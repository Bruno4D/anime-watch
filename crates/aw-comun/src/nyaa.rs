//! nyaa.si: búsqueda por RSS, lectura de la página de un torrent y detección de subtítulos
//! en español (castellano o latino) antes de descargar.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::nombre::{self, Analisis};
use crate::subs::{Comprobacion, Ingles, Subs};

pub const BASE: &str = "https://nyaa.si";

/// Categorías de anime de nyaa.
pub const CAT_ANIME: &str = "1_0";

/// Web de la que sale un torrent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fuente {
    #[default]
    Nyaa,
    Nekobt,
}

impl Fuente {
    pub fn nombre(self) -> &'static str {
        match self {
            Fuente::Nyaa => "nyaa",
            Fuente::Nekobt => "nekoBT",
        }
    }
}

/// Un torrent de una búsqueda (en nyaa o en nekoBT).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resultado {
    #[serde(default)]
    pub fuente: Fuente,
    /// Anime de AniList, si la web lo sabe.
    #[serde(default)]
    pub anilist: Option<u64>,
    /// El de su web.
    pub id: u64,
    pub titulo: String,
    pub url_torrent: String,
    pub info_hash: String,
    /// Marca de tiempo Unix.
    pub fecha: i64,
    pub seeders: u32,
    pub leechers: u32,
    pub descargas: u32,
    pub categoria: String,
    pub tamaño: u64,
    pub trusted: bool,
    pub remake: bool,
    pub analisis: Analisis,
    /// Estimación por el título y la categoría (se sustituye al comprobar la página).
    pub comprobacion: Comprobacion,
}

impl Resultado {
    pub fn url_vista(&self) -> String {
        match self.fuente {
            Fuente::Nyaa => format!("{BASE}/view/{}", self.id),
            Fuente::Nekobt => format!("{}/torrents/{}", crate::nekobt::BASE, self.id),
        }
    }
}

/// URL del RSS de una búsqueda. Los guiones se cambian por espacios porque en nyaa
/// `-palabra` significa «excluir» (y «Erai-raws» no encontraría nada).
pub fn url_busqueda(consulta: &str, categoria: &str) -> String {
    let limpia: String = consulta
        .chars()
        .map(|c| if c == '-' || c == '"' { ' ' } else { c })
        .collect();
    let limpia = limpia.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut q = String::new();
    for b in limpia.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'~' => q.push(b as char),
            b' ' => q.push('+'),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    format!("{BASE}/?page=rss&q={q}&c={categoria}&f=0")
}

macro_rules! re {
    ($nombre:ident, $patron:expr) => {
        static $nombre: LazyLock<Regex> = LazyLock::new(|| Regex::new($patron).unwrap());
    };
}

re!(ITEM, r"(?s)<item>(.*?)</item>");
re!(ENTIDAD, r"&(#x[0-9a-fA-F]+|#\d+|amp|lt|gt|quot|apos);");

/// Decodifica las entidades HTML/XML habituales.
pub fn desescapar(s: &str) -> String {
    ENTIDAD
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[1];
            match e {
                "amp" => "&".into(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "quot" => "\"".into(),
                "apos" => "'".into(),
                _ => {
                    let n = if let Some(h) = e.strip_prefix("#x") {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        e[1..].parse().ok()
                    };
                    n.and_then(char::from_u32)
                        .map(String::from)
                        .unwrap_or_else(|| c[0].to_string())
                }
            }
        })
        .into_owned()
}

/// Contenido de `<nombre ...>…</nombre>` (la etiqueta puede llevar atributos).
fn etiqueta<'a>(item: &'a str, nombre: &str) -> Option<&'a str> {
    let ini = format!("<{nombre}");
    let mut desde = 0;
    let a = loop {
        let p = item[desde..].find(&ini)? + desde + ini.len();
        // Que sea exactamente esa etiqueta (no `<nombreX`).
        match item[p..].chars().next()? {
            '>' => break p + 1,
            ' ' => break p + item[p..].find('>')? + 1,
            _ => desde = p,
        }
    };
    let fin = format!("</{nombre}>");
    let b = item[a..].find(&fin)? + a;
    Some(item[a..b].trim())
}

/// El `.torrent` de un torrent de nyaa.
pub fn url_torrent(id: u64) -> String {
    format!("{BASE}/download/{id}.torrent")
}

/// Lee el RSS de una búsqueda de nyaa.
pub fn parsear_rss(xml: &str) -> Vec<Resultado> {
    ITEM.captures_iter(xml)
        .filter_map(|c| {
            let item = c.get(1)?.as_str();
            let titulo = desescapar(etiqueta(item, "title")?);
            let id = etiqueta(item, "guid")?.rsplit('/').next()?.parse().ok()?;
            let num = |n: &str| etiqueta(item, n).and_then(|v| v.parse().ok()).unwrap_or(0);
            let categoria = etiqueta(item, "nyaa:categoryId").unwrap_or("").to_string();
            let analisis = nombre::analizar(&titulo);
            let comprobacion = subs_por_titulo(&titulo, &categoria);
            Some(Resultado {
                fuente: Fuente::Nyaa,
                anilist: None,
                id,
                url_torrent: etiqueta(item, "link")?.to_string(),
                info_hash: etiqueta(item, "nyaa:infoHash").unwrap_or("").to_string(),
                fecha: etiqueta(item, "pubDate")
                    .and_then(fecha_rfc2822)
                    .unwrap_or(0),
                seeders: num("nyaa:seeders"),
                leechers: num("nyaa:leechers"),
                descargas: num("nyaa:downloads"),
                tamaño: etiqueta(item, "nyaa:size").map(tamaño_bytes).unwrap_or(0),
                trusted: etiqueta(item, "nyaa:trusted") == Some("Yes"),
                remake: etiqueta(item, "nyaa:remake") == Some("Yes"),
                categoria,
                titulo,
                analisis,
                comprobacion,
            })
        })
        .collect()
}

/// «390.4 MiB» → bytes.
pub fn tamaño_bytes(s: &str) -> u64 {
    let mut partes = s.split_whitespace();
    let (Some(n), Some(u)) = (partes.next(), partes.next()) else {
        return 0;
    };
    let n: f64 = n.parse().unwrap_or(0.0);
    let mult = match u {
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (n * mult) as u64
}

/// «Sun, 29 Nov 2026 14:28:00 -0000» → marca de tiempo Unix (UTC).
pub fn fecha_rfc2822(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    let [_, dia, mes, año, hora, ..] = p.as_slice() else {
        return None;
    };
    let mes = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| m == mes)? as i64
        + 1;
    let (d, a): (i64, i64) = (dia.parse().ok()?, año.parse().ok()?);
    let hms: Vec<i64> = hora.split(':').filter_map(|x| x.parse().ok()).collect();
    let [h, mi, se] = hms.as_slice() else {
        return None;
    };
    // Días desde 1970-01-01 (algoritmo de Howard Hinnant).
    let y = if mes <= 2 { a - 1 } else { a };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mes + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let dias = era * 146097 + doe - 719468;
    Some(dias * 86400 + h * 3600 + mi * 60 + se)
}

// ---------- detección de subtítulos ----------

re!(
    T_CASTELLANO,
    r"(?i)\b(castellano|castilian|es-es|spain|españa|vose)\b"
);
// Los códigos: «[SPA]» es el de España si no dice otra cosa.
re!(T_CODIGO, r"(?i)\b(esp|spa)\b");
// «[ESP-LA]», «[Esp LA]», «ES(LA)».
re!(
    T_CODIGO_LATINO,
    r"(?i)\b(?:(?:esp|spa)[- ]la|es-la|(?:esp|spa|es) ?\(la)\b\)?"
);
re!(
    T_LATINO,
    r"(?i)\b(latino|latam|lat|es-419|latin[- ]america)\b"
);
// «[Sub_Esp]», «[SubEsp]»: lo mismo que «Sub Español».
re!(T_SUB_ESP, r"(?i)\bsubs?[-. ]?esp\b|\besp[-. ]?subs?\b");
re!(T_ESPANOL, r"(?i)\b(spanish|español|espanol)\b");
re!(
    T_MULTI,
    r"(?i)multi[-_ .]?subs?\b|multiple[-_ ]subtitles?|\bmulti[-_ .]?sub\b|\bmultisub\b|\bmulti\b"
);
re!(T_INGLES, r"(?i)\b(eng|english|en[-_]us)\b");
re!(
    T_OTRO_IDIOMA,
    r"(?i)\b(vostfr|vost|ita|italian|german|deutsch|russian|arabic|pt-br|portuguese|indonesian|vietnamese|polish|turkish|french)\b|简|繁|内封|内嵌|內嵌|內封"
);

/// Estimación a partir del título y la categoría de nyaa (sin abrir la página).
pub fn subs_por_titulo(titulo: &str, categoria: &str) -> Comprobacion {
    // «Sub_Esp»: para las expresiones, un guion bajo es una letra más.
    let titulo = &titulo.replace('_', " ");
    let latino = T_LATINO.is_match(titulo);
    let codigo_latino = T_CODIGO_LATINO.is_match(titulo);
    let resto = T_CODIGO_LATINO.replace_all(titulo, " ");
    let sub_esp = T_SUB_ESP.is_match(&resto);
    let codigo = T_CODIGO.is_match(&T_SUB_ESP.replace_all(&resto, " "));
    let subs = if T_CASTELLANO.is_match(titulo) || (codigo && !latino) {
        Subs::Castellano
    } else if codigo || (sub_esp && !latino && !codigo_latino) {
        // Con «latino» y «spa» no está claro qué es cada cosa: «[Spa Subs][Audio Latino]».
        Subs::Espanol
    } else if latino || codigo_latino {
        Subs::Latino
    } else if T_ESPANOL.is_match(titulo) {
        Subs::Espanol
    } else if T_MULTI.is_match(titulo) && !T_OTRO_IDIOMA.is_match(titulo) {
        // «Multi» sin nombrar otro idioma: suele incluir español. (Con «VOSTFR», «ITA»…
        // el «MULTI» suele ser el audio y los subtítulos de ese otro idioma.)
        Subs::Probable
    } else if solo_ingles(titulo) {
        Subs::No
    } else if categoria == "1_4" {
        // RAW: sin subtítulos.
        Subs::No
    } else if categoria == "1_3" && T_OTRO_IDIOMA.is_match(titulo) {
        // Traducido a otro idioma que se nombra en el título.
        Subs::No
    } else {
        // Sin pistas en el título (en «1_2», traducido al inglés, suele ser solo inglés, pero
        // no se puede asegurar).
        Subs::Desconocido
    };
    let detalle = if subs == Subs::No && solo_ingles(titulo) {
        vec!["grupo que solo publica subtítulos en inglés".to_string()]
    } else {
        Vec::new()
    };
    Comprobacion {
        subs,
        confirmado: false,
        detalle,
        cabecera: false,
        ingles: ingles_por_titulo(titulo, categoria),
    }
}

/// Inglés por el título y la categoría: «1_2» es «traducido al inglés», «1_3» a otro idioma y
/// «1_4» sin traducir.
fn ingles_por_titulo(titulo: &str, categoria: &str) -> Ingles {
    if T_INGLES.is_match(titulo) || solo_ingles(titulo) {
        Ingles::Si
    } else if categoria == "1_2" || T_MULTI.is_match(titulo) {
        Ingles::Probable
    } else if categoria == "1_3" || categoria == "1_4" {
        Ingles::No
    } else {
        Ingles::NoSe
    }
}

/// Grupos conocidos que solo sacan subtítulos en inglés (y no lo dicen en la página).
const GRUPOS_SOLO_INGLES: [&str; 4] = ["SubsPlease", "ASW", "Judas", "EMBER"];

fn solo_ingles(titulo: &str) -> bool {
    GRUPOS_SOLO_INGLES
        .iter()
        .any(|g| titulo.starts_with(&format!("[{g}]")))
}

re!(
    DESCRIPCION,
    r#"(?s)id="torrent-description"[^>]*>(.*?)</div>"#
);
re!(
    LISTA_ARCHIVOS,
    r#"(?s)class="torrent-file-list[^"]*"[^>]*>(.*?)</div>"#
);
re!(
    ARCHIVO,
    r#"(?s)<i class="fa fa-file"></i>\s*(.*?)\s*<span class="file-size">"#
);
re!(
    P_CASTELLANO,
    r"(?i)CR_Spanish\)|Spanish\s*\((?:Spain|España|European|Castilian|Castellano)\)|\bcastellano\b|español\s*\(españa\)|\bes[-_]ES\b|European Spanish|\bspa[-_]es\b|\b(?:es|spa)\s*\(eu\)"
);
re!(
    P_LATINO,
    r"(?i)Latin[-_ ]?America|\blatin am\b|\blat[-_ ]?am\b|\blatino\b|\bes[-_]419\b|\b(?:spa|esp|es)[-_]la\b|\b(?:spa|esp) la\b|\b(?:spa|esp|es)\s*\(la\)"
);
// («esp.» en inglés es «sobre todo»: solo en mayúsculas o detrás de «sub».)
re!(
    P_ESPANOL,
    r"(?i)\bspanish\b|\bespañol\b|\bspa\b|\.es\.(?:ass|srt|ssa)\b|(?:^|[^\p{L}\d])(?:subs?[-_. ]?esp|(?-i:ESP))(?:$|[^\p{L}\d])"
);
re!(
    P_INGLES,
    r"(?i)\benglish\b|\beng\b|\ben[-_]us\b|\.en(?:[-_]us)?\.(?:ass|srt|ssa)\b"
);
// Líneas que hablan del audio o el doblaje, no de los subtítulos («Audio: English, Japanese»).
re!(P_AUDIO, r"(?i)\b(audio|dub|dubbed|dual)\b");
// Cabecera de sección de mediainfo («Audio», «Audio #2», «Text #1»…).
re!(
    P_MEDIAINFO,
    r"(?i)^\s*(general|video|audio|text|menu)(?:\s*#\d+)?\s*$"
);
re!(P_SECCION_SUBS, r"(?i)subtitles?|subs\b|subtítulos|softsubs");

/// Descripción (texto) y nombres de archivo de la página de un torrent.
pub fn parsear_vista(html: &str) -> (String, Vec<String>) {
    let descripcion = DESCRIPCION
        .captures(html)
        .map(|c| desescapar(&c[1]))
        .unwrap_or_default();
    let archivos = LISTA_ARCHIVOS
        .captures(html)
        .map(|c| {
            ARCHIVO
                .captures_iter(&c[1])
                .map(|a| desescapar(a[1].trim()))
                .collect()
        })
        .unwrap_or_default();
    (descripcion, archivos)
}

/// Comprobación a partir de la página del torrent. None si la página no dice nada sobre
/// los subtítulos (entonces vale la estimación por el título).
pub fn subs_por_pagina(descripcion: &str, archivos: &[String]) -> Option<Comprobacion> {
    let lineas = descripcion
        .lines()
        .chain(archivos.iter().map(String::as_str));
    // Cada idioma por separado aunque vengan varios en la misma línea
    // («[ENG, SPA-LA, SPA, ARA]», «| Spanish (Spain) | Spanish | ASS |»).
    let (mut hay_cast, mut hay_lat, mut hay_gen) = (false, false, false);
    let (mut castellano, mut espanol, mut en_ingles) = (Vec::new(), Vec::new(), Vec::new());
    // En un volcado de mediainfo, el idioma de una pista de audio no dice nada de los subtítulos.
    let mut en_audio = false;
    for l in lineas {
        let (mut cast, mut esp) = (false, false);
        if let Some(c) = P_MEDIAINFO.captures(l) {
            en_audio = !c[1].eq_ignore_ascii_case("text");
        }
        if P_INGLES.is_match(l) && !en_audio && (!P_AUDIO.is_match(l) || P_SECCION_SUBS.is_match(l))
        {
            en_ingles.push(limpiar_linea(l));
        }
        for trozo in l.split([',', '|', '[', ']', ';']) {
            if P_CASTELLANO.is_match(trozo) {
                cast = true;
            } else if P_LATINO.is_match(trozo) {
                hay_lat = true;
                esp = true;
            } else if P_ESPANOL.is_match(trozo) {
                hay_gen = true;
                esp = true;
            }
        }
        if cast {
            hay_cast = true;
            castellano.push(limpiar_linea(l));
        } else if esp {
            espanol.push(limpiar_linea(l));
        }
    }
    let (subs, mut detalle) = if hay_cast {
        (Subs::Castellano, castellano)
    } else if hay_gen && hay_lat {
        // «Spanish (Latin_America_CR)» + «Spanish (CR)»: si hay una latina aparte, la
        // genérica es la de España (convención de Crunchyroll/Erai-raws).
        (Subs::Castellano, espanol)
    } else if hay_gen {
        (Subs::Espanol, espanol)
    } else if hay_lat {
        (Subs::Latino, espanol)
    } else if P_SECCION_SUBS.is_match(descripcion) {
        // Hay una lista de subtítulos y el español no está.
        (Subs::No, Vec::new())
    } else if !en_ingles.is_empty() {
        // Solo dice que hay inglés: del español no se sabe nada.
        (Subs::Desconocido, Vec::new())
    } else {
        return None;
    };
    let ingles = if !en_ingles.is_empty() {
        Ingles::Si
    } else if P_SECCION_SUBS.is_match(descripcion) {
        Ingles::No
    } else {
        Ingles::NoSe
    };
    if detalle.is_empty() {
        detalle = en_ingles;
    }
    detalle.dedup();
    detalle.truncate(4);
    Some(Comprobacion {
        subs,
        confirmado: true,
        detalle,
        cabecera: false,
        ingles,
    })
}

fn limpiar_linea(l: &str) -> String {
    let s: String = l.replace(['*', '`', '#'], "");
    let s = s.trim().trim_start_matches('-').trim();
    s.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = include_str!("../tests/datos/nyaa_rss.xml");
    const VISTA_ERAI: &str = include_str!("../tests/datos/nyaa_vista_erai.html");

    #[test]
    fn grupos_que_solo_sacan_ingles() {
        let c = subs_por_titulo(
            "[ASW] Choujun! Choujou-senpai - 09v2 [1080p HEVC x265 10Bit][AAC]",
            "1_2",
        );
        assert_eq!((c.subs, c.confirmado), (Subs::No, false));
        assert!(!c.detalle.is_empty());
        let c = subs_por_titulo("[ASWX] Otra cosa - 01", "1_2");
        assert_eq!(c.subs, Subs::Desconocido);
        assert_eq!(c.ingles, Ingles::Probable);
    }

    #[test]
    fn ingles_por_el_titulo() {
        let i = |t, cat| subs_por_titulo(t, cat).ingles;
        assert_eq!(i("[SubsPlease] Serie - 01 (1080p)", "1_2"), Ingles::Si);
        assert_eq!(i("[Grupo] Serie - 01 [ENG][1080p]", "1_0"), Ingles::Si);
        assert_eq!(i("[Grupo] Serie - 01 [1080p]", "1_2"), Ingles::Probable);
        assert_eq!(
            i("[Grupo] Serie - 01 [Multi-Subs]", "1_3"),
            Ingles::Probable
        );
        assert_eq!(i("[Grupo] Serie - 01 VOSTFR", "1_3"), Ingles::No);
        assert_eq!(i("[Ohys-Raws] Serie - 01", "1_4"), Ingles::No);
        assert_eq!(i("[Grupo] Serie - 01", "1_0"), Ingles::NoSe);
        // «Engage» no es «eng».
        assert_eq!(i("[Grupo] Engage Kiss - 01", "1_0"), Ingles::NoSe);
    }

    #[test]
    fn espanol_entre_parentesis() {
        let d = "| Subtitles | Multi-Subs : ENG(US) ES(LA) ES(EU) FR PT(BR) ARA ITA |";
        assert_eq!(subs_por_pagina(d, &[]).unwrap().subs, Subs::Castellano);
        let d = "| Subtitles | Multi-Subs : ENG(US) ES(LA) FR |";
        assert_eq!(subs_por_pagina(d, &[]).unwrap().subs, Subs::Latino);
    }

    #[test]
    fn ingles_por_la_pagina() {
        // Solo dice que hay inglés.
        let c = subs_por_pagina("Subs: English (CR)", &[]).unwrap();
        assert_eq!((c.ingles, c.subs), (Ingles::Si, Subs::No));
        let c = subs_por_pagina("", &["Serie - 01.en.ass".into()]).unwrap();
        assert_eq!((c.ingles, c.subs), (Ingles::Si, Subs::Desconocido));
        // El audio en inglés no cuenta como subtítulos.
        let c = subs_por_pagina("Audio: English, Japanese\nSubtitles: Spanish", &[]).unwrap();
        assert_eq!(c.ingles, Ingles::No);
        let c = subs_por_pagina("Dual audio. Subtitles: English, Spanish", &[]).unwrap();
        assert_eq!(c.ingles, Ingles::Si);
        // mediainfo: el inglés del audio no cuenta, el de los subtítulos sí.
        let audio = "Audio #1\nLanguage : English\nText #1\nLanguage : Japanese\nTitle : Subtitles";
        assert_eq!(subs_por_pagina(audio, &[]).unwrap().ingles, Ingles::No);
        let texto = "Audio #1\nLanguage : Japanese\nText #1\nLanguage : English";
        assert_eq!(subs_por_pagina(texto, &[]).unwrap().ingles, Ingles::Si);
        // Sin hablar de subtítulos: no se sabe.
        assert!(subs_por_pagina("Encoded by me", &[]).is_none());
    }

    #[test]
    fn varios_idiomas_en_una_linea() {
        let tabla = "|Subtitles|[ENG, SPA-LA, SPA, ARA, FRE, GER, ITA, POR-BR, RUS](https://x)|";
        assert_eq!(subs_por_pagina(tabla, &[]).unwrap().subs, Subs::Castellano);
        let texto = "Subs : French, English, German, Italian, Spanish, Latin Am Spanish, Brazil";
        assert_eq!(subs_por_pagina(texto, &[]).unwrap().subs, Subs::Castellano);
        let solo_lat = "Subtitles: [ENG, SPA-LA, POR-BR]";
        assert_eq!(subs_por_pagina(solo_lat, &[]).unwrap().subs, Subs::Latino);
        // «ESP», como «SPA»: español, y con otro latino al lado, el de España.
        let pagina = |t: &str| subs_por_pagina(t, &[]).unwrap().subs;
        assert_eq!(pagina("Subs: ENG, ESP"), Subs::Espanol);
        assert_eq!(pagina("Subs: ENG, ESP-LA"), Subs::Latino);
        assert_eq!(pagina("Subs: ENG, ESP LA, ESP"), Subs::Castellano);
        let archivos = ["[WZF]Serie_-_01[X264-AAC][Sub_Esp].mp4".to_string()];
        assert_eq!(subs_por_pagina("", &archivos).unwrap().subs, Subs::Espanol);
        // «esp.» es «especially».
        assert_eq!(pagina("Subtitles: English, esp. the songs"), Subs::No);
        let tabla_md = "| Spanish (Spain) | Spanish | ASS | Yes | No |";
        assert_eq!(
            subs_por_pagina(tabla_md, &[]).unwrap().subs,
            Subs::Castellano
        );
    }

    #[test]
    fn generico_junto_a_latino_es_castellano() {
        let d = "**Subtitles:**\n- Spanish (Latin_America_CR) | ASS\n- Spanish (CR) | ASS\n- English (CR) | ASS";
        let c = subs_por_pagina(d, &[]).unwrap();
        assert_eq!((c.subs, c.confirmado), (Subs::Castellano, true));
        let solo_latino = "**Subtitles:**\n- Spanish (Latin_America_CR) | ASS\n- English | ASS";
        assert_eq!(
            subs_por_pagina(solo_latino, &[]).unwrap().subs,
            Subs::Latino
        );
        let solo_generico = "**Subtitles:**\n- Spanish | ASS\n- English | ASS";
        assert_eq!(
            subs_por_pagina(solo_generico, &[]).unwrap().subs,
            Subs::Espanol
        );
    }

    #[test]
    fn lee_el_rss() {
        let rs = parsear_rss(RSS);
        assert_eq!(rs.len(), 3);
        let r = &rs[0];
        assert!(r.titulo.starts_with("[7³ACG] Sayonara Lara"));
        assert!(r.url_torrent.starts_with("https://nyaa.si/download/"));
        assert!(r.id > 0 && r.fecha > 1_700_000_000);
        assert_eq!(r.info_hash.len(), 40);
        assert!(r.tamaño > 1_000_000_000);
        // La KuroNeko es VOSTFR (francés) en 1_3 → sin español; la china también.
        assert_eq!(rs[2].categoria, "1_3");
        assert_eq!(rs[2].comprobacion.subs, Subs::No);
    }

    #[test]
    fn pagina_de_erai_distingue_castellano_y_latino() {
        let (descripcion, archivos) = parsear_vista(VISTA_ERAI);
        assert!(descripcion.contains("Subtitles Info"));
        assert_eq!(archivos.len(), 1);
        assert!(archivos[0].starts_with("[Erai-raws] Sayonara Lara - 12"));
        let c = subs_por_pagina(&descripcion, &archivos).unwrap();
        assert_eq!(c.subs, Subs::Castellano);
        assert!(c.confirmado);
        assert_eq!(c.ingles, Ingles::Si);
        assert!(c.detalle[0].contains("CR_Spanish)"), "{:?}", c.detalle);

        // Si solo tuviera el latino:
        let solo_latino = descripcion.replace(
            "**Spanish** (CR_Spanish) | ASS",
            "**Arabic** (CR_Arabic) | ASS",
        );
        assert_ne!(solo_latino, descripcion);
        let c = subs_por_pagina(&solo_latino, &[]).unwrap();
        assert_eq!(c.subs, Subs::Latino);

        // Lista de subtítulos sin español:
        let sin = "Subtitles: English, French, German";
        assert_eq!(subs_por_pagina(sin, &[]).unwrap().subs, Subs::No);
        // Nada sobre subtítulos: no se puede saber.
        assert_eq!(subs_por_pagina("Encoded by X. Enjoy!", &[]), None);
        // Archivos de subtítulos sueltos.
        let archivos = vec!["Serie - 01.es.ass".to_string()];
        assert_eq!(subs_por_pagina("", &archivos).unwrap().subs, Subs::Espanol);
    }

    #[test]
    fn estimacion_por_titulo() {
        let t = |s: &str, c: &str| subs_por_titulo(s, c).subs;
        assert_eq!(
            t("[Fansub] Frieren - 05 [Castellano][1080p]", "1_3"),
            Subs::Castellano
        );
        assert_eq!(t("[X] Frieren - 05 (VOSE) 1080p", "1_3"), Subs::Castellano);
        assert_eq!(
            t("[X] Frieren - 05 [Sub Español Latino]", "1_3"),
            Subs::Latino
        );
        assert_eq!(t("[X] Frieren - 05 [Spanish]", "1_3"), Subs::Espanol);
        // Como lo escriben los fansubs.
        for esp in ["Sub_Esp", "Sub Esp", "SubEsp", "Subs-Esp", "Esp Sub"] {
            let titulo = format!("[WZF]Serie_-_Capitulo_05[X264-AAC][{esp}].mp4");
            assert_eq!(t(&titulo, "1_3"), Subs::Espanol, "{esp}");
        }
        for (codigos, subs) in [
            ("[ENG][SPA]", Subs::Castellano),
            ("[ENG][SPA-LA]", Subs::Latino),
            ("[ENG][SPA-LA][SPA]", Subs::Castellano),
            ("[Esp LA]", Subs::Latino),
            ("(Sub Esp-LA)", Subs::Latino),
            ("(Latino-Castellano-Japonés)", Subs::Castellano),
            // Aquí «Spa» puede ser cualquiera de los dos.
            ("[Spa-Eng Subs][Audio Latino]", Subs::Espanol),
        ] {
            assert_eq!(
                t(&format!("[X] Serie - 05 {codigos}"), "1_3"),
                subs,
                "{codigos}"
            );
        }
        // «¡Su nombre es La…!» no es un código.
        assert_eq!(
            t("[X] Mi nombre es La Bestia - 05", "1_0"),
            Subs::Desconocido
        );
        assert_eq!(
            t(
                "[Erai-raws] Sayonara Lara - 12 [1080p CR WEBRip HEVC AAC][MultiSub][BE18BA43]",
                "1_2"
            ),
            Subs::Probable
        );
        assert_eq!(
            t("[SubsPlease] Frieren - 05 (1080p) [ABCD1234].mkv", "1_2"),
            Subs::No
        );
        assert_eq!(t("[Raw] Frieren - 05 (BS11 1080p)", "1_4"), Subs::No);
        assert_eq!(
            t(
                "Sayonara.Lara.2026.S01E12.MULTI.Audio.Sub.1080p.BDRip.x264-KuroNeko VOSTFR",
                "1_2"
            ),
            Subs::Desconocido
        );
        // «Spa» de «Space» o «Lat» de «Latte» no cuentan.
        assert_eq!(t("[X] Space Dandy - 05", "1_2"), Subs::Desconocido);
    }

    #[test]
    fn busqueda_sin_guiones() {
        assert_eq!(
            url_busqueda("Erai-raws Sayonara Lara", CAT_ANIME),
            "https://nyaa.si/?page=rss&q=Erai+raws+Sayonara+Lara&c=1_0&f=0"
        );
        assert!(url_busqueda("Re:Zero", CAT_ANIME).contains("Re%3AZero"));
    }

    #[test]
    fn utilidades() {
        assert_eq!(tamaño_bytes("390.4 MiB"), (390.4 * 1048576.0) as u64);
        assert_eq!(fecha_rfc2822("Thu, 01 Jan 1970 00:00:10 -0000"), Some(10));
        assert_eq!(
            fecha_rfc2822("Sun, 29 Nov 2026 14:28:00 -0000"),
            Some(1_795_962_480)
        );
        assert_eq!(desescapar("A &amp; B &#34;x&#34; &#x41;"), "A & B \"x\" A");
    }
}
