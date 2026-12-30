//! Cliente de nekoBT, la fuente principal de torrents si hay clave de API (`[nekobt] clave`).
//!
//! Sus normas no permiten automatizar sin clave, y con una que no vale las búsquedas responden
//! igual: por eso se comprueba antes de usarla y, si la rechaza, no se le pide nada más.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aw_comun::api::EstadoNekobt;
use aw_comun::nekobt::{self, Filtros};
use aw_comun::nyaa::Resultado;
use reqwest::StatusCode;
use reqwest::header::{COOKIE, HeaderValue, RETRY_AFTER};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// Es una consulta más por búsqueda, a la vez que nyaa: que no la retrase mucho.
const ESPERA: Duration = Duration::from_secs(10);
/// Si pide esperar poco, se espera; si no, se sigue sin ella hasta que pase.
const ESPERA_CORTA: Duration = Duration::from_secs(4);
const PAUSA_POR_DEFECTO: Duration = Duration::from_secs(60);
const PAUSA_MAXIMA: Duration = Duration::from_secs(3600);

/// Sección `[nekobt]` (en el PC, `[local.nekobt]`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigNekobt {
    /// Clave de API de la cuenta («API Keys» en sus ajustes). Sin ella no se usa nekoBT.
    pub clave: Option<String>,
    /// Otra dirección en lugar de nekobt.to (para las pruebas; no se lee del TOML).
    #[serde(skip)]
    pub base: Option<String>,
}

/// Sin la clave: podría acabar en un registro.
impl std::fmt::Debug for ConfigNekobt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigNekobt")
            .field("clave", &self.clave.as_ref().map(|_| "…"))
            .finish()
    }
}

#[derive(Default)]
struct Situacion {
    clave_comprobada: bool,
    clave_rechazada: bool,
    /// No pedir nada hasta entonces.
    pausa: Option<Instant>,
    error: Option<String>,
}

pub struct Nekobt {
    http: reqwest::Client,
    base: String,
    cookie: HeaderValue,
    situacion: Mutex<Situacion>,
}

impl Nekobt {
    /// None si no hay clave.
    pub fn new(config: &ConfigNekobt) -> Option<Self> {
        let clave = config.clave.as_deref()?.trim();
        if clave.is_empty() || clave == "CAMBIAME" {
            return None;
        }
        let valida = clave.bytes().all(|b| b.is_ascii_graphic() && b != b';');
        let cookie = valida
            .then(|| HeaderValue::from_str(&format!("ssid={clave}")).ok())
            .flatten();
        let Some(mut cookie) = cookie else {
            warn!("la clave de [nekobt] tiene caracteres que no valen: no se usará nekoBT");
            return None;
        };
        cookie.set_sensitive(true);
        let http = aw_comun::red::cliente()
            .user_agent(concat!("aw-servidor/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(ESPERA)
            // La clave no se va a ninguna otra parte.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Some(Self {
            http,
            base: config.base.clone().unwrap_or_else(|| nekobt::BASE.into()),
            cookie,
            situacion: Mutex::default(),
        })
    }

    fn situacion(&self) -> std::sync::MutexGuard<'_, Situacion> {
        self.situacion.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cómo va, para el diagnóstico.
    pub fn estado(&self) -> EstadoNekobt {
        let s = self.situacion();
        if s.clave_rechazada {
            EstadoNekobt::ClaveRechazada
        } else if let Some(e) = &s.error {
            EstadoNekobt::Error(e.clone())
        } else if s.clave_comprobada {
            EstadoNekobt::Bien
        } else {
            EstadoNekobt::SinUsar
        }
    }

    pub async fn buscar(
        &self,
        texto: &str,
        anilist: Option<u64>,
        filtros: &Filtros,
    ) -> Result<Vec<Resultado>> {
        let r = self.buscar_sin_anotar(texto, anilist, filtros).await;
        self.situacion().error = r.as_ref().err().map(|e| format!("{e:#}"));
        r
    }

    async fn buscar_sin_anotar(
        &self,
        texto: &str,
        anilist: Option<u64>,
        filtros: &Filtros,
    ) -> Result<Vec<Resultado>> {
        let mut query = vec![
            ("limit", nekobt::LIMITE.to_string()),
            ("sort_by", "latest".to_string()),
        ];
        if !texto.is_empty() {
            query.push(("query", texto.to_string()));
        }
        if let Some(id) = anilist {
            query.push(("media_id", format!("anilist-{id}")));
        }
        query.extend(filtros.parametros().map(|(p, v)| (p, v.to_string())));
        let resp = self.pedir("/api/v1/torrents/search", &query).await?;
        let json = resp.text().await.context("respuesta de nekoBT cortada")?;
        nekobt::parsear_busqueda(&json, anilist).context("no se entiende la respuesta de nekoBT")
    }

    /// Pide `ruta` (con su query), comprobando antes la clave si aún no se ha hecho.
    pub async fn pedir(&self, ruta: &str, query: &[(&str, String)]) -> Result<reqwest::Response> {
        let comprobada = self.situacion().clave_comprobada;
        if !comprobada {
            self.enviar("/api/v1/users/@me", &[]).await?;
            self.situacion().clave_comprobada = true;
            info!("nekoBT acepta la clave: se busca primero allí");
        }
        self.enviar(ruta, query).await
    }

    async fn enviar(&self, ruta: &str, query: &[(&str, String)]) -> Result<reqwest::Response> {
        {
            let mut s = self.situacion();
            if s.clave_rechazada {
                bail!("nekoBT rechazó la clave de API");
            }
            match s.pausa {
                Some(p) if p > Instant::now() => {
                    bail!(
                        "nekoBT pide esperar {} s",
                        (p - Instant::now()).as_secs() + 1
                    )
                }
                _ => s.pausa = None,
            }
        }
        let mut reintentado = false;
        loop {
            let mut req = self.http.get(format!("{}{ruta}", self.base));
            if !query.is_empty() {
                req = req.query(query);
            }
            let resp = req
                .header(COOKIE, self.cookie.clone())
                .send()
                .await
                .map_err(|e| anyhow::anyhow!(aw_comun::red::no_responde("nekoBT", &e)))?;
            match resp.status() {
                s if s.is_success() => return Ok(resp),
                StatusCode::UNAUTHORIZED => {
                    self.situacion().clave_rechazada = true;
                    warn!("nekoBT rechaza la clave de [nekobt]: se busca solo en nyaa");
                    bail!("nekoBT rechazó la clave de API");
                }
                StatusCode::TOO_MANY_REQUESTS => {
                    let espera = cuanto_esperar(resp).await;
                    if !reintentado && espera <= ESPERA_CORTA {
                        reintentado = true;
                        tokio::time::sleep(espera).await;
                        continue;
                    }
                    self.situacion().pausa = Some(Instant::now() + espera);
                    bail!("nekoBT pide esperar {} s", espera.as_secs().max(1));
                }
                s => bail!("nekoBT respondió {s}"),
            }
        }
    }
}

/// Lo que pide esperar un 429: en la cabecera (Cloudflare) o en el JSON (la API).
async fn cuanto_esperar(resp: reqwest::Response) -> Duration {
    #[derive(Deserialize)]
    struct Limite {
        retry_after: f64,
    }
    let cabecera = resp
        .headers()
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.parse::<f64>().ok());
    let segundos = match cabecera {
        Some(s) => Some(s),
        None => resp.json::<Limite>().await.ok().map(|l| l.retry_after),
    };
    segundos
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
        .unwrap_or(PAUSA_POR_DEFECTO)
        .min(PAUSA_MAXIMA)
}

#[cfg(test)]
pub mod pruebas {
    use std::sync::Arc;
    use std::sync::Mutex;

    use axum::Router;
    use axum::extract::Request;
    use axum::http::{StatusCode, header};
    use axum::response::{IntoResponse, Response};

    use super::*;

    pub const CLAVE: &str = "clave-buena";

    /// Un nekoBT de mentira: pide la clave en todo y da esa búsqueda y ese `.torrent`.
    /// Devuelve la configuración para usarlo y lo que se le va pidiendo.
    pub async fn servir(
        busqueda: String,
        torrent: Vec<u8>,
        limites: u32,
    ) -> (ConfigNekobt, Arc<Mutex<Vec<String>>>) {
        let pedido: Arc<Mutex<Vec<String>>> = Default::default();
        let limites = Arc::new(Mutex::new(limites));
        let p = pedido.clone();
        let responder = move |req: Request| {
            let (p, busqueda, torrent) = (p.clone(), busqueda.clone(), torrent.clone());
            let limites = limites.clone();
            async move { responder(&req, &p, &limites, busqueda, torrent) }
        };
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", escucha.local_addr().unwrap());
        tokio::spawn(axum::serve(escucha, Router::new().fallback(responder)).into_future());
        let config = ConfigNekobt {
            clave: Some(CLAVE.into()),
            base: Some(base),
        };
        (config, pedido)
    }

    fn responder(
        req: &Request,
        pedido: &Mutex<Vec<String>>,
        limites: &Mutex<u32>,
        busqueda: String,
        torrent: Vec<u8>,
    ) -> Response {
        pedido.lock().unwrap().push(req.uri().to_string());
        let cookie = req.headers().get(header::COOKIE);
        if cookie.is_none_or(|c| c != format!("ssid={CLAVE}").as_str()) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        match req.uri().path() {
            "/api/v1/users/@me" => "{}".into_response(),
            "/api/v1/torrents/search" => {
                let mut l = limites.lock().unwrap();
                if *l > 0 {
                    *l -= 1;
                    let cuerpo = r#"{"error":true,"retry_after":0.05}"#;
                    return (StatusCode::TOO_MANY_REQUESTS, cuerpo).into_response();
                }
                busqueda.into_response()
            }
            _ => torrent.into_response(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::servir;
    use super::*;

    const VACIA: &str = r#"{"data":{"results":[]}}"#;

    fn sin() -> Filtros {
        Filtros::default()
    }

    #[tokio::test]
    async fn comprueba_la_clave_una_vez() {
        let (config, pedido) = servir(VACIA.into(), vec![], 1).await;
        let n = Nekobt::new(&config).unwrap();
        assert_eq!(n.estado(), EstadoNekobt::SinUsar);
        // El primer 429 pide esperar poco: se reintenta.
        n.buscar("Erai-raws", Some(7), &sin()).await.unwrap();
        n.buscar("", None, &sin()).await.unwrap();
        assert_eq!(n.estado(), EstadoNekobt::Bien);
        let busqueda = "/api/v1/torrents/search?limit=100&sort_by=latest";
        let con_todo = format!("{busqueda}&query=Erai-raws&media_id=anilist-7");
        assert_eq!(
            *pedido.lock().unwrap(),
            ["/api/v1/users/@me", &con_todo, &con_todo, busqueda]
        );
    }

    #[tokio::test]
    async fn con_la_clave_mala_no_se_insiste() {
        let (config, pedido) = servir(VACIA.into(), vec![], 0).await;
        let n = Nekobt::new(&ConfigNekobt {
            clave: Some("mala".into()),
            ..config
        })
        .unwrap();
        assert!(n.buscar("a", None, &sin()).await.is_err());
        assert!(n.buscar("a", None, &sin()).await.is_err());
        assert_eq!(n.estado(), EstadoNekobt::ClaveRechazada);
        assert_eq!(pedido.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn respeta_el_limite() {
        let (config, pedido) = servir(VACIA.into(), vec![], 2).await;
        let n = Nekobt::new(&config).unwrap();
        assert!(n.buscar("a", None, &sin()).await.is_err());
        assert!(matches!(n.estado(), EstadoNekobt::Error(_)));
        assert_eq!(pedido.lock().unwrap().len(), 3);
        // Pasada la pausa, vuelve a funcionar.
        tokio::time::sleep(Duration::from_millis(80)).await;
        n.buscar("a", None, &sin()).await.unwrap();
        assert_eq!(n.estado(), EstadoNekobt::Bien);
    }

    #[test]
    fn sin_clave_no_se_usa() {
        for clave in [None, Some(""), Some("CAMBIAME"), Some("a;b"), Some("a\nb")] {
            let clave = clave.map(String::from);
            assert!(Nekobt::new(&ConfigNekobt { clave, base: None }).is_none());
        }
        let c = ConfigNekobt {
            clave: Some("secreta".into()),
            base: None,
        };
        assert!(!format!("{c:?}").contains("secreta"));
    }
}
