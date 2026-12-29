//! mpv: se lanza con la URL y se sigue la posición por su IPC (socket Unix, o tubería con
//! nombre en Windows).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::{FuturoReproduccion, Peticion, Posicion, Reproductor};

pub struct Mpv {
    /// Ejecutable.
    pub programa: String,
    /// Argumentos extra (p. ej. `--fullscreen`).
    pub argumentos: Vec<String>,
}

impl Reproductor for Mpv {
    fn nombre(&self) -> &str {
        "mpv"
    }

    fn manda_cabeceras(&self) -> bool {
        true
    }

    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        posicion: &'a (dyn Fn(Posicion) + Send + Sync),
    ) -> FuturoReproduccion<'a> {
        Box::pin(self.reproducir_(peticion, posicion))
    }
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

impl Mpv {
    async fn reproducir_(
        &self,
        peticion: Peticion,
        posicion: &(dyn Fn(Posicion) + Send + Sync),
    ) -> Result<()> {
        let (socket, ruta_opciones) = rutas_ipc();
        // El token va en un archivo de opciones privado y no en la línea de órdenes, que
        // cualquier usuario del equipo puede ver con `ps`.
        let opciones = ArchivoOpciones::crear(&ruta_opciones, &peticion.token)?;
        let mut orden = Command::new(&self.programa);
        // Sin ventana de consola negra al lado del vídeo (p. ej. al abrir desde el navegador).
        #[cfg(windows)]
        orden.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let mut hijo = orden
            .arg(format!("--input-ipc-server={}", socket.display()))
            .arg(format!("--include={}", opciones.0.display()))
            .arg(format!("--force-media-title={}", peticion.titulo))
            .args(peticion.inicio.map(|s| format!("--start={s:.1}")))
            // mpv decodifica por software si no se le dice otra cosa; por hardware gasta mucha menos
            // CPU y batería. auto-safe usa el hardware solo donde va bien.
            // Solo si el mpv.conf del usuario no elige ya (lo de la línea de órdenes manda), y antes
            // de `argumentos` para que se pueda cambiar desde [reproductor].
            .args((!hwdec_en_mpv_conf()).then_some("--hwdec=auto-safe"))
            .args(&self.argumentos)
            .arg("--")
            .arg(&peticion.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| {
                t!(
                    "no se pudo ejecutar «%{programa}»; ¿está instalado mpv?",
                    programa = self.programa
                )
                .to_string()
            })?;

        // Esperar a que mpv cree el socket.
        let mut conexion = None;
        for _ in 0..50 {
            if let Ok(c) = conectar(&socket).await {
                conexion = Some(c);
                break;
            }
            if let Ok(Some(estado)) = hijo.try_wait() {
                anyhow::bail!(
                    "{}",
                    t!("mpv se cerró al arrancar (%{estado})", estado = estado)
                );
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let Some(conexion) = conexion else {
            let _ = hijo.wait().await;
            anyhow::bail!("{}", t!("no se pudo conectar con mpv"));
        };

        // Con el socket abierto, mpv ya ha leído sus opciones: el archivo sobra.
        drop(opciones);
        let (lectura, mut escritura) = tokio::io::split(conexion);
        escritura
            .write_all(
                b"{\"command\":[\"observe_property\",1,\"percent-pos\"]}\n\
                  {\"command\":[\"observe_property\",2,\"time-pos\"]}\n",
            )
            .await?;

        let (mut pct, mut seg) = (None, None);
        let mut lineas = BufReader::new(lectura).lines();
        while let Ok(Some(linea)) = lineas.next_line().await {
            match propiedad(&linea) {
                Some(("percent-pos", v)) => pct = Some(v),
                Some(("time-pos", v)) => seg = Some(v),
                _ => continue,
            }
            if let (Some(porcentaje), Some(segundos)) = (pct, seg) {
                posicion(Posicion {
                    porcentaje,
                    segundos,
                });
            }
        }
        let _ = hijo.wait().await;
        if cfg!(unix) {
            let _ = std::fs::remove_file(&socket);
        }
        Ok(())
    }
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

/// Nombre y valor numérico de un cambio de propiedad de mpv, si lo es.
fn propiedad(linea: &str) -> Option<(&'static str, f64)> {
    let v: Value = serde_json::from_str(linea).ok()?;
    if v.get("event")?.as_str()? != "property-change" {
        return None;
    }
    let nombre = match v.get("name")?.as_str()? {
        "percent-pos" => "percent-pos",
        "time-pos" => "time-pos",
        _ => return None,
    };
    Some((nombre, v.get("data")?.as_f64()?))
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
    fn lee_propiedades() {
        let l = r#"{"event":"property-change","id":1,"name":"percent-pos","data":86.5}"#;
        assert_eq!(propiedad(l), Some(("percent-pos", 86.5)));
        let l = r#"{"event":"property-change","id":2,"name":"time-pos","data":12.25}"#;
        assert_eq!(propiedad(l), Some(("time-pos", 12.25)));
        assert_eq!(
            propiedad(r#"{"event":"property-change","id":1,"name":"percent-pos"}"#),
            None
        );
        assert_eq!(
            propiedad(r#"{"event":"property-change","id":3,"name":"volume","data":50}"#),
            None
        );
        assert_eq!(
            propiedad(r#"{"data":null,"error":"success","request_id":0}"#),
            None
        );
    }
}
