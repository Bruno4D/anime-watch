//! La web: una página con lo que estás viendo, tus dispositivos y la sesión de AniList, para
//! los equipos donde no se usa la terminal. Los episodios se abren en mpv con enlaces `aw://`
//! (ver `aw abrir`).
//!
//! La página, el JS y el CSS van dentro del binario. Se entra con un código de vinculación,
//! que se cambia por un token de dispositivo guardado en una cookie `HttpOnly` y
//! `SameSite=Strict`: la página no lo puede leer y se revoca como cualquier otro dispositivo.

use std::sync::Arc;

use aw_comun::anilist::{self, Estado as EstadoLista};
use aw_comun::api::SesionAnilist;
use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::Estado;
use crate::api::{ErrorApi, nuevo_dispositivo};
use crate::dispositivos::Identidad;

const COOKIE: &str = "aw";
/// Lo máximo que dejan los navegadores (400 días). Se revoca desde Dispositivos.
const DURACION_COOKIE: u32 = 400 * 24 * 3600;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
                   connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// Lo que se sirve sin token: la página (sin cookie solo pide el código) y la entrada.
pub fn paginas() -> Router<Arc<Estado>> {
    Router::new()
        .route(
            "/",
            get(|| estatico(include_str!("../web/index.html"), "text/html")),
        )
        .route(
            "/web/app.js",
            get(|| estatico(include_str!("../web/app.js"), "text/javascript")),
        )
        .route(
            "/web/app.css",
            get(|| estatico(include_str!("../web/app.css"), "text/css")),
        )
        .route(
            "/web/icono.svg",
            get(|| estatico(include_str!("../web/icono.svg"), "image/svg+xml")),
        )
        // Los navegadores lo piden aunque la página diga otro.
        .route("/favicon.ico", get(|| async { StatusCode::NO_CONTENT }))
        .route("/web/entrar", post(entrar))
}

/// Lo de la web que va con token, dentro de `/api/web`.
pub fn api() -> Router<Arc<Estado>> {
    Router::new()
        .route("/inicio", get(inicio))
        .route("/viendo", get(viendo))
        .route("/progreso", post(progreso))
        .route("/nota", post(nota))
        .route("/salir", post(salir))
}

async fn estatico(contenido: &'static str, tipo: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, format!("{tipo}; charset=utf-8")),
            (header::CACHE_CONTROL, "no-cache".into()),
        ],
        contenido,
    )
        .into_response()
}

/// Cabeceras de seguridad en todas las respuestas.
pub async fn cabeceras_seguras(req: Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    r
}

/// El token de la cookie de la web, si la hay.
pub fn token_de_cookie(cabeceras: &HeaderMap) -> Option<&str> {
    cabeceras
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .filter(|t| !t.is_empty())
}

/// ¿Viene la petición de la propia página? Con `Sec-Fetch-Site` (todos los navegadores
/// actuales), o si no con `Origin` contra `Host`. Sin ninguna de las dos, no.
pub fn mismo_origen(cabeceras: &HeaderMap) -> bool {
    let texto = |n: header::HeaderName| cabeceras.get(n).and_then(|v| v.to_str().ok());
    if let Some(sitio) = texto(header::HeaderName::from_static("sec-fetch-site")) {
        return sitio == "same-origin";
    }
    match (texto(header::ORIGIN), texto(header::HOST)) {
        (Some(origen), Some(host)) => origen
            .split_once("://")
            .is_some_and(|(_, resto)| resto.eq_ignore_ascii_case(host)),
        _ => false,
    }
}

/// Nombre para el dispositivo según el navegador: «Navegador (Firefox en Windows)».
fn nombre_navegador(cabeceras: &HeaderMap) -> String {
    let ua = cabeceras
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let navegador = [
        ("Edg/", "Edge"),
        ("OPR/", "Opera"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(m, _)| ua.contains(m))
    .map(|(_, n)| n);
    let sistema = [
        ("Android", "Android"),
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Windows", "Windows"),
        ("Mac OS", "macOS"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find(|(m, _)| ua.contains(m))
    .map(|(_, n)| n);
    match (navegador, sistema) {
        (Some(n), Some(s)) => format!("Navegador ({n} en {s})"),
        (Some(x), None) | (None, Some(x)) => format!("Navegador ({x})"),
        (None, None) => "Navegador".into(),
    }
}

fn cookie(valor: &str, segundos: u32) -> HeaderValue {
    // Sin `Secure`: el servidor va por HTTP dentro de la LAN o WireGuard, y con `Secure` el
    // navegador no la guardaría.
    HeaderValue::from_str(&format!(
        "{COOKIE}={valor}; Path=/; Max-Age={segundos}; HttpOnly; SameSite=Strict"
    ))
    .expect("cookie con caracteres válidos")
}

#[derive(Deserialize)]
struct Entrar {
    codigo: String,
}

/// Cambia un código de vinculación por la cookie de la web.
async fn entrar(
    State(estado): State<Arc<Estado>>,
    cabeceras: HeaderMap,
    Json(p): Json<Entrar>,
) -> Result<Response, ErrorApi> {
    if !mismo_origen(&cabeceras) {
        return Ok((StatusCode::FORBIDDEN, "petición de otra web").into_response());
    }
    let nombre = nombre_navegador(&cabeceras);
    Ok(match nuevo_dispositivo(&estado, &nombre, &p.codigo)? {
        Ok(v) => (
            StatusCode::NO_CONTENT,
            [(header::SET_COOKIE, cookie(&v.token, DURACION_COOKIE))],
        )
            .into_response(),
        Err(r) => r,
    })
}

/// Sale de la web: revoca el dispositivo de este navegador y borra la cookie.
async fn salir(
    State(estado): State<Arc<Estado>>,
    Extension(quien): Extension<Identidad>,
) -> Result<Response, ErrorApi> {
    if let Identidad::Dispositivo(id) = quien {
        estado.bd.borrar_dispositivo(id)?;
        tracing::info!("dispositivo {id} ha salido de la web");
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cookie("", 0))],
    )
        .into_response())
}

#[derive(Serialize)]
struct Inicio {
    version: &'static str,
    anilist: Option<SesionAnilist>,
    /// Dónde sacar un token de AniList para dárselo al servidor.
    url_autorizacion: String,
}

async fn inicio(State(estado): State<Arc<Estado>>) -> Result<Json<Inicio>, ErrorApi> {
    let anilist = estado
        .bd
        .sesion_anilist()?
        .map(|(_, usuario_id, usuario)| -> anyhow::Result<_> {
            Ok(SesionAnilist {
                usuario_id,
                usuario,
                pendientes: estado.bd.num_vistos_pendientes()?,
                error: estado.error_anilist(),
            })
        })
        .transpose()?;
    Ok(Json(Inicio {
        version: env!("CARGO_PKG_VERSION"),
        anilist,
        url_autorizacion: anilist::url_autorizacion(anilist::CLIENTE_AW),
    }))
}

/// Un anime de la lista, con lo que hay descargado.
#[derive(Serialize)]
struct Viendo {
    media_id: u64,
    titulo: String,
    estado: EstadoLista,
    progreso: u32,
    /// Nota de 0 a 100 (0 = sin nota).
    puntuacion: f64,
    episodios: Option<u32>,
    /// Último episodio emitido, si aún está en emisión.
    emitido: Option<u32>,
    /// Episodios que se pueden ver ya, en orden.
    descargados: Vec<u32>,
}

impl Viendo {
    fn nuevo(e: anilist::Entrada, descargados: Vec<u32>) -> Self {
        Viendo {
            media_id: e.media.id,
            emitido: e
                .media
                .proximo
                .as_ref()
                .map(|p| p.episodio.saturating_sub(1)),
            titulo: e.media.titulo.preferido,
            estado: e.estado,
            progreso: e.progreso,
            puntuacion: e.puntuacion,
            episodios: e.media.episodios,
            descargados,
        }
    }
}

/// Cliente de AniList con la sesión del servidor; o la respuesta si no la tiene.
fn cliente(estado: &Estado) -> anyhow::Result<Result<(anilist::Cliente, u64), Response>> {
    Ok(match estado.bd.sesion_anilist()? {
        Some((token, usuario_id, _)) => Ok((estado.cliente_anilist(Some(token)), usuario_id)),
        None => Err((
            StatusCode::CONFLICT,
            "el servidor no tiene sesión de AniList",
        )
            .into_response()),
    })
}

fn error_anilist(e: anilist::Error) -> Response {
    let codigo = match e {
        anilist::Error::NoAutorizado => StatusCode::CONFLICT,
        anilist::Error::Limite(_) => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_GATEWAY,
    };
    (codigo, format!("AniList: {e}")).into_response()
}

/// Lo que estás viendo (o reviendo), lo último tocado primero.
async fn viendo(State(estado): State<Arc<Estado>>) -> Result<Response, ErrorApi> {
    let (cliente, usuario_id) = match cliente(&estado)? {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let estados = [EstadoLista::Current, EstadoLista::Repeating];
    let (lista, archivos) = tokio::join!(
        cliente.lista_en(usuario_id, &estados),
        crate::api::archivos(&estado)
    );
    let mut lista = match lista {
        Ok(l) => l,
        Err(e) => return Ok(error_anilist(e)),
    };
    // Solo importa qué episodios hay, no con qué copia se queda.
    let descargados = aw_comun::api::agrupar(&archivos?, Default::default());
    // Por si acaso: AniList ya las da filtradas.
    lista.retain(|e| estados.contains(&e.estado));
    lista.sort_by_key(|e| std::cmp::Reverse(e.actualizado));
    let viendo: Vec<Viendo> = lista
        .into_iter()
        .map(|e| {
            let eps = descargados
                .get(&e.media.id)
                .map(|d| d.keys().copied().collect())
                .unwrap_or_default();
            Viendo::nuevo(e, eps)
        })
        .collect();
    Ok(Json(viendo).into_response())
}

#[derive(Deserialize)]
struct CambioProgreso {
    media_id: u64,
    progreso: i64,
    /// El que enseñaba la página, que puede llevar rato abierta.
    desde: Option<u32>,
}

/// Cambia el progreso de un anime de tu lista (con los cambios de estado del TUI). Si había
/// cambiado en otro sitio, solo dice cómo está: lo que se pide se contó desde un número viejo.
async fn progreso(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<CambioProgreso>,
) -> Result<Response, ErrorApi> {
    if p.media_id == 0 || !(0..=10_000).contains(&p.progreso) {
        return Ok((StatusCode::BAD_REQUEST, "progreso no válido").into_response());
    }
    let (cliente, usuario_id) = match cliente(&estado)? {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let mut entrada = match cliente.entrada(usuario_id, p.media_id).await {
        Ok(Some(e)) => e,
        Ok(None) => return Ok((StatusCode::NOT_FOUND, "no está en tu lista").into_response()),
        Err(e) => return Ok(error_anilist(e)),
    };
    if p.desde.is_none_or(|d| d == entrada.progreso)
        && let Some(cambios) = entrada.cambiar_progreso(p.progreso)
    {
        entrada = match cliente.guardar(p.media_id, &cambios).await {
            Ok(e) => e,
            Err(e) => return Ok(error_anilist(e)),
        };
    }
    Ok(Json(Viendo::nuevo(entrada, Vec::new())).into_response())
}

#[derive(Deserialize)]
struct CambioNota {
    media_id: u64,
    /// De 0 a 10, con decimales.
    nota: f64,
}

/// Pone la nota de un anime de tu lista.
async fn nota(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<CambioNota>,
) -> Result<Response, ErrorApi> {
    if p.media_id == 0 || !(0.0..=10.0).contains(&p.nota) {
        return Ok((StatusCode::BAD_REQUEST, "la nota debe ir de 0 a 10").into_response());
    }
    let (cliente, _) = match cliente(&estado)? {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let cambios = anilist::Cambios {
        puntuacion: Some((p.nota * 10.0).round() as u32),
        ..Default::default()
    };
    Ok(match cliente.guardar(p.media_id, &cambios).await {
        Ok(e) => Json(Viendo::nuevo(e, Vec::new())).into_response(),
        Err(e) => error_anilist(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cabeceras(pares: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pares {
            h.append(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn lee_la_cookie() {
        let h = cabeceras(&[("cookie", "otra=1; aw=awd_abc; x=y")]);
        assert_eq!(token_de_cookie(&h), Some("awd_abc"));
        assert_eq!(
            token_de_cookie(&cabeceras(&[("cookie", "awx=1; aw=")])),
            None
        );
        assert_eq!(token_de_cookie(&HeaderMap::new()), None);
    }

    #[test]
    fn solo_la_propia_pagina() {
        assert!(mismo_origen(&cabeceras(&[(
            "sec-fetch-site",
            "same-origin"
        )])));
        assert!(!mismo_origen(&cabeceras(&[(
            "sec-fetch-site",
            "cross-site"
        )])));
        assert!(!mismo_origen(&cabeceras(&[
            ("sec-fetch-site", "same-site"),
            ("origin", "http://10.8.0.1:8081"),
            ("host", "10.8.0.1:8081"),
        ])));
        assert!(mismo_origen(&cabeceras(&[
            ("origin", "http://10.8.0.1:8081"),
            ("host", "10.8.0.1:8081"),
        ])));
        assert!(!mismo_origen(&cabeceras(&[
            ("origin", "http://malo.example"),
            ("host", "10.8.0.1:8081"),
        ])));
        assert!(!mismo_origen(&cabeceras(&[("host", "10.8.0.1:8081")])));
    }

    #[test]
    fn nombre_del_navegador() {
        let h = cabeceras(&[(
            "user-agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0",
        )]);
        assert_eq!(nombre_navegador(&h), "Navegador (Firefox en Windows)");
        let h = cabeceras(&[(
            "user-agent",
            "Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/130.0 Safari/537.36 Edg/130.0",
        )]);
        assert_eq!(nombre_navegador(&h), "Navegador (Edge en Windows)");
        assert_eq!(nombre_navegador(&HeaderMap::new()), "Navegador");
    }
}
