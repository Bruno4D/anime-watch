//! Modo standalone: `aw-servidor` dentro del propio `aw`, escuchando solo en 127.0.0.1.
//!
//! La interfaz no distingue los modos: habla por HTTP con «un servidor» que aquí está en el
//! mismo proceso, así que todo funciona igual que con el servidor en otra máquina.

use std::fs::OpenOptions;
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use tracing::{error, info};

use crate::config::{self, ConfigLocal, ConfigServidor, dir_datos, expandir};

/// Registro del servidor local (la terminal la ocupa la interfaz).
fn ruta_registro() -> Result<std::path::PathBuf> {
    Ok(dir_datos()?.join("servidor.log"))
}

/// Arranca el servidor local y devuelve cómo conectarse a él.
pub async fn arrancar(c: &ConfigLocal) -> Result<ConfigServidor> {
    let biblioteca = expandir(&c.biblioteca);
    if !biblioteca.is_dir() {
        bail!(
            "la biblioteca {} ([local] en {}) no existe o no es una carpeta",
            biblioteca.display(),
            config::ruta_config()?.display()
        );
    }
    let datos = dir_datos()?;
    std::fs::create_dir_all(&datos)
        .with_context(|| format!("no se pudo crear {}", datos.display()))?;
    iniciar_registro()?;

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
            .unwrap_or_else(|| datos.join("biblioteca.db")),
        qbittorrent: aw_servidor::ConfigQbit {
            url: q
                .url
                .clone()
                .unwrap_or_else(|| aw_servidor::ConfigQbit::default().url),
            usuario: q.usuario.clone(),
            contraseña: q.contraseña.clone(),
            carpeta: q.carpeta.as_deref().map(expandir),
        },
    })?;
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("no se pudo abrir un puerto local para el servidor")?;
    let dir = escucha.local_addr()?;
    info!("servidor local en http://{dir}");
    tokio::spawn(async move {
        if let Err(e) = servicio.servir(escucha).await {
            error!("el servidor local se ha detenido: {e:#}");
        }
    });
    Ok(ConfigServidor {
        url: format!("http://{dir}"),
        token,
    })
}

fn iniciar_registro() -> Result<()> {
    let ruta = ruta_registro()?;
    let archivo = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
        .with_context(|| format!("no se pudo abrir {}", ruta.display()))?;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "aw_servidor=info,aw=info".into()),
        )
        .with_ansi(false)
        .with_writer(Mutex::new(archivo))
        .try_init();
    Ok(())
}
