//! nekoBT (nekobt.to): lectura de sus búsquedas (API JSON) y cómo se juntan con las de nyaa.
//!
//! Cada torrent dice sus idiomas de subtítulos, con el español de España aparte del
//! latinoamericano, así que no hace falta leer su página. Los rellena quien lo sube: se le cree
//! cuando dice que hay castellano, pero a veces faltan idiomas y un «no hay» no es seguro si
//! el título sugiere otra cosa.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer};

use crate::nombre;
use crate::nyaa::{self, Fuente, Resultado};
use crate::subs::{Comprobacion, Ingles, Subs};

pub const BASE: &str = "https://nekobt.to";

/// Máximo de resultados por búsqueda que admite la API.
pub const LIMITE: u32 = 100;

/// Por lo que se puede filtrar una búsqueda.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Filtro {
    /// Idiomas de las pistas de audio.
    Audio,
    /// Idiomas de los subtítulos oficiales…
    Subs,
    /// …y de los del fansub.
    Fansub,
    /// De dónde sale el vídeo y si va recomprimido.
    Video,
    Codec,
    /// Cuánto se han trabajado los subtítulos.
    Nivel,
    /// Trae una temporada entera.
    Temporada,
    /// Los subtítulos van en la imagen.
    Incrustados,
    /// El fansub traduce a máquina…
    Automatica,
    /// …o por su cuenta, sin partir de una traducción oficial.
    Propia,
    /// Hay otro torrent que lo reemplaza.
    Reemplazado,
}

impl Filtro {
    pub const TODOS: [Filtro; 11] = [
        Filtro::Audio,
        Filtro::Subs,
        Filtro::Fansub,
        Filtro::Video,
        Filtro::Codec,
        Filtro::Nivel,
        Filtro::Temporada,
        Filtro::Incrustados,
        Filtro::Automatica,
        Filtro::Propia,
        Filtro::Reemplazado,
    ];

    /// Cómo se llama en la API (`/api/v1/torrents/search`).
    pub fn parametro(self) -> &'static str {
        match self {
            Filtro::Audio => "audio_lang",
            Filtro::Subs => "sub_lang",
            Filtro::Fansub => "fansub_lang",
            Filtro::Video => "video_type",
            Filtro::Codec => "video_codec",
            Filtro::Nivel => "levels",
            Filtro::Temporada => "batch",
            Filtro::Incrustados => "hardsub",
            Filtro::Automatica => "mtl",
            Filtro::Propia => "otl",
            Filtro::Reemplazado => "upgraded",
        }
    }
}

/// Los filtros puestos, cada uno con el valor que espera la API («es-es», «11,12», «true»…).
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Filtros(BTreeMap<Filtro, String>);

impl Filtros {
    /// Los que haya entre los parámetros de una petición.
    pub fn leer(parametros: &HashMap<String, String>) -> Self {
        let mut filtros = Self::default();
        for f in Filtro::TODOS {
            if let Some(valor) = parametros.get(f.parametro()) {
                filtros.poner(f, valor);
            }
        }
        filtros
    }

    /// Con el valor vacío, lo quita.
    pub fn poner(&mut self, f: Filtro, valor: &str) {
        if valor.is_empty() {
            self.0.remove(&f);
        } else {
            self.0.insert(f, valor.to_string());
        }
    }

    /// Vacío si no se filtra por él.
    pub fn valor(&self, f: Filtro) -> &str {
        self.0.get(&f).map_or("", String::as_str)
    }

    pub fn ninguno(&self) -> bool {
        self.0.is_empty()
    }

    /// Los puestos, como parámetros de la API.
    pub fn parametros(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|(f, v)| (f.parametro(), v.as_str()))
    }
}

#[derive(Deserialize)]
struct Respuesta {
    data: Datos,
}

#[derive(Deserialize)]
struct Datos {
    results: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Torrent {
    #[serde(deserialize_with = "numero")]
    id: u64,
    title: String,
    infohash: String,
    /// Milisegundos Unix.
    #[serde(deserialize_with = "numero")]
    uploaded_at: u64,
    #[serde(deserialize_with = "numero")]
    filesize: u64,
    #[serde(deserialize_with = "numero")]
    seeders: u64,
    #[serde(deserialize_with = "numero")]
    leechers: u64,
    #[serde(deserialize_with = "numero")]
    completed: u64,
    /// Idiomas separados por comas: subtítulos oficiales y de fansub.
    #[serde(default)]
    sub_lang: Option<String>,
    #[serde(default)]
    fsub_lang: Option<String>,
    /// Los de fansub son traducción automática.
    #[serde(default)]
    mtl: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    waiting_approve: bool,
    #[serde(default)]
    deleted: Option<serde_json::Value>,
    #[serde(default)]
    groups: Vec<Grupo>,
}

#[derive(Deserialize)]
struct Grupo {
    display_name: String,
    #[serde(default)]
    uploading_group: bool,
}

/// La API manda los números a veces como número y a veces como texto.
fn numero<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum N {
        Numero(u64),
        Texto(String),
    }
    match N::deserialize(d)? {
        N::Numero(n) => Ok(n),
        N::Texto(t) => t.parse().map_err(serde::de::Error::custom),
    }
}

/// Lee la respuesta de `/api/v1/torrents/search`. `anilist` es el anime por el que se ha
/// filtrado, si se ha hecho. Un torrent que no se entienda se salta; que no se entienda nada es
/// un error (habrán cambiado la API).
pub fn parsear_busqueda(json: &str, anilist: Option<u64>) -> serde_json::Result<Vec<Resultado>> {
    let crudos = serde_json::from_str::<Respuesta>(json)?.data.results;
    let habia = !crudos.is_empty();
    let mut error = None;
    let torrents: Vec<Torrent> = crudos
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).map_err(|e| error = Some(e)).ok())
        .collect();
    match error {
        Some(e) if habia && torrents.is_empty() => return Err(e),
        _ => {}
    }
    Ok(torrents
        .into_iter()
        .filter(|t| !t.hidden && !t.waiting_approve && t.deleted.as_ref().is_none_or(no_borrado))
        .map(|t| a_resultado(t, anilist))
        .collect())
}

fn no_borrado(v: &serde_json::Value) -> bool {
    matches!(v, serde_json::Value::Null | serde_json::Value::Bool(false))
}

fn a_resultado(t: Torrent, anilist: Option<u64>) -> Resultado {
    let mut analisis = nombre::analizar(&t.title);
    if analisis.grupo.is_none() {
        analisis.grupo = t
            .groups
            .into_iter()
            .find(|g| g.uploading_group)
            .map(|g| g.display_name);
    }
    let comprobacion = subs_por_idiomas(
        &t.title,
        t.sub_lang.as_deref().unwrap_or_default(),
        t.fsub_lang.as_deref().unwrap_or_default(),
        t.mtl,
    );
    let corto = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
    Resultado {
        fuente: Fuente::Nekobt,
        anilist,
        id: t.id,
        url_torrent: url_torrent(t.id),
        info_hash: t.infohash.to_ascii_lowercase(),
        fecha: (t.uploaded_at / 1000) as i64,
        seeders: corto(t.seeders),
        leechers: corto(t.leechers),
        descargas: corto(t.completed),
        categoria: String::new(),
        tamaño: t.filesize,
        trusted: false,
        remake: false,
        titulo: t.title,
        analisis,
        comprobacion,
    }
}

/// El `.torrent` público: sin la clave de nadie dentro.
pub fn url_torrent(id: u64) -> String {
    format!("{BASE}/api/v1/torrents/{id}/download?public=true")
}

/// Subtítulos según los idiomas que declara el torrent.
fn subs_por_idiomas(titulo: &str, oficiales: &str, fansub: &str, mtl: bool) -> Comprobacion {
    let lista = |s: &str| -> Vec<String> {
        s.split(',')
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty())
            .collect()
    };
    let mut idiomas = lista(oficiales);
    let de_fansub = lista(fansub);
    // Un español traducido a máquina no cuenta como confirmado.
    let automatico = mtl && de_fansub.iter().any(|l| l.starts_with("es"));
    if !mtl {
        idiomas.extend(de_fansub);
    }
    let hay = |l: &str| idiomas.iter().any(|i| i == l);
    let por_titulo = nyaa::subs_por_titulo(titulo, "");
    let (castellano, latino) = (hay("es-es"), hay("es-419"));
    // Un «Spanish» sin más se etiqueta como es-es: si el título dice latino, no está claro.
    let dudoso = castellano && !latino && por_titulo.subs == Subs::Latino;
    let titulo_sugiere = matches!(
        por_titulo.subs,
        Subs::Castellano | Subs::Espanol | Subs::Latino | Subs::Probable
    );
    let (subs, confirmado) = if dudoso {
        (Subs::Espanol, false)
    } else if castellano {
        (Subs::Castellano, true)
    } else if latino {
        (Subs::Latino, true)
    } else if automatico {
        (Subs::Probable, false)
    } else if idiomas.is_empty() || titulo_sugiere {
        (por_titulo.subs, false)
    } else {
        (Subs::No, true)
    };
    let ingles = if hay("en") {
        Ingles::Si
    } else if confirmado {
        Ingles::No
    } else {
        por_titulo.ingles
    };
    let detalle = if idiomas.is_empty() {
        por_titulo.detalle
    } else {
        vec![format!("nekoBT: {}", idiomas.join(", "))]
    };
    Comprobacion {
        subs,
        confirmado,
        detalle,
        cabecera: false,
        ingles,
    }
}

/// Junta los resultados de las dos webs, los de nekoBT primero. El mismo torrent (por
/// infohash) sale una vez: con los datos de nekoBT si confirma castellano y, si no, con los
/// de nyaa, donde aún se puede leer la página.
pub fn juntar(nekobt: Vec<Resultado>, mut nyaa: Vec<Resultado>) -> Vec<Resultado> {
    let mut v = Vec::with_capacity(nekobt.len() + nyaa.len());
    for mut n in nekobt {
        let Some(i) = nyaa
            .iter()
            .position(|y| y.info_hash.eq_ignore_ascii_case(&n.info_hash))
        else {
            v.push(n);
            continue;
        };
        let y = &mut nyaa[i];
        y.seeders = y.seeders.max(n.seeders);
        if n.comprobacion.confirmado && n.comprobacion.subs == Subs::Castellano {
            // Lo que solo sabe nyaa.
            (n.trusted, n.remake, n.seeders) = (y.trusted, y.remake, y.seeders);
            nyaa.remove(i);
            v.push(n);
        } else {
            y.anilist = n.anilist;
        }
    }
    v.extend(nyaa);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buscar() -> Vec<Resultado> {
        parsear_busqueda(include_str!("../tests/datos/nekobt_busqueda.json"), Some(7)).unwrap()
    }

    #[test]
    fn lee_una_busqueda() {
        let rs = buscar();
        // El oculto y el que no se entiende no salen.
        assert_eq!(rs.len(), 3);
        let r = &rs[0];
        assert_eq!((r.fuente, r.id), (Fuente::Nekobt, 13887837243919));
        assert_eq!(r.analisis.grupo.as_deref(), Some("Erai-raws"));
        assert_eq!(r.analisis.episodio, Some(12));
        assert_eq!((r.seeders, r.tamaño, r.fecha), (14, 409408738, 1789938964));
        assert_eq!(r.anilist, Some(7));
        assert_eq!(r.comprobacion.subs, Subs::Castellano);
        assert!(r.comprobacion.confirmado);
        assert_eq!(r.comprobacion.ingles, Ingles::Si);
        assert_eq!(r.url_vista(), "https://nekobt.to/torrents/13887837243919");
        // Un MultiSub que solo declara inglés: seguramente le faltan idiomas.
        assert_eq!(rs[1].comprobacion.subs, Subs::Probable);
        assert!(!rs[1].comprobacion.confirmado);
        // Sin grupo en el título, el que lo sube.
        assert_eq!(rs[2].analisis.grupo.as_deref(), Some("Tsundere-Raws"));
        assert_eq!(rs[2].comprobacion.subs, Subs::No);
        assert!(rs[2].comprobacion.confirmado);
    }

    #[test]
    fn filtros_como_parametros() {
        let mut f = Filtros::default();
        f.poner(Filtro::Temporada, "false");
        f.poner(Filtro::Subs, "es-es");
        f.poner(Filtro::Codec, "2");
        f.poner(Filtro::Codec, "");
        let mut parametros: HashMap<String, String> = f
            .parametros()
            .map(|(p, v)| (p.to_string(), v.to_string()))
            .collect();
        assert_eq!(parametros.len(), 2);
        assert_eq!(parametros["sub_lang"], "es-es");
        assert_eq!(parametros["batch"], "false");
        // Lo demás de la petición no es un filtro.
        parametros.insert("q".into(), "lara".into());
        parametros.insert("levels".into(), "".into());
        assert_eq!(Filtros::leer(&parametros), f);
        assert!(!f.ninguno() && Filtros::default().ninguno());
    }

    #[test]
    fn respuestas_raras() {
        assert!(parsear_busqueda("<html>", None).is_err());
        assert!(parsear_busqueda(r#"{"error":true,"message":"x"}"#, None).is_err());
        let vacia = r#"{"data":{"results":[]}}"#;
        assert!(parsear_busqueda(vacia, None).unwrap().is_empty());
        let otra = r#"{"data":{"results":[{"otra":"cosa"}]}}"#;
        assert!(parsear_busqueda(otra, None).is_err());
    }

    #[test]
    fn subtitulos_por_idiomas() {
        let s = |t: &str, o: &str, f: &str, mtl| {
            let c = subs_por_idiomas(t, o, f, mtl);
            (c.subs, c.confirmado)
        };
        assert_eq!(
            s("X - 01", "en,es-419,es-es", "", false),
            (Subs::Castellano, true)
        );
        assert_eq!(s("X - 01", "", "es-es", false), (Subs::Castellano, true));
        assert_eq!(s("X - 01", "en,es-419", "", false), (Subs::Latino, true));
        assert_eq!(s("X - 01", "en", "", false), (Subs::No, true));
        assert_eq!(s("X - 01", "", "", false), (Subs::Desconocido, false));
        assert_eq!(s("X - 01", "en", "es-es", true), (Subs::Probable, false));
        assert_eq!(
            s("X - 01 [Latino]", "es-es", "", false),
            (Subs::Espanol, false)
        );
    }

    #[test]
    fn junta_sin_repetir() {
        let neko = buscar();
        let mut nyaa = nyaa::parsear_rss(include_str!("../tests/datos/nyaa_rss.xml"));
        nyaa.truncate(3);
        let total = nyaa.len();
        nyaa[0].info_hash = neko[0].info_hash.to_uppercase();
        nyaa[0].trusted = true;
        nyaa[0].seeders = 500;
        nyaa[1].info_hash = neko[1].info_hash.clone();
        let v = juntar(neko, nyaa);
        assert_eq!(v.len(), 3 + total - 2);
        // Con castellano confirmado, el de nekoBT, con lo que añade nyaa.
        assert_eq!(v[0].fuente, Fuente::Nekobt);
        assert!(v[0].trusted);
        assert_eq!(v[0].seeders, 500);
        // Sin confirmar, el de nyaa, sabiendo ya de qué anime es.
        assert!(!v.iter().any(|r| r.id == 13418734967823));
        let r = v.iter().find(|r| r.fuente == Fuente::Nyaa).unwrap();
        assert_eq!(r.anilist, Some(7));
    }
}
