//! Cliente mínimo de la API GraphQL de AniList.

use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const API_URL: &str = "https://graphql.anilist.co";

/// URL de autorización para el flujo "implicit grant".
/// El cliente de AniList debe tener como redirect `https://anilist.co/api/v2/oauth/pin`.
pub fn url_autorizacion(client_id: &str) -> String {
    format!("https://anilist.co/api/v2/oauth/authorize?client_id={client_id}&response_type=token")
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("error de red: {0}")]
    Red(#[from] reqwest::Error),
    #[error("token inválido o caducado; ejecuta `aw login`")]
    NoAutorizado,
    #[error("límite de peticiones de AniList alcanzado; reintenta en {0} s")]
    Limite(u64),
    #[error("AniList devolvió un error: {0}")]
    Api(String),
    #[error("respuesta inesperada de AniList: {0}")]
    Formato(#[from] serde_json::Error),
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

    pub fn nombre(self) -> &'static str {
        match self {
            Estado::Current => "Viendo",
            Estado::Planning => "Pendiente",
            Estado::Completed => "Completado",
            Estado::Paused => "En pausa",
            Estado::Dropped => "Abandonado",
            Estado::Repeating => "Reviendo",
        }
    }

    /// Nombre aceptado en la línea de comandos.
    pub fn desde_texto(s: &str) -> Option<Estado> {
        let s = s.to_lowercase();
        Self::TODOS
            .into_iter()
            .find(|e| e.nombre().to_lowercase() == s || format!("{e:?}").to_lowercase() == s)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Titulo {
    #[serde(rename = "userPreferred")]
    pub preferido: String,
    pub romaji: Option<String>,
    pub english: Option<String>,
    pub native: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProximoEpisodio {
    #[serde(rename = "episode")]
    pub episodio: u32,
    /// Marca de tiempo Unix.
    #[serde(rename = "airingAt")]
    pub emision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub title: TituloCorto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TituloCorto {
    #[serde(rename = "userPreferred")]
    pub preferido: String,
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

/// Episodios y secuela de un anime (ver [`Cliente::info_medio`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoMedio {
    pub id: u64,
    pub episodios: Option<u32>,
    pub titulo: String,
    pub secuela: Option<u64>,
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
}

const CAMPOS_ENTRADA: &str = r#"
    id status progress score(format: POINT_100) updatedAt
    media {
        id episodes format status siteUrl synonyms
        title { userPreferred romaji english native }
        nextAiringEpisode { episode airingAt }
    }
"#;

impl Cliente {
    pub fn new(token: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self { http, token }
    }

    async fn consulta<T: DeserializeOwned>(&self, query: &str, variables: Value) -> Resultado<T> {
        let mut req = self
            .http
            .post(API_URL)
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

    /// Todas las entradas de anime del usuario.
    pub async fn lista(&self, usuario_id: u64) -> Resultado<Vec<Entrada>> {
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
        let query = format!(
            "query($u: Int) {{ MediaListCollection(userId: $u, type: ANIME) {{ lists {{ entries {{ {CAMPOS_ENTRADA} }} }} }} }}"
        );
        let r: R = self.consulta(&query, json!({ "u": usuario_id })).await?;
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
            season seasonYear source genres averageScore popularity siteUrl
            title { userPreferred romaji english native }
            startDate { year month day } endDate { year month day }
            tags { name rank isMediaSpoiler }
            studios(isMain: true) { nodes { name } }
            coverImage { extraLarge large color }
            nextAiringEpisode { episode airingAt }
            relations { edges { relationType(version: 2) node { id type format status title { userPreferred } } } }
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
            title: TituloCorto,
            relations: Relaciones,
        }
        const QUERY: &str = r#"query($id: Int) { Media(id: $id, type: ANIME) {
            id episodes title { userPreferred }
            relations { edges { relationType(version: 2) node { id type format status title { userPreferred } } } }
        } }"#;
        let r: R = self.consulta(QUERY, json!({ "id": media_id })).await?;
        let m = r.media;
        // Secuela: preferir la temporada de TV a películas u OVAs.
        let secuela = m
            .relations
            .edges
            .iter()
            .filter(|e| e.tipo == "SEQUEL" && e.node.tipo == "ANIME")
            .min_by_key(|r| match r.node.format.as_deref() {
                Some("TV") => 0,
                Some("TV_SHORT" | "ONA") => 1,
                _ => 2,
            })
            .map(|r| r.node.id);
        Ok(InfoMedio {
            id: m.id,
            episodios: m.episodes,
            titulo: m.title.preferido,
            secuela,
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
}
