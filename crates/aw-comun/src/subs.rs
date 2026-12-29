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

/// Qué subtítulos se exigen: para descargar automáticamente, para ordenar los torrents y
/// para avisar de lo que llega sin ellos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exigencia {
    /// Español de España (lo de siempre).
    #[default]
    Castellano,
    /// Cualquier español, también el latinoamericano.
    Espanol,
    /// Ninguno: vale cualquier torrent.
    Ninguna,
}

impl Exigencia {
    pub const TODAS: [Exigencia; 3] = [
        Exigencia::Castellano,
        Exigencia::Espanol,
        Exigencia::Ninguna,
    ];

    /// ¿Valen estos subtítulos?
    pub fn cumple(self, subs: Subs) -> bool {
        match self {
            Exigencia::Castellano => subs == Subs::Castellano,
            Exigencia::Espanol => matches!(subs, Subs::Castellano | Subs::Espanol | Subs::Latino),
            Exigencia::Ninguna => true,
        }
    }

    /// ¿Seguro que no valen? (Lo desconocido o probable aún puede valer.)
    pub fn descarta(self, subs: Subs) -> bool {
        match self {
            Exigencia::Castellano => matches!(subs, Subs::Latino | Subs::No),
            Exigencia::Espanol => subs == Subs::No,
            Exigencia::Ninguna => false,
        }
    }

    /// ¿Vale una comprobación para descargar sin preguntar? Hace falta que lo confirme la
    /// página del torrent o el vídeo, salvo si no se exige nada.
    pub fn acepta(self, c: &Comprobacion) -> bool {
        self == Exigencia::Ninguna || (c.confirmado && self.cumple(c.subs))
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
    /// true si sale de las pistas de la cabecera del vídeo, bajada antes de descargarlo.
    #[serde(default)]
    pub cabecera: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exigencias() {
        let c = |subs, confirmado| Comprobacion {
            subs,
            confirmado,
            detalle: vec![],
            cabecera: false,
        };
        let e = Exigencia::Castellano;
        assert!(e.acepta(&c(Subs::Castellano, true)));
        assert!(!e.acepta(&c(Subs::Castellano, false)));
        assert!(!e.acepta(&c(Subs::Latino, true)));
        assert!(e.descarta(Subs::Latino) && !e.descarta(Subs::Desconocido));
        let e = Exigencia::Espanol;
        assert!(e.acepta(&c(Subs::Latino, true)));
        assert!(!e.descarta(Subs::Latino) && e.descarta(Subs::No));
        let e = Exigencia::Ninguna;
        assert!(e.acepta(&c(Subs::No, false)) && !e.descarta(Subs::No));
    }
}
