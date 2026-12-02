//! Subtítulos en español de un torrent o de un vídeo: qué se sabe y cómo de bueno es para
//! alguien que quiere castellano. Cómo se averigua depende de la fuente (`nyaa` por el título y
//! la página del torrent, `pistas` por las pistas reales del vídeo).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subs {
    /// Español de España.
    Castellano,
    /// Español, pero no se sabe de qué variante.
    Espanol,
    /// Por el título parece que hay español (Multi-Sub…), sin confirmar.
    Probable,
    /// No se sabe.
    Desconocido,
    /// Solo español latinoamericano.
    Latino,
    /// Sin subtítulos en español.
    No,
}

impl Subs {
    /// Puntuación para ordenar: mayor = mejor para alguien que quiere castellano.
    pub fn puntos(self) -> u8 {
        match self {
            Subs::Castellano => 5,
            Subs::Espanol => 4,
            Subs::Probable => 3,
            Subs::Desconocido => 2,
            Subs::Latino => 1,
            Subs::No => 0,
        }
    }
}

/// Resultado de comprobar los subtítulos de un torrent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comprobacion {
    pub subs: Subs,
    /// true si sale de la página del torrent (descripción o lista de archivos), no solo del título.
    pub confirmado: bool,
    /// Líneas de la descripción o archivos que lo justifican (para mostrar).
    pub detalle: Vec<String>,
}
