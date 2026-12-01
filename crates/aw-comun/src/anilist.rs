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
