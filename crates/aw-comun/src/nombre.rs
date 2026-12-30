//! Análisis de nombres de archivo de anime:
//! `[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv` → título, episodio, grupo…

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Extensiones de vídeo que se tienen en cuenta.
pub const EXTENSIONES_VIDEO: [&str; 6] = ["mkv", "mp4", "avi", "webm", "m4v", "mov"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analisis {
    /// Título tal como aparece (sin grupo, etiquetas ni episodio).
    pub titulo: String,
    pub episodio: Option<u32>,
    /// Último episodio si el archivo es un lote (`01-12`).
    pub episodio_fin: Option<u32>,
    pub temporada: Option<u32>,
    pub grupo: Option<String>,
    pub resolucion: Option<String>,
    pub version: Option<u32>,
    /// Opening/ending sin créditos, avances, menús, especiales…: no es un episodio de la serie.
    #[serde(default)]
    pub extra: bool,
}

impl Analisis {
    /// Los episodios de la serie que trae, si se sabe. El «S00E02» no es el episodio 2.
    pub fn episodios(&self) -> Option<RangeInclusive<u32>> {
        let desde = self.episodio.filter(|_| !self.extra)?;
        Some(desde..=self.episodio_fin.unwrap_or(desde))
    }

    /// El episodio, si se cuenta de otra forma: con -12, el 13 es el 1 y del 1 al 12 no hay
    /// ninguno, que son de otro anime.
    pub fn episodio_con(&self, desfase: i32) -> Option<u32> {
        let ep = self.episodio?;
        match desfase {
            0 => Some(ep),
            _ => ep.checked_add_signed(desfase).filter(|&ep| ep > 0),
        }
    }

    /// Texto para buscar en AniList (añade «Season N» si la temporada es > 1 y no lo dice ya:
    /// «Mob Psycho 100 II»).
    pub fn busqueda(&self) -> String {
        let dicha = |t: u32| {
            let titulo = normalizar(&self.titulo);
            let numero = titulo.rsplit(' ').next().unwrap_or_default();
            let romano = ["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
            TEMPORADA_DICHA.is_match(&titulo)
                || numero == t.to_string()
                || romano.get(t as usize - 2) == Some(&numero)
        };
        match self.temporada {
            Some(t) if t > 1 && !dicha(t) => format!("{} Season {t}", self.titulo),
            _ => self.titulo.clone(),
        }
    }

    /// Clave con la que se agrupan los archivos de una misma serie. Los especiales («S00E02») y
    /// los demás extras («NCED 2») van aparte: vincular la serie no es vincularlos a ellos, ni al
    /// revés. Vacía si el nombre no dice de qué serie es («S02E05»).
    pub fn clave(&self) -> String {
        let clave = normalizar(&self.busqueda());
        match self.temporada {
            _ if normalizar(&self.titulo).is_empty() => String::new(),
            Some(0) => format!("{clave} season 0"),
            _ if self.extra => format!("{clave} extra"),
            _ => clave,
        }
    }
}

pub fn es_video(nombre: &str) -> bool {
    nombre
        .rsplit_once('.')
        .is_some_and(|(_, ext)| EXTENSIONES_VIDEO.contains(&ext.to_ascii_lowercase().as_str()))
}

macro_rules! re {
    ($nombre:ident, $patron:expr) => {
        static $nombre: LazyLock<Regex> = LazyLock::new(|| Regex::new($patron).unwrap());
    };
}

re!(ETIQUETA, r"\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|【[^】]*】");
// Las que lleva un torrent. Con una cualquiera, «Kaiju No.8» se quedaría en «Kaiju No».
re!(
    EXTENSION,
    r"(?i)\.(?:mkv|mp4|avi|webm|m4v|mov|m?2?ts|vob|ogm|wmv|flv|mpe?g|iso|ass|srt|zip|rar|7z)$"
);
// «1080p», «1920x1080», «4K», «FHD»; y pegada a de dónde sale: «BD1080p», «WEBDL480p».
re!(
    RESOLUCION,
    r"(?i)\b(?:(?:bd|dvd|web)(?:-?dl|rip)?)?(?:(\d{3,4})p|(\d{3,4})x(\d{3,4})p?|(4k|uhd)|(fhd|full\s?hd))\b"
);
// «[1080]»: solo si nada más dice la resolución (el episodio 480 de una serie larga existe).
re!(RESOLUCION_ETIQUETA, r"^[\[(](480|576|720|1080|2160)[\])]$");
// «S01E05», «S01E05v2» y, con varios, «S02E01-03», «S01E01-E12», «S01E01E02».
re!(
    SXXEXX,
    r"(?i)\bS(\d{1,2})\s?E(\d{1,4})(?:v(\d))?(?:(?:\s?[-~]\s?)?(?:S\d{1,2})?E(\d{1,4})|[-~](\d{1,4}))?\b"
);
// «1x05», «2x01-13»: como se suele numerar en español.
re!(
    TEMPORADA_X_EP,
    r"(?i)(?:^|[\s_-])([1-9]\d?)x(\d{2,3})(?:v(\d))?(?:[-~](\d{2,3}))?\b"
);
re!(
    GUION_EP,
    r"\s[-–]\s(\d{1,4})(?:\s?[-~]\s?(\d{1,4}))?(?:v(\d))?(?:\s|$)"
);
// «Título - 12.5», «Título Capítulo 12.5»: un resumen o un especial entre dos episodios.
re!(
    MEDIO_EPISODIO,
    r"(?i)(?:\s[-–]\s|\b(?:ep|episode|episodio|cap|cap[ií]tulo)\.?\s?)\d{1,4}\.5(?:\s|$)"
);
re!(
    EP_PALABRA,
    r"(?i)\b(?:eps?|episodes?|episodios?|caps?|cap[ií]tulos?|e)\.?\s?(\d{1,4})(?:v(\d))?(?:[-~](\d{1,4}))?\b"
);
re!(NUM_FINAL, r"\s(\d{1,3})(?:v(\d))?$");
// «Título OVA 01-04». Sin el cero podría ser del título: «Tatsuki Fujimoto 17-26».
re!(RANGO_FINAL, r"\s(0\d{1,2})\s?[-~]\s?(\d{2,4})$");
// Lo que lleva detrás un número que no es el del episodio: «Season 2», «Part 2», «Movie 3»…
re!(
    ANTES_DE_OTRO_NUMERO,
    r"(?i)(?:^|[\s,])(?:seasons?|temporadas?|part|parte|cour|movie|film|pel[ií]cula|vol(?:ume|umen)?\.?|disc|arc|saga|no\.)$"
);
re!(
    TOMO_FINAL,
    r"(?i)[\s,–-]+(?:vol(?:ume|umen)?\.?|disc)\s*\d{1,2}$"
);
re!(TEMPORADA_S, r"(?i)[\s,–-]+[ST](\d{1,2})$");
re!(
    TEMPORADA_PALABRA,
    r"(?i)[\s,–-]+(?:(?:Season|Temporada)\s*(\d{1,2})|(\d{1,2})(?:(?:st|nd|rd|th)\s+Season|\.?ª\s+Temporada))$"
);
re!(
    TEMPORADA_ETIQUETA,
    r"(?i)^[\[(](?:(?:Season|Temporada)\s*(\d{1,2})|S(\d{1,2}))[\])]$"
);
// En un nombre sin episodio, la temporada con algo detrás: «Título S02 1080p NF», «Título
// Season 2 + OVA».
re!(
    TEMPORADA_EN_MEDIO,
    r"(?i)[\s,–-]+(?:S(\d{1,2})|(?:Season|Temporada)\s*(\d{1,2})|(\d{1,2})(?:st|nd|rd|th)\s+Season)(?:\s?v(\d))?\b"
);
// Detrás de una temporada, que son varias: «S1 + S2», «S01-S03», «Season 1-3».
re!(
    MAS_TEMPORADAS,
    r"(?i)^\s*(?:(?:[+&,~–-]|and\s|y\s)\s*(?:S|Season\s*)?\d|S\d)"
);
// Y que aún es el título: «Season 2 Part 2» y «4th Season: 2-nensei-hen» son anime distintos.
re!(
    SIGUE_EL_TITULO,
    r"(?i)^(?:[\s,–-]*(?:part|parte|cour|p)\s?\d{1,2}\b|:\s?\w.*|\s[-–][^\W\d].*)"
);
// Y que no es la temporada, sino algo suyo: «S2 OVA», «S1 - NCOP+NCED».
re!(
    DE_LA_TEMPORADA,
    r"(?i)^[\s,–-]*(?:ova|oad|specials?|especial(?:es)?|extras?|nc\s?op|nc\s?ed)s?\b"
);
re!(
    EXTRA,
    r"(?i)(?:\s+[-–])?\s+NC\s?(?:OP|ED)s?(?:\b|\d).*$|\s+[-–]\s+(?:Creditless\b.*|(?:Opening|Ending)s?(?:\s+(?:en|y|and)\b.*)?|(?:OP|ED|PV|CM|Preview|Trailer|Teaser|Menu)\s*\d*)$"
);
re!(
    EXTRA_SOLO,
    r"(?i)^(?:NC\s?(?:OP|ED)s?(?:\b|\d).*|Creditless\b.*|(?:OP|ED|PV|CM|Preview|Trailer|Teaser|Menu)\s*\d*)$"
);
re!(PELICULA, r"(?i)\s+[-–]\s+Movie(?:\s+(\d{1,2}))?$");
re!(LOTE_FINAL, r"(?i)[\s,–-]+(?:batch|complete)$");
re!(
    LOTE_ETIQUETA,
    r"(?i)^[\[(](?:batch|complete|complet[ao])[\])]$"
);
// «[12]», «[12v2]», «(01-12)», «[01~24]», «(Episodes 1 - 11)». Como mucho 3 cifras sueltas
// para no confundir años como «(2024)» con episodios.
re!(
    EPISODIO_ETIQUETA,
    r"(?i)^[\[(](?:ep(?:isod(?:e|io)s?|s)?\.?\s*)?(\d{1,3})(?:v\d)?(?:\s*[-~]\s*(\d{1,4}))?(?:\s*(?:END|Fin))?[\])]$"
);
re!(
    BASURA_TECNICA,
    r"(?i)\b(?:web(?:-?dl|rip)?|bluray|bd(?:rip)?|hevc|x26[45]|h\.?26[45]|aac\d?(?:\.\d)?|flac|opus|10-?bit|multi-?subs?|dual[- ]audio)\b.*$"
);
// Sin corchetes delante, el grupo va al final, pegado a lo técnico: «… x264-GRUPO»,
// «… H.264-VARYG», «… AV1-Tsundere-Raws».
re!(
    GRUPO_FINAL,
    r"(?i)(?:\b(?:web(?:-?dl|-?rip)?|blu-?ray|bd(?:rip)?|dvd(?:rip)?|remux|hevc|avc|av1|[xh][. ]?26[45]|(?:e-?)?ac-?3|aac|ddp?|dts\w*|truehd|atmos|l?pcm|flac|opus|10-?bit|\d{3,4}p)(?:\d\.\d)?|\d\.\d)\s?-([a-z0-9]\w*(?:-(?:raws?|subs?|fansubs?))?)$"
);
re!(
    NO_ES_GRUPO,
    r"(?i)^(?:dl|rip|ray|remux|hd|ma|audio|subs?|raws?|web|bd|hevc|avc|av1|[xh]26[45]|aac|flac|opus|\d*bit|v?\d+)$"
);

/// Analiza el nombre de un archivo (sin la ruta).
pub fn analizar(nombre: &str) -> Analisis {
    let mut a = Analisis::default();
    let numero = |m: Option<regex::Match>| m.and_then(|v| v.as_str().parse::<u32>().ok());

    let mut texto = EXTENSION.replace(nombre, "").into_owned();

    // Grupo: primera etiqueta entre corchetes al principio.
    for (abre, cierra) in [('[', ']'), ('【', '】')] {
        if let Some(resto) = texto.trim_start().strip_prefix(abre)
            && let Some((grupo, resto)) = resto.split_once(cierra)
        {
            a.grupo = Some(grupo.trim().to_string()).filter(|g| !g.is_empty());
            texto = resto.to_string();
            break;
        }
    }

    // Resolución, en etiquetas o en el texto.
    a.resolucion = RESOLUCION
        .find(&texto.replace('_', " "))
        .map(|m| resolucion(m.as_str()));

    // Temporada dentro de una etiqueta: «(Season 02)», «[S2]». Y episodio o lote entre
    // corchetes («[12]», «(01-12)»), que se usa si el nombre no lo dice de otra forma.
    let mut ep_etiqueta: Option<(u32, Option<u32>)> = None;
    let mut lote = false;
    for m in ETIQUETA.find_iter(&texto) {
        lote |= LOTE_ETIQUETA.is_match(m.as_str());
        if let Some(c) = TEMPORADA_ETIQUETA.captures(m.as_str()) {
            a.temporada = numero(c.get(1).or(c.get(2)));
        } else if a.resolucion.is_none()
            && let Some(c) = RESOLUCION_ETIQUETA.captures(m.as_str())
        {
            a.resolucion = Some(format!("{}p", &c[1]));
        } else if let Some(c) = EPISODIO_ETIQUETA.captures(m.as_str())
            && ep_etiqueta.is_none()
        {
            ep_etiqueta = numero(c.get(1)).map(|i| (i, numero(c.get(2))));
        }
    }

    // Quitar todas las etiquetas ([…], (…), {…}).
    texto = ETIQUETA.replace_all(&texto, " ").trim().to_string();

    if a.grupo.is_none() {
        a.grupo = GRUPO_FINAL
            .captures(&texto)
            .map(|c| c[1].to_string())
            .filter(|g| !NO_ES_GRUPO.is_match(g));
    }

    // Nombres con puntos o guiones bajos en vez de espacios.
    if !texto.contains(' ') || texto.matches('_').count() > 1 {
        texto = texto.replace('_', " ");
    }
    if texto.matches('.').count() > 2 && texto.matches(' ').count() < 2 {
        texto = texto.replace('.', " ");
    }
    let texto = colapsar(&texto);

    // Lo que hay antes del episodio son los nombres de la serie.
    let mut nombres = texto.as_str();
    // S01E05
    if let Some(c) = SXXEXX.captures(&texto) {
        nombres = &texto[..c.get(0).unwrap().start()];
        a.temporada = numero(c.get(1));
        a.episodio = numero(c.get(2));
        a.version = numero(c.get(3));
        a.episodio_fin = numero(c.get(4).or(c.get(5)));
    }
    // «1x05»
    else if let Some(c) = TEMPORADA_X_EP
        .captures(&texto)
        .filter(|c| !matches!(&c[2], "264" | "265" | "266"))
    {
        nombres = &texto[..c.get(0).unwrap().start()];
        a.temporada = numero(c.get(1));
        a.episodio = numero(c.get(2));
        a.version = numero(c.get(3));
        a.episodio_fin = numero(c.get(4));
    }
    // «Título - 12.5»
    else if let Some(m) = MEDIO_EPISODIO.find(&texto) {
        nombres = &texto[..m.start()];
        a.extra = true;
    }
    // «Título - 05», «Título - 01-12», «Título - 05 - Nombre del episodio»
    else if let Some(c) = GUION_EP.captures(&texto) {
        nombres = &texto[..c.get(0).unwrap().start()];
        a.episodio = numero(c.get(1));
        a.episodio_fin = numero(c.get(2));
        a.version = numero(c.get(3));
    }
    // «Título Ep 05», «Título Episode 5», «Título Capítulo 5»
    else if let Some(c) = EP_PALABRA.captures(&texto) {
        nombres = &texto[..c.get(0).unwrap().start()];
        a.episodio = numero(c.get(1));
        a.version = numero(c.get(2));
        a.episodio_fin = numero(c.get(3));
    }
    a.titulo = limpiar_titulo(primera_parte(nombres));
    if a.episodio.is_none() && !a.extra {
        let primera = sin_lo_tecnico(primera_parte(&texto));
        // «Vol 3» son varios episodios. Y con varios títulos, el número es del título.
        let tomo = TOMO_FINAL.find(&primera).map(|m| m.start());
        // También es del título si los episodios van en otra parte: «Kaiju No. 8 (01-12)».
        let suelto = tomo.is_none() && partes(&texto).nth(1).is_none();
        let suelto = suelto && !lote && ep_etiqueta.is_none();
        let texto = &primera[..tomo.unwrap_or(primera.len())];
        let final_suelto = NUM_FINAL.captures(texto).filter(|c| {
            let antes = &texto[..c.get(0).unwrap().start()];
            suelto && !antes.is_empty() && !ANTES_DE_OTRO_NUMERO.is_match(antes)
        });
        // «Título 05» (número al final)
        if let Some(c) = final_suelto {
            a.episodio = numero(c.get(1));
            a.version = numero(c.get(2));
            a.titulo = limpiar_titulo(&texto[..c.get(0).unwrap().start()]);
        }
        // «Título 01-12»
        else if let Some(c) = RANGO_FINAL.captures(texto) {
            a.episodio = numero(c.get(1));
            a.episodio_fin = numero(c.get(2));
            a.titulo = limpiar_titulo(&texto[..c.get(0).unwrap().start()]);
        }
        // Sin episodio: una película, un especial o una temporada entera.
        else {
            let titulo = match TEMPORADA_EN_MEDIO.captures(texto) {
                Some(c) => sin_temporada_en_medio(texto, &c, &mut a),
                None => texto,
            };
            a.titulo = limpiar_titulo(&LOTE_FINAL.replace(titulo, ""));
        }
    }
    if a.episodio.is_none()
        && !a.extra
        && let Some((ini, fin)) = ep_etiqueta
    {
        a.episodio = Some(ini);
        a.episodio_fin = fin;
    }
    a.episodio_fin = a.episodio_fin.filter(|&fin| Some(fin) > a.episodio);

    // Extras: «Título - NCOP», «Título - NCED 2», «Título - PV»… Su número no es de un episodio.
    if let Some(c) = EXTRA.captures(&a.titulo) {
        a.extra = true;
        (a.episodio, a.episodio_fin) = (None, None);
        a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
    } else if a.episodio.is_none() && EXTRA_SOLO.is_match(&a.titulo) {
        a.extra = true;
    }
    // «S00E02»: un especial, no el episodio 2.
    a.extra |= a.temporada == Some(0);

    // Películas: «Título - Movie», «Título - Movie 01». El número hace de episodio, y si es de
    // la segunda, pasará a su secuela.
    if let Some(c) = PELICULA.captures(&a.titulo) {
        a.episodio = a.episodio.or(numero(c.get(1)));
        a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
    }

    // Temporada al final del título: «Título S2», «Título Season 2», «Título 2nd Season». O de
    // otro de sus nombres: «Hataraku Maou-sama!! | The Devil is a Part-Timer! Season 2».
    let (titulo, temporada) = temporada_al_final(&a.titulo);
    if temporada.is_some() && (a.temporada.is_none() || a.temporada == temporada) {
        a.temporada = temporada;
        a.titulo = titulo.to_string();
    } else if a.temporada.is_none() && !varias_temporadas(nombres) {
        a.temporada = partes(nombres)
            .skip(1)
            .find_map(|p| temporada_al_final(&sin_lo_tecnico(p)).1);
    }
    a.titulo = a.titulo.trim().to_string();
    a
}

/// Los nombres de una serie cuando lleva varios: «Romaji | English», «中文 / Romaji».
fn partes(nombres: &str) -> impl Iterator<Item = &str> {
    nombres
        .split('|')
        .flat_map(|p| p.split(" / "))
        .map(|p| p.trim_matches([' ', '/']))
        .filter(|p| !p.is_empty())
}

/// De varios nombres, el primero que esté en nuestro alfabeto: del todo, si puede ser, o más que
/// en otro. Si no lo está ninguno, el primero.
pub fn primera_parte(nombres: &str) -> &str {
    let letras = |p: &str| {
        let latina = |c: &char| *c < '\u{250}' || ('\u{1e00}'..'\u{1f00}').contains(c);
        let (nuestras, otras): (Vec<_>, Vec<_>) =
            p.chars().filter(|c| c.is_alphabetic()).partition(latina);
        (nuestras.len(), otras.len())
    };
    partes(nombres)
        .find(|p| matches!(letras(p), (1.., 0)))
        .or_else(|| partes(nombres).find(|p| letras(p).0 > letras(p).1))
        .or_else(|| partes(nombres).next())
        .unwrap_or_default()
}

/// Un nombre sin episodio, sin lo técnico que lleve detrás: «… 1080p NF WEB-DL DUAL AAC2.0».
fn sin_lo_tecnico(texto: &str) -> String {
    let antes_de_resolucion = RESOLUCION.find(texto).and_then(|m| {
        let detras = &texto[m.end()..];
        let entre = &detras[..BASURA_TECNICA.find(detras)?.start()];
        // «Título 720p 05 x264»: el episodio va detrás.
        let episodio = entre.trim().parse::<u32>().is_ok();
        (m.start() > 0 && !episodio).then(|| &texto[..m.start()])
    });
    let texto = BASURA_TECNICA.replace(antes_de_resolucion.unwrap_or(texto), "");
    let texto = RESOLUCION.replace_all(&texto, " ");
    colapsar(texto.trim_end_matches([' ', '-', '–']))
}

/// El título de un nombre sin episodio que dice la temporada (`c`, de `TEMPORADA_EN_MEDIO`): lo
/// que va detrás ya no es del título. Apunta en `a` lo que se sabe por ella.
fn sin_temporada_en_medio<'a>(texto: &'a str, c: &regex::Captures, a: &mut Analisis) -> &'a str {
    let m = c.get(0).unwrap();
    let detras = &texto[m.end()..];
    if let Some(sigue) = SIGUE_EL_TITULO.find(detras) {
        return &texto[..m.end() + sigue.end()];
    }
    let numero = |m: regex::Match| m.as_str().parse().ok();
    if !MAS_TEMPORADAS.is_match(detras) {
        let temporada = c.get(1).or(c.get(2)).or(c.get(3)).and_then(numero);
        a.temporada = a.temporada.or(temporada);
    }
    a.version = c.get(4).and_then(numero);
    a.extra = DE_LA_TEMPORADA.is_match(detras);
    &texto[..m.start()]
}

/// ¿Dice que son varias temporadas? «S1+S2», «Season 1-3».
fn varias_temporadas(nombres: &str) -> bool {
    TEMPORADA_EN_MEDIO
        .find_iter(nombres)
        .any(|m| MAS_TEMPORADAS.is_match(&nombres[m.end()..]))
}

/// El título sin la temporada que lleve al final, y cuál es.
fn temporada_al_final(titulo: &str) -> (&str, Option<u32>) {
    let c = TEMPORADA_S
        .captures(titulo)
        .or_else(|| TEMPORADA_PALABRA.captures(titulo));
    let Some(c) = c else {
        return (titulo, None);
    };
    let numero = c.get(1).or(c.get(2)).and_then(|m| m.as_str().parse().ok());
    (&titulo[..c.get(0).unwrap().start()], numero)
}

/// La resolución escrita siempre igual: «1920x1080» y «FHD» son 1080p, y «4K», 2160p.
pub fn resolucion(texto: &str) -> String {
    let Some(c) = RESOLUCION.captures(texto) else {
        return texto.to_lowercase();
    };
    let en = |i: usize| c.get(i).map(|m| m.as_str());
    let alto = match (en(1), en(2), en(3)) {
        (Some(alto), ..) => alto,
        // En las películas falta alto, no ancho: «1920x804».
        (_, Some("3840" | "4096"), _) => "2160",
        (_, Some("1920"), _) => "1080",
        (_, Some("1280"), _) => "720",
        (_, _, Some(alto)) => alto,
        _ if en(4).is_some() => "2160",
        _ => "1080",
    };
    format!("{alto}p")
}

fn colapsar(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn limpiar_titulo(s: &str) -> String {
    let s = BASURA_TECNICA.replace(s, "");
    let s = s.trim_end_matches(['-', '–', '_', '.', ',', ':', ';', '+', '[', '(', ' ']);
    colapsar(s.trim_start_matches(['-', '–', ' ']))
}

re!(ORDINAL_TEMPORADA, r"\b(\d{1,2})(?:st|nd|rd|th) season\b");
re!(S_TEMPORADA, r"\bs(\d{1,2})\b");
re!(TEMPORADA_CON_CERO, r"\bseason 0(\d)\b");

/// Forma canónica de un título para comparar: minúsculas, sin puntuación, y las distintas
/// formas de indicar la temporada unificadas («2nd Season», «S2» → «season 2»).
pub fn normalizar(titulo: &str) -> String {
    let mut minus = String::with_capacity(titulo.len());
    for c in titulo.to_lowercase().chars() {
        match c {
            // Romanización con macrones: «Sōsō» = «Sousou».
            'ō' | 'ô' => minus.push_str("ou"),
            'ū' | 'û' => minus.push_str("uu"),
            'ā' | 'â' => minus.push_str("aa"),
            'ē' | 'ê' => minus.push_str("ee"),
            'ī' | 'î' => minus.push_str("ii"),
            // Sustitutos de «:» en nombres de archivo de Windows (ː, ꞉, ∶, ：): para Unicode
            // algunos son letras, así que hay que tratarlos como separadores a mano.
            'ː' | '꞉' | '∶' | '：' => minus.push(' '),
            c if c.is_alphanumeric() => minus.push(c),
            _ => minus.push(' '),
        }
    }
    let s = colapsar(&minus);
    let s = ORDINAL_TEMPORADA.replace_all(&s, "season $1");
    let s = S_TEMPORADA.replace_all(&s, "season $1");
    let s = TEMPORADA_CON_CERO.replace_all(&s, "season $1");
    // «season 1» no aporta nada.
    let s = TEMPORADA_UNO.replace_all(&s, " ");
    // La partícula を se romaniza «wo» u «o»: unificar.
    let s = PARTICULA_WO.replace_all(&s, "o");
    colapsar(&s)
}

/// Variante de la clave en la que un número final suelto es la temporada:
/// «re zero kara hajimeru isekai seikatsu 2» → «… season 2». None si no aplica.
pub fn variante_temporada(clave: &str) -> Option<String> {
    let c = NUMERO_FINAL_TEMPORADA.captures(clave)?;
    Some(format!("{} season {}", &clave[..c.get(0)?.start()], &c[1]))
}

re!(TEMPORADA_UNO, r"\bseason 1\b");
re!(TEMPORADA_DICHA, r"\bseason \d");
re!(PARTICULA_WO, r"\bwo\b");
re!(NUMERO_FINAL_TEMPORADA, r"\s([2-9])$");

#[cfg(test)]
mod tests {
    use super::*;

    fn a(nombre: &str) -> Analisis {
        analizar(nombre)
    }

    #[test]
    fn subsplease() {
        let r = a("[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv");
        assert_eq!(r.titulo, "Sousou no Frieren");
        assert_eq!(r.episodio, Some(12));
        assert_eq!(r.grupo.as_deref(), Some("SubsPlease"));
        assert_eq!(r.resolucion.as_deref(), Some("1080p"));
    }

    #[test]
    fn erai_con_varias_etiquetas() {
        let r = a("[Erai-raws] Dandadan - 05 [1080p][Multiple Subtitle][ENG][SPA][ABCD1234].mkv");
        assert_eq!(r.titulo, "Dandadan");
        assert_eq!(r.episodio, Some(5));
        assert_eq!(r.grupo.as_deref(), Some("Erai-raws"));
    }

    #[test]
    fn temporada_con_s() {
        let r = a("[ASW] Kusuriya no Hitorigoto S2 - 03 [1080p HEVC][A1B2C3D4].mkv");
        assert_eq!(r.titulo, "Kusuriya no Hitorigoto");
        assert_eq!(r.temporada, Some(2));
        assert_eq!(r.episodio, Some(3));
        assert_eq!(r.busqueda(), "Kusuriya no Hitorigoto Season 2");
    }

    #[test]
    fn temporada_ordinal() {
        let r = a("[Group] Re Zero kara Hajimeru Isekai Seikatsu 3rd Season - 05 [1080p].mkv");
        assert_eq!(r.titulo, "Re Zero kara Hajimeru Isekai Seikatsu");
        assert_eq!(r.temporada, Some(3));
        assert_eq!(r.episodio, Some(5));
    }

    #[test]
    fn estilo_occidental_con_puntos() {
        let r = a("Frieren.S01E05.1080p.WEB.x264-GROUP.mkv");
        assert_eq!(r.titulo, "Frieren");
        assert_eq!(r.temporada, Some(1));
        assert_eq!(r.episodio, Some(5));
        assert_eq!(r.resolucion.as_deref(), Some("1080p"));
    }

    #[test]
    fn sxxexx_tras_guion() {
        let r = a("[Judas] Shingeki no Kyojin - S04E16.mkv");
        assert_eq!(r.titulo, "Shingeki no Kyojin");
        assert_eq!(r.temporada, Some(4));
        assert_eq!(r.episodio, Some(16));
    }

    #[test]
    fn numeros_dentro_del_titulo() {
        let r = a("[Group] Mob Psycho 100 - 03 [720p].mkv");
        assert_eq!(r.titulo, "Mob Psycho 100");
        assert_eq!(r.episodio, Some(3));
        let r = a("[Group] 86 - Eighty Six - 05 (1080p).mkv");
        assert_eq!(r.titulo, "86 - Eighty Six");
        assert_eq!(r.episodio, Some(5));
    }

    #[test]
    fn version_y_episodios_largos() {
        let r = a("[Group] Spy x Family - 01v2 [1080p].mkv");
        assert_eq!((r.episodio, r.version), (Some(1), Some(2)));
        let r = a("[Group] One Piece - 1100 (1080p).mkv");
        assert_eq!(r.episodio, Some(1100));
    }

    #[test]
    fn sin_grupo_y_nombre_de_episodio() {
        let r = a("Bocchi the Rock! - 07 [1080p].mkv");
        assert_eq!(r.titulo, "Bocchi the Rock!");
        assert_eq!(r.grupo, None);
        let r = a("[Group] Some Anime (2024) - 05 - The Episode Name [1080p].mkv");
        assert_eq!(r.titulo, "Some Anime");
        assert_eq!(r.episodio, Some(5));
    }

    #[test]
    fn lote() {
        let r = a("[Group] Sousou no Frieren - 01-28 [1080p][Batch]");
        assert_eq!(r.episodio, Some(1));
        assert_eq!(r.episodio_fin, Some(28));
    }

    #[test]
    fn numero_final_y_palabra_episodio() {
        let r = a("[Group] Kimi no Na wa 01 [BD 1080p].mkv");
        assert_eq!(r.titulo, "Kimi no Na wa");
        assert_eq!(r.episodio, Some(1));
        let r = a("Dandadan Episode 7 1080p.mkv");
        assert_eq!(r.titulo, "Dandadan");
        assert_eq!(r.episodio, Some(7));
    }

    #[test]
    fn pelicula_sin_episodio() {
        let r = a("[Group] Kimi no Na wa. [BD 1080p HEVC].mkv");
        // El punto final se pierde; da igual porque la comparación ignora la puntuación.
        assert_eq!(r.titulo, "Kimi no Na wa");
        assert_eq!(r.episodio, None);
    }

    #[test]
    fn guiones_bajos() {
        let r = a("[Group]_Cowboy_Bebop_-_05_[DVD].mkv");
        assert_eq!(r.titulo, "Cowboy Bebop");
        assert_eq!(r.episodio, Some(5));
    }

    #[test]
    fn normalizacion() {
        assert_eq!(normalizar("Sousou no Frieren!"), "sousou no frieren");
        assert_eq!(
            normalizar("Kusuriya no Hitorigoto 2nd Season"),
            normalizar("Kusuriya no Hitorigoto Season 2")
        );
        assert_eq!(
            normalizar("Kusuriya no Hitorigoto S2"),
            "kusuriya no hitorigoto season 2"
        );
        assert_eq!(
            normalizar("Re:ZERO -Starting Life-"),
            "re zero starting life"
        );
        assert_eq!(normalizar("Frieren Season 1"), "frieren");
    }

    #[test]
    fn temporada_en_etiqueta_de_carpeta() {
        let r = a(
            "[Judas] Sono Bisque Doll wa Koi o Suru (My Dress-Up Darling) (Season 02) [1080p][HEVC x265 10bit]",
        );
        assert_eq!(r.titulo, "Sono Bisque Doll wa Koi o Suru");
        assert_eq!(r.temporada, Some(2));
    }

    #[test]
    fn extras() {
        let r = a("[Judas] Sono Bisque Doll wa Koi wo Suru - NCED.mkv");
        assert!(r.extra);
        assert_eq!(r.titulo, "Sono Bisque Doll wa Koi wo Suru");
        assert!(a("[Grupo] Frieren - NCOP 2 [1080p].mkv").extra);
        assert!(a("[Grupo] Frieren - NCED2v2 [1080p].mkv").extra);
        assert!(a("NCOP1.mkv").extra);
        assert!(!a("[SubsPlease] Sousou no Frieren - 01 (1080p).mkv").extra);
        // «OP» dentro del título no es un extra.
        assert!(!a("[Grupo] One Piece - 1100 [1080p].mkv").extra);
    }

    #[test]
    fn peliculas() {
        let r = a("[Erai-raws] Look Back - Movie [1080p][HEVC][Multiple Subtitle][F80D4C5D].mkv");
        assert_eq!(r.titulo, "Look Back");
        let r = a(
            "[Erai-raws] Kimetsu no Yaiba - Mugenjou Hen - Movie 01 [1080p CR WEBRip HEVC AAC][MultiSub][8E47462C].mkv",
        );
        assert_eq!(r.titulo, "Kimetsu no Yaiba - Mugenjou Hen");
        assert_eq!(r.episodio, Some(1));
    }

    #[test]
    fn normalizacion_de_variantes() {
        assert_eq!(
            normalizar("ReːZero kara Hajimeru"),
            normalizar("Re:Zero kara Hajimeru")
        );
        assert_eq!(
            normalizar("Sound! Euphonium꞉ Ensemble Contest Arc"),
            "sound euphonium ensemble contest arc"
        );
        assert_eq!(
            normalizar("Sōsō no Frieren"),
            normalizar("Sousou no Frieren")
        );
        assert_eq!(
            normalizar("Sono Bisque Doll wa Koi o Suru Season 2"),
            normalizar("Sono Bisque Doll wa Koi wo Suru Season 2")
        );
        // «season 12» no debe confundirse con «season 1».
        assert_eq!(normalizar("Gintama Season 12"), "gintama season 12");
    }

    #[test]
    fn numero_final_como_temporada() {
        assert_eq!(
            variante_temporada("re zero kara hajimeru isekai seikatsu 2").as_deref(),
            Some("re zero kara hajimeru isekai seikatsu season 2")
        );
        assert_eq!(variante_temporada("mob psycho 100"), None);
        assert_eq!(variante_temporada("frieren"), None);
    }

    #[test]
    fn episodio_entre_corchetes() {
        let r = a("[北宇治字幕组] 再见，菈菈 / Sayonara Lara [12][WebRip][HEVC_AAC][简繁日内封]");
        assert_eq!(r.episodio, Some(12));
        let r = a("[SubsPlease] Sayonara Lara (01-12) (1080p) [Batch]");
        assert_eq!(r.titulo, "Sayonara Lara");
        assert_eq!((r.episodio, r.episodio_fin), (Some(1), Some(12)));
        // Un año no es un episodio.
        let r = a("[Group] Some Anime (2024) [1080p].mkv");
        assert_eq!(r.episodio, None);
        // Si el nombre ya dice el episodio, manda el nombre.
        let r = a("[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv");
        assert_eq!(r.episodio, Some(12));
    }

    /// Lo que se lee de un nombre, en una línea: «Título · S2 · 1-12 · extra · 1080p · Grupo».
    fn leido(nombre: &str) -> String {
        let r = a(nombre);
        let episodios = r.episodio.map(|e| match r.episodio_fin {
            Some(fin) => format!("{e}-{fin}"),
            None => e.to_string(),
        });
        let partes = [
            Some(r.titulo),
            r.temporada.map(|t| format!("S{t}")),
            episodios,
            r.extra.then(|| "extra".into()),
            r.resolucion,
            r.grupo,
        ];
        partes.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    fn comprobar(casos: &[(&str, &str)]) {
        for (nombre, esperado) in casos {
            assert_eq!(leido(nombre), *esperado, "{nombre}");
        }
    }

    // Los de aquí abajo son nombres publicados de verdad.

    #[test]
    fn temporadas_enteras() {
        comprobar(&[
            (
                "Blue Box S02 1080p NF DUAL WEB-DL DDP5.1 H.264-VARYG (Ao no Hako Season 2, Dual-Audio, Multi-Subs, Batch)",
                "Blue Box · S2 · 1080p · VARYG",
            ),
            (
                "[KnF] Kamonohashi Ron no Kindan Suiri T2 [BDrip 1080p] [Spanish Sub]",
                "Kamonohashi Ron no Kindan Suiri · S2 · 1080p · KnF",
            ),
            (
                "Haikyu! (Temporada 3) [WEBDL 1080p] [Català+Subtítols]",
                "Haikyu! · S3 · 1080p",
            ),
            (
                "[Almighty] Jujutsu Kaisen S3 Vol.3 [BD 1920x1080 x264 FLAC][Multiple subs]",
                "Jujutsu Kaisen · S3 · 1080p · Almighty",
            ),
            // Varias: ninguna.
            (
                "[neoHEVC] Fruits Basket [Season 1 + 2 + 3] [BD 1080p x265 HEVC AAC] [Dual Audio]",
                "Fruits Basket · 1080p · neoHEVC",
            ),
            (
                "[Sokudo] DanMachi S1-S5+OVAs+Oratoria+Arrow v3 | Dungeon ni Deai wo Motomeru no wa Machigatteiru Darou ka [1080p AV1][dual audio] | S2 S3 S4",
                "DanMachi · 1080p · Sokudo",
            ),
            // Lo de detrás es del título, y en AniList está así.
            (
                "[DB] Youkoso Jitsuryoku Shijou Shugi no Kyoushitsu e 4th Season: 2-nensei-hen 1 Gakki | Classroom of the Elite 4th Season: Second Year, First Semester [Dual Audio 10bit BD1080p][HEVC-x265]",
                "Youkoso Jitsuryoku Shijou Shugi no Kyoushitsu e 4th Season: 2-nensei-hen 1 Gakki · 1080p · DB",
            ),
            (
                "[Mehul] That Time I Got Reincarnated as a Slime Season 2 Part 1 (S02) (BD 1080p HEVC 10-bit Opus) [Dual-Audio] | Tensei shitara Slime Datta Ken 2nd Season",
                "That Time I Got Reincarnated as a Slime Season 2 Part 1 · S2 · 1080p · Mehul",
            ),
        ]);
        // Para buscarlo en AniList, la temporada solo una vez.
        let busqueda = |n: &str| a(n).busqueda();
        assert_eq!(busqueda("[X] Serie S02 [1080p]"), "Serie Season 2");
        assert_eq!(busqueda("[X] Mob Psycho 100 II (S02)"), "Mob Psycho 100 II");
        assert_eq!(
            busqueda("[X] Serie Season 2 Part 2 (S02)"),
            "Serie Season 2 Part 2"
        );
    }

    #[test]
    fn varios_nombres() {
        comprobar(&[
            // La temporada puede decirla el otro.
            (
                "[Cleo] Hataraku Maou-sama!! | The Devil is a Part-Timer! Season 2 [Dual Audio 10bit 1080p][HEVC-x265]",
                "Hataraku Maou-sama!! · S2 · 1080p · Cleo",
            ),
            (
                "[LoliHouse] 青箱 第二季 / Ao no Hako S2 / Blue Box S2 - 37 [WebRip 1080p HEVC-10bit AAC][简繁内封字幕][END]",
                "Ao no Hako · S2 · 37 · 1080p · LoliHouse",
            ),
            // Mejor el que esté entero en nuestro alfabeto.
            (
                "[SR] 美少女戦士セーラームーンS | Sailor Moon S (BD 1080p)",
                "Sailor Moon S · 1080p · SR",
            ),
            (
                "[Kawaiika-Raws] Ranma 1/2 - 05 [1080p]",
                "Ranma 1/2 · 5 · 1080p · Kawaiika-Raws",
            ),
        ]);
    }

    #[test]
    fn extras_y_especiales() {
        comprobar(&[
            (
                "My Happy Marriage S00E04 Special Part 3 1080p NF WEB-DL MULTi AAC2.0 H.264-VARYG (Watashi no Shiawase na Kekkon, Multi-Audio, Multi-Subs)",
                "My Happy Marriage · S0 · 4 · extra · 1080p · VARYG",
            ),
            (
                "[Kawaiika-Raws] (2017) KonoSuba S2 OVA | Kono Subarashii Sekai ni Shukufuku o! [BDRip 1920x1080 HEVC FLAC]",
                "KonoSuba · S2 · extra · 1080p · Kawaiika-Raws",
            ),
            (
                "[Kashikoi]_Spy_X_Family_S2_-_NCOP+NCED_[BDRip_1920x1080_x264_FLAC][MKV]",
                "Spy X Family · S2 · extra · 1080p · Kashikoi",
            ),
            (
                "Majutsushi Orphen NCOP NCED DVDRIP",
                "Majutsushi Orphen · extra",
            ),
            (
                "Captain Tsubasa (1983) - Opening en Castellano [RAW] [Selecta Visión].vob",
                "Captain Tsubasa · extra",
            ),
            ("[X] Serie - 12.5 [1080p].mkv", "Serie · extra · 1080p · X"),
            // Es el segundo que hay, no el del episodio 2.
            (
                "[X] Serie - NCED 2 [1080p].mkv",
                "Serie · extra · 1080p · X",
            ),
            // Con sus OVA, sigue siendo la temporada.
            (
                "[X] Lucky Star S01 + OVA [BD 1080p]",
                "Lucky Star · S1 · 1080p · X",
            ),
        ]);
        assert_eq!(a("[X] Serie S00E02 [1080p]").episodios(), None);
        assert_eq!(a("[X] Serie S01E02 [1080p]").episodios(), Some(2..=2));
        assert_eq!(a("[X] Serie (01-12) [1080p]").episodios(), Some(1..=12));
    }

    #[test]
    fn numeracion_en_español() {
        comprobar(&[
            (
                "Soredemo Ayumu wa Yosetekuru - Capitulo 1 (1080p) [Español - Inglés]",
                "Soredemo Ayumu wa Yosetekuru · 1 · 1080p",
            ),
            (
                "Dragon Ball Super - Eps. 001-010 [Castellano]",
                "Dragon Ball Super · 1-10",
            ),
            ("Serie 1x05.mkv", "Serie · S1 · 5"),
            (
                "Serie.2x03.Título.del.episodio.720p.mkv",
                "Serie · S2 · 3 · 720p",
            ),
            ("[X] Serie Temporada 2 - 05.mkv", "Serie · S2 · 5 · X"),
            ("Serie Cap. 05 [1080p].mkv", "Serie · 5 · 1080p"),
            // Estos no son una temporada y un episodio.
            ("[X] 3x3 Eyes - 02 [1080p].mkv", "3x3 Eyes · 2 · 1080p · X"),
            ("[X] Serie - 02 [1x264].mkv", "Serie · 2 · X"),
        ]);
    }

    #[test]
    fn varios_episodios() {
        comprobar(&[
            (
                "[ToonsHub] Spirit Circle S01E01-E07 1080p CR WEB-DL AAC2.0 H.264 (Multi-Subs) [Batch]",
                "Spirit Circle · S1 · 1-7 · 1080p · ToonsHub",
            ),
            (
                "Blue Archive the Animation 01-06 (BD 1080p) (Vol. 1-2)",
                "Blue Archive the Animation · 1-6 · 1080p",
            ),
            (
                "Hunter x Hunter (1999) OVA1 Japanese DVD Release (Episodes 63-70)",
                "Hunter x Hunter OVA1 Japanese DVD Release · 63-70",
            ),
        ]);
    }

    #[test]
    fn numeros_que_no_son_el_episodio() {
        comprobar(&[
            // Los episodios van en otra parte, o están todos.
            (
                "[SubsPlease] Kaiju No. 8 (01-12) (1080p) [Batch]",
                "Kaiju No. 8 · 1-12 · 1080p · SubsPlease",
            ),
            (
                "[RUBaDUB] City Hunter 2 (Complete) (1080p) (SUB)",
                "City Hunter 2 · 1080p · RUBaDUB",
            ),
            ("[X] Kaiju No.8", "Kaiju No.8 · X"),
            ("[X] Serie Movie 3 [1080p]", "Serie Movie 3 · 1080p · X"),
            ("[X] Serie Vol. 3 [1080p]", "Serie · 1080p · X"),
            (
                "[DB] Tatsuki Fujimoto 17-26 [Dual Audio 10bit BD1080p][HEVC-x265]",
                "Tatsuki Fujimoto 17-26 · 1080p · DB",
            ),
            // La resolución sin la «p»; si ya está dicha, es un episodio.
            (
                "Dr. Slump 1997 Episodio 70 [480] Español Latino",
                "Dr. Slump 1997 · 70 · 480p",
            ),
            ("Beyblade 2001 [480]", "Beyblade 2001 · 480p"),
            ("[X] One Piece [480][1080p]", "One Piece · 480 · 1080p · X"),
        ]);
    }

    #[test]
    fn grupo_al_final() {
        comprobar(&[
            (
                "Captivated, By You S01E05 VOSTFR 1080p WEB x264 AAC -Tsundere-Raws (CR) (Muchuu sa, Kimi ni.)",
                "Captivated, By You · S1 · 5 · 1080p · Tsundere-Raws",
            ),
            (
                "Frieren.S01E05.1080p.WEB.x264-GRUPO.mkv",
                "Frieren · S1 · 5 · 1080p · GRUPO",
            ),
            // Lo que va tras el guion es técnico, o del título.
            ("Serie - 05 1080p WEB-DL.mkv", "Serie · 5 · 1080p"),
            ("Bocchi the Rock! - 07.mkv", "Bocchi the Rock! · 7"),
            // El del principio, también con los corchetes chinos.
            (
                "【今晚月色真美】Ao no Hako [12][WebRip][1080P]",
                "Ao no Hako · 12 · 1080p · 今晚月色真美",
            ),
        ]);
    }

    #[test]
    fn resoluciones() {
        for (texto, esperada) in [
            ("1080P", "1080p"),
            ("1920x1080", "1080p"),
            // Una película: falta alto, no ancho.
            ("1920x804", "1080p"),
            ("1440x1080", "1080p"),
            ("BD720p", "720p"),
            ("4K", "2160p"),
            ("FHD", "1080p"),
            ("rara", "rara"),
        ] {
            assert_eq!(resolucion(texto), esperada);
        }
        // Los 1080 y pico de una serie larga son episodios.
        assert_eq!(leido("[X] One Piece - 1080.mkv"), "One Piece · 1080 · X");
    }

    #[test]
    fn videos() {
        assert!(es_video("a.MKV"));
        assert!(!es_video("a.mkv.!qB"));
        assert!(!es_video("subs.ass"));
    }
}
