//! Modo standalone: el servidor dentro del propio `aw`, escuchando solo en 127.0.0.1.
//!
//! La interfaz no distingue los modos: habla por HTTP con «un servidor» que aquí está en el
//! mismo proceso (o en `aw servidor`, en segundo plano), así que todo funciona igual que con el
//! servidor en otra máquina.
//!
//! Solo puede haber un servidor local por usuario (comparten base de datos y qBittorrent): el
//! que tiene el cerrojo `servidor.lock` sirve la biblioteca y apunta en `servidor.json` cómo
//! conectarse; los demás `aw` usan ese.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tracing::{error, info};

use crate::config::{self, ConfigLocal, ConfigServidor, dir_datos, expandir};
use crate::servidor::Servidor;

/// Cuánto esperar a que responda el servidor local de otro `aw` que acaba de arrancar.
const ESPERA_OTRO: Duration = Duration::from_secs(20);
/// Con este tamaño se empieza otro registro (y se guarda uno de los anteriores).
const MAXIMO_REGISTRO: u64 = 5 * 1024 * 1024;

fn ruta_registro() -> Result<PathBuf> {
    Ok(dir_datos()?.join("servidor.log"))
}

fn ruta_info() -> Result<PathBuf> {
    Ok(dir_datos()?.join("servidor.json"))
}

fn abrir_cerrojo() -> Result<File> {
    let datos = dir_datos()?;
    std::fs::create_dir_all(&datos)
        .with_context(|| t!("no se pudo crear %{datos}", datos = datos.display()).to_string())?;
    let ruta = datos.join("servidor.lock");
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&ruta)
        .with_context(|| t!("no se pudo abrir %{ruta}", ruta = ruta.display()).to_string())
}

/// Para la interfaz: usa el servidor local que ya esté en marcha (`aw servidor` u otro `aw`)
/// o arranca uno dentro de este proceso.
pub async fn conectar(c: &ConfigLocal) -> Result<ConfigServidor> {
    let cerrojo = abrir_cerrojo()?;
    match cerrojo.try_lock() {
        Ok(()) => {
            iniciar_registro(false)?;
            let (servicio, escucha, conexion) = preparar(c).await?;
            tokio::spawn(async move {
                // El cerrojo se suelta cuando termina el servidor (o al salir de aw).
                let _cerrojo = cerrojo;
                if let Err(e) = servicio.servir(escucha).await {
                    error!("el servidor local se ha detenido: {e:#}");
                }
            });
            Ok(conexion)
        }
        Err(TryLockError::WouldBlock) => {
            let limite = tokio::time::Instant::now() + ESPERA_OTRO;
            loop {
                if let Some(c) = en_marcha().await {
                    return Ok(c);
                }
                if tokio::time::Instant::now() >= limite {
                    bail!(
                        "{}",
                        t!(
                            "hay otro servidor local en marcha, pero no responde; mira %{ruta_registro} o, si \
                         está como servicio, `%{como_ver_registro}`",
                            ruta_registro = ruta_registro()?.display(),
                            como_ver_registro = crate::servicio::como_ver_registro()
                        )
                    );
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
        Err(TryLockError::Error(e)) => Err(e).context(t!("no se pudo comprobar el servidor local")),
    }
}

/// `aw servidor`: el servidor local sin interfaz, hasta que lo paren. Si la interfaz tiene
/// el suyo dentro, espera a que se cierre y entonces toma el relevo.
pub async fn servir(c: &ConfigLocal) -> Result<()> {
    iniciar_registro(true)?;
    let cerrojo = abrir_cerrojo()?;
    let cerrojo = match cerrojo.try_lock() {
        Ok(()) => cerrojo,
        Err(TryLockError::WouldBlock) => {
            info!("otro aw tiene el servidor local; espero a que se cierre");
            tokio::task::spawn_blocking(move || cerrojo.lock().map(|()| cerrojo)).await??
        }
        Err(TryLockError::Error(e)) => return Err(e.into()),
    };
    let (servicio, escucha, _) = preparar(c).await?;
    let resultado = servicio.servir(escucha).await;
    drop(cerrojo);
    resultado
}

/// El servidor local de otro proceso, si responde.
pub async fn en_marcha() -> Option<ConfigServidor> {
    let texto = std::fs::read_to_string(ruta_info().ok()?).ok()?;
    let c: ConfigServidor = serde_json::from_str(&texto).ok()?;
    Servidor::new(&c.url, &c.token)
        .estado(Duration::from_secs(5))
        .await
        .ok()?;
    Some(c)
}

/// Abre la base de datos, escucha en un puerto libre y apunta cómo conectarse.
/// Solo debe llamarse con el cerrojo tomado.
async fn preparar(
    c: &ConfigLocal,
) -> Result<(
    aw_servidor::Servicio,
    tokio::net::TcpListener,
    ConfigServidor,
)> {
    let biblioteca = expandir(&c.biblioteca);
    if !biblioteca.is_dir() {
        bail!(
            "{}",
            t!(
                "la biblioteca %{biblioteca} ([local] en %{ruta_config}) no existe o no es una carpeta",
                biblioteca = biblioteca.display(),
                ruta_config = config::ruta_config()?.display()
            )
        );
    }
    let token = aw_servidor::generar_token()?;
    let q = &c.qbittorrent;
    let servicio = aw_servidor::Servicio::abrir(aw_servidor::Config {
        biblioteca,
        escuchar: "127.0.0.1:0".into(),
        token: token.clone(),
        bd: c
            .bd
            .as_deref()
            .map(expandir)
            .unwrap_or(dir_datos()?.join("biblioteca.db")),
        qbittorrent: aw_servidor::ConfigQbit {
            url: q
                .url
                .clone()
                .unwrap_or_else(|| aw_servidor::ConfigQbit::default().url),
            usuario: q.usuario.clone(),
            contraseña: q.contraseña.clone(),
            carpeta: q.carpeta.as_deref().map(expandir),
            interfaz_web: q.interfaz_web.unwrap_or(true),
        },
        nekobt: c.nekobt.clone(),
        seguridad: c.seguridad.clone(),
        api_anilist: None,
        nyaa: None,
    })?;
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context(t!("no se pudo abrir un puerto local para el servidor"))?;
    let dir = escucha.local_addr()?;
    info!("servidor local en http://{dir}");
    let conexion = ConfigServidor {
        url: format!("http://{dir}"),
        token,
    };
    // Privado: lleva el token.
    config::escribir(&ruta_info()?, &serde_json::to_vec(&conexion)?, true)?;
    Ok((servicio, escucha, conexion))
}

/// Registro del servidor: a la terminal (o al journal) con `aw servidor`; a un archivo con la
/// interfaz, que ocupa la terminal.
pub fn iniciar_registro(terminal: bool) -> Result<()> {
    let filtro = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "aw_servidor=info,aw=info,tower_http=warn".into());
    let base = tracing_subscriber::fmt().with_env_filter(filtro);
    let _ = if terminal {
        base.with_ansi(std::io::stderr().is_terminal())
            .with_writer(std::io::stderr)
            .try_init()
    } else {
        let ruta = ruta_registro()?;
        apartar_si_es_grande(&ruta, MAXIMO_REGISTRO);
        let archivo = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&ruta)
            .with_context(|| t!("no se pudo abrir %{ruta}", ruta = ruta.display()).to_string())?;
        base.with_ansi(false)
            .with_writer(Mutex::new(archivo))
            .try_init()
    };
    Ok(())
}

/// `servidor.log` pasa a ser `servidor.log.1` si ya es grande, para que no crezca sin fin.
fn apartar_si_es_grande(ruta: &Path, maximo: u64) {
    if std::fs::metadata(ruta).is_ok_and(|m| m.len() > maximo) {
        // Si no se puede, se sigue con el mismo.
        let _ = std::fs::rename(ruta, ruta.with_extension("log.1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_registro_no_crece_sin_fin() {
        let dir = std::env::temp_dir().join(format!("aw-prueba-registro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (ruta, anterior) = (dir.join("servidor.log"), dir.join("servidor.log.1"));
        apartar_si_es_grande(&ruta, 3);
        std::fs::write(&ruta, "abc").unwrap();
        apartar_si_es_grande(&ruta, 3);
        assert!(ruta.exists() && !anterior.exists());
        std::fs::write(&anterior, "viejo").unwrap();
        std::fs::write(&ruta, "abcd").unwrap();
        apartar_si_es_grande(&ruta, 3);
        assert!(!ruta.exists());
        assert_eq!(std::fs::read_to_string(&anterior).unwrap(), "abcd");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
