//! Configuración del servidor (`/etc/aw-servidor/config.toml` por defecto).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    /// Carpeta con el anime (la misma que comparte Samba).
    pub biblioteca: PathBuf,
    /// Dirección y puerto donde escuchar.
    #[serde(default = "por_defecto_escuchar")]
    pub escuchar: String,
    /// Token que deben enviar los clientes (`Authorization: Bearer …`).
    pub token: String,
    /// Base de datos SQLite.
    #[serde(default = "por_defecto_bd")]
    pub bd: PathBuf,
}

fn por_defecto_escuchar() -> String {
    "0.0.0.0:8081".into()
}

fn por_defecto_bd() -> PathBuf {
    "/var/lib/aw-servidor/aw.db".into()
}

impl Config {
    pub fn cargar(ruta: &Path) -> Result<Config> {
        let texto = std::fs::read_to_string(ruta)
            .with_context(|| format!("no se pudo leer la configuración {}", ruta.display()))?;
        let config: Config = toml::from_str(&texto)
            .with_context(|| format!("error en la configuración {}", ruta.display()))?;
        if config.token.len() < 16 {
            bail!(
                "el token debe tener al menos 16 caracteres (genera uno con `aw-servidor token`)"
            );
        }
        if !config.biblioteca.is_dir() {
            bail!(
                "la biblioteca {} no existe o no es una carpeta",
                config.biblioteca.display()
            );
        }
        Ok(config)
    }
}

/// Genera un token aleatorio leyendo de /dev/urandom.
pub fn generar_token() -> Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
