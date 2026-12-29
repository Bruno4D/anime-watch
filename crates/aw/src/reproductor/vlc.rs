//! VLC: se le da un enlace firmado (no puede mandar la cabecera con el token) y se le pregunta
//! por dónde va a su interfaz HTTP, que solo escucha en 127.0.0.1, en un puerto libre y con
//! una contraseña aleatoria nueva cada vez.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::process::Command;

use super::{FuturoReproduccion, Peticion, Posicion, Reproductor};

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
            .args(argumentos(&peticion, puerto, &clave))
            .args(&self.argumentos)
            .arg(&peticion.url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut hijo = orden.spawn().with_context(|| {
            t!(
                "no se pudo ejecutar «%{programa}»; ¿está instalado VLC?",
                programa = self.programa
            )
            .to_string()
        })?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()?;
        let url = format!("http://127.0.0.1:{puerto}/requests/status.json");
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
                            t!("VLC no dijo por dónde ibas (¿tiene la interfaz web, el módulo «lua»?): marca el episodio con + si lo terminaste")
                        );
                    }
                    return Ok(());
                }
                () = tokio::time::sleep(Duration::from_secs(1)) => {
                    if let Some(p) = consultar(&http, &url, &clave).await {
                        respondio = true;
                        posicion(p);
                    }
                }
            }
        }
    }
}

/// Opciones de VLC para esta reproducción (sin el enlace ni los argumentos del usuario).
fn argumentos(p: &Peticion, puerto: u16, clave: &str) -> Vec<String> {
    let mut a = vec![
        // Una instancia nueva: con «solo una», el enlace iría a otra ya abierta y esta
        // terminaría al momento.
        "--no-one-instance".into(),
        "--play-and-exit".into(),
        "--extraintf=http".into(),
        "--http-host=127.0.0.1".into(),
        format!("--http-port={puerto}"),
        format!("--http-password={clave}"),
        format!("--meta-title={}", p.titulo),
    ];
    if let Some(s) = p.inicio {
        a.push(format!("--start-time={s:.1}"));
    }
    a
}

/// Por dónde va, según la interfaz HTTP de VLC (None si aún no responde o no hay vídeo).
async fn consultar(http: &reqwest::Client, url: &str, clave: &str) -> Option<Posicion> {
    let r = http
        .get(url)
        .basic_auth("", Some(clave))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    leer_estado(&r.json::<Value>().await.ok()?)
}

/// `{"time": 120, "length": 1440, "position": 0.083, …}` → posición.
fn leer_estado(v: &Value) -> Option<Posicion> {
    let duracion = v["length"].as_f64().filter(|&d| d > 0.0)?;
    let segundos = v["time"].as_f64()?;
    let porcentaje = v["position"]
        .as_f64()
        .unwrap_or(segundos / duracion)
        .clamp(0.0, 1.0)
        * 100.0;
    Some(Posicion {
        porcentaje,
        segundos,
    })
}

fn clave_aleatoria() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("sin números aleatorios: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lee_el_estado() {
        let p = leer_estado(&json!({ "time": 720, "length": 1440, "position": 0.5 })).unwrap();
        assert_eq!((p.segundos, p.porcentaje), (720.0, 50.0));
        // Sin «position», de la duración.
        let p = leer_estado(&json!({ "time": 360, "length": 1440 })).unwrap();
        assert_eq!(p.porcentaje, 25.0);
        // Aún sin vídeo cargado.
        assert!(leer_estado(&json!({ "time": 0, "length": 0, "position": 0.0 })).is_none());
        assert!(leer_estado(&json!({ "state": "stopped" })).is_none());
    }

    #[test]
    fn opciones_de_vlc() {
        let p = Peticion {
            url: "http://x/ver/a.mkv?firma=1".into(),
            token: String::new(),
            titulo: "Serie — 3".into(),
            inicio: Some(95.0),
        };
        let a = argumentos(&p, 4321, "abc");
        assert!(a.contains(&"--http-host=127.0.0.1".to_string()));
        assert!(a.contains(&"--http-port=4321".to_string()));
        assert!(a.contains(&"--http-password=abc".to_string()));
        assert!(a.contains(&"--start-time=95.0".to_string()));
        assert!(a.contains(&"--meta-title=Serie — 3".to_string()));
        // El enlace no va aquí (va el último, tras los argumentos del usuario).
        assert!(!a.iter().any(|x| x.contains("firma")));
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
        let p = consultar(&http, &url, "abc").await.unwrap();
        assert_eq!((p.segundos, p.porcentaje), (100.0, 10.0));
        assert!(consultar(&http, &url, "mala").await.is_none());
    }
}
