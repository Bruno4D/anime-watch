//! Subtítulos en español (y, aparte, en inglés) de un torrent o de un vídeo: qué se sabe y
//! cómo de bueno es para lo que se exige. Cómo se averigua depende de la fuente (`nyaa` por el
//! título y la página del torrent, `pistas` por las pistas reales del vídeo).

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

/// ¿Hay subtítulos en inglés? (Para quien los quiere en inglés en vez de en español.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ingles {
    Si,
    /// Por el título o la categoría parece que sí, sin confirmar.
    Probable,
    #[default]
    NoSe,
    No,
}

impl Ingles {
    fn puntos(self) -> u8 {
        match self {
            Ingles::Si => 3,
            Ingles::Probable => 2,
            Ingles::NoSe => 1,
            Ingles::No => 0,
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
    /// Inglés.
    Ingles,
    /// Ninguno: vale cualquier torrent.
    Ninguna,
}

impl Exigencia {
    pub const TODAS: [Exigencia; 4] = [
        Exigencia::Castellano,
        Exigencia::Espanol,
        Exigencia::Ingles,
        Exigencia::Ninguna,
    ];

    /// ¿Valen estos subtítulos?
    pub fn cumple(self, c: &Comprobacion) -> bool {
        match self {
            Exigencia::Castellano => c.subs == Subs::Castellano,
            Exigencia::Espanol => {
                matches!(c.subs, Subs::Castellano | Subs::Espanol | Subs::Latino)
            }
            Exigencia::Ingles => c.ingles == Ingles::Si,
            Exigencia::Ninguna => true,
        }
    }

    /// ¿Seguro que no valen? (Lo desconocido o probable aún puede valer.)
    pub fn descarta(self, c: &Comprobacion) -> bool {
        match self {
            Exigencia::Castellano => matches!(c.subs, Subs::Latino | Subs::No),
            Exigencia::Espanol => c.subs == Subs::No,
            Exigencia::Ingles => c.ingles == Ingles::No,
            Exigencia::Ninguna => false,
        }
    }

    /// ¿Vale una comprobación para descargar sin preguntar? Hace falta que lo confirme la
    /// página del torrent o el vídeo, salvo si no se exige nada.
    pub fn acepta(self, c: &Comprobacion) -> bool {
        self == Exigencia::Ninguna || (c.confirmado && self.cumple(c))
    }

    /// Puntuación para ordenar: mayor = mejor para lo que se exige.
    pub fn puntos(self, c: &Comprobacion) -> u8 {
        match self {
            Exigencia::Ingles => c.ingles.puntos(),
            _ => c.subs.puntos(),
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
    /// true si sale de las pistas de la cabecera del vídeo, bajada antes de descargarlo.
    #[serde(default)]
    pub cabecera: bool,
    #[serde(default)]
    pub ingles: Ingles,
}

impl Comprobacion {
    /// La de la página, completada con lo que sugiere el título donde la página no dice nada.
    pub fn con_titulo(mut self, titulo: &Comprobacion) -> Comprobacion {
        if self.ingles == Ingles::NoSe {
            self.ingles = titulo.ingles;
        }
        self
    }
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
            ingles: Ingles::NoSe,
        };
        let e = Exigencia::Castellano;
        assert!(e.acepta(&c(Subs::Castellano, true)));
        assert!(!e.acepta(&c(Subs::Castellano, false)));
        assert!(!e.acepta(&c(Subs::Latino, true)));
        assert!(e.descarta(&c(Subs::Latino, true)) && !e.descarta(&c(Subs::Desconocido, true)));
        let e = Exigencia::Espanol;
        assert!(e.acepta(&c(Subs::Latino, true)));
        assert!(!e.descarta(&c(Subs::Latino, true)) && e.descarta(&c(Subs::No, true)));
        let e = Exigencia::Ninguna;
        assert!(e.acepta(&c(Subs::No, false)) && !e.descarta(&c(Subs::No, true)));

        let ing = |ingles, confirmado| Comprobacion {
            ingles,
            ..c(Subs::No, confirmado)
        };
        let e = Exigencia::Ingles;
        assert!(e.acepta(&ing(Ingles::Si, true)));
        assert!(!e.acepta(&ing(Ingles::Si, false)));
        assert!(!e.acepta(&ing(Ingles::Probable, true)));
        assert!(e.descarta(&ing(Ingles::No, true)) && !e.descarta(&ing(Ingles::NoSe, true)));
        assert!(e.puntos(&ing(Ingles::Si, false)) > e.puntos(&ing(Ingles::Probable, false)));
        // Lo que la página no dice lo completa el título.
        let pagina = ing(Ingles::NoSe, true).con_titulo(&ing(Ingles::Probable, false));
        assert_eq!((pagina.ingles, pagina.confirmado), (Ingles::Probable, true));
        let pagina = ing(Ingles::No, true).con_titulo(&ing(Ingles::Si, false));
        assert_eq!(pagina.ingles, Ingles::No);
        // Lo guardado antes de existir `ingles` se sigue leyendo.
        let viejo: Comprobacion =
            serde_json::from_str(r#"{"subs":"castellano","confirmado":true,"detalle":[]}"#)
                .unwrap();
        assert_eq!(viejo.ingles, Ingles::NoSe);
    }
}
