//! Cliente mínimo de la API GraphQL de AniList.

use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::borrow::Cow;

const API_URL: &str = "https://graphql.anilist.co";

/// URL de autorización para el flujo "implicit grant".
/// El cliente de AniList debe tener como redirect `https://anilist.co/api/v2/oauth/pin`.
/// Cliente de API de AniList de aw (flujo implícito: sin secreto, el id es público). Quien
/// prefiera el suyo puede ponerlo en `[anilist] client_id`.
pub const CLIENTE_AW: &str = "58668";

pub fn url_autorizacion(client_id: &str) -> String {
    format!("https://anilist.co/api/v2/oauth/authorize?client_id={client_id}&response_type=token")
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No se ha podido hablar con AniList.
    Red(#[from] reqwest::Error),
    /// Contesta, pero está caído o en mantenimiento (código HTTP).
    Caido(u16),
    NoAutorizado,
    /// No existe (p. ej. el anime no está en la lista del usuario).
    NoEncontrado,
    Limite(u64),
    Api(String),
    Formato(#[from] serde_json::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let texto = match self {
            Error::Red(e) => crate::red::no_responde("AniList", e).into(),
            Error::Caido(codigo) => t!(
                "AniList no funciona ahora mismo (error %{codigo})",
                codigo = codigo
            ),
            Error::NoAutorizado => t!("tu sesión de AniList ha caducado; ejecuta `aw login`"),
            Error::NoEncontrado => t!("no está en AniList"),
            Error::Limite(s) => t!("AniList pide esperar %{s} s", s = s),
            Error::Api(e) => t!("AniList devolvió un error: %{e}", e = e),
            Error::Formato(e) => t!("respuesta inesperada de AniList: %{e}", e = e),
        };
        f.write_str(&texto)
    }
}

impl Error {
    /// ¿Es cosa de un momento? Lo mismo, más tarde, puede salir bien.
    pub fn es_pasajero(&self) -> bool {
        matches!(self, Error::Red(_) | Error::Caido(_) | Error::Limite(_))
    }
}

pub type Resultado<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Estado {
    Current,
    Planning,
    Completed,
    Paused,
    Dropped,
    Repeating,
}

impl Estado {
    pub const TODOS: [Estado; 6] = [
        Estado::Current,
        Estado::Repeating,
        Estado::Planning,
        Estado::Paused,
        Estado::Completed,
        Estado::Dropped,
    ];

    pub fn nombre(self) -> Cow<'static, str> {
        self.nombre_en(&rust_i18n::locale())
    }

    fn nombre_en(self, idioma: &str) -> Cow<'static, str> {
        match self {
            Estado::Current => t!("Viendo", locale = idioma),
            Estado::Planning => t!("Pendiente", locale = idioma),
            Estado::Completed => t!("Completado", locale = idioma),
            Estado::Paused => t!("En pausa", locale = idioma),
            Estado::Dropped => t!("Abandonado", locale = idioma),
            Estado::Repeating => t!("Reviendo", locale = idioma),
        }
    }

    /// El que se escribe en la línea de comandos: en español o en inglés, esté como esté aw, o
    /// como lo llama AniList («current»). Vale también sin acabar o en plural («pend»,
    /// «completados», «pausa»), si no puede ser otro.
    pub fn desde_texto(s: &str) -> Option<Estado> {
        let s = s.trim().to_lowercase();
        let nombres = |e: Estado| {
            let en = |idioma| e.nombre_en(idioma).to_lowercase();
            [en("es"), en("en"), format!("{e:?}").to_lowercase()]
        };
        let exacto = |e: &Estado| nombres(*e).contains(&s);
        // Sin la terminación: «completad-as».
        let raiz = |p: &str| {
            let sin_plural = p.strip_suffix('s').unwrap_or(p);
            sin_plural.trim_end_matches(['a', 'e', 'o']).to_string()
        };
        let buscada = raiz(&s);
        let parecido = |e: &Estado| {
            nombres(*e)
                .iter()
                .flat_map(|n| n.split(' '))
                .any(|palabra| {
                    let palabra = raiz(palabra);
                    palabra.starts_with(&buscada)
                        || palabra.len() >= 4 && buscada.starts_with(&palabra)
                })
        };
        if let Some(e) = Self::TODOS.into_iter().find(exacto) {
            return Some(e);
        }
        let mut parecidos = Self::TODOS.into_iter().filter(parecido);
        match (parecidos.next(), parecidos.next()) {
            (e, None) if buscada.len() >= 4 => e,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Titulo {
    /// El que eligió el usuario en su cuenta de AniList. Es el que se usa para carpetas,
    /// búsquedas y vinculaciones; para mostrar, `visible()`.
    #[serde(rename = "userPreferred")]
    pub preferido: String,
    #[serde(default)]
    pub romaji: Option<String>,
    #[serde(default)]
    pub english: Option<String>,
    #[serde(default)]
    pub native: Option<String>,
}

/// En qué idioma se muestran los títulos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstiloTitulo {
    /// El de tu cuenta de AniList.
    #[default]
    Preferido,
    Romaji,
    Ingles,
    Nativo,
}

impl EstiloTitulo {
    pub const TODOS: [EstiloTitulo; 4] = [
        EstiloTitulo::Preferido,
        EstiloTitulo::Romaji,
        EstiloTitulo::Ingles,
        EstiloTitulo::Nativo,
    ];
}

static ESTILO_TITULO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Fija cómo se muestran los títulos (para toda la aplicación).
pub fn fijar_estilo_titulo(e: EstiloTitulo) {
    let n = EstiloTitulo::TODOS
        .iter()
        .position(|&x| x == e)
        .unwrap_or(0);
    ESTILO_TITULO.store(n as u8, std::sync::atomic::Ordering::Relaxed);
}

fn estilo_titulo() -> EstiloTitulo {
    let n = ESTILO_TITULO.load(std::sync::atomic::Ordering::Relaxed) as usize;
    EstiloTitulo::TODOS.get(n).copied().unwrap_or_default()
}

impl Titulo {
    /// El título que se muestra, según `fijar_estilo_titulo` (si falta, el preferido).
    pub fn visible(&self) -> &str {
        let otro = match estilo_titulo() {
            EstiloTitulo::Preferido => None,
            EstiloTitulo::Romaji => self.romaji.as_deref(),
            EstiloTitulo::Ingles => self.english.as_deref().or(self.romaji.as_deref()),
            EstiloTitulo::Nativo => self.native.as_deref(),
        };
        otro.filter(|t| !t.is_empty()).unwrap_or(&self.preferido)
    }

    /// Los demás títulos (preferido, romaji, inglés y nativo), sin el visible ni repetidos.
    pub fn alternativos(&self) -> Vec<&str> {
        let visible = self.visible();
        let mut v: Vec<&str> = Vec::new();
        let todos = [
            Some(self.preferido.as_str()),
            self.romaji.as_deref(),
            self.english.as_deref(),
            self.native.as_deref(),
        ];
        for t in todos.into_iter().flatten() {
            if !t.is_empty() && t != visible && !v.contains(&t) {
                v.push(t);
            }
        }
        v
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProximoEpisodio {
    #[serde(rename = "episode")]
    pub episodio: u32,
    /// Marca de tiempo Unix.
    #[serde(rename = "airingAt")]
    pub emision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Media {
    pub id: u64,
    #[serde(rename = "title")]
    pub titulo: Titulo,
    #[serde(rename = "episodes")]
    pub episodios: Option<u32>,
    #[serde(rename = "format")]
    pub formato: Option<String>,
    /// FINISHED, RELEASING, NOT_YET_RELEASED, CANCELLED, HIATUS
    #[serde(rename = "status")]
    pub emision: Option<String>,
    #[serde(rename = "nextAiringEpisode")]
    pub proximo: Option<ProximoEpisodio>,
    #[serde(rename = "siteUrl")]
    pub url: String,
    #[serde(default)]
    pub synonyms: Vec<String>,
    // Lo que sigue solo sirve para filtrar la lista (como en «Buscar»).
    #[serde(rename = "season", default)]
    pub temporada: Option<Temporada>,
    #[serde(rename = "seasonYear", default)]
    pub año: Option<i32>,
    #[serde(rename = "countryOfOrigin", default)]
    pub pais: Option<String>,
    #[serde(rename = "source", default)]
    pub fuente: Option<String>,
    /// Nota media en AniList (0-100).
    #[serde(rename = "averageScore", default)]
    pub nota_media: Option<u32>,
    #[serde(rename = "genres", default)]
    pub generos: Vec<String>,
    #[serde(rename = "tags", default)]
    pub etiquetas: Vec<Etiqueta>,
}

impl Media {
    /// ¿Tiene menos episodios que ese? (Si no se sabe cuántos, no.)
    pub fn no_llega_al(&self, episodio: u32) -> bool {
        self.episodios.is_some_and(|n| n > 0 && episodio > n)
    }
}

/// Un episodio en el calendario de emisiones.
#[derive(Debug, Clone, Deserialize)]
pub struct Programado {
    #[serde(rename = "mediaId")]
    pub media_id: u64,
    #[serde(rename = "episode")]
    pub episodio: u32,
    /// Marca de tiempo Unix.
    #[serde(rename = "airingAt")]
    pub emision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entrada {
    /// Id de la entrada de lista (no del anime).
    pub id: u64,
    #[serde(rename = "status")]
    pub estado: Estado,
    #[serde(rename = "progress")]
    pub progreso: u32,
    /// Puntuación de 0 a 100 (`score(format: POINT_100)`); 0 = sin puntuar.
    #[serde(rename = "score")]
    pub puntuacion: f64,
    #[serde(rename = "updatedAt")]
    pub actualizado: i64,
    pub media: Media,
}

impl Entrada {
    /// Pone el progreso en `nuevo` (sin pasar de 0 ni del total) y devuelve los cambios para
    /// AniList, con los cambios de estado automáticos:
    /// - avanzar en algo Pendiente o En pausa → Viendo
    /// - llegar al último episodio → Completado
    ///
    /// None si no cambia nada.
    pub fn cambiar_progreso(&mut self, nuevo: i64) -> Option<Cambios> {
        let max = self.media.episodios.map_or(i64::MAX, i64::from);
        let nuevo = u32::try_from(nuevo.clamp(0, max)).unwrap_or(u32::MAX);
        if nuevo == self.progreso {
            return None;
        }
        let mut cambios = Cambios {
            progreso: Some(nuevo),
            ..Default::default()
        };
        if nuevo > self.progreso && matches!(self.estado, Estado::Planning | Estado::Paused) {
            cambios.estado = Some(Estado::Current);
        }
        if Some(nuevo) == self.media.episodios && self.estado != Estado::Completed {
            cambios.estado = Some(Estado::Completed);
        }
        self.progreso = nuevo;
        if let Some(e) = cambios.estado {
            self.estado = e;
        }
        Some(cambios)
    }

    /// Se ha visto el episodio `episodio`: sube el progreso si iba por debajo. Volver a ver el
    /// 1 de algo completado lo pasa a Reviendo. None si no cambia nada; tampoco si el anime no
    /// llega a ese episodio: el archivo será de otro.
    pub fn ver_episodio(&mut self, episodio: u32) -> Option<Cambios> {
        if self.media.no_llega_al(episodio) {
            return None;
        }
        if self.estado == Estado::Completed && episodio == 1 {
            self.estado = Estado::Repeating;
            self.progreso = 1;
            return Some(Cambios {
                progreso: Some(1),
                estado: Some(Estado::Repeating),
                ..Default::default()
            });
        }
        if self.progreso >= episodio {
            return None;
        }
        self.cambiar_progreso(i64::from(episodio))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Fecha {
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Portada {
    #[serde(rename = "extraLarge")]
    pub muy_grande: Option<String>,
    #[serde(rename = "large")]
    pub grande: Option<String>,
    /// Color dominante en hexadecimal (`#e4a15d`).
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Etiqueta {
    pub name: String,
    pub rank: Option<u32>,
    #[serde(rename = "isMediaSpoiler")]
    pub spoiler: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relacion {
    /// PREQUEL, SEQUEL, SIDE_STORY, …
    #[serde(rename = "relationType")]
    pub tipo: String,
    pub node: NodoRelacion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodoRelacion {
    pub id: u64,
    /// ANIME o MANGA
    #[serde(rename = "type")]
    pub tipo: String,
    pub format: Option<String>,
    pub status: Option<String>,
    pub title: Titulo,
}

/// Información completa de un anime para la ficha.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ficha {
    pub id: u64,
    #[serde(rename = "title")]
    pub titulo: Titulo,
    #[serde(default)]
    pub synonyms: Vec<String>,
    /// Sinopsis (en inglés, con algo de HTML).
    pub description: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<u32>,
    /// Minutos por episodio.
    pub duration: Option<u32>,
    pub season: Option<String>,
    #[serde(rename = "seasonYear")]
    pub season_year: Option<i32>,
    #[serde(rename = "startDate")]
    pub inicio: Fecha,
    #[serde(rename = "endDate")]
    pub fin: Fecha,
    pub source: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tags: Vec<Etiqueta>,
    #[serde(rename = "averageScore")]
    pub nota_media: Option<u32>,
    pub popularity: Option<u32>,
    pub studios: Estudios,
    #[serde(rename = "coverImage")]
    pub portada: Portada,
    #[serde(rename = "nextAiringEpisode")]
    pub proximo: Option<ProximoEpisodio>,
    pub relations: Relaciones,
    #[serde(rename = "siteUrl")]
    pub url: String,
    /// Webs oficiales, redes y plataformas donde se emite.
    #[serde(rename = "externalLinks", default)]
    pub enlaces: Vec<EnlaceExterno>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnlaceExterno {
    pub site: String,
    /// STREAMING, INFO o SOCIAL.
    #[serde(rename = "type")]
    pub tipo: Option<String>,
    /// Idioma del enlace (`Japanese`, `Spanish`…), si lo tiene.
    pub language: Option<String>,
    pub url: String,
}

impl Ficha {
    /// Plataformas donde se emite (web e idioma, si es solo para uno), sin repetir.
    pub fn donde_se_emite(&self) -> Vec<(&str, Option<&str>)> {
        let mut v = vec![];
        for e in &self.enlaces {
            let par = (e.site.as_str(), e.language.as_deref());
            if e.tipo.as_deref() == Some("STREAMING") && !v.contains(&par) {
                v.push(par);
            }
        }
        v
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Estudios {
    pub nodes: Vec<Nombre>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Nombre {
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Relaciones {
    pub edges: Vec<Relacion>,
}

impl Relaciones {
    /// La secuela: mejor la temporada de TV que una película o una OVA.
    pub fn secuela(&self) -> Option<&NodoRelacion> {
        let secuelas = self
            .edges
            .iter()
            .filter(|r| r.tipo == "SEQUEL" && r.node.tipo == "ANIME");
        let secuela = secuelas.min_by_key(|r| match r.node.format.as_deref() {
            Some("TV") => 0,
            Some("TV_SHORT" | "ONA") => 1,
            _ => 2,
        });
        secuela.map(|r| &r.node)
    }
}

/// Episodios y secuela de un anime (ver [`Cliente::info_medio`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoMedio {
    pub id: u64,
    pub episodios: Option<u32>,
    pub titulo: String,
    pub secuela: Option<u64>,
}

/// Cómo va un anime y qué ha hecho el usuario con él (ver [`Cliente::situaciones`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situacion {
    pub id: u64,
    /// Ya se ha emitido el último episodio.
    pub finalizado: bool,
    pub episodios: Option<u32>,
    /// Estado en la lista del usuario (None si no está o si no hay sesión).
    pub lista: Option<Estado>,
}

/// Resultado de una búsqueda de anime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultadoBusqueda {
    pub id: u64,
    #[serde(rename = "title")]
    pub titulo: Titulo,
    #[serde(default)]
    pub synonyms: Vec<String>,
    pub format: Option<String>,
    pub episodes: Option<u32>,
    #[serde(rename = "seasonYear")]
    pub season_year: Option<i32>,
    pub status: Option<String>,
    /// Nota media en AniList (0-100).
    #[serde(rename = "averageScore", default)]
    pub nota_media: Option<u32>,
}

impl ResultadoBusqueda {
    /// Todos los títulos conocidos (preferido, romaji, inglés, nativo y sinónimos).
    pub fn titulos(&self) -> impl Iterator<Item = &str> {
        let t = &self.titulo;
        std::iter::once(t.preferido.as_str())
            .chain(t.romaji.as_deref())
            .chain(t.english.as_deref())
            .chain(t.native.as_deref())
            .chain(self.synonyms.iter().map(String::as_str))
    }
}

/// Orden de los resultados al explorar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OrdenBusqueda {
    /// Con texto, lo más parecido; sin texto, lo que está en tendencia.
    #[default]
    Relevancia,
    Tendencia,
    Popularidad,
    Nota,
    Recientes,
}

impl OrdenBusqueda {
    pub const TODOS: [OrdenBusqueda; 5] = [
        OrdenBusqueda::Relevancia,
        OrdenBusqueda::Tendencia,
        OrdenBusqueda::Popularidad,
        OrdenBusqueda::Nota,
        OrdenBusqueda::Recientes,
    ];

    fn sort(self, con_texto: bool) -> &'static str {
        match self {
            OrdenBusqueda::Relevancia if con_texto => "SEARCH_MATCH",
            OrdenBusqueda::Relevancia | OrdenBusqueda::Tendencia => "TRENDING_DESC",
            OrdenBusqueda::Popularidad => "POPULARITY_DESC",
            OrdenBusqueda::Nota => "SCORE_DESC",
            OrdenBusqueda::Recientes => "START_DATE_DESC",
        }
    }
}

/// Temporada de emisión (`MediaSeason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Temporada {
    Winter,
    Spring,
    Summer,
    Fall,
}

impl Temporada {
    pub const TODAS: [Temporada; 4] = [
        Temporada::Winter,
        Temporada::Spring,
        Temporada::Summer,
        Temporada::Fall,
    ];

    /// Temporada de un mes (1-12): invierno = enero-marzo, como en AniList.
    pub fn de_mes(mes: u32) -> Temporada {
        Temporada::TODAS[((mes.clamp(1, 12) - 1) / 3) as usize]
    }

    /// Temporada y año en curso.
    pub fn actual() -> (Temporada, i32) {
        let (año, mes) = año_y_mes(crate::ahora());
        (Temporada::de_mes(mes), año)
    }
}

/// Año y mes (UTC) de una marca de tiempo Unix.
pub fn año_y_mes(ts: i64) -> (i32, u32) {
    // Algoritmo «civil_from_days» de Howard Hinnant.
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let año = (yoe + era * 400 + i64::from(mes <= 2)) as i32;
    (año, mes)
}

/// Un tramo de números, con los dos extremos incluidos. Sin uno de ellos, abierto por ese lado;
/// sin ninguno, no filtra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tramo<T> {
    pub desde: Option<T>,
    pub hasta: Option<T>,
}

impl<T: Copy + PartialOrd> Tramo<T> {
    /// Solo ese número.
    pub fn solo(n: T) -> Self {
        Self {
            desde: Some(n),
            hasta: Some(n),
        }
    }

    pub fn vacio(&self) -> bool {
        self.desde.is_none() && self.hasta.is_none()
    }

    /// ¿Está dentro? Si no se sabe el número, solo cuando no se filtra.
    pub fn contiene(&self, n: Option<T>) -> bool {
        self.desde.is_none_or(|a| n.is_some_and(|n| n >= a))
            && self.hasta.is_none_or(|b| n.is_some_and(|n| n <= b))
    }
}

/// Filtros para explorar anime en AniList. Lo que está a `None`/vacío no filtra.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filtros {
    pub texto: String,
    pub orden: OrdenBusqueda,
    pub temporada: Option<Temporada>,
    /// El de la temporada en que se estrenó.
    pub años: Tramo<i32>,
    /// TV, TV_SHORT, MOVIE, SPECIAL, OVA, ONA, MUSIC
    pub formato: Option<String>,
    /// RELEASING, FINISHED, NOT_YET_RELEASED, CANCELLED, HIATUS
    pub emision: Option<String>,
    /// País de origen: JP, CN, KR, TW
    pub pais: Option<String>,
    /// Material original: MANGA, LIGHT_NOVEL, ORIGINAL… (versión 3 de AniList).
    pub fuente: Option<String>,
    /// Nota media mínima (0–100).
    pub nota_minima: Option<u32>,
    /// Cuántos episodios tiene.
    pub episodios: Tramo<u32>,
    /// Deben tener todos estos géneros.
    pub generos: Vec<String>,
    /// No deben tener ninguno de estos géneros.
    pub generos_excluidos: Vec<String>,
    /// Deben tener todas estas etiquetas.
    pub etiquetas: Vec<String>,
    /// No deben tener ninguna de estas etiquetas.
    pub etiquetas_excluidas: Vec<String>,
    /// Quitar lo que ya está en la lista del usuario (necesita sesión).
    pub ocultar_en_lista: bool,
}

/// Una página de resultados al explorar.
#[derive(Debug, Clone)]
pub struct PaginaBusqueda {
    pub resultados: Vec<ResultadoBusqueda>,
    pub hay_mas: bool,
}

/// Etiqueta de AniList (para elegir filtros).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EtiquetaCatalogo {
    pub name: String,
    pub category: Option<String>,
    #[serde(rename = "isAdult", default)]
    pub adulta: bool,
}

/// Géneros y etiquetas que existen en AniList.
#[derive(Debug, Clone, Default)]
pub struct Catalogo {
    pub generos: Vec<String>,
    pub etiquetas: Vec<EtiquetaCatalogo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usuario {
    pub id: u64,
    #[serde(rename = "name")]
    pub nombre: String,
}

/// Campos a cambiar en una entrada. `None` = no tocar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cambios {
    pub progreso: Option<u32>,
    pub estado: Option<Estado>,
    /// 0..=100
    pub puntuacion: Option<u32>,
}

#[derive(Clone)]
pub struct Cliente {
    http: reqwest::Client,
    token: Option<String>,
    api: String,
}

const CAMPOS_ENTRADA: &str = r#"
    id status progress score(format: POINT_100) updatedAt
    media {
        id episodes format status siteUrl synonyms
        season seasonYear countryOfOrigin source(version: 3) averageScore genres
        tags { name rank isMediaSpoiler }
        title { userPreferred romaji english native }
        nextAiringEpisode { episode airingAt }
    }
"#;

impl Cliente {
    pub fn new(token: Option<String>) -> Self {
        // Uno para todo el proceso: reutiliza las conexiones (y el TLS) entre peticiones y
        // entre clientes; clonarlo es barato.
        static HTTP: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
            crate::red::cliente()
                .user_agent(concat!("aw/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(20))
                .build()
                .expect("no se pudo crear el cliente HTTP")
        });
        Self {
            http: HTTP.clone(),
            token,
            api: API_URL.into(),
        }
    }

    /// Usa otra URL para la API (en los tests, una que no responde).
    pub fn con_api(mut self, url: &str) -> Self {
        self.api = url.into();
        self
    }

    async fn consulta<T: DeserializeOwned>(&self, query: &str, variables: Value) -> Resultado<T> {
        let mut req = self
            .http
            .post(&self.api)
            .json(&json!({ "query": query, "variables": variables }));
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let espera = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
                .unwrap_or(60);
            return Err(Error::Limite(espera));
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Error::NoAutorizado);
        }
        // El 403 es lo que da mientras tiene la API cerrada.
        if status.is_server_error() || status == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::Caido(status.as_u16()));
        }
        let cuerpo: Value = resp.json().await?;
        if let Some(errores) = cuerpo.get("errors").and_then(|e| e.as_array()) {
            let msg = errores
                .iter()
                .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                .collect::<Vec<_>>()
                .join("; ");
            if msg.contains("Invalid token") || msg.contains("Unauthorized") {
                return Err(Error::NoAutorizado);
            }
            if errores
                .iter()
                .any(|e| e.get("status").and_then(Value::as_u64) == Some(404))
            {
                return Err(Error::NoEncontrado);
            }
            return Err(Error::Api(msg));
        }
        let datos = cuerpo.get("data").cloned().unwrap_or(Value::Null);
        Ok(serde_json::from_value(datos)?)
    }

    /// Usuario dueño del token.
    pub async fn yo(&self) -> Resultado<Usuario> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Viewer")]
            viewer: Usuario,
        }
        let r: R = self
            .consulta("query { Viewer { id name } }", json!({}))
            .await?;
        Ok(r.viewer)
    }

    /// La entrada de un anime en la lista del usuario (None si no está en ella).
    pub async fn entrada(&self, usuario_id: u64, media_id: u64) -> Resultado<Option<Entrada>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "MediaList")]
            entrada: Entrada,
        }
        let query = format!(
            "query($u: Int, $m: Int) {{ MediaList(userId: $u, mediaId: $m, type: ANIME) {{ {CAMPOS_ENTRADA} }} }}"
        );
        match self
            .consulta::<R>(&query, json!({ "u": usuario_id, "m": media_id }))
            .await
        {
            Ok(r) => Ok(Some(r.entrada)),
            Err(Error::NoEncontrado) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Anota que el usuario ha visto `episodio` (ver [`Entrada::ver_episodio`]). Devuelve la
    /// entrada como queda, o None si el anime no está en su lista (entonces no se toca nada).
    pub async fn ver_episodio(
        &self,
        usuario_id: u64,
        media_id: u64,
        episodio: u32,
    ) -> Resultado<Option<Entrada>> {
        let Some(mut entrada) = self.entrada(usuario_id, media_id).await? else {
            return Ok(None);
        };
        match entrada.ver_episodio(episodio) {
            Some(cambios) => self.guardar(media_id, &cambios).await.map(Some),
            None => Ok(Some(entrada)),
        }
    }

    /// Todas las entradas de anime del usuario.
    pub async fn lista(&self, usuario_id: u64) -> Resultado<Vec<Entrada>> {
        self.lista_en(usuario_id, &[]).await
    }

    /// Las entradas del usuario con alguno de esos estados (todas, si no se da ninguno).
    pub async fn lista_en(&self, usuario_id: u64, estados: &[Estado]) -> Resultado<Vec<Entrada>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "MediaListCollection")]
            coleccion: Coleccion,
        }
        #[derive(Deserialize)]
        struct Coleccion {
            lists: Vec<Lista>,
        }
        #[derive(Deserialize)]
        struct Lista {
            entries: Vec<Entrada>,
        }
        let (decl, filtro, variables) = if estados.is_empty() {
            ("", "", json!({ "u": usuario_id }))
        } else {
            (
                ", $s: [MediaListStatus]",
                ", status_in: $s",
                json!({ "u": usuario_id, "s": estados }),
            )
        };
        let query = format!(
            "query($u: Int{decl}) {{ MediaListCollection(userId: $u, type: ANIME{filtro}) {{ lists {{ entries {{ {CAMPOS_ENTRADA} }} }} }} }}"
        );
        let r: R = self.consulta(&query, variables).await?;
        // Una entrada puede aparecer en listas personalizadas además de la suya: quitar duplicados.
        let mut vistas = std::collections::HashSet::new();
        Ok(r.coleccion
            .lists
            .into_iter()
            .flat_map(|l| l.entries)
            .filter(|e| vistas.insert(e.id))
            .collect())
    }

    /// Ficha completa de un anime.
    pub async fn ficha(&self, media_id: u64) -> Resultado<Ficha> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Media")]
            media: Ficha,
        }
        const QUERY: &str = r#"query($id: Int) { Media(id: $id, type: ANIME) {
            id synonyms description(asHtml: false) format status episodes duration
            season seasonYear source(version: 3) genres averageScore popularity siteUrl
            title { userPreferred romaji english native }
            startDate { year month day } endDate { year month day }
            tags { name rank isMediaSpoiler }
            studios(isMain: true) { nodes { name } }
            coverImage { extraLarge large color }
            nextAiringEpisode { episode airingAt }
            relations { edges { relationType(version: 2) node { id type format status title { userPreferred romaji english native } } } }
            externalLinks { site type language url }
        } }"#;
        let r: R = self.consulta(QUERY, json!({ "id": media_id })).await?;
        Ok(r.media)
    }

    /// Busca anime por texto (hasta `cuantos` resultados, por relevancia).
    pub async fn buscar(&self, texto: &str, cuantos: u32) -> Resultado<Vec<ResultadoBusqueda>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Page")]
            pagina: Pagina,
        }
        #[derive(Deserialize)]
        struct Pagina {
            media: Vec<ResultadoBusqueda>,
        }
        const QUERY: &str = r#"query($q: String, $n: Int) { Page(perPage: $n) {
            media(search: $q, type: ANIME, sort: SEARCH_MATCH) {
                id synonyms format episodes seasonYear status averageScore
                title { userPreferred romaji english native }
            }
        } }"#;
        let r: R = self
            .consulta(QUERY, json!({ "q": texto, "n": cuantos }))
            .await?;
        Ok(r.pagina.media)
    }

    /// Explora anime con filtros (página `pagina`, desde 1).
    pub async fn explorar(
        &self,
        f: &Filtros,
        pagina: u32,
        cuantos: u32,
    ) -> Resultado<PaginaBusqueda> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Page")]
            pagina: Pagina,
        }
        #[derive(Deserialize)]
        struct Pagina {
            #[serde(rename = "pageInfo")]
            info: Info,
            media: Vec<Uno>,
        }
        #[derive(Deserialize)]
        struct Info {
            #[serde(rename = "hasNextPage")]
            hay_mas: Option<bool>,
        }
        #[derive(Deserialize)]
        struct Uno {
            #[serde(flatten)]
            resultado: ResultadoBusqueda,
            #[serde(rename = "startDate")]
            estreno: Option<Fecha>,
        }
        impl Uno {
            /// Los especiales y las OVA muchas veces no tienen temporada: el del estreno.
            fn año(&self) -> Option<i32> {
                let del_estreno = || self.estreno.as_ref()?.year;
                self.resultado.season_year.or_else(del_estreno)
            }
        }
        // Solo se declaran los filtros usados: así no hay que fiarse de cómo trata AniList
        // los `null`.
        let texto = f.texto.trim();
        let mut decl = vec!["$p: Int", "$n: Int", "$o: [MediaSort]"];
        let mut args = vec!["type: ANIME", "sort: $o"];
        let mut vars = serde_json::Map::new();
        vars.insert("p".into(), json!(pagina));
        vars.insert("n".into(), json!(cuantos));
        vars.insert("o".into(), json!([f.orden.sort(!texto.is_empty())]));
        let mut añadir = |d: &'static str, a: &'static str, k: &str, v: Value| {
            decl.push(d);
            args.push(a);
            vars.insert(k.into(), v);
        };
        if !texto.is_empty() {
            añadir("$q: String", "search: $q", "q", json!(texto));
        }
        if let Some(t) = f.temporada {
            añadir("$t: MediaSeason", "season: $t", "t", json!(t));
        }
        let Tramo { desde, hasta } = f.años;
        if desde.is_some() && desde == hasta {
            añadir("$a: Int", "seasonYear: $a", "a", json!(desde));
        } else {
            // Varios años solo se pueden pedir por la fecha de estreno (AAAAMMDD). La temporada
            // de invierno empieza en el diciembre de antes: se pide también y, de lo que llegue,
            // se quita lo que es de otro año.
            if let Some(a) = desde {
                añadir(
                    "$a1: FuzzyDateInt",
                    "startDate_greater: $a1",
                    "a1",
                    json!((a - 1) * 10_000 + 1130),
                );
            }
            if let Some(b) = hasta {
                añadir(
                    "$a2: FuzzyDateInt",
                    "startDate_lesser: $a2",
                    "a2",
                    json!((b + 1) * 10_000),
                );
            }
        }
        if let Some(x) = &f.formato {
            añadir("$f: MediaFormat", "format: $f", "f", json!(x));
        }
        if let Some(x) = &f.emision {
            añadir("$e: MediaStatus", "status: $e", "e", json!(x));
        }
        if let Some(x) = &f.pais {
            añadir("$pa: CountryCode", "countryOfOrigin: $pa", "pa", json!(x));
        }
        if let Some(x) = &f.fuente {
            añadir("$fu: MediaSource", "source: $fu", "fu", json!(x));
        }
        // Los `_greater`/`_lesser` de AniList no incluyen el límite.
        if let Some(n) = f.nota_minima {
            añadir(
                "$nm: Int",
                "averageScore_greater: $nm",
                "nm",
                json!(n.saturating_sub(1)),
            );
        }
        if let Some(n) = f.episodios.desde {
            añadir(
                "$e1: Int",
                "episodes_greater: $e1",
                "e1",
                json!(n.saturating_sub(1)),
            );
        }
        if let Some(n) = f.episodios.hasta {
            añadir("$e2: Int", "episodes_lesser: $e2", "e2", json!(n + 1));
        }
        if !f.generos.is_empty() {
            añadir("$g: [String]", "genre_in: $g", "g", json!(f.generos));
        }
        if !f.generos_excluidos.is_empty() {
            añadir(
                "$gx: [String]",
                "genre_not_in: $gx",
                "gx",
                json!(f.generos_excluidos),
            );
        }
        if !f.etiquetas.is_empty() {
            añadir("$et: [String]", "tag_in: $et", "et", json!(f.etiquetas));
        }
        if !f.etiquetas_excluidas.is_empty() {
            añadir(
                "$ex: [String]",
                "tag_not_in: $ex",
                "ex",
                json!(f.etiquetas_excluidas),
            );
        }
        if f.ocultar_en_lista {
            añadir("$l: Boolean", "onList: $l", "l", json!(false));
        }
        let query = format!(
            "query({}) {{ Page(page: $p, perPage: $n) {{ pageInfo {{ hasNextPage }} media({}) {{
                id synonyms format episodes seasonYear status averageScore
                title {{ userPreferred romaji english native }} startDate {{ year }}
            }} }} }}",
            decl.join(", "),
            args.join(", ")
        );
        let r: R = self.consulta(&query, Value::Object(vars)).await?;
        let suyos = r.pagina.media.into_iter();
        let suyos = suyos.filter(|m| f.años.contiene(m.año()));
        Ok(PaginaBusqueda {
            resultados: suyos.map(|m| m.resultado).collect(),
            hay_mas: r.pagina.info.hay_mas.unwrap_or(false),
        })
    }

    /// Todos los géneros y etiquetas de AniList.
    pub async fn catalogo(&self) -> Resultado<Catalogo> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "GenreCollection")]
            generos: Vec<String>,
            #[serde(rename = "MediaTagCollection")]
            etiquetas: Vec<EtiquetaCatalogo>,
        }
        let r: R = self
            .consulta(
                "query { GenreCollection MediaTagCollection { name category isAdult } }",
                json!({}),
            )
            .await?;
        Ok(Catalogo {
            generos: r.generos,
            etiquetas: r.etiquetas,
        })
    }

    /// Si han acabado de emitirse varios anime y en qué estado los tiene el usuario.
    pub async fn situaciones(&self, ids: &[u64]) -> Resultado<Vec<Situacion>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Page")]
            pagina: P,
        }
        #[derive(Deserialize)]
        struct P {
            media: Vec<M>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct M {
            id: u64,
            status: Option<String>,
            episodes: Option<u32>,
            media_list_entry: Option<E>,
        }
        #[derive(Deserialize)]
        struct E {
            status: Option<Estado>,
        }
        const QUERY: &str = "query($ids: [Int]) { Page(perPage: 50) {
            media(id_in: $ids, type: ANIME) { id status episodes mediaListEntry { status } }
        } }";
        let mut v = Vec::new();
        // AniList da como mucho 50 por página.
        for ids in ids.chunks(50) {
            let r: R = self.consulta(QUERY, json!({ "ids": ids })).await?;
            v.extend(r.pagina.media.into_iter().map(|m| Situacion {
                id: m.id,
                finalizado: m.status.as_deref() == Some("FINISHED"),
                episodios: m.episodes,
                lista: m.media_list_entry.and_then(|e| e.status),
            }));
        }
        Ok(v)
    }

    /// Datos mínimos de un anime para repartir episodios con numeración continua entre
    /// temporadas: número de episodios y secuela.
    pub async fn info_medio(&self, media_id: u64) -> Resultado<InfoMedio> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Media")]
            media: M,
        }
        #[derive(Deserialize)]
        struct M {
            id: u64,
            episodes: Option<u32>,
            title: Titulo,
            relations: Relaciones,
        }
        const QUERY: &str = r#"query($id: Int) { Media(id: $id, type: ANIME) {
            id episodes title { userPreferred }
            relations { edges { relationType(version: 2) node { id type format status title { userPreferred romaji english native } } } }
        } }"#;
        let r: R = self.consulta(QUERY, json!({ "id": media_id })).await?;
        let m = r.media;
        Ok(InfoMedio {
            id: m.id,
            episodios: m.episodes,
            titulo: m.title.preferido,
            secuela: m.relations.secuela().map(|n| n.id),
        })
    }

    /// Descarga un archivo (p. ej. una portada).
    pub async fn descargar(&self, url: &str) -> Resultado<Vec<u8>> {
        let resp = self.http.get(url).send().await?.error_for_status()?;
        Ok(resp.bytes().await?.to_vec())
    }

    /// Guarda cambios en la entrada del anime `media_id` y devuelve la entrada actualizada.
    pub async fn guardar(&self, media_id: u64, cambios: &Cambios) -> Resultado<Entrada> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "SaveMediaListEntry")]
            entrada: Entrada,
        }
        // Solo se envían los argumentos presentes: un `null` explícito podría borrar el valor.
        let mut decl = vec!["$m: Int"];
        let mut args = vec!["mediaId: $m"];
        let mut vars = serde_json::Map::new();
        vars.insert("m".into(), json!(media_id));
        if let Some(p) = cambios.progreso {
            decl.push("$p: Int");
            args.push("progress: $p");
            vars.insert("p".into(), json!(p));
        }
        if let Some(s) = cambios.estado {
            decl.push("$s: MediaListStatus");
            args.push("status: $s");
            vars.insert("s".into(), json!(s));
        }
        if let Some(r) = cambios.puntuacion {
            decl.push("$r: Int");
            args.push("scoreRaw: $r");
            vars.insert("r".into(), json!(r));
        }
        let query = format!(
            "mutation({}) {{ SaveMediaListEntry({}) {{ {CAMPOS_ENTRADA} }} }}",
            decl.join(", "),
            args.join(", ")
        );
        let r: R = self.consulta(&query, Value::Object(vars)).await?;
        Ok(r.entrada)
    }

    /// Episodios de esos anime que se emiten entre `desde` (incluido) y `hasta` (excluido),
    /// por orden de emisión.
    pub async fn programacion(
        &self,
        ids: &[u64],
        desde: i64,
        hasta: i64,
    ) -> Resultado<Vec<Programado>> {
        #[derive(Deserialize)]
        struct R {
            #[serde(rename = "Page")]
            pagina: P,
        }
        #[derive(Deserialize)]
        struct P {
            #[serde(rename = "pageInfo")]
            info: InfoPagina,
            #[serde(rename = "airingSchedules")]
            programados: Vec<Programado>,
        }
        #[derive(Deserialize)]
        struct InfoPagina {
            #[serde(rename = "hasNextPage")]
            hay_mas: bool,
        }
        const QUERY: &str = r#"query($ids: [Int], $a: Int, $b: Int, $p: Int) {
            Page(page: $p, perPage: 50) {
                pageInfo { hasNextPage }
                airingSchedules(mediaId_in: $ids, airingAt_greater: $a, airingAt_lesser: $b, sort: TIME) {
                    mediaId episode airingAt
                }
            }
        }"#;
        let mut todos = Vec::new();
        if ids.is_empty() {
            return Ok(todos);
        }
        // `airingAt_greater` no incluye el valor dado.
        for p in 1..=10 {
            let r: R = self
                .consulta(
                    QUERY,
                    json!({ "ids": ids, "a": desde - 1, "b": hasta, "p": p }),
                )
                .await?;
            todos.extend(r.pagina.programados);
            if !r.pagina.info.hay_mas {
                break;
            }
        }
        Ok(todos)
    }

    /// Quita de tu lista una entrada (por su id de entrada, no del anime).
    pub async fn borrar_entrada(&self, entrada_id: u64) -> Resultado<()> {
        self.consulta::<Value>(
            "mutation($id: Int) { DeleteMediaListEntry(id: $id) { deleted } }",
            json!({ "id": entrada_id }),
        )
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entrada(estado: Estado, progreso: u32, episodios: Option<u32>) -> Entrada {
        Entrada {
            id: 1,
            estado,
            progreso,
            puntuacion: 0.0,
            actualizado: 0,
            media: Media {
                id: 10,
                episodios,
                ..Default::default()
            },
        }
    }

    #[test]
    fn estados_por_su_nombre_en_los_dos_idiomas() {
        for texto in ["viendo", "Watching", "current"] {
            assert_eq!(Estado::desde_texto(texto), Some(Estado::Current), "{texto}");
        }
        assert_eq!(Estado::desde_texto("En pausa"), Some(Estado::Paused));
        assert_eq!(Estado::desde_texto("paused"), Some(Estado::Paused));
        // Sin acabar, en plural o en femenino.
        for (texto, estado) in [
            ("viend", Estado::Current),
            ("reviend", Estado::Repeating),
            ("pend", Estado::Planning),
            ("pendientes", Estado::Planning),
            ("pausa", Estado::Paused),
            ("pausados", Estado::Paused),
            ("completadas", Estado::Completed),
            ("abandonado", Estado::Dropped),
            ("drop", Estado::Dropped),
        ] {
            assert_eq!(Estado::desde_texto(texto), Some(estado), "{texto}");
        }
        for texto in ["visto", "", "en", "s", "pau", "ningunas"] {
            assert_eq!(Estado::desde_texto(texto), None, "{texto}");
        }
    }

    #[test]
    fn tramos() {
        let t = |desde, hasta| Tramo::<u32> { desde, hasta };
        let dentro = |t: Tramo<u32>| [11, 12, 13, 14].map(|n| t.contiene(Some(n)));
        assert_eq!(dentro(t(None, None)), [true; 4]);
        assert_eq!(dentro(Tramo::solo(12)), [false, true, false, false]);
        assert_eq!(dentro(t(Some(12), Some(13))), [false, true, true, false]);
        assert_eq!(dentro(t(Some(13), None)), [false, false, true, true]);
        assert_eq!(dentro(t(None, Some(12))), [true, true, false, false]);
        // Sin saber el número, solo si no se filtra.
        assert!(t(None, None).contiene(None) && t(None, None).vacio());
        assert!(!t(None, Some(12)).contiene(None) && !Tramo::solo(1).vacio());
    }

    /// Las variables con las que se pide a AniList lo de esos años, y los anime que quedan de su
    /// respuesta: cada uno, con el año de su temporada y el de su estreno.
    async fn explorar_años(
        años: Tramo<i32>,
        anime: &[(u64, Option<i32>, i32)],
    ) -> (Value, Vec<u64>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let media: Vec<Value> = anime
            .iter()
            .map(|(id, temporada, estreno)| {
                json!({
                    "id": id, "title": { "userPreferred": "x" }, "seasonYear": temporada,
                    "startDate": { "year": estreno }
                })
            })
            .collect();
        let pagina = json!({ "pageInfo": { "hasNextPage": true }, "media": media });
        let respuesta = json!({ "data": { "Page": pagina } }).to_string();
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", escucha.local_addr().unwrap());
        let anilist = tokio::spawn(async move {
            let (mut c, _) = escucha.accept().await.unwrap();
            let mut pedido = Vec::new();
            loop {
                c.read_buf(&mut pedido).await.unwrap();
                let texto = String::from_utf8_lossy(&pedido);
                let cuerpo = texto.split_once("\r\n\r\n").map_or("", |(_, c)| c);
                if let Ok(v) = serde_json::from_str::<Value>(cuerpo) {
                    let largo = respuesta.len();
                    let r =
                        format!("HTTP/1.1 200 OK\r\ncontent-length: {largo}\r\n\r\n{respuesta}");
                    c.write_all(r.as_bytes()).await.unwrap();
                    return v["variables"].clone();
                }
            }
        });
        let filtros = Filtros {
            años,
            ..Default::default()
        };
        let cliente = Cliente::new(None).con_api(&url);
        let p = cliente.explorar(&filtros, 1, 30).await.unwrap();
        assert!(p.hay_mas);
        let ids = p.resultados.iter().map(|r| r.id).collect();
        (anilist.await.unwrap(), ids)
    }

    #[tokio::test]
    async fn explorar_uno_o_varios_años() {
        // Uno: el de la temporada, tal cual.
        let (pedido, ids) = explorar_años(Tramo::solo(2022), &[(1, Some(2022), 2021)]).await;
        assert_eq!((&pedido["a"], ids), (&json!(2022), vec![1]));
        assert_eq!((&pedido["a1"], &pedido["a2"]), (&Value::Null, &Value::Null));
        // Varios: por el estreno, desde diciembre, sin lo que es de otro año. Lo que no tiene
        // temporada, por su estreno.
        let anime = [
            (1, Some(2022), 2021),
            (2, Some(2021), 2021),
            (3, None, 2021),
            (4, None, 2022),
            (5, Some(2024), 2023),
        ];
        let tramo = |desde, hasta| Tramo { desde, hasta };
        let (pedido, ids) = explorar_años(tramo(Some(2022), Some(2023)), &anime).await;
        assert_eq!(pedido["a"], Value::Null);
        assert_eq!(pedido["a1"], json!(20_211_130));
        assert_eq!(pedido["a2"], json!(20_240_000));
        assert_eq!(ids, [1, 4]);
        let (pedido, ids) = explorar_años(tramo(None, Some(2021)), &anime).await;
        assert_eq!(
            (&pedido["a1"], &pedido["a2"]),
            (&Value::Null, &json!(20_220_000))
        );
        assert_eq!(ids, [2, 3]);
        let (pedido, ids) = explorar_años(tramo(Some(2022), None), &anime).await;
        assert_eq!(
            (&pedido["a1"], &pedido["a2"]),
            (&json!(20_211_130), &Value::Null)
        );
        assert_eq!(ids, [1, 4, 5]);
    }

    #[test]
    fn progreso_con_cambios_de_estado() {
        // Pendiente pasa a Viendo.
        let mut e = entrada(Estado::Planning, 0, Some(28));
        assert_eq!(e.cambiar_progreso(1).unwrap().estado, Some(Estado::Current));
        assert_eq!(e.estado, Estado::Current);
        // El último episodio completa.
        let mut e = entrada(Estado::Current, 27, Some(28));
        assert_eq!(
            e.cambiar_progreso(28).unwrap().estado,
            Some(Estado::Completed)
        );
        // Ni más allá del total ni por debajo de cero.
        let mut e = entrada(Estado::Current, 28, Some(28));
        assert!(e.cambiar_progreso(29).is_none());
        let mut e = entrada(Estado::Current, 0, Some(28));
        assert!(e.cambiar_progreso(-1).is_none());
        // Retroceder no cambia el estado.
        let mut e = entrada(Estado::Paused, 5, Some(28));
        assert_eq!(e.cambiar_progreso(4).unwrap().estado, None);
    }

    #[test]
    fn ver_un_episodio() {
        let mut e = entrada(Estado::Current, 3, Some(12));
        assert!(e.ver_episodio(2).is_none());
        assert!(e.ver_episodio(3).is_none());
        assert_eq!(e.ver_episodio(5).unwrap().progreso, Some(5));
        // Un archivo mal vinculado: de los 12 no es ninguno, y no se dan por vistos todos.
        assert!(e.ver_episodio(13).is_none());
        assert_eq!((e.progreso, e.estado), (5, Estado::Current));
        // Volver a ver el 1 de algo completado: Reviendo.
        let mut e = entrada(Estado::Completed, 12, Some(12));
        assert!(e.ver_episodio(2).is_none());
        let c = e.ver_episodio(1).unwrap();
        assert_eq!((c.progreso, c.estado), (Some(1), Some(Estado::Repeating)));
    }

    #[test]
    fn titulo_visible() {
        let t = Titulo {
            preferido: "Sousou no Frieren".into(),
            romaji: Some("Sousou no Frieren".into()),
            english: Some("Frieren: Beyond Journey's End".into()),
            native: None,
        };
        assert_eq!(t.visible(), "Sousou no Frieren");
        fijar_estilo_titulo(EstiloTitulo::Ingles);
        assert_eq!(t.visible(), "Frieren: Beyond Journey's End");
        // Sin título nativo, el preferido.
        fijar_estilo_titulo(EstiloTitulo::Nativo);
        assert_eq!(t.visible(), "Sousou no Frieren");
        fijar_estilo_titulo(EstiloTitulo::Preferido);
    }

    #[test]
    fn año_y_mes_de_una_fecha() {
        assert_eq!(año_y_mes(0), (1970, 1));
        // 2026-12-02 12:00 UTC
        assert_eq!(año_y_mes(1_796_212_800), (2026, 12));
        // 2024-02-29
        assert_eq!(año_y_mes(1_709_164_800), (2024, 2));
        assert_eq!(Temporada::de_mes(3), Temporada::Winter);
        assert_eq!(Temporada::de_mes(4), Temporada::Spring);
        assert_eq!(Temporada::de_mes(12), Temporada::Fall);
    }
}
