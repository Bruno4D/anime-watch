//! VLC: se le da un enlace firmado (no puede mandar la cabecera con el token) y se le pregunta
//! por dónde va a su interfaz HTTP, que solo escucha en 127.0.0.1, en un puerto libre y con
//! una contraseña aleatoria nueva cada vez.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::process::Command;

use super::{FuturoReproduccion, Peticion, Posicion, Reproductor, Video};

/// Si VLC se cierra antes de esto sin haber contestado, no se avisa (se abrió y se cerró).
const SIN_RESPUESTA: Duration = Duration::from_secs(30);

pub struct Vlc {
    pub programa: String,
    pub argumentos: Vec<String>,
}

impl Reproductor for Vlc {
    fn nombre(&self) -> &str {
        "VLC"
    }

    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        posicion: &'a (dyn Fn(Posicion) + Send + Sync),
    ) -> FuturoReproduccion<'a> {
        Box::pin(self.reproducir_(peticion, posicion))
    }
}

impl Vlc {
    async fn reproducir_(
        &self,
        peticion: Peticion,
        posicion: &(dyn Fn(Posicion) + Send + Sync),
    ) -> Result<()> {
        let puerto = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let clave = clave_aleatoria()?;
        let mut orden = Command::new(&self.programa);
        orden
            .args(argumentos(puerto, &clave))
            .args(&self.argumentos)
            .args(lista(&peticion.videos))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut hijo = orden.spawn().with_context(|| {
            t!(
                "no se pudo ejecutar «%{programa}»; ¿está instalado?",
                programa = self.programa
            )
            .to_string()
        })?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()?;
        let base = format!("http://127.0.0.1:{puerto}/requests");
        // Los ids de VLC de los vídeos de la lista, cuando los diga.
        let mut ids = Vec::new();
        let (empezo, mut respondio) = (std::time::Instant::now(), false);
        loop {
            tokio::select! {
                r = hijo.wait() => {
                    r?;
                    // Abierto un buen rato sin contestar nunca: su interfaz HTTP no funciona
                    // (en algunas distribuciones va en un paquete aparte, p. ej. vlc-plugin-lua).
                    if !respondio && empezo.elapsed() > SIN_RESPUESTA {
                        anyhow::bail!(
                            "{}",
                            t!("no dijo por dónde ibas (¿tiene la interfaz web, el módulo «lua»?): marca el episodio con + si lo terminaste")
                        );
                    }
                    return Ok(());
                }
                () = tokio::time::sleep(Duration::from_secs(1)) => {
                    let total = peticion.videos.len();
                    if ids.len() < total
                        && let Some(v) = consultar(&http, &format!("{base}/playlist.json"), &clave).await
                    {
                        ids = leer_lista(&v, total);
                    }
                    if let Some(v) = consultar(&http, &format!("{base}/status.json"), &clave).await
                        && let Some(p) = leer_estado(&v, &ids)
                    {
                        respondio = true;
                        posicion(p);
                    }
                }
            }
        }
    }
}

/// Opciones de VLC para esta reproducción (sin los enlaces ni los argumentos del usuario).
fn argumentos(puerto: u16, clave: &str) -> Vec<String> {
    vec![
        // Una instancia nueva: con «solo una», el enlace iría a otra ya abierta y esta
        // terminaría al momento.
        "--no-one-instance".into(),
        "--play-and-exit".into(),
        "--extraintf=http".into(),
        "--http-host=127.0.0.1".into(),
        format!("--http-port={puerto}"),
        format!("--http-password={clave}"),
    ]
}

/// Los vídeos para la línea de órdenes: las opciones con «:» son del enlace que va delante.
fn lista(videos: &[Video]) -> Vec<String> {
    let mut a = Vec::new();
    for v in videos {
        a.push(v.url.clone());
        a.push(format!(":meta-title={}", v.titulo));
        a.extend(v.inicio.map(|s| format!(":start-time={s:.1}")));
    }
    a
}

/// Lo que dice la interfaz HTTP de VLC (None si aún no responde).
async fn consultar(http: &reqwest::Client, url: &str, clave: &str) -> Option<Value> {
    let r = http
        .get(url)
        .basic_auth("", Some(clave))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    r.json().await.ok()
}

/// Los ids de los primeros `total` vídeos de `playlist.json`, en orden. Es un árbol: carpetas
/// («Playlist», y detrás la biblioteca de medios) con `children` y vídeos de tipo «leaf».
fn leer_lista(v: &Value, total: usize) -> Vec<u64> {
    fn recorrer(v: &Value, ids: &mut Vec<u64>) {
        if v["type"] == "leaf" {
            ids.extend(id(&v["id"]));
        }
        for hijo in v["children"].as_array().into_iter().flatten() {
            recorrer(hijo, ids);
        }
    }
    let mut ids = Vec::new();
    recorrer(v, &mut ids);
    ids.truncate(total);
    ids
}

/// Un id de VLC: un número o, según dónde, un número en texto.
fn id(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

/// `{"currentplid": 4, "time": 120, "length": 1440, "position": 0.083, …}` → posición en el
/// vídeo con ese id (None si no hay vídeo o no es de la lista).
fn leer_estado(v: &Value, ids: &[u64]) -> Option<Posicion> {
    let actual = id(&v["currentplid"])?;
    let video = ids.iter().position(|&i| i == actual)?;
    let duracion = v["length"].as_f64().filter(|&d| d > 0.0)?;
    let segundos = v["time"].as_f64()?;
    let porcentaje = v["position"]
        .as_f64()
        .unwrap_or(segundos / duracion)
        .clamp(0.0, 1.0)
        * 100.0;
    Some(Posicion {
        video,
        porcentaje,
        segundos,
    })
}

fn clave_aleatoria() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b)
        .map_err(|e| anyhow::anyhow!("{}", t!("sin números aleatorios: %{e}", e = e)))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lee_el_estado() {
        let ids = leer_lista(
            &json!({ "type": "node", "id": "1", "children": [
                { "type": "node", "id": "2", "name": "Playlist", "children": [
                    { "type": "leaf", "id": "4", "current": "current" },
                    { "type": "leaf", "id": "5" }
                ] },
                { "type": "node", "id": "3", "name": "Media Library", "children": [
                    { "type": "leaf", "id": "9" }
                ] }
            ] }),
            2,
        );
        assert_eq!(ids, [4, 5]);
        let leer = |mut v: Value| {
            v["currentplid"] = 5.into();
            leer_estado(&v, &ids)
        };
        let p = leer(json!({ "time": 720, "length": 1440, "position": 0.5 })).unwrap();
        assert_eq!((p.video, p.segundos, p.porcentaje), (1, 720.0, 50.0));
        // Algo que ha añadido el usuario no es ningún episodio.
        let otro = json!({ "currentplid": 9, "time": 720, "length": 1440 });
        assert!(leer_estado(&otro, &ids).is_none());
        // Sin «position», de la duración.
        let p = leer(json!({ "time": 360, "length": 1440 })).unwrap();
        assert_eq!(p.porcentaje, 25.0);
        // Aún sin vídeo cargado.
        assert!(leer(json!({ "time": 0, "length": 0, "position": 0.0 })).is_none());
        assert!(leer(json!({ "state": "stopped" })).is_none());
    }

    #[test]
    fn opciones_de_vlc() {
        let v = |n: u32, inicio| Video {
            url: format!("http://x/ver/{n}.mkv?firma=1"),
            titulo: format!("Serie — {n}"),
            inicio,
        };
        let a = argumentos(4321, "abc");
        assert!(a.contains(&"--http-host=127.0.0.1".to_string()));
        assert!(a.contains(&"--http-port=4321".to_string()));
        assert!(a.contains(&"--http-password=abc".to_string()));
        // Las opciones de cada vídeo van detrás de su enlace.
        assert_eq!(
            lista(&[v(3, Some(95.0)), v(4, None)]),
            [
                "http://x/ver/3.mkv?firma=1",
                ":meta-title=Serie — 3",
                ":start-time=95.0",
                "http://x/ver/4.mkv?firma=1",
                ":meta-title=Serie — 4",
            ]
        );
    }

    /// Contra una interfaz HTTP de VLC simulada: con la contraseña responde, sin ella no.
    #[tokio::test]
    async fn pregunta_a_la_interfaz_http() {
        use axum::{Router, http::HeaderMap, routing::get};
        let app = Router::new().route(
            "/requests/status.json",
            get(|h: HeaderMap| async move {
                // «:abc» en base64.
                if h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Basic OmFiYw==") {
                    Ok(axum::Json(
                        json!({ "time": 100, "length": 1000, "position": 0.1 }),
                    ))
                } else {
                    Err(axum::http::StatusCode::UNAUTHORIZED)
                }
            }),
        );
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/requests/status.json",
            escucha.local_addr().unwrap()
        );
        tokio::spawn(async move { axum::serve(escucha, app).await });
        let http = reqwest::Client::new();
        let v = consultar(&http, &url, "abc").await.unwrap();
        assert_eq!(v["time"], 100);
        assert!(consultar(&http, &url, "mala").await.is_none());
    }
}
