//! Reproducción con mpv y seguimiento del progreso por su socket IPC.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::Command;

use crate::config::ConfigReproductor;

/// Qué reproducir.
pub struct Peticion {
    pub url: String,
    pub token: String,
    pub titulo: String,
}

/// Eventos que se envían a la interfaz.
#[derive(Debug)]
pub enum Evento {
    /// Se ha superado el umbral: el episodio cuenta como visto.
    Visto,
    /// mpv se ha cerrado.
    Cerrado,
    Error(String),
}

fn ruta_socket() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    dir.join(format!("aw-mpv-{}-{n}.sock", std::process::id()))
}

/// Lanza mpv y llama a `avisar` con cada evento. Termina cuando mpv se cierra.
pub async fn reproducir(config: &ConfigReproductor, peticion: Peticion, avisar: impl Fn(Evento)) {
    if let Err(e) = reproducir_(config, peticion, &avisar).await {
        avisar(Evento::Error(format!("{e:#}")));
    }
    avisar(Evento::Cerrado);
}

async fn reproducir_(
    config: &ConfigReproductor,
    peticion: Peticion,
    avisar: &impl Fn(Evento),
) -> Result<()> {
    let socket = ruta_socket();
    // El token va en un archivo de opciones privado y no en la línea de órdenes, que
    // cualquier usuario del equipo puede ver con `ps`.
    let opciones = ArchivoOpciones::crear(&socket.with_extension("conf"), &peticion.token)?;
    let mut hijo = Command::new(&config.mpv)
        .arg(format!("--input-ipc-server={}", socket.display()))
        .arg(format!("--include={}", opciones.0.display()))
        .arg(format!("--force-media-title={}", peticion.titulo))
        .args(&config.argumentos)
        .arg("--")
        .arg(&peticion.url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("no se pudo ejecutar «{}»; ¿está instalado mpv?", config.mpv))?;

    // Esperar a que mpv cree el socket.
    let mut conexion = None;
    for _ in 0..50 {
        if let Ok(c) = UnixStream::connect(&socket).await {
            conexion = Some(c);
            break;
        }
        if let Ok(Some(estado)) = hijo.try_wait() {
            anyhow::bail!("mpv se cerró al arrancar ({estado})");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let Some(conexion) = conexion else {
        let _ = hijo.wait().await;
        anyhow::bail!("no se pudo conectar con mpv");
    };

    // Con el socket abierto, mpv ya ha leído sus opciones: el archivo sobra.
    drop(opciones);
    let (lectura, mut escritura) = conexion.into_split();
    escritura
        .write_all(b"{\"command\":[\"observe_property\",1,\"percent-pos\"]}\n")
        .await?;

    let umbral = config.umbral_visto.clamp(0.0, 1.0) * 100.0;
    let mut visto = false;
    let mut lineas = BufReader::new(lectura).lines();
    while let Ok(Some(linea)) = lineas.next_line().await {
        if visto {
            continue;
        }
        if let Some(pos) = porcentaje(&linea)
            && pos >= umbral
        {
            visto = true;
            avisar(Evento::Visto);
        }
    }
    let _ = hijo.wait().await;
    let _ = std::fs::remove_file(&socket);
    Ok(())
}

/// Archivo temporal (permisos 600) con la cabecera de autenticación para mpv. Se borra al
/// soltarlo.
struct ArchivoOpciones(PathBuf);

impl ArchivoOpciones {
    fn crear(ruta: &std::path::Path, token: &str) -> Result<Self> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        // Un token con comillas o saltos de línea rompería (o ampliaría) el archivo.
        if token
            .chars()
            .any(|c| c.is_control() || c == '"' || c == ',')
        {
            anyhow::bail!("el token del servidor tiene caracteres no válidos");
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(ruta)
            .with_context(|| format!("no se pudo crear {}", ruta.display()))?;
        let archivo = Self(ruta.to_path_buf());
        writeln!(f, "http-header-fields=\"Authorization: Bearer {token}\"")?;
        Ok(archivo)
    }
}

impl Drop for ArchivoOpciones {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Extrae `percent-pos` de un mensaje de mpv, si lo es.
fn porcentaje(linea: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(linea).ok()?;
    if v.get("event")?.as_str()? != "property-change" || v.get("name")?.as_str()? != "percent-pos" {
        return None;
    }
    v.get("data")?.as_f64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archivo_de_opciones_privado_y_temporal() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aw-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("mpv.conf");
        let a = ArchivoOpciones::crear(&ruta, "abc123").unwrap();
        let meta = std::fs::metadata(&ruta).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            std::fs::read_to_string(&ruta).unwrap(),
            "http-header-fields=\"Authorization: Bearer abc123\"\n"
        );
        drop(a);
        assert!(!ruta.exists());
        assert!(ArchivoOpciones::crear(&ruta, "a\"\nb").is_err());
        assert!(!ruta.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn lee_porcentaje() {
        let l = r#"{"event":"property-change","id":1,"name":"percent-pos","data":86.5}"#;
        assert_eq!(porcentaje(l), Some(86.5));
        assert_eq!(
            porcentaje(r#"{"event":"property-change","id":1,"name":"percent-pos"}"#),
            None
        );
        assert_eq!(
            porcentaje(r#"{"data":null,"error":"success","request_id":0}"#),
            None
        );
    }
}
