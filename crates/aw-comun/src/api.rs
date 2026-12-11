//! Tipos de la API HTTP de `aw-servidor`, compartidos con el cliente.

use serde::{Deserialize, Serialize};

use crate::nombre::Analisis;
use std::borrow::Cow;

/// Rutas de la API JSON. Todas las peticiones llevan `Authorization: Bearer <token>`.
pub const PREFIJO_API: &str = "/api";
/// Ruta de streaming: `GET /ver/<ruta relativa codificada>`.
pub const PREFIJO_VER: &str = "/ver";

/// Cómo se decidió a qué anime pertenece un archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origen {
    /// Por una regla creada por el usuario.
    Regla,
    /// Por búsqueda automática en AniList (coincidencia exacta del título).
    Automatico,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Archivo {
    /// Ruta relativa a la carpeta de la biblioteca, con `/`.
    pub ruta: String,
    pub tamaño: u64,
    /// Marca de tiempo Unix de la última modificación.
    pub modificado: i64,
    pub analisis: Analisis,
    /// Anime de AniList al que pertenece (None = sin identificar o ignorado).
    pub media_id: Option<u64>,
    /// Título del anime vinculado, para mostrarlo sin consultar AniList.
    pub titulo_anime: Option<String>,
    /// Episodio de AniList tras aplicar el desfase de la regla.
    pub episodio: Option<u32>,
    pub origen: Option<Origen>,
    /// El usuario ha marcado este archivo para ignorarlo (openings, extras…).
    pub ignorado: bool,
    /// Si qBittorrent aún lo está descargando, el progreso (0.0 – 1.0).
    #[serde(default)]
    pub descargando: Option<f32>,
    /// Subtítulos que tiene de verdad el archivo (leídos con ffprobe); None si aún no se ha
    /// analizado.
    #[serde(default)]
    pub subs: Option<crate::subs::Comprobacion>,
}

/// Carpeta de una ruta relativa con `/` («» si está en la raíz).
pub fn carpeta_de(ruta: &str) -> &str {
    ruta.rsplit_once('/').map_or("", |(c, _)| c)
}

/// Nombre del archivo de una ruta relativa con `/`.
pub fn nombre_de(ruta: &str) -> &str {
    ruta.rsplit_once('/').map_or(ruta, |(_, n)| n)
}

impl Archivo {
    pub fn nombre(&self) -> &str {
        nombre_de(&self.ruta)
    }

    pub fn carpeta(&self) -> &str {
        carpeta_de(&self.ruta)
    }

    pub fn sin_identificar(&self) -> bool {
        self.media_id.is_none() && !self.ignorado
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Biblioteca {
    pub archivos: Vec<Archivo>,
    /// Hay búsquedas automáticas en AniList todavía en curso.
    pub emparejando: usize,
    /// ¿Está ffprobe instalado en el servidor? (None si aún no se sabe.)
    #[serde(default)]
    pub ffprobe: Option<bool>,
    /// Anime con descarga automática de los episodios nuevos.
    #[serde(default)]
    pub seguimientos: Vec<Seguimiento>,
    /// ¿Ve el servidor los torrents de qBittorrent (interfaz web)? Sin ella solo se pueden
    /// añadir: no hay descargas automáticas, lista de descargas ni organizar.
    #[serde(default = "si")]
    pub qbit_interfaz_web: bool,
}

fn si() -> bool {
    true
}

/// Organizar la biblioteca en una carpeta por anime. `titulos` da el nombre de la carpeta de
/// cada anime (el título que usa el cliente, el mismo que en las descargas); si falta, el
/// servidor usa el suyo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PeticionOrganizar {
    pub titulos: std::collections::HashMap<u64, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Movimiento {
    pub desde: String,
    pub hasta: String,
}

/// Lo que se haría al organizar (sin tocar nada).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanOrganizar {
    pub movimientos: Vec<Movimiento>,
    /// Archivos que no se pueden mover y por qué.
    pub omitidos: Vec<(String, String)>,
    /// Torrents terminados de qBittorrent que se quitarían de la lista (sin borrar archivos).
    pub torrents: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResultadoOrganizar {
    pub movidos: usize,
    pub errores: Vec<(String, String)>,
    pub torrents_quitados: usize,
}

/// Descarga automática de los episodios nuevos de un anime, de un grupo concreto y solo si
/// el torrent tiene subtítulos en castellano confirmados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seguimiento {
    pub media_id: u64,
    pub titulo_anime: String,
    /// Búsqueda en nyaa (normalmente el título en romaji).
    pub consulta: String,
    /// Título de la serie tal como lo escribe el grupo en sus torrents (para no confundirla
    /// con otras que salgan en la búsqueda).
    pub titulo_torrent: String,
    /// Grupo (Erai-raws, SubsPlease…).
    pub grupo: String,
    pub resolucion: Option<String>,
    /// Primer episodio que se descarga, en la numeración de los torrents.
    pub desde_episodio: u32,
    /// Lo rellena el servidor: episodios ya descargados automáticamente.
    #[serde(default)]
    pub descargados: Vec<u32>,
    /// Lo rellena el servidor: cuándo se revisó por última vez (segundos Unix).
    #[serde(default)]
    pub revisado: Option<i64>,
    /// Lo rellena el servidor: resultado de la última revisión.
    #[serde(default)]
    pub estado: Option<String>,
}

/// A qué archivos se aplica una vinculación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alcance {
    /// Solo este archivo.
    Archivo,
    /// Todos los archivos de su carpeta (y subcarpetas).
    Carpeta,
    /// Todos los archivos cuyo título analizado coincida (sirve para episodios futuros).
    Titulo,
}

impl Alcance {
    pub const TODOS: [Alcance; 3] = [Alcance::Titulo, Alcance::Carpeta, Alcance::Archivo];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Alcance::Titulo => t!("Todos los archivos con este título"),
            Alcance::Carpeta => t!("Toda la carpeta"),
            Alcance::Archivo => t!("Solo este archivo"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vincular {
    /// Archivo de referencia.
    pub ruta: String,
    pub alcance: Alcance,
    /// Anime de AniList; None = ignorar estos archivos.
    pub media_id: Option<u64>,
    pub titulo_anime: Option<String>,
    /// Se suma al episodio del nombre (p. ej. -24 si la 2.ª temporada sigue numerando desde 25).
    #[serde(default)]
    pub desfase: i32,
}

/// Petición de descargar un torrent de nyaa con qBittorrent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeticionDescarga {
    /// Enlace al `.torrent` (de nyaa).
    pub url_torrent: String,
    /// Subcarpeta de la biblioteca donde guardarlo (normalmente el título del anime).
    pub carpeta: Option<String>,
    /// Anime al que pertenece: la carpeta queda vinculada a él.
    pub media_id: Option<u64>,
    pub titulo_anime: Option<String>,
}

/// Torrent en qBittorrent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Descarga {
    pub hash: String,
    pub nombre: String,
    /// 0.0 – 1.0
    pub progreso: f32,
    /// Bytes por segundo.
    pub velocidad: u64,
    /// Segundos que faltan (None si no se sabe).
    pub eta: Option<i64>,
    /// Estado de qBittorrent (downloading, stalledDL, pausedUP…).
    pub estado: String,
    pub tamaño: u64,
    pub añadido: i64,
}

/// Petición de borrar archivos de la biblioteca (rutas relativas).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Borrar {
    pub rutas: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResultadoBorrar {
    pub borrados: Vec<String>,
    /// (ruta, motivo)
    pub errores: Vec<(String, String)>,
    pub bytes_liberados: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Estado {
    pub version: String,
    pub archivos: usize,
    pub sin_identificar: usize,
}

/// Codifica una ruta relativa para usarla en `/ver/…` (cada segmento por separado).
pub fn codificar_ruta(ruta: &str) -> String {
    ruta.split('/')
        .map(|seg| {
            let mut s = String::with_capacity(seg.len());
            for b in seg.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        s.push(b as char)
                    }
                    _ => s.push_str(&format!("%{b:02X}")),
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codifica_rutas() {
        assert_eq!(
            codificar_ruta("Sousou no Frieren/[SubsPlease] Frieren - 01 (1080p).mkv"),
            "Sousou%20no%20Frieren/%5BSubsPlease%5D%20Frieren%20-%2001%20%281080p%29.mkv"
        );
        assert_eq!(
            codificar_ruta("Kusuriya/薬屋.mkv"),
            "Kusuriya/%E8%96%AC%E5%B1%8B.mkv"
        );
    }
}
