//! Cliente de la API de `aw-servidor`.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use aw_comun::api::{
    Archivo, Biblioteca, Borrar, CodigoVinculacion, Descarga, Dispositivo, PREFIJO_API,
    PREFIJO_VER, PeticionDescarga, PeticionOrganizar, PeticionSesionAnilist, PeticionVinculacion,
    PlanOrganizar, ResultadoBorrar, ResultadoOrganizar, ResultadoVincular, Seguimiento,
    SesionAnilist, Vinculado, Vincular, Visto, codificar_ruta,
};
use aw_comun::nekobt::Filtros;
use aw_comun::nyaa::{Fuente, Resultado};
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

fn no_responde(e: reqwest::Error) -> anyhow::Error {
    anyhow!(aw_comun::red::no_responde(&t!("el servidor"), &e))
}

/// Lo que dice el servidor cuando algo no sale. Si contesta otro en su lugar (un proxy con su página
/// de error, o nadie), el código.
fn rechazo(status: reqwest::StatusCode, cuerpo: &str) -> String {
    match cuerpo.trim() {
        c if c.is_empty() || c.starts_with('<') => {
            t!("el servidor respondió %{status}", status = status).into()
        }
        c => c.to_string(),
    }
}

/// Lo que se busca, como parámetros de la petición.
fn que_buscar(consulta: &str, anilist: Option<u64>) -> String {
    let q: String = consulta
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    let anime = anilist.map_or(String::new(), |id| format!("&anilist={id}"));
    format!("q={q}{anime}")
}

/// Qué decir si el servidor que contesta no es del mismo código que este aw. En `local`, el que
/// está en marcha es de otro aw o del servicio.
pub fn aviso_de_version(antiguedad: Ordering, local: bool) -> Option<Cow<'static, str>> {
    match antiguedad {
        Ordering::Equal => None,
        Ordering::Greater => Some(t!(
            "este aw es de antes que el servidor: conviene actualizarlo"
        )),
        Ordering::Less if local => Some(t!(
            "el servidor en marcha es de antes que este aw: cierra los otros aw o reinícialo"
        )),
        Ordering::Less => Some(t!(
            "el servidor es de antes que este aw: actualízalo, o habrá cosas que fallen"
        )),
    }
}

/// La respuesta, si no es un error.
async fn aceptada(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        bail!(
            "{}",
            t!("el servidor rechazó el token; revisa [servidor] en config.toml")
        );
    }
    if !status.is_success() {
        bail!(rechazo(status, &resp.text().await.unwrap_or_default()));
    }
    Ok(resp)
}

async fn leer<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T> {
    resp.json().await.map_err(no_responde)
}

impl Servidor {
    pub fn new(url: &str, token: &str) -> Self {
        let http = aw_comun::red::cliente()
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

    /// Enlace a un vídeo que no necesita el token (caduca en unas horas): para reproductores
    /// que no pueden mandar la cabecera `Authorization`.
    pub async fn enlace_firmado(&self, ruta: &str) -> Result<String> {
        #[derive(serde::Deserialize)]
        struct Enlace {
            url: String,
        }
        let resp = self
            .enviar(
                reqwest::Method::POST,
                "/enlace",
                Some(&serde_json::json!({ "ruta": ruta })),
                None,
            )
            .await
            .context(t!(
                "no se pudo pedir el enlace del vídeo (los reproductores que no son mpv \
                 necesitan un servidor actualizado)"
            ))?;
        Ok(format!("{}{}", self.url, leer::<Enlace>(resp).await?.url))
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
        aceptada(self.mandar(metodo, ruta, cuerpo, espera).await?).await
    }

    /// Lo mismo, sea cual sea la respuesta.
    async fn mandar(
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
        req.send().await.map_err(no_responde)
    }

    async fn get<T: DeserializeOwned>(&self, ruta: &str, espera: Option<Duration>) -> Result<T> {
        let resp = self
            .enviar(reqwest::Method::GET, ruta, None::<&()>, espera)
            .await?;
        leer(resp).await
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
        leer(resp).await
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

    /// Busca en nekoBT y en nyaa. Con `anilist`, en nekoBT se buscan los torrents de ese anime, se
    /// llamen como se llamen.
    pub async fn nyaa_buscar(
        &self,
        consulta: &str,
        anilist: Option<u64>,
    ) -> Result<Vec<Resultado>> {
        let ruta = format!("/nyaa/buscar?{}", que_buscar(consulta, anilist));
        self.get(&ruta, Some(ESPERA_NYAA)).await
    }

    /// Lo mismo solo en nekoBT, con sus filtros.
    pub async fn nekobt_buscar(
        &self,
        consulta: &str,
        anilist: Option<u64>,
        filtros: &Filtros,
    ) -> Result<Vec<Resultado>> {
        let mut ruta = format!("/nekobt/buscar?{}", que_buscar(consulta, anilist));
        for (nombre, valor) in filtros.parametros() {
            ruta.push_str(&format!("&{nombre}={valor}"));
        }
        let resp = self
            .mandar(reqwest::Method::GET, &ruta, None::<&()>, Some(ESPERA_NYAA))
            .await?;
        if resp.status() != reqwest::StatusCode::NOT_FOUND {
            return leer(aceptada(resp).await?).await;
        }
        // Un servidor de antes solo sabe buscar en las dos: se puede quitar lo de nyaa, pero no
        // filtrar.
        if !filtros.ninguno() {
            bail!(
                "{}",
                t!("el servidor es de antes que este aw y no sabe filtrar en nekoBT: actualízalo")
            );
        }
        let mut rs = self.nyaa_buscar(consulta, anilist).await?;
        rs.retain(|r| r.fuente == Fuente::Nekobt);
        Ok(rs)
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
        fuente: Fuente,
        id: u64,
        hash: &str,
    ) -> Result<Option<Comprobacion>> {
        if !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            anyhow::bail!("{}", t!("infohash no válido"));
        }
        let fuente = match fuente {
            Fuente::Nyaa => "",
            Fuente::Nekobt => "&fuente=nekobt",
        };
        self.get(
            &format!("/nyaa/comprobar/{id}?forzar=true&cabecera=true&hash={hash}{fuente}"),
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

    /// Pide revisar ya las descargas automáticas.
    pub async fn revisar_seguimientos(&self) -> Result<()> {
        self.post_vacio("/seguimientos/revisar", &()).await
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

    /// None: lo ha hecho, pero no dice a cuántos (un servidor de una versión anterior).
    pub async fn vincular(&self, v: &Vincular) -> Result<Option<ResultadoVincular>> {
        let resp = self
            .enviar(reqwest::Method::POST, "/vincular", Some(v), None)
            .await?;
        if resp.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        leer(resp).await.map(Some)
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
        leer(resp).await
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
            .map_err(no_responde)?;
        let status = resp.status();
        if status == reqwest::StatusCode::FORBIDDEN {
            bail!("{}", t!("el código no es válido o ha caducado; pide otro"));
        }
        if !status.is_success() {
            bail!(rechazo(status, &resp.text().await.unwrap_or_default()));
        }
        leer(resp).await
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

pub use aw_comun::api::{Descargados, agrupar};

/// Los episodios de `hay` que van justo detrás de `ep`, para verlos seguidos. Para en el primero
/// que falte: ver uno posterior daría por visto el que falta.
pub fn siguientes(hay: &BTreeMap<u32, Archivo>, ep: u32) -> Vec<(u32, &Archivo)> {
    (ep.saturating_add(1)..)
        .map_while(|ep| Some((ep, hay.get(&ep)?)))
        .take(crate::reproductor::MAXIMO_LISTA - 1)
        .collect()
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

    #[test]
    fn codigo_o_token() {
        assert!(es_codigo_vinculacion("K7QP-3MXD"));
        assert!(es_codigo_vinculacion(" k7qp3mxd "));
        assert!(!es_codigo_vinculacion("K7QP-3MX"));
        assert!(!es_codigo_vinculacion(&"a".repeat(48)));
        assert!(!es_codigo_vinculacion("awd_0123"));
    }

    #[test]
    fn lo_que_dice_el_servidor() {
        use reqwest::StatusCode;
        let e = StatusCode::INTERNAL_SERVER_ERROR;
        assert_eq!(
            rechazo(e, "qBittorrent no responde: conexión rechazada\n"),
            "qBittorrent no responde: conexión rechazada"
        );
        for cuerpo in ["", "<html><h1>502 Bad Gateway</h1></html>"] {
            assert_eq!(
                rechazo(StatusCode::BAD_GATEWAY, cuerpo),
                "el servidor respondió 502 Bad Gateway"
            );
        }
    }

    /// Un servidor con esas rutas de la API.
    async fn servir(rutas: axum::Router) -> Servidor {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        let rutas = axum::Router::new().nest("/api", rutas);
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        Servidor::new(&url, "t")
    }

    #[tokio::test]
    async fn buscar_solo_en_nekobt() {
        use aw_comun::nekobt::Filtro;
        use axum::{Json, extract::RawQuery, routing::get};
        let de_nekobt = include_str!("../../aw-comun/tests/datos/nekobt_busqueda.json");
        let de_nyaa = include_str!("../../aw-comun/tests/datos/nyaa_rss.xml");
        let de_nekobt = aw_comun::nekobt::parsear_busqueda(de_nekobt, None).unwrap();
        let mut todos = de_nekobt.clone();
        todos.extend(aw_comun::nyaa::parsear_rss(de_nyaa));
        let (n, total) = (de_nekobt.len(), todos.len());
        assert!(n > 0 && total > n);
        let mut filtros = Filtros::default();
        filtros.poner(Filtro::Subs, "es-es");
        filtros.poner(Filtro::Video, "11,12");

        let en_las_dos = move |RawQuery(q): RawQuery| async move {
            assert_eq!(q.as_deref(), Some("q=lara%2012&anilist=7"));
            Json(todos)
        };
        let en_nekobt = |RawQuery(q): RawQuery| async move {
            let q = q.unwrap();
            let f = q.strip_prefix("q=lara%2012&anilist=7").unwrap();
            assert!(["", "&sub_lang=es-es&video_type=11,12"].contains(&f), "{q}");
            Json(de_nekobt)
        };
        let de_antes = axum::Router::new().route("/nyaa/buscar", get(en_las_dos));
        let s = servir(de_antes.clone().route("/nekobt/buscar", get(en_nekobt))).await;
        let buscar = async |s: &Servidor, f: &Filtros| s.nekobt_buscar("lara 12", Some(7), f).await;
        assert_eq!(
            s.nyaa_buscar("lara 12", Some(7)).await.unwrap().len(),
            total
        );
        assert_eq!(buscar(&s, &filtros).await.unwrap().len(), n);
        assert_eq!(buscar(&s, &Filtros::default()).await.unwrap().len(), n);

        // Uno de antes: sin filtros, lo de nekoBT de lo que manda; con ellos, se dice.
        let s = servir(de_antes).await;
        let rs = buscar(&s, &Filtros::default()).await.unwrap();
        assert_eq!(rs.len(), n);
        assert!(rs.iter().all(|r| r.fuente == Fuente::Nekobt));
        let e = buscar(&s, &filtros).await.unwrap_err().to_string();
        assert!(e.contains("no sabe filtrar en nekoBT"), "{e}");
    }

    #[test]
    fn texto_de_rangos() {
        assert_eq!(rangos([1, 2, 3, 5, 7, 8]), "1-3, 5, 7-8");
        assert_eq!(rangos([]), "");
    }
}
