//! Episodios vistos desde la web u otros equipos: el servidor los anota en AniList con la
//! sesión que tiene guardada.
//!
//! Cada aviso se guarda en la base de datos antes de contestar, así que no se pierde aunque
//! AniList no responda o el servidor se reinicie: se reintenta hasta que entra, caduca
//! (`CADUCIDAD`) o falla demasiadas veces por algo que no es pasajero (`MAX_INTENTOS`).

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use aw_comun::anilist::{Cliente, Error};
use tracing::{info, warn};

use crate::Estado;
use crate::bd::Bd;

/// Cada cuánto se reintenta lo pendiente si no llega ningún aviso nuevo.
const REINTENTO: Duration = Duration::from_secs(2 * 60);
/// Un episodio visto hace más de una semana ya no se anota.
const CADUCIDAD: i64 = 7 * 24 * 3600;
/// Fallos que no son de red ni del límite de AniList antes de rendirse con un episodio.
const MAX_INTENTOS: u32 = 5;

/// Cómo ha ido una pasada por la cola.
#[derive(Debug, PartialEq, Eq)]
pub enum Pasada {
    /// Todo anotado (o descartado).
    AlDia,
    /// Queda algo; con el motivo para enseñarlo, y cuánto esperar si AniList lo pidió.
    Pendiente {
        error: String,
        espera: Option<Duration>,
    },
}

pub async fn trabajar(estado: Arc<Estado>) {
    loop {
        let espera = match pasada_con_sesion(&estado).await {
            Ok(Pasada::AlDia) => {
                estado.anotar_error_anilist(None);
                None
            }
            Ok(Pasada::Pendiente { error, espera }) => {
                estado.anotar_error_anilist(Some(error));
                espera
            }
            Err(e) => {
                warn!("error con los episodios vistos: {e:#}");
                estado.anotar_error_anilist(Some(format!("{e:#}")));
                None
            }
        };
        tokio::select! {
            _ = estado.aviso_vistos.notified() => {}
            _ = tokio::time::sleep(espera.unwrap_or(REINTENTO)) => {}
        }
    }
}

async fn pasada_con_sesion(estado: &Estado) -> Result<Pasada> {
    let Some((token, usuario_id, _)) = estado.bd.sesion_anilist()? else {
        return Ok(Pasada::AlDia);
    };
    let cliente = estado.cliente_anilist(Some(token));
    pasada(&estado.bd, &cliente, usuario_id).await
}

/// Intenta anotar todo lo pendiente, en el orden en que se vio.
pub async fn pasada(bd: &Bd, cliente: &Cliente, usuario_id: u64) -> Result<Pasada> {
    let mut fallo = None;
    for (media_id, episodio, creado, intentos) in bd.vistos_pendientes()? {
        if aw_comun::ahora() - creado > CADUCIDAD {
            warn!("ep {episodio} de {media_id}: visto hace más de una semana, no se anota");
            bd.quitar_visto(media_id, episodio)?;
            continue;
        }
        match anotar(cliente, usuario_id, media_id, episodio).await {
            Ok(()) => bd.quitar_visto(media_id, episodio)?,
            // Pasajero o de la sesión: lo demás tampoco entraría ahora.
            Err(Error::Limite(s)) => {
                return Ok(Pasada::Pendiente {
                    error: Error::Limite(s).to_string(),
                    espera: Some(Duration::from_secs(s.max(1))),
                });
            }
            Err(e) if e.es_pasajero() || matches!(e, Error::NoAutorizado) => {
                return Ok(Pasada::Pendiente {
                    error: e.to_string(),
                    espera: None,
                });
            }
            Err(e) if intentos + 1 >= MAX_INTENTOS => {
                warn!("ep {episodio} de {media_id}: no se pudo anotar ({e}); se descarta");
                bd.quitar_visto(media_id, episodio)?;
            }
            Err(e) => {
                warn!("ep {episodio} de {media_id}: no se pudo anotar ({e}); se reintentará");
                bd.fallo_visto(media_id, episodio)?;
                fallo = Some(e.to_string());
            }
        }
    }
    Ok(match fallo {
        None => Pasada::AlDia,
        Some(error) => Pasada::Pendiente {
            error,
            espera: None,
        },
    })
}

/// Anota en AniList que se ha visto `episodio`, con las mismas reglas que el TUI (sube el
/// progreso si iba por debajo, completa al llegar al final…). Si no está en tu lista, nada.
async fn anotar(
    cliente: &Cliente,
    usuario_id: u64,
    media_id: u64,
    episodio: u32,
) -> Result<(), Error> {
    match cliente.ver_episodio(usuario_id, media_id, episodio).await? {
        Some(e) => info!(
            "«{}»: visto el ep {episodio}, va por el {}",
            e.media.titulo.preferido, e.progreso
        ),
        None => info!("ep {episodio} de {media_id} visto, pero no está en tu lista: no se anota"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use axum::{Json, Router, extract::State, routing::post};
    use serde_json::{Value, json};

    use super::*;

    /// AniList de mentira: una sola entrada (anime 7, 12 episodios) y lo que se guarda.
    #[derive(Default)]
    struct Falso {
        progreso: Mutex<u32>,
        estado: Mutex<String>,
        guardados: Mutex<Vec<Value>>,
        /// Contestar con «demasiadas peticiones».
        limite: Mutex<bool>,
        /// No aceptar lo que se guarda.
        rechaza: Mutex<bool>,
    }

    async fn graphql(
        State(f): State<Arc<Falso>>,
        Json(p): Json<Value>,
    ) -> axum::response::Response {
        use axum::response::IntoResponse;
        if *f.limite.lock().unwrap() {
            return (
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", "3")],
            )
                .into_response();
        }
        let query = p["query"].as_str().unwrap_or_default();
        let vars = &p["variables"];
        if query.contains("SaveMediaListEntry") {
            if *f.rechaza.lock().unwrap() {
                return Json(json!({ "errors": [{ "message": "No me gusta", "status": 400 }] }))
                    .into_response();
            }
            f.guardados.lock().unwrap().push(vars.clone());
            if let Some(n) = vars["p"].as_u64() {
                *f.progreso.lock().unwrap() = n as u32;
            }
            if let Some(s) = vars["s"].as_str() {
                *f.estado.lock().unwrap() = s.to_string();
            }
        } else if vars["m"] != 7 {
            return Json(json!({ "data": { "MediaList": null },
                "errors": [{ "message": "Not Found.", "status": 404 }] }))
            .into_response();
        }
        let entrada = json!({
            "id": 1, "status": *f.estado.lock().unwrap(), "progress": *f.progreso.lock().unwrap(),
            "score": 0, "updatedAt": 0,
            "media": { "id": 7, "episodes": 12, "siteUrl": "", "synonyms": [],
                "title": { "userPreferred": "Serie" } }
        });
        let clave = if query.contains("SaveMediaListEntry") {
            "SaveMediaListEntry"
        } else {
            "MediaList"
        };
        Json(json!({ "data": { clave: entrada } })).into_response()
    }

    async fn falso() -> (Arc<Falso>, Cliente) {
        let f = Arc::new(Falso::default());
        *f.estado.lock().unwrap() = "CURRENT".into();
        *f.progreso.lock().unwrap() = 3;
        let app = Router::new()
            .route("/", post(graphql))
            .with_state(f.clone());
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", escucha.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(escucha, app).await });
        (f, Cliente::new(Some("t".into())).con_api(&url))
    }

    #[tokio::test]
    async fn anota_lo_visto_y_vacia_la_cola() {
        let (f, cliente) = falso().await;
        let bd = Bd::en_memoria().unwrap();
        bd.encolar_visto(7, 5).unwrap();
        // Ya visto: no hace falta guardar nada.
        bd.encolar_visto(7, 2).unwrap();
        // No está en tu lista: se descarta sin error.
        bd.encolar_visto(99, 1).unwrap();
        assert_eq!(pasada(&bd, &cliente, 1).await.unwrap(), Pasada::AlDia);
        assert_eq!(*f.progreso.lock().unwrap(), 5);
        assert_eq!(f.guardados.lock().unwrap().len(), 1);
        assert_eq!(bd.num_vistos_pendientes().unwrap(), 0);
        // El último episodio completa.
        bd.encolar_visto(7, 12).unwrap();
        pasada(&bd, &cliente, 1).await.unwrap();
        assert_eq!(*f.estado.lock().unwrap(), "COMPLETED");
    }

    #[tokio::test]
    async fn con_el_limite_de_anilist_espera_y_no_pierde_nada() {
        let (f, cliente) = falso().await;
        let bd = Bd::en_memoria().unwrap();
        bd.encolar_visto(7, 5).unwrap();
        *f.limite.lock().unwrap() = true;
        let p = pasada(&bd, &cliente, 1).await.unwrap();
        assert!(
            matches!(&p, Pasada::Pendiente { espera: Some(d), .. } if *d == Duration::from_secs(3)),
            "{p:?}"
        );
        assert_eq!(bd.num_vistos_pendientes().unwrap(), 1);
        *f.limite.lock().unwrap() = false;
        assert_eq!(pasada(&bd, &cliente, 1).await.unwrap(), Pasada::AlDia);
        assert_eq!(*f.progreso.lock().unwrap(), 5);
    }

    #[tokio::test]
    async fn se_dice_por_que_no_se_ha_podido_anotar() {
        let (f, cliente) = falso().await;
        let bd = Bd::en_memoria().unwrap();
        bd.encolar_visto(7, 5).unwrap();
        *f.rechaza.lock().unwrap() = true;
        for _ in 1..MAX_INTENTOS {
            let Pasada::Pendiente { error, .. } = pasada(&bd, &cliente, 1).await.unwrap() else {
                panic!("debería quedar pendiente");
            };
            assert!(error.contains("No me gusta"), "{error}");
        }
        // Al último intento se descarta: no se insiste para siempre.
        assert_eq!(pasada(&bd, &cliente, 1).await.unwrap(), Pasada::AlDia);
        assert_eq!(bd.num_vistos_pendientes().unwrap(), 0);
    }

    #[tokio::test]
    async fn sin_conexion_se_queda_en_la_cola() {
        let bd = Bd::en_memoria().unwrap();
        bd.encolar_visto(7, 5).unwrap();
        let cliente = Cliente::new(Some("t".into())).con_api("http://127.0.0.1:9/");
        let p = pasada(&bd, &cliente, 1).await.unwrap();
        assert!(matches!(p, Pasada::Pendiente { espera: None, .. }), "{p:?}");
        assert_eq!(bd.num_vistos_pendientes().unwrap(), 1);
    }
}
