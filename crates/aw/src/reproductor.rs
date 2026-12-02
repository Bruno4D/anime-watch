//! Reproducción con mpv y seguimiento del progreso por su IPC (socket Unix, o tubería con
//! nombre en Windows).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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

/// Dónde escucha mpv (socket o tubería) y dónde va su archivo de opciones.
fn rutas_ipc() -> (PathBuf, PathBuf) {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = format!("aw-mpv-{}-{n}", std::process::id());
    let ipc = if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\{base}"))
    } else {
        dir.join(format!("{base}.sock"))
    };
    (ipc, dir.join(format!("{base}.conf")))
}

#[cfg(unix)]
async fn conectar(ipc: &std::path::Path) -> std::io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(ipc).await
}

#[cfg(windows)]
async fn conectar(
    ipc: &std::path::Path,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(ipc)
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
    let (socket, ruta_opciones) = rutas_ipc();
    // El token va en un archivo de opciones privado y no en la línea de órdenes, que
    // cualquier usuario del equipo puede ver con `ps`.
    let opciones = ArchivoOpciones::crear(&ruta_opciones, &peticion.token)?;
    let mut hijo = Command::new(&config.mpv)
        .arg(format!("--input-ipc-server={}", socket.display()))
        .arg(format!("--include={}", opciones.0.display()))
        .arg(format!("--force-media-title={}", peticion.titulo))
        // mpv decodifica por software si no se le dice otra cosa, y un HEVC 1080p de 10 bits
        // puede no llegar a tiempo (tirones). auto-safe usa el hardware solo donde va bien.
        // Solo si el mpv.conf del usuario no elige ya (lo de la línea de órdenes manda), y antes
        // de `argumentos` para que se pueda cambiar desde [reproductor].
        .args((!hwdec_en_mpv_conf()).then_some("--hwdec=auto-safe"))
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
        if let Ok(c) = conectar(&socket).await {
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
    let (lectura, mut escritura) = tokio::io::split(conexion);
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
    if cfg!(unix) {
        let _ = std::fs::remove_file(&socket);
    }
    Ok(())
}

/// ¿Elige el `mpv.conf` del usuario cómo decodificar (`hwdec=…`)?
fn hwdec_en_mpv_conf() -> bool {
    let dir = if cfg!(windows) {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("mpv"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("mpv"))
    };
    dir.and_then(|d| std::fs::read_to_string(d.join("mpv.conf")).ok())
        .is_some_and(|t| elige_hwdec(&t))
}

/// ¿Hay una opción `hwdec` en este mpv.conf (fuera de los perfiles)?
fn elige_hwdec(conf: &str) -> bool {
    conf.lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with('['))
        .any(|l| {
            let l = l.strip_prefix("--").unwrap_or(l);
            l.strip_prefix("hwdec")
                .is_some_and(|r| r.trim_start().starts_with('='))
        })
}

/// Archivo temporal (permisos 600) con la cabecera de autenticación para mpv. Se borra al
/// soltarlo.
struct ArchivoOpciones(PathBuf);

impl ArchivoOpciones {
    fn crear(ruta: &std::path::Path, token: &str) -> Result<Self> {
        use std::io::Write;
        // Un token con comillas o saltos de línea rompería (o ampliaría) el archivo.
        if token
            .chars()
            .any(|c| c.is_control() || c == '"' || c == ',')
        {
            anyhow::bail!("el token del servidor tiene caracteres no válidos");
        }
        let mut opciones = std::fs::OpenOptions::new();
        opciones.write(true).create_new(true);
        // En Windows, la carpeta temporal ya es solo del usuario.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opciones, 0o600);
        let mut f = opciones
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
        let dir = std::env::temp_dir().join(format!("aw-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("mpv.conf");
        let a = ArchivoOpciones::crear(&ruta, "abc123").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(&ruta).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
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
    fn hwdec_del_mpv_conf() {
        assert!(elige_hwdec("slang=es\nhwdec=vaapi\n"));
        assert!(elige_hwdec("  hwdec = no"));
        assert!(!elige_hwdec("# hwdec=vaapi\nhwdec-codecs=all\n"));
        assert!(!elige_hwdec("slang=es\n[perfil]\nhwdec=vaapi\n"));
        assert!(!elige_hwdec(""));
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
