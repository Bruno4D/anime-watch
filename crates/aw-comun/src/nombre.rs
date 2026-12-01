//! Análisis de nombres de archivo de anime:
//! `[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv` → título, episodio, grupo…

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
    /// Opening/ending sin créditos, avances, menús…: no es un episodio.
    #[serde(default)]
    pub extra: bool,
}

impl Analisis {
    /// Texto para buscar en AniList (añade «Season N» si la temporada es > 1).
    pub fn busqueda(&self) -> String {
        match self.temporada {
            Some(t) if t > 1 => format!("{} Season {t}", self.titulo),
            _ => self.titulo.clone(),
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
re!(RESOLUCION, r"(?i)\b(\d{3,4}p|\d{3,4}x\d{3,4}|4k)\b");
re!(SXXEXX, r"(?i)\bS(\d{1,2})\s?E(\d{1,4})(?:v(\d))?\b");
re!(
    GUION_EP,
    r"\s[-–]\s(\d{1,4})(?:\s?[-~]\s?(\d{1,4}))?(?:v(\d))?(?:\s|$)"
);
re!(
    EP_PALABRA,
    r"(?i)\b(?:ep|episode|episodio|e)\.?\s?(\d{1,4})(?:v(\d))?\b"
);
re!(NUM_FINAL, r"\s(\d{1,3})(?:v(\d))?$");
re!(TEMPORADA_S, r"(?i)\s+S(\d{1,2})$");
re!(
    TEMPORADA_PALABRA,
    r"(?i)\s+(?:Season\s*(\d{1,2})|(\d{1,2})(?:st|nd|rd|th)\s+Season)$"
);
re!(
    TEMPORADA_ETIQUETA,
    r"(?i)^[\[(](?:Season\s*(\d{1,2})|S(\d{1,2}))[\])]$"
);
re!(
    EXTRA,
    r"(?i)\s+[-–]\s+(?:NC\s?(?:OP|ED)|Creditless\b.*|OP|ED|PV|CM|Preview|Trailer|Teaser|Menu)\s*\d*$"
);
re!(
    EXTRA_SOLO,
    r"(?i)^(?:NC\s?(?:OP|ED)|Creditless\b.*|OP|ED|PV|CM|Preview|Trailer|Teaser|Menu)\s*\d*$"
);
re!(PELICULA, r"(?i)\s+[-–]\s+Movie(?:\s+\d{1,2})?$");
// «[12]», «[12v2]», «(01-12)», «[01~24]». Como mucho 3 cifras sueltas para no confundir
// años como «(2024)» con episodios.
re!(
    EPISODIO_ETIQUETA,
    r"^[\[(](\d{1,3})(?:v\d)?(?:\s*[-~]\s*(\d{1,4}))?(?:\s*(?:END|Fin))?[\])]$"
);
re!(
    BASURA_TECNICA,
    r"(?i)\b(?:web(?:-?dl|rip)?|bluray|bd(?:rip)?|hevc|x26[45]|h\.?26[45]|aac\d?(?:\.\d)?|flac|opus|10-?bit|multi-?subs?|dual[- ]audio)\b.*$"
);

/// Analiza el nombre de un archivo (sin la ruta).
pub fn analizar(nombre: &str) -> Analisis {
    let mut a = Analisis::default();

    // Quitar la extensión.
    let mut texto = match nombre.rsplit_once('.') {
        Some((base, ext)) if ext.len() <= 4 && !ext.contains(' ') => base.to_string(),
        _ => nombre.to_string(),
    };

    // Grupo: primera etiqueta entre corchetes al principio.
    let recortado = texto.trim_start();
    if let Some(resto) = recortado.strip_prefix('[')
        && let Some(fin) = resto.find(']')
    {
        a.grupo = Some(resto[..fin].trim().to_string()).filter(|g| !g.is_empty());
        texto = resto[fin + 1..].to_string();
    }

    // Resolución, en etiquetas o en el texto.
    if let Some(m) = RESOLUCION.captures(&texto) {
        a.resolucion = Some(m[1].to_lowercase());
    }

    // Temporada dentro de una etiqueta: «(Season 02)», «[S2]». Y episodio o lote entre
    // corchetes («[12]», «(01-12)»), que se usa si el nombre no lo dice de otra forma.
    let mut ep_etiqueta: Option<(u32, Option<u32>)> = None;
    for m in ETIQUETA.find_iter(&texto) {
        if let Some(c) = TEMPORADA_ETIQUETA.captures(m.as_str()) {
            a.temporada = c.get(1).or(c.get(2)).and_then(|v| v.as_str().parse().ok());
        } else if let Some(c) = EPISODIO_ETIQUETA.captures(m.as_str())
            && ep_etiqueta.is_none()
        {
            let ini = c[1].parse().ok();
            let fin = c.get(2).and_then(|v| v.as_str().parse().ok());
            ep_etiqueta = ini.map(|i| (i, fin));
        }
    }

    // Quitar todas las etiquetas ([…], (…), {…}).
    texto = ETIQUETA.replace_all(&texto, " ").into_owned();

    // Nombres con puntos o guiones bajos en vez de espacios.
    if !texto.contains(' ') || texto.matches('_').count() > 1 {
        texto = texto.replace('_', " ");
    }
    if texto.matches('.').count() > 2 && texto.matches(' ').count() < 2 {
        texto = texto.replace('.', " ");
    }
    let texto = colapsar(&texto);

    // S01E05
    if let Some(c) = SXXEXX.captures(&texto) {
        a.temporada = c[1].parse().ok();
        a.episodio = c[2].parse().ok();
        a.version = c.get(3).and_then(|v| v.as_str().parse().ok());
        a.titulo = limpiar_titulo(&texto[..c.get(0).unwrap().start()]);
    }
    // «Título - 05», «Título - 01-12», «Título - 05 - Nombre del episodio»
    else if let Some(c) = GUION_EP.captures(&texto) {
        a.episodio = c[1].parse().ok();
        a.episodio_fin = c.get(2).and_then(|v| v.as_str().parse().ok());
        a.version = c.get(3).and_then(|v| v.as_str().parse().ok());
        a.titulo = limpiar_titulo(&texto[..c.get(0).unwrap().start()]);
    }
    // «Título Ep 05», «Título Episode 5»
    else if let Some(c) = EP_PALABRA.captures(&texto) {
        a.episodio = c[1].parse().ok();
        a.version = c.get(2).and_then(|v| v.as_str().parse().ok());
        a.titulo = limpiar_titulo(&texto[..c.get(0).unwrap().start()]);
    }
    // «Título 05» (número al final)
    else {
        let sin_basura = BASURA_TECNICA.replace(&texto, "");
        let sin_basura = RESOLUCION.replace_all(&sin_basura, "");
        let sin_basura = sin_basura.trim();
        match NUM_FINAL.captures(sin_basura) {
            Some(c) if c.get(0).unwrap().start() > 0 => {
                a.episodio = c[1].parse().ok();
                a.version = c.get(2).and_then(|v| v.as_str().parse().ok());
                a.titulo = limpiar_titulo(&sin_basura[..c.get(0).unwrap().start()]);
            }
            _ => a.titulo = limpiar_titulo(sin_basura),
        }
    }
    if a.episodio.is_none()
        && let Some((ini, fin)) = ep_etiqueta
    {
        a.episodio = Some(ini);
        a.episodio_fin = fin;
    }

    // Extras: «Título - NCOP», «Título - NCED 2», «Título - PV»…
    if let Some(c) = EXTRA.captures(&a.titulo) {
        a.extra = true;
        a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
    } else if a.episodio.is_none() && EXTRA_SOLO.is_match(&a.titulo) {
        a.extra = true;
    }

    // Películas: «Título - Movie», «Título - Movie 01».
    if let Some(c) = PELICULA.captures(&a.titulo) {
        a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
    }

    // Temporada en el título: «Título S2», «Título Season 2», «Título 2nd Season».
    if a.temporada.is_none() {
        if let Some(c) = TEMPORADA_S.captures(&a.titulo) {
            a.temporada = c[1].parse().ok();
            a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
        } else if let Some(c) = TEMPORADA_PALABRA.captures(&a.titulo) {
            a.temporada = c.get(1).or(c.get(2)).and_then(|v| v.as_str().parse().ok());
            a.titulo = a.titulo[..c.get(0).unwrap().start()].to_string();
        }
    }
    a.titulo = a.titulo.trim().to_string();
    a
}

fn colapsar(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn limpiar_titulo(s: &str) -> String {
    let s = BASURA_TECNICA.replace(s, "");
    colapsar(s.trim().trim_end_matches(['-', '–', '_', '.', ' ']))
}

re!(ORDINAL_TEMPORADA, r"\b(\d{1,2})(?:st|nd|rd|th) season\b");
re!(S_TEMPORADA, r"\bs(\d{1,2})\b");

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

    #[test]
    fn videos() {
        assert!(es_video("a.MKV"));
        assert!(!es_video("a.mkv.!qB"));
        assert!(!es_video("subs.ass"));
    }
}
