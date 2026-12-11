//! Configuración (`~/.config/aw/config.toml`), sesión de AniList y caché local.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use aw_comun::anilist::{Cambios, Entrada};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

fn dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("", "", "aw").context(t!("no se pudo determinar el directorio personal"))
}

pub fn ruta_config() -> Result<PathBuf> {
    Ok(dirs()?.config_dir().join("config.toml"))
}

fn ruta_sesion() -> Result<PathBuf> {
    Ok(dirs()?.config_dir().join("sesion.json"))
}

fn ruta_cache_lista() -> Result<PathBuf> {
    Ok(dirs()?.cache_dir().join("lista.json"))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub anilist: ConfigAnilist,
    /// Conexión con aw-servidor (opcional: sin ella solo funciona la lista).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub servidor: Option<ConfigServidor>,
    /// Modo standalone: la biblioteca está en este PC y el servidor va dentro de `aw`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<ConfigLocal>,
    #[serde(default)]
    pub reproductor: ConfigReproductor,
    #[serde(default)]
    pub descargas: ConfigDescargas,
    #[serde(default, skip_serializing_if = "ConfigInterfaz::por_defecto")]
    pub interfaz: ConfigInterfaz,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigInterfaz {
    /// `"auto"` (el del sistema), `"es"` o `"en"`.
    #[serde(default)]
    pub idioma: crate::idioma::Idioma,
}

impl ConfigInterfaz {
    fn por_defecto(&self) -> bool {
        self.idioma == crate::idioma::Idioma::Auto
    }
}

/// Preferencias para ordenar los resultados de nyaa.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigDescargas {
    /// Grupos preferidos, de más a menos (p. ej. `["Erai-raws", "SubsPlease"]`).
    #[serde(default)]
    pub grupos_preferidos: Vec<String>,
    /// Resolución preferida (`"1080p"`, `"720p"`…).
    pub resolucion: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigServidor {
    /// Por ejemplo `http://192.168.1.10:8081` (o la IP de WireGuard).
    pub url: String,
    /// El mismo token que en la configuración del servidor.
    pub token: String,
}

/// `[local]`: lo mismo que `/etc/aw-servidor/config.toml`, sin token ni dirección (se escucha
/// solo en 127.0.0.1, en un puerto libre, con un token nuevo en cada arranque).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigLocal {
    /// Carpeta con el anime. Admite `~/`.
    pub biblioteca: String,
    /// Base de datos; por defecto `~/.local/share/aw/biblioteca.db`.
    pub bd: Option<String>,
    #[serde(default)]
    pub qbittorrent: ConfigQbitLocal,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigQbitLocal {
    /// Interfaz web de qBittorrent; por defecto `http://127.0.0.1:8080`.
    pub url: Option<String>,
    pub usuario: Option<String>,
    /// En el TOML va entre comillas (`"contraseña" = …`) o sin ñ (`contrasena`).
    #[serde(alias = "contrasena")]
    pub contraseña: Option<String>,
    /// Carpeta de descargas; por defecto la biblioteca. Admite `~/`.
    pub carpeta: Option<String>,
    /// `false`: sin interfaz web; aw abre los torrents en qBittorrent y no hay descargas
    /// automáticas, lista de descargas ni organizar. Por defecto, `true`.
    pub interfaz_web: Option<bool>,
}

/// Expande `~/` al directorio personal.
pub fn expandir(ruta: &str) -> PathBuf {
    match ruta.strip_prefix("~/") {
        Some(resto) => directories::BaseDirs::new()
            .map(|d| d.home_dir().join(resto))
            .unwrap_or_else(|| PathBuf::from(ruta)),
        None => PathBuf::from(ruta),
    }
}

#[cfg_attr(not(feature = "local"), allow(dead_code))]
pub fn dir_datos() -> Result<PathBuf> {
    Ok(dirs()?.data_dir().to_path_buf())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigReproductor {
    /// Ejecutable de mpv.
    #[serde(default = "por_defecto_mpv")]
    pub mpv: String,
    /// Argumentos extra para mpv (p. ej. `["--fullscreen"]`).
    #[serde(default)]
    pub argumentos: Vec<String>,
    /// Fracción vista a partir de la cual el episodio cuenta como visto (0.85 = 85 %).
    #[serde(default = "por_defecto_umbral")]
    pub umbral_visto: f64,
}

impl Default for ConfigReproductor {
    fn default() -> Self {
        Self {
            mpv: por_defecto_mpv(),
            argumentos: Vec::new(),
            umbral_visto: por_defecto_umbral(),
        }
    }
}

fn por_defecto_mpv() -> String {
    "mpv".into()
}

fn por_defecto_umbral() -> f64 {
    0.85
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigAnilist {
    /// Id de un cliente propio de https://anilist.co/settings/developer (por defecto, el de aw)
    pub client_id: Option<String>,
}

impl Config {
    pub fn cargar() -> Result<Config> {
        let ruta = ruta_config()?;
        match fs::read_to_string(&ruta) {
            Ok(texto) => toml::from_str(&texto).with_context(|| {
                t!(
                    "error en el archivo de configuración %{ruta}",
                    ruta = ruta.display()
                )
                .to_string()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e)
                .with_context(|| t!("no se pudo leer %{ruta}", ruta = ruta.display()).to_string()),
        }
    }
}

/// Guarda los grupos preferidos en `[descargas]` del archivo de configuración, sin tocar el
/// resto (comentarios y orden incluidos).
pub fn guardar_grupos_preferidos(grupos: &[String]) -> Result<()> {
    editar(|texto| con_grupos_preferidos(texto, grupos))
}

/// Cambia el archivo de configuración con `cambio` (texto actual → texto nuevo), conservando
/// lo que no toque: comentarios, orden y demás secciones.
pub fn editar(cambio: impl FnOnce(&str) -> Result<String>) -> Result<()> {
    let ruta = ruta_config()?;
    let texto = match fs::read_to_string(&ruta) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(e)
                .with_context(|| t!("no se pudo leer %{ruta}", ruta = ruta.display()).to_string());
        }
    };
    let nuevo = cambio(&texto).with_context(|| {
        t!(
            "error en el archivo de configuración %{ruta}",
            ruta = ruta.display()
        )
        .to_string()
    })?;
    // Privado: puede contener el token del servidor o la contraseña de qBittorrent.
    escribir(&ruta, nuevo.as_bytes(), true)
}

fn con_grupos_preferidos(texto: &str, grupos: &[String]) -> Result<String> {
    let mut doc: toml_edit::DocumentMut = texto.parse()?;
    let tabla = doc
        .entry("descargas")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .context(t!("«descargas» no es una tabla"))?;
    let lista: toml_edit::Array = grupos.iter().map(String::as_str).collect();
    tabla.insert("grupos_preferidos", toml_edit::value(lista));
    Ok(doc.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sesion {
    pub token: String,
    pub usuario_id: u64,
    pub usuario: String,
}

impl Sesion {
    pub fn cargar() -> Result<Option<Sesion>> {
        let ruta = ruta_sesion()?;
        match fs::read_to_string(&ruta) {
            Ok(texto) => Ok(Some(
                serde_json::from_str(&texto).context(t!("sesión corrupta; ejecuta `aw login`"))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn guardar(&self) -> Result<()> {
        escribir(
            &ruta_sesion()?,
            serde_json::to_string_pretty(self)?.as_bytes(),
            true,
        )
    }

    pub fn borrar() -> Result<bool> {
        let ruta = ruta_sesion()?;
        match fs::remove_file(ruta) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

/// Última lista descargada, para arrancar al instante y sin conexión.
pub fn cargar_cache_lista() -> Option<Vec<Entrada>> {
    let texto = fs::read_to_string(ruta_cache_lista().ok()?).ok()?;
    serde_json::from_str(&texto).ok()
}

pub fn guardar_cache_lista(lista: &[Entrada]) -> Result<()> {
    escribir(&ruta_cache_lista()?, &serde_json::to_vec(lista)?, false)
}

fn ruta_pendientes() -> Result<PathBuf> {
    Ok(dirs()?.cache_dir().join("pendientes.json"))
}

/// Cambios que no se pudieron enviar a AniList (id del anime → cambios).
pub fn cargar_pendientes() -> HashMap<u64, Cambios> {
    ruta_pendientes()
        .ok()
        .and_then(|r| fs::read_to_string(r).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn guardar_pendientes(pendientes: &HashMap<u64, Cambios>) -> Result<()> {
    let ruta = ruta_pendientes()?;
    if pendientes.is_empty() {
        match fs::remove_file(&ruta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => return Ok(()),
        }
    }
    escribir(&ruta, &serde_json::to_vec(pendientes)?, false)
}

fn ruta_posiciones() -> Result<PathBuf> {
    Ok(dirs()?.cache_dir().join("posiciones.json"))
}

/// Por dónde ibas en cada episodio a medias (ver `posiciones`).
pub fn cargar_posiciones<T: serde::de::DeserializeOwned>() -> Option<T> {
    let texto = fs::read_to_string(ruta_posiciones().ok()?).ok()?;
    serde_json::from_str(&texto).ok()
}

pub fn guardar_posiciones(posiciones: &impl Serialize) -> Result<()> {
    escribir(&ruta_posiciones()?, &serde_json::to_vec(posiciones)?, false)
}

fn ruta_portada(media_id: u64) -> Result<PathBuf> {
    Ok(dirs()?
        .cache_dir()
        .join("portadas")
        .join(format!("{media_id}.img")))
}

pub fn cargar_portada(media_id: u64) -> Option<Vec<u8>> {
    fs::read(ruta_portada(media_id).ok()?).ok()
}

pub fn guardar_portada(media_id: u64, datos: &[u8]) -> Result<()> {
    escribir(&ruta_portada(media_id)?, datos, false)
}

/// Escritura atómica (archivo temporal + rename). `privado` = permisos 0600.
pub fn escribir(ruta: &PathBuf, datos: &[u8], privado: bool) -> Result<()> {
    if let Some(dir) = ruta.parent() {
        fs::create_dir_all(dir)?;
    }
    // En Windows no hay permisos Unix; la carpeta del usuario (%APPDATA%) ya es suya.
    #[cfg(not(unix))]
    let _ = privado;
    let tmp = ruta.with_extension("tmp");
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if privado {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .with_context(|| t!("no se pudo escribir %{tmp}", tmp = tmp.display()).to_string())?;
        // `mode` solo cuenta al crear: si quedó un temporal de antes, ajustarlo también.
        #[cfg(unix)]
        if privado {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(datos)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, ruta)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcion_en_la_seccion_equivocada_da_error() {
        let mal = "[anilist]\nclient_id = \"1\"\nurl = \"http://x:8081\"\ntoken = \"t\"\n";
        let e = toml::from_str::<Config>(mal).unwrap_err().to_string();
        assert!(e.contains("unknown field"), "{e}");
        let bien =
            "[anilist]\nclient_id = \"1\"\n\n[servidor]\nurl = \"http://x:8081\"\ntoken = \"t\"\n";
        let c: Config = toml::from_str(bien).unwrap();
        assert_eq!(c.servidor.unwrap().url, "http://x:8081");
    }

    #[test]
    fn seccion_local() {
        let t = "[local]\nbiblioteca = \"~/Anime\"\n\n[local.qbittorrent]\nusuario = \"admin\"\n";
        let c: Config = toml::from_str(t).unwrap();
        let l = c.local.unwrap();
        assert_eq!(l.qbittorrent.usuario.as_deref(), Some("admin"));
        assert!(expandir(&l.biblioteca).ends_with("Anime"));
        assert_eq!(expandir("/srv/anime"), PathBuf::from("/srv/anime"));
    }

    #[test]
    fn contraseña_con_comillas_o_sin_ñ() {
        for t in ["\"contraseña\" = \"c\"", "contrasena = \"c\""] {
            let texto = format!("[local]\nbiblioteca = \"/a\"\n[local.qbittorrent]\n{t}\n");
            let c: Config = toml::from_str(&texto).unwrap();
            assert_eq!(
                c.local.unwrap().qbittorrent.contraseña.as_deref(),
                Some("c")
            );
        }
    }

    #[test]
    fn guarda_grupos_sin_tocar_lo_demas() {
        let original = "# mi config\n[servidor]\nurl = \"http://x:8081\" # casa\ntoken = \"t\"\n";
        let g = vec!["Erai-raws".to_string(), "SubsPlease".to_string()];
        let nuevo = con_grupos_preferidos(original, &g).unwrap();
        assert!(nuevo.starts_with(original), "{nuevo}");
        let c: Config = toml::from_str(&nuevo).unwrap();
        assert_eq!(c.descargas.grupos_preferidos, g);
        // Con [descargas] ya existente: se sustituye la lista y se conserva la resolución.
        let con = "[descargas]\ngrupos_preferidos = [\"A\"]\nresolucion = \"1080p\"\n";
        let nuevo = con_grupos_preferidos(con, &g[1..]).unwrap();
        let c: Config = toml::from_str(&nuevo).unwrap();
        assert_eq!(c.descargas.grupos_preferidos, ["SubsPlease"]);
        assert_eq!(c.descargas.resolucion.as_deref(), Some("1080p"));
    }
}
