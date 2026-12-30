//! Emparejamiento automático: busca en AniList el título de cada serie nueva y lo acepta
//! solo si hay una coincidencia exacta e inequívoca. Lo demás queda «sin identificar».
//!
//! Lo que falta por consultar se saca cada vez de la base de datos, así que no se pierde nada
//! aunque AniList no conteste o el servidor se reinicie.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Result;
use aw_comun::ahora;
use aw_comun::anilist::{self, Cliente, ResultadoBusqueda};
use aw_comun::nombre;
use tracing::{info, warn};

use crate::Estado;
use crate::bd::Bd;

/// Pausa entre búsquedas para respetar el límite de AniList (~30 por minuto).
const PAUSA: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 2500 });
/// Lo que ya se sabe se vuelve a mirar sin prisa: puede ser la biblioteca entera.
const PAUSA_REPASO: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 20_000 });
/// Volver a intentar las series sin coincidencia pasado este tiempo.
const REINTENTAR_FALLIDAS: i64 = 7 * 24 * 3600;
/// Cuánto esperar si AniList no responde; cada vez que vuelve a fallar, el doble.
const REINTENTO: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 60_000 });
const REINTENTO_MAXIMO: Duration = Duration::from_secs(30 * 60);
/// Cuánto se deja estar una consulta que AniList no acepta (p. ej. de un anime que ya no existe).
const APARTADA: Duration = Duration::from_secs(24 * 3600);
/// Sin nada que hacer, cada cuánto se mira si ya toca volver a preguntar por algo.
const REPASO: Duration = Duration::from_secs(3600);

/// Elige el resultado cuyo título normalizado coincide exactamente con la búsqueda.
/// Si varios coinciden, se prefiere el de formato TV; si sigue habiendo empate, ninguno.
/// Si no hay ninguno, prueba a interpretar un número final suelto como temporada
/// («… Seikatsu 2» → «… Seikatsu 2nd Season»).
pub fn elegir(clave: &str, resultados: &[ResultadoBusqueda]) -> Option<(u64, String)> {
    elegir_exacto(clave, resultados).or_else(|| {
        let variante = nombre::variante_temporada(clave)?;
        elegir_exacto(&variante, resultados)
    })
}

/// Texto para la búsqueda en AniList: devuelve los «:» que Windows no admite en nombres.
pub fn texto_busqueda(texto: &str) -> String {
    texto.replace(['ː', '꞉', '∶', '：'], ":")
}

fn elegir_exacto(clave: &str, resultados: &[ResultadoBusqueda]) -> Option<(u64, String)> {
    let exactos: Vec<&ResultadoBusqueda> = resultados
        .iter()
        .filter(|r| r.titulos().any(|t| nombre::normalizar(t) == clave))
        .collect();
    let elegido = match exactos.as_slice() {
        [uno] => *uno,
        [] => return None,
        varios => {
            let tv: Vec<_> = varios
                .iter()
                .filter(|r| r.format.as_deref() == Some("TV"))
                .collect();
            match tv.as_slice() {
                [uno] => **uno,
                _ => return None,
            }
        }
    };
    Some((elegido.id, elegido.titulo.preferido.clone()))
}

/// Una consulta a AniList por hacer (de una en una, respetando el límite).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Tarea {
    /// Buscar el título de una serie: (clave normalizada, texto de búsqueda).
    Buscar(String, String),
    /// Averiguar episodios y secuela de un anime (para la numeración continua).
    Medio(u64),
    /// Lo mismo de uno que ya se sabe, por si ha cambiado.
    Repasar(u64),
}

pub async fn trabajar(estado: Arc<Estado>) {
    let cliente = estado.cliente_anilist(None);
    let mut apartadas: HashMap<Tarea, Instant> = HashMap::new();
    let mut espera = REINTENTO;
    loop {
        let est = estado.clone();
        let faltan = tokio::task::spawn_blocking(move || pendientes(&est.bd)).await;
        let mut faltan = match faltan.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(v) => v,
            Err(e) => {
                warn!("error buscando qué falta por identificar: {e:#}");
                tokio::time::sleep(REINTENTO).await;
                continue;
            }
        };
        apartadas.retain(|_, hasta| *hasta > Instant::now());
        faltan.retain(|t| !apartadas.contains_key(t));
        let quedan = series_por_buscar(&faltan);
        estado.emparejando.store(quedan, Ordering::Relaxed);
        let Some(tarea) = faltan.into_iter().next() else {
            tokio::select! {
                _ = estado.aviso_emparejar.notified() => {}
                _ = tokio::time::sleep(REPASO) => {}
            }
            continue;
        };
        let r = match &tarea {
            Tarea::Buscar(clave, texto) => buscar(&estado, &cliente, clave, texto).await,
            Tarea::Medio(id) | Tarea::Repasar(id) => medio(&estado, &cliente, *id).await,
        };
        let Err(e) = r else {
            espera = REINTENTO;
            tokio::time::sleep(PAUSA).await;
            if matches!(tarea, Tarea::Repasar(_)) {
                // Si llega algo nuevo, va antes.
                tokio::select! {
                    _ = estado.aviso_emparejar.notified() => {}
                    _ = tokio::time::sleep(PAUSA_REPASO) => {}
                }
            }
            continue;
        };
        let error = e.downcast_ref::<anilist::Error>();
        if error.is_some_and(anilist::Error::es_pasajero) {
            // Lo demás tampoco saldría ahora.
            warn!("{e}: se vuelve a intentar en {} s", espera.as_secs());
            estado.emparejando.store(0, Ordering::Relaxed);
            tokio::time::sleep(espera).await;
            espera = (espera * 2).min(REINTENTO_MAXIMO);
        } else {
            warn!("no ha salido la consulta {tarea:?}: {e:#}");
            apartadas.insert(tarea, Instant::now() + APARTADA);
            tokio::time::sleep(PAUSA).await;
        }
    }
}

/// Lo que falta por consultar, sin repetir: primero los títulos sin identificar, después los
/// datos de los anime ya vinculados y, al final, los que pueden haber cambiado.
fn pendientes(bd: &Bd) -> Result<Vec<Tarea>> {
    let mut v = Vec::new();
    for (clave, texto) in bd.por_emparejar()? {
        let ya = bd.busqueda(&clave)?;
        let ya =
            ya.is_some_and(|b| b.media_id.is_some() || ahora() - b.fecha < REINTENTAR_FALLIDAS);
        if !ya && !clave.is_empty() {
            v.push(Tarea::Buscar(clave, texto));
        }
    }
    let (faltan, viejos) = bd.medios_por_pedir()?;
    v.extend(faltan.into_iter().map(Tarea::Medio));
    v.extend(viejos.into_iter().map(Tarea::Repasar));
    Ok(v)
}

/// Lo que se enseña de lo pendiente: los títulos por buscar o, mientras solo falten datos de los
/// ya encontrados, uno (aún pueden cambiar de temporada algún episodio). Repasar los que ya se
/// saben no se nota.
fn series_por_buscar(pendientes: &[Tarea]) -> usize {
    let cuantos = |f: fn(&Tarea) -> bool| pendientes.iter().filter(|t| f(t)).count();
    let titulos = cuantos(|t| matches!(t, Tarea::Buscar(..)));
    titulos.max(cuantos(|t| matches!(t, Tarea::Medio(_))).min(1))
}

/// Repite una consulta a AniList mientras el problema sea el límite de peticiones.
async fn con_reintentos<T, F, Fut>(mut consulta: F) -> Result<T, anilist::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, anilist::Error>>,
{
    loop {
        match consulta().await {
            Err(anilist::Error::Limite(s)) => {
                warn!("límite de AniList; esperando {s} s");
                tokio::time::sleep(Duration::from_secs(s.max(5))).await;
            }
            r => return r,
        }
    }
}

async fn buscar(estado: &Estado, cliente: &Cliente, clave: &str, texto: &str) -> Result<()> {
    let consulta = texto_busqueda(texto);
    let resultados = con_reintentos(|| cliente.buscar(&consulta, 10)).await?;
    let elegido = elegir(clave, &resultados);
    match &elegido {
        Some((id, titulo)) => info!("«{texto}» → {titulo} ({id})"),
        None => info!("«{texto}»: sin coincidencia clara, queda sin identificar"),
    }
    let (id, titulo) = elegido.unzip();
    estado.bd.guardar_busqueda(clave, id, titulo.as_deref())
}

async fn medio(estado: &Estado, cliente: &Cliente, id: u64) -> Result<()> {
    let m = con_reintentos(|| cliente.info_medio(id)).await?;
    info!(
        "{} ({id}): {} episodios, secuela {:?}",
        m.titulo,
        m.episodios.map_or("?".to_string(), |n| n.to_string()),
        m.secuela
    );
    estado.bd.guardar_medio(&m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::anilist::Titulo;

    fn r(id: u64, romaji: &str, english: Option<&str>, format: &str) -> ResultadoBusqueda {
        ResultadoBusqueda {
            id,
            titulo: Titulo {
                preferido: romaji.into(),
                romaji: Some(romaji.into()),
                english: english.map(Into::into),
                native: None,
            },
            synonyms: vec![],
            format: Some(format.into()),
            episodes: None,
            season_year: None,
            status: None,
            nota_media: None,
        }
    }

    /// Un AniList que las tres primeras veces no contesta bien: lo que ha fallado se repite solo, y
    /// ninguna consulta se hace de más.
    #[tokio::test]
    async fn se_repite_lo_que_falla() {
        use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
        use serde_json::{Value, json};
        use std::sync::Mutex;

        let dir = tempfile::tempdir().unwrap();
        for f in ["Dandadan - 01.mkv", "Dandadan - 02.mkv", "Otra - 01.mkv"] {
            std::fs::write(dir.path().join(f), b"x").unwrap();
        }
        let pedidas: Arc<Mutex<Vec<String>>> = Default::default();
        let anotadas = pedidas.clone();
        let graphql = move |Json(p): Json<Value>| async move {
            let v = &p["variables"];
            let que = v["q"].as_str().map(str::to_string);
            let que = que.unwrap_or_else(|| v["id"].to_string());
            let n = {
                let mut a = anotadas.lock().unwrap();
                a.push(que.clone());
                a.len()
            };
            if n <= 3 {
                return (StatusCode::BAD_GATEWAY, "<html>caído</html>").into_response();
            }
            let titulo = |t: &str| json!({"userPreferred": t, "romaji": t});
            let datos = match que.as_str() {
                "Dandadan" => json!({"Page": {"media": [
                    {"id": 7, "title": titulo("Dandadan"), "synonyms": [], "format": "TV"}]}}),
                "7" => json!({"Media": {"id": 7, "episodes": 12, "title": titulo("Dandadan"),
                    "relations": {"edges": []}}}),
                _ => json!({"Page": {"media": []}}),
            };
            Json(json!({ "data": datos })).into_response()
        };
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut c = crate::tests::config(dir.path());
        c.api_anilist = Some(format!("http://{}", escucha.local_addr().unwrap()));
        let rutas = Router::new().route("/", post(graphql));
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        let estado = crate::Servicio::abrir(c).unwrap().estado;
        tokio::spawn(trabajar(estado.clone()));

        // Llegan con el servidor en marcha.
        crate::escaner::escanear(&estado).await.unwrap();
        let limite = Instant::now() + Duration::from_secs(10);
        while !pendientes(&estado.bd).unwrap().is_empty() {
            assert!(Instant::now() < limite, "{:?}", pedidas.lock().unwrap());
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let archivos = estado.bd.biblioteca().unwrap();
        let de_dandadan = archivos.iter().filter(|a| a.media_id == Some(7));
        assert_eq!(de_dandadan.count(), 2);
        // Las tres que fallaron, y después cada cosa una sola vez.
        let mut pedidas = pedidas.lock().unwrap().split_off(3);
        pedidas.sort();
        assert_eq!(pedidas, ["7", "Dandadan", "Otra"]);
        while estado.emparejando.load(Ordering::Relaxed) > 0 {
            assert!(Instant::now() < limite);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[test]
    fn lo_que_se_ensena_de_lo_pendiente() {
        let titulo = |t: &str| Tarea::Buscar(t.into(), t.into());
        assert_eq!(series_por_buscar(&[]), 0);
        let v = [
            titulo("a"),
            titulo("b"),
            Tarea::Medio(1),
            Tarea::Medio(2),
            Tarea::Repasar(3),
        ];
        assert_eq!(series_por_buscar(&v), 2);
        assert_eq!(series_por_buscar(&v[2..]), 1);
        assert_eq!(series_por_buscar(&v[4..]), 0);
    }

    #[test]
    fn elige_coincidencia_exacta() {
        let rs = [
            r(
                176301,
                "Kusuriya no Hitorigoto 2nd Season",
                Some("The Apothecary Diaries Season 2"),
                "TV",
            ),
            r(186148, "Maomao no Hitorigoto 2nd Season", None, "ONA"),
        ];
        let clave = nombre::normalizar("Kusuriya no Hitorigoto Season 2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(176301));
        // Por título inglés también.
        let clave = nombre::normalizar("The Apothecary Diaries S2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(176301));
    }

    #[test]
    fn sin_coincidencia_exacta_no_adivina() {
        let rs = [r(1, "Sousou no Frieren 2nd Season", None, "TV")];
        assert_eq!(elegir(&nombre::normalizar("Sousou no Frieren"), &rs), None);
    }

    #[test]
    fn numero_final_como_temporada() {
        let rs = [
            r(21355, "Re:Zero kara Hajimeru Isekai Seikatsu", None, "TV"),
            r(
                108632,
                "Re:Zero kara Hajimeru Isekai Seikatsu 2nd Season",
                None,
                "TV",
            ),
        ];
        let clave = nombre::normalizar("ReːZero kara Hajimeru Isekai Seikatsu 2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(108632));
        let clave = nombre::normalizar("ReːZero kara Hajimeru Isekai Seikatsu");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(21355));
        assert_eq!(
            texto_busqueda("ReːZero kara Hajimeru"),
            "Re:Zero kara Hajimeru"
        );
    }

    #[test]
    fn empate_se_resuelve_por_tv_o_nada() {
        let rs = [r(1, "Hyouka", None, "TV"), r(2, "Hyouka", None, "OVA")];
        assert_eq!(elegir("hyouka", &rs).map(|e| e.0), Some(1));
        let rs = [r(1, "Hyouka", None, "TV"), r(2, "Hyouka", None, "TV")];
        assert_eq!(elegir("hyouka", &rs), None);
    }
}
