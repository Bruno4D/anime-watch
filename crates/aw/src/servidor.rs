//! Cliente de la API de `aw-servidor`.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use aw_comun::api::{
    Archivo, Biblioteca, Borrar, CodigoVinculacion, Descarga, Dispositivo, PREFIJO_API,
    PREFIJO_VER, PeticionDescarga, PeticionOrganizar, PeticionSesionAnilist, PeticionVinculacion,
    PlanOrganizar, ResultadoBorrar, ResultadoOrganizar, Seguimiento, SesionAnilist, Vinculado,
    Vincular, Visto, codificar_ruta,
};
use aw_comun::nyaa::Resultado;
use aw_comun::subs::Comprobacion;
use serde::de::DeserializeOwned;

/// Tiempo máximo de lo que depende de nyaa.si o qBittorrent.
const ESPERA_NYAA: Duration = Duration::from_secs(40);
/// Tiempo máximo para comprobar la cabecera del vídeo de un torrent (el servidor se rinde a
/// los 4 minutos, más lo que espere su turno).
const ESPERA_CABECERA: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub struct Servidor {
    http: reqwest::Client,
    url: String,
    token: String,
}

impl Servidor {
    pub fn new(url: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self {
            http,
            url: url.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// URL de streaming de un archivo (necesita la cabecera de autenticación).
    pub fn url_ver(&self, ruta: &str) -> String {
        format!("{}{PREFIJO_VER}/{}", self.url, codificar_ruta(ruta))
    }

    /// Envía una petición autenticada a la API (`ruta` sin el prefijo `/api`) y comprueba la
    /// respuesta. `espera` amplía el tiempo máximo para las operaciones lentas.
    async fn enviar(
        &self,
        metodo: reqwest::Method,
        ruta: &str,
        cuerpo: Option<&(impl serde::Serialize + ?Sized)>,
        espera: Option<Duration>,
    ) -> Result<reqwest::Response> {
        let mut req = self
            .http
            .request(metodo, format!("{}{PREFIJO_API}{ruta}", self.url))
            .bearer_auth(&self.token);
        if let Some(c) = cuerpo {
            req = req.json(c);
        }
        if let Some(t) = espera {
            req = req.timeout(t);
        }
        let resp = req
            .send()
            .await
            .context(t!("no se pudo conectar con el servidor"))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            bail!(
                "{}",
                t!("el servidor rechazó el token; revisa [servidor] en config.toml")
            );
        }
        if !status.is_success() {
            let cuerpo = resp.text().await.unwrap_or_default();
            bail!(
                "{}",
                t!(
                    "el servidor respondió %{status}: %{cuerpo}",
                    status = status,
                    cuerpo = cuerpo
                )
            );
        }
        Ok(resp)
    }

    async fn get<T: DeserializeOwned>(&self, ruta: &str, espera: Option<Duration>) -> Result<T> {
        let resp = self
            .enviar(reqwest::Method::GET, ruta, None::<&()>, espera)
            .await?;
        Ok(resp.json().await?)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        ruta: &str,
        cuerpo: &(impl serde::Serialize + ?Sized),
        espera: Option<Duration>,
    ) -> Result<T> {
        let resp = self
            .enviar(reqwest::Method::POST, ruta, Some(cuerpo), espera)
            .await?;
        Ok(resp.json().await?)
    }

    /// POST sin respuesta (204).
    async fn post_vacio(
        &self,
        ruta: &str,
        cuerpo: &(impl serde::Serialize + ?Sized),
    ) -> Result<()> {
        self.enviar(reqwest::Method::POST, ruta, Some(cuerpo), None)
            .await?;
        Ok(())
    }

    /// Comprueba que el servidor responde y acepta el token.
    pub async fn estado(&self, espera: Duration) -> Result<aw_comun::api::Estado> {
        self.get("/estado", Some(espera)).await
    }

    pub async fn biblioteca(&self) -> Result<Biblioteca> {
        self.get("/biblioteca", None).await
    }

    pub async fn nyaa_buscar(&self, consulta: &str) -> Result<Vec<Resultado>> {
        let q: String = consulta
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect();
        self.get(&format!("/nyaa/buscar?q={q}"), Some(ESPERA_NYAA))
            .await
    }

    /// Con `forzar`, el servidor vuelve a leer la página aunque ya la tuviera comprobada.
    pub async fn nyaa_comprobar(&self, id: u64, forzar: bool) -> Result<Option<Comprobacion>> {
        let extra = if forzar { "?forzar=true" } else { "" };
        self.get(&format!("/nyaa/comprobar/{id}{extra}"), Some(ESPERA_NYAA))
            .await
    }

    /// Como [`Servidor::nyaa_comprobar`] (forzando), pero si la página no confirma
    /// castellano el servidor baja el principio del vídeo y lee sus pistas.
    pub async fn nyaa_comprobar_cabecera(
        &self,
        id: u64,
        hash: &str,
    ) -> Result<Option<Comprobacion>> {
        if !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            anyhow::bail!("{}", t!("infohash no válido"));
        }
        self.get(
            &format!("/nyaa/comprobar/{id}?forzar=true&cabecera=true&hash={hash}"),
            Some(ESPERA_CABECERA),
        )
        .await
    }

    pub async fn descargas(&self) -> Result<Vec<Descarga>> {
        self.get("/descargas", Some(ESPERA_NYAA)).await
    }

    pub async fn descargar(&self, p: &PeticionDescarga) -> Result<()> {
        // Se añade a qBittorrent, que a su vez descarga el .torrent de nyaa.
        self.enviar(
            reqwest::Method::POST,
            "/descargar",
            Some(p),
            Some(ESPERA_NYAA),
        )
        .await?;
        Ok(())
    }

    /// Activa (o cambia) la descarga automática de un anime.
    pub async fn seguir(&self, s: &Seguimiento) -> Result<()> {
        self.post_vacio("/seguimientos", s).await
    }

    pub async fn dejar_de_seguir(&self, media_id: u64) -> Result<()> {
        self.enviar(
            reqwest::Method::DELETE,
            &format!("/seguimientos/{media_id}"),
            None::<&()>,
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn organizar_plan(&self, p: &PeticionOrganizar) -> Result<PlanOrganizar> {
        self.post("/organizar/plan", p, Some(Duration::from_secs(60)))
            .await
    }

    pub async fn organizar(&self, p: &PeticionOrganizar) -> Result<ResultadoOrganizar> {
        // Mover cientos de archivos y volver a escanear puede tardar.
        self.post("/organizar", p, Some(Duration::from_secs(600)))
            .await
    }

    pub async fn borrar(&self, rutas: Vec<String>) -> Result<ResultadoBorrar> {
        // Borrar muchos archivos y volver a escanear puede tardar.
        self.post("/borrar", &Borrar { rutas }, Some(Duration::from_secs(120)))
            .await
    }

    pub async fn vincular(&self, v: &Vincular) -> Result<()> {
        self.post_vacio("/vincular", v).await
    }

    /// Sesión de AniList con la que el servidor anota lo visto (None si no tiene).
    pub async fn sesion_anilist(&self) -> Result<Option<SesionAnilist>> {
        self.get("/anilist", None).await
    }

    /// Le da al servidor tu sesión de AniList (la comprueba con AniList antes de guardarla).
    pub async fn guardar_sesion_anilist(&self, token: &str) -> Result<SesionAnilist> {
        let peticion = PeticionSesionAnilist {
            token: token.to_string(),
        };
        let resp = self
            .enviar(reqwest::Method::PUT, "/anilist", Some(&peticion), None)
            .await?;
        Ok(resp.json().await?)
    }

    /// Avisa de que se ha visto un episodio: el servidor lo anota en AniList.
    pub async fn visto(&self, media_id: u64, episodio: u32) -> Result<()> {
        self.post_vacio("/visto", &Visto { media_id, episodio })
            .await
    }

    pub async fn dispositivos(&self) -> Result<Vec<Dispositivo>> {
        self.get("/dispositivos", None).await
    }

    /// Código para vincular otro dispositivo (vale una vez y caduca).
    pub async fn codigo_vinculacion(&self) -> Result<CodigoVinculacion> {
        self.post("/dispositivos/codigo", &(), None).await
    }

    /// Revoca un dispositivo: su token deja de valer.
    pub async fn quitar_dispositivo(&self, id: u64) -> Result<()> {
        self.enviar(
            reqwest::Method::DELETE,
            &format!("/dispositivos/{id}"),
            None::<&()>,
            None,
        )
        .await?;
        Ok(())
    }

    /// Da de alta este equipo en el servidor de `url` con un código de vinculación y devuelve
    /// su token (no hace falta ninguno para esto).
    pub async fn vincular_dispositivo(url: &str, codigo: &str, nombre: &str) -> Result<Vinculado> {
        let s = Servidor::new(url, "");
        let peticion = PeticionVinculacion {
            codigo: codigo.to_string(),
            nombre: nombre.to_string(),
        };
        let resp = s
            .http
            .post(format!("{}{PREFIJO_API}/dispositivos/vincular", s.url))
            .json(&peticion)
            .send()
            .await
            .context(t!("no se pudo conectar con el servidor"))?;
        let status = resp.status();
        if status == reqwest::StatusCode::FORBIDDEN {
            bail!("{}", t!("el código no es válido o ha caducado; pide otro"));
        }
        if !status.is_success() {
            let cuerpo = resp.text().await.unwrap_or_default();
            bail!(
                "{}",
                t!(
                    "el servidor respondió %{status}: %{cuerpo}",
                    status = status,
                    cuerpo = cuerpo
                )
            );
        }
        Ok(resp.json().await?)
    }
}

/// ¿Es un código de vinculación («K7QP-3MXD») y no un token? Los tokens son mucho más largos.
pub fn es_codigo_vinculacion(texto: &str) -> bool {
    let texto = texto.trim();
    let letras = texto.chars().filter(char::is_ascii_alphanumeric).count();
    letras == 8
        && texto.len() <= 10
        && texto
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ')
}

/// Nombre de este equipo, para la lista de dispositivos del servidor.
pub fn nombre_equipo() -> String {
    let equipo = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match equipo {
        Some(e) => t!("aw en %{equipo}", equipo = e).into(),
        None => "aw".into(),
    }
}

/// Episodios disponibles por anime: id → (episodio → archivo).
pub type Descargados = HashMap<u64, BTreeMap<u32, Archivo>>;

/// Agrupa los archivos por anime y episodio. Si hay varias versiones de un episodio, se
/// queda con la más reciente (mayor `vN`, y si no, la modificada más tarde).
pub fn agrupar(archivos: &[Archivo]) -> Descargados {
    let mut d: Descargados = HashMap::new();
    for a in archivos {
        let (Some(id), Some(ep)) = (a.media_id, a.episodio) else {
            continue;
        };
        // Lo que qBittorrent aún está descargando no se puede ver todavía.
        if a.descargando.is_some() {
            continue;
        }
        let eps = d.entry(id).or_default();
        let mejor = match eps.get(&ep) {
            None => true,
            Some(otro) => {
                (a.analisis.version.unwrap_or(1), a.modificado)
                    > (otro.analisis.version.unwrap_or(1), otro.modificado)
            }
        };
        if mejor {
            eps.insert(ep, a.clone());
        }
        // Un lote (01-12) cuenta para todos sus episodios.
        if let Some(fin) = a.analisis.episodio_fin {
            let desfase = i64::from(ep) - i64::from(a.analisis.episodio.unwrap_or(ep));
            let fin = (i64::from(fin) + desfase).max(0) as u32;
            for e in ep + 1..=fin {
                eps.entry(e).or_insert_with(|| a.clone());
            }
        }
    }
    d
}

/// Tamaño legible: «850 MB», «4.2 GB».
pub fn texto_tamaño(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

/// Texto compacto con los episodios: «1-5, 7, 9-12».
pub fn rangos(eps: impl IntoIterator<Item = u32>) -> String {
    let mut partes = Vec::new();
    let mut iter = eps.into_iter().peekable();
    while let Some(inicio) = iter.next() {
        let mut fin = inicio;
        while iter.peek() == Some(&(fin + 1)) {
            fin = iter.next().unwrap();
        }
        partes.push(if inicio == fin {
            inicio.to_string()
        } else {
            format!("{inicio}-{fin}")
        });
    }
    partes.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::nombre::analizar;

    fn archivo(ruta: &str, media_id: u64, modificado: i64) -> Archivo {
        let analisis = analizar(ruta);
        Archivo {
            ruta: ruta.into(),
            tamaño: 1,
            modificado,
            episodio: analisis.episodio,
            analisis,
            media_id: Some(media_id),
            titulo_anime: None,
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        }
    }

    #[test]
    fn agrupa_y_prefiere_version_nueva() {
        let d = agrupar(&[
            archivo("[A] Frieren - 01 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02v2 [1080p].mkv", 1, 5),
            archivo("[A] Frieren - 01-04 [Batch].mkv", 2, 10),
        ]);
        assert_eq!(d[&1].len(), 2);
        assert_eq!(d[&1][&2].ruta, "[A] Frieren - 02v2 [1080p].mkv");
        assert_eq!(d[&2].keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
    }

    #[test]
    fn codigo_o_token() {
        assert!(es_codigo_vinculacion("K7QP-3MXD"));
        assert!(es_codigo_vinculacion(" k7qp3mxd "));
        assert!(!es_codigo_vinculacion("K7QP-3MX"));
        assert!(!es_codigo_vinculacion(&"a".repeat(48)));
        assert!(!es_codigo_vinculacion("awd_0123"));
    }

    #[test]
    fn texto_de_rangos() {
        assert_eq!(rangos([1, 2, 3, 5, 7, 8]), "1-3, 5, 7-8");
        assert_eq!(rangos([]), "");
    }
}
