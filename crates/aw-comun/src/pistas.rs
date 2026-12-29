//! Clasificación de las pistas de subtítulos de un vídeo ya descargado (según `ffprobe`).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::subs::{Comprobacion, Ingles, Subs};

/// Pista de subtítulos tal como la describe ffprobe (o un archivo de subtítulos externo).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pista {
    /// Código de idioma (`spa`, `es`, `es-419`, `eng`…).
    pub idioma: Option<String>,
    /// Nombre de la pista (`Spanish`, `Spanish(Latin_America)`, `Español (España)`…).
    pub titulo: Option<String>,
}

static LATINO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)latin|latino|am[eé]rica|latam|es[-_]419|mexic|neutro").unwrap()
});
static ESPAÑA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)espa[ñn]a|spain|castellano|castilian|europe|es[-_]es\b").unwrap()
});
static INGLES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\benglish\b").unwrap());
static ESPAÑOL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)spanish|espa[ñn]ol|castellano|latino").unwrap());

#[derive(Debug, PartialEq, Eq)]
enum Variante {
    Castellano,
    Latino,
    Generico,
}

fn variante(p: &Pista) -> Option<Variante> {
    let idioma = p.idioma.as_deref().unwrap_or("").to_lowercase();
    let titulo = p.titulo.as_deref().unwrap_or("");
    let es_español = matches!(idioma.as_str(), "spa" | "es" | "esp")
        || idioma.starts_with("es-")
        || idioma.starts_with("es_")
        || ESPAÑOL.is_match(titulo);
    if !es_español {
        return None;
    }
    let texto = format!("{idioma} {titulo}");
    Some(if LATINO.is_match(&texto) {
        Variante::Latino
    } else if ESPAÑA.is_match(&texto) {
        Variante::Castellano
    } else {
        Variante::Generico
    })
}

fn es_ingles(p: &Pista) -> bool {
    let idioma = p.idioma.as_deref().unwrap_or("").to_lowercase();
    matches!(idioma.as_str(), "eng" | "en" | "english")
        || idioma.starts_with("en-")
        || idioma.starts_with("en_")
        || p.titulo.as_deref().is_some_and(|t| INGLES.is_match(t))
}

fn describir(p: &Pista) -> String {
    match (&p.idioma, &p.titulo) {
        (Some(i), Some(t)) => format!("{i} · {t}"),
        (Some(i), None) => i.clone(),
        (None, Some(t)) => t.clone(),
        (None, None) => "—".into(),
    }
}

/// Resultado para el archivo: castellano si alguna pista lo es (o si hay una genérica junto a
/// una latina: en Crunchyroll y Erai-raws «Spanish» a secas es la de España).
pub fn clasificar(pistas: &[Pista]) -> Comprobacion {
    let españolas: Vec<(&Pista, Variante)> = pistas
        .iter()
        .filter_map(|p| variante(p).map(|v| (p, v)))
        .collect();
    let hay = |v: Variante| españolas.iter().any(|(_, x)| *x == v);
    // Una genérica junto a una latina es la de España (convención de Crunchyroll/Erai-raws).
    let subs = if hay(Variante::Castellano) || (hay(Variante::Latino) && hay(Variante::Generico)) {
        Subs::Castellano
    } else if hay(Variante::Generico) {
        Subs::Espanol
    } else if hay(Variante::Latino) {
        Subs::Latino
    } else {
        Subs::No
    };
    let ingles = if pistas.iter().any(es_ingles) {
        Ingles::Si
    } else {
        Ingles::No
    };
    let detalle = if españolas.is_empty() {
        // Sin español: enseñar qué hay.
        pistas.iter().take(4).map(describir).collect()
    } else {
        españolas.iter().map(|(p, _)| describir(p)).collect()
    };
    Comprobacion {
        subs,
        confirmado: true,
        detalle,
        cabecera: false,
        ingles,
    }
}

/// Lo que interesa de la salida JSON de ffprobe.
#[derive(Debug, PartialEq, Eq)]
pub struct Ffprobe {
    /// ¿Hay alguna pista de vídeo? (Solo se sabe si se pidió `stream=codec_type`.)
    pub video: bool,
    /// Pistas de subtítulos.
    pub pistas: Vec<Pista>,
}

/// Lee la salida JSON de `ffprobe -show_entries stream=codec_type:stream_tags=language,title`.
/// Sin `codec_type` (con `-select_streams s`), todas las pistas cuentan como subtítulos.
pub fn desde_ffprobe(json: &str) -> Result<Ffprobe, serde_json::Error> {
    #[derive(Deserialize)]
    struct Salida {
        #[serde(default)]
        streams: Vec<Stream>,
    }
    #[derive(Deserialize)]
    struct Stream {
        codec_type: Option<String>,
        #[serde(default)]
        tags: Tags,
    }
    #[derive(Deserialize, Default)]
    struct Tags {
        language: Option<String>,
        title: Option<String>,
    }
    let s: Salida = serde_json::from_str(json)?;
    let tipo = |s: &Stream| s.codec_type.as_deref().unwrap_or("subtitle").to_string();
    Ok(Ffprobe {
        video: s.streams.iter().any(|s| tipo(s) == "video"),
        pistas: s
            .streams
            .into_iter()
            .filter(|s| tipo(s) == "subtitle")
            .map(|s| Pista {
                idioma: s.tags.language.filter(|l| l != "und"),
                titulo: s.tags.title,
            })
            .collect(),
    })
}

/// Pista que representa un archivo de subtítulos externo junto al vídeo
/// (`Episodio 01.es.ass`, `Episodio 01.spa.srt`…).
pub fn desde_nombre_externo(nombre_video: &str, nombre_sub: &str) -> Option<Pista> {
    let base = nombre_video
        .rsplit_once('.')
        .map_or(nombre_video, |(b, _)| b);
    let resto = nombre_sub.strip_prefix(base)?.strip_prefix('.')?;
    let (etiqueta, ext) = resto.rsplit_once('.').unwrap_or(("", resto));
    if !["ass", "ssa", "srt", "vtt"].contains(&ext.to_lowercase().as_str()) {
        return None;
    }
    Some(Pista {
        idioma: (!etiqueta.is_empty()).then(|| etiqueta.to_string()),
        titulo: Some(nombre_sub.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(idioma: &str, titulo: &str) -> Pista {
        Pista {
            idioma: Some(idioma.into()),
            titulo: (!titulo.is_empty()).then(|| titulo.into()),
        }
    }

    #[test]
    fn erai_crunchyroll() {
        let c = clasificar(&[
            p("eng", "English"),
            p("spa", "Spanish(Latin_America)"),
            p("spa", "Spanish"),
        ]);
        assert_eq!(c.subs, Subs::Castellano);
        assert_eq!(c.detalle.len(), 2);
    }

    #[test]
    fn variantes() {
        assert_eq!(
            clasificar(&[p("spa", "Español (España)")]).subs,
            Subs::Castellano
        );
        assert_eq!(clasificar(&[p("es-ES", "")]).subs, Subs::Castellano);
        assert_eq!(clasificar(&[p("spa", "Latino")]).subs, Subs::Latino);
        assert_eq!(clasificar(&[p("es-419", "")]).subs, Subs::Latino);
        assert_eq!(clasificar(&[p("spa", "")]).subs, Subs::Espanol);
        assert_eq!(
            clasificar(&[p("eng", "English"), p("fre", "French")]).subs,
            Subs::No
        );
        assert_eq!(clasificar(&[]).subs, Subs::No);
    }

    #[test]
    fn ingles() {
        assert_eq!(clasificar(&[p("eng", "")]).ingles, Ingles::Si);
        assert_eq!(clasificar(&[p("en-US", "")]).ingles, Ingles::Si);
        assert_eq!(clasificar(&[p("", "English (CR)")]).ingles, Ingles::Si);
        assert_eq!(clasificar(&[p("spa", "Español")]).ingles, Ingles::No);
        assert_eq!(
            clasificar(&[p("ger", "Deutsch"), p("ben", "")]).ingles,
            Ingles::No
        );
        assert_eq!(clasificar(&[]).ingles, Ingles::No);
    }

    #[test]
    fn lee_ffprobe() {
        let json = r#"{"streams":[
            {"index":1,"codec_name":"ass","tags":{"language":"eng","title":"English"}},
            {"index":2,"codec_name":"ass","tags":{"language":"spa"}},
            {"index":3,"codec_name":"ass"}
        ]}"#;
        let ps = desde_ffprobe(json).unwrap().pistas;
        assert_eq!(ps.len(), 3);
        assert_eq!(ps[1], p("spa", ""));
        assert_eq!(ps[2], Pista::default());
        assert!(desde_ffprobe("{}").unwrap().pistas.is_empty());
        // Con `codec_type`: solo los subtítulos, y se sabe si hay vídeo.
        let f = desde_ffprobe(
            r#"{"streams":[{"codec_type":"video","tags":{}},
            {"codec_type":"subtitle","tags":{"language":"spa","title":"Español (España)"}},
            {"codec_type":"attachment","tags":{}}]}"#,
        )
        .unwrap();
        assert!(f.video);
        assert_eq!(f.pistas, [p("spa", "Español (España)")]);
    }

    #[test]
    fn subtitulos_externos() {
        let v = "[A] Serie - 01.mkv";
        assert_eq!(
            desde_nombre_externo(v, "[A] Serie - 01.es.ass")
                .unwrap()
                .idioma
                .as_deref(),
            Some("es")
        );
        assert!(
            desde_nombre_externo(v, "[A] Serie - 01.ass")
                .unwrap()
                .idioma
                .is_none()
        );
        assert!(desde_nombre_externo(v, "[A] Serie - 010.es.ass").is_none());
        assert!(desde_nombre_externo(v, "[A] Serie - 01.nfo").is_none());
    }
}
