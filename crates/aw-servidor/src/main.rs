//! aw-servidor: servicio de biblioteca de anime para `aw`.

use std::path::PathBuf;

use anyhow::{Context, Result};
use aw_servidor::{Config, Servicio};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about = "Servicio de biblioteca de anime para aw")]
struct Cli {
    /// Archivo de configuración.
    #[arg(short, long, default_value = "/etc/aw-servidor/config.toml")]
    config: PathBuf,
    #[command(subcommand)]
    orden: Option<Orden>,
}

#[derive(Subcommand)]
enum Orden {
    /// Genera un token aleatorio para la configuración.
    Token,
    /// Escanea la biblioteca una vez, muestra el resultado y sale.
    Escanear,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Los textos de aw-comun (subtítulos, errores) van en español en el servidor.
    rust_i18n::set_locale("es");
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "aw_servidor=info,tower_http=warn".into()),
        )
        .init();

    let cli = Cli::parse();
    if let Some(Orden::Token) = cli.orden {
        println!("{}", aw_servidor::generar_token()?);
        return Ok(());
    }

    let config = Config::cargar(&cli.config)?;
    let escuchar = config.escuchar.clone();
    let servicio = Servicio::abrir(config)?;

    if let Some(Orden::Escanear) = cli.orden {
        for linea in servicio.informe_escaneo()? {
            println!("{linea}");
        }
        return Ok(());
    }

    let escucha = tokio::net::TcpListener::bind(&escuchar)
        .await
        .with_context(|| format!("no se pudo escuchar en {escuchar}"))?;
    servicio.servir(escucha).await
}
