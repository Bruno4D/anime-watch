//! Configuración del servidor (`/etc/aw-servidor/config.toml` por defecto).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::nekobt::ConfigNekobt;
use crate::seguridad::ConfigSeguridad;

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
    #[serde(default)]
    pub qbittorrent: ConfigQbit,
    #[serde(default)]
    pub nekobt: ConfigNekobt,
    #[serde(default)]
    pub seguridad: ConfigSeguridad,
    /// Otra API de AniList en lugar de la de verdad (para las pruebas; no se lee del TOML).
    #[serde(skip)]
    pub api_anilist: Option<String>,
    /// Otra dirección en lugar de nyaa.si (ídem).
    #[serde(skip)]
    pub nyaa: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ConfigQbit {
    /// Interfaz web de qBittorrent vista desde el servidor.
    #[serde(default = "por_defecto_qbit")]
    pub url: String,
    /// Credenciales de la interfaz web. Si se omiten, qBittorrent debe permitir el acceso sin
    /// contraseña desde el servidor («Omitir autenticación para clientes en localhost», o una
    /// lista blanca de red que incluya la IP con la que se conecta).
    pub usuario: Option<String>,
    /// En el TOML va entre comillas (`"contraseña" = …`) o sin ñ (`contrasena`).
    #[serde(alias = "contrasena")]
    pub contraseña: Option<String>,
    /// Carpeta donde qBittorrent guarda las descargas; por defecto, la de la biblioteca.
    /// Cada serie va a una subcarpeta con su título.
    pub carpeta: Option<PathBuf>,
    /// `false`: qBittorrent no tiene la interfaz web; los torrents se le pasan abriendo el
    /// programa (`qbittorrent --save-path=… <url>`), y lo que necesita ver los torrents
    /// (descargas automáticas, lista de descargas, organizar) queda desactivado.
    #[serde(default = "si")]
    pub interfaz_web: bool,
}

impl Default for ConfigQbit {
    fn default() -> Self {
        Self {
            url: por_defecto_qbit(),
            usuario: None,
            contraseña: None,
            carpeta: None,
            interfaz_web: true,
        }
    }
}

fn si() -> bool {
    true
}

fn por_defecto_qbit() -> String {
    "http://127.0.0.1:8080".into()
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
                "el token debe tener al menos 16 caracteres (genera uno con `aw servidor token`)"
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

/// Genera un token aleatorio (con el generador del sistema: también en Windows).
pub fn generar_token() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no se pudo generar el token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
