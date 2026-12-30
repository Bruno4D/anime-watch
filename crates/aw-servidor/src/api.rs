//! API HTTP: JSON en `/api/*` y streaming de vídeo en `/ver/*`, todo con token.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use aw_comun::api::{
    Biblioteca, Borrar, CodigoVinculacion, Dispositivo, Estado as EstadoApi, PREFIJO_API,
    PREFIJO_VER, PeticionSesionAnilist, PeticionVinculacion, ResultadoBorrar, Seguimiento,
    SesionAnilist, Vinculado, Vincular, Visto,
};
use aw_comun::nekobt::Filtros;
use aw_comun::nyaa::{Fuente, Resultado};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::Estado;
use crate::buscador::Consulta;
use crate::cabecera;
use crate::dispositivos::{self, Identidad};
use crate::web;

pub fn rutas(estado: Arc<Estado>) -> Router {
    let api = Router::new()
        .route("/estado", get(estado_api))
        .route("/biblioteca", get(biblioteca))
        .route("/vincular", post(vincular))
        .route("/borrar", post(borrar))
        .route("/escanear", post(escanear))
        .route("/nyaa/buscar", get(nyaa_buscar))
        .route("/nekobt/buscar", get(nekobt_buscar))
        .route("/nyaa/comprobar/{id}", get(nyaa_comprobar))
        .route("/descargas", get(descargas))
        .route("/descargar", post(descargar))
        .route("/seguimientos", get(seguimientos).post(seguir))
        .route("/organizar/plan", post(organizar_plan))
        .route("/organizar", post(organizar))
        .route("/seguimientos/revisar", post(revisar_seguimientos))
        .route("/seguimientos/{id}", delete(dejar_de_seguir))
        .route(
            "/anilist",
            get(sesion_anilist)
                .put(guardar_sesion_anilist)
                .delete(borrar_sesion_anilist),
        )
        .route("/visto", post(visto))
        .route("/enlace", post(enlace_firmado))
        .route("/dispositivos", get(dispositivos))
        .route("/dispositivos/codigo", post(codigo_vinculacion))
        .route("/dispositivos/{id}", delete(quitar_dispositivo))
        .nest("/web", web::api());
    let protegido = Router::new()
        .nest(PREFIJO_API, api)
        .nest_service(PREFIJO_VER, ServeDir::new(&estado.config.biblioteca))
        .layer(middleware::from_fn_with_state(estado.clone(), autenticar));
    // Lo único sin token: cambiar un código de vinculación por uno, y la página de la web
    // (que sin cookie solo pide el código).
    let publico = Router::new()
        .route(
            &format!("{PREFIJO_API}/dispositivos/vincular"),
            post(vincular_dispositivo),
        )
        .merge(web::paginas());
    publico
        .merge(protegido)
        .layer(middleware::from_fn(web::cabeceras_seguras))
        .layer(TraceLayer::new_for_http())
        .with_state(estado)
}

async fn autenticar(State(estado): State<Arc<Estado>>, mut req: Request, next: Next) -> Response {
    let cabeceras = req.headers();
    let bearer = cabeceras
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    // Los navegadores mandan la cookie también en peticiones que provoca otra web: lo que
    // cambia algo tiene que venir de la propia página (además de SameSite=Strict).
    let token = match bearer {
        Some(t) => Some(t),
        None => {
            let t = web::token_de_cookie(cabeceras);
            if t.is_some() && !req.method().is_safe() && !web::mismo_origen(cabeceras) {
                return (StatusCode::FORBIDDEN, "petición de otra web").into_response();
            }
            t
        }
    };
    if token.is_none()
        && let Some(quien) = enlace_valido(&estado, &req)
    {
        req.extensions_mut().insert(quien);
        return next.run(req).await;
    }
    match token.map(|t| identificar(&estado, t)) {
        Some(Ok(Some(quien))) => {
            req.extensions_mut().insert(quien);
            next.run(req).await
        }
        Some(Err(e)) => ErrorApi(e).into_response(),
        _ => (StatusCode::UNAUTHORIZED, "token no válido").into_response(),
    }
}

/// Un enlace firmado a un vídeo (`/ver/…?caduca=…&quien=…&firma=…`, ver `firmas`): de quién
/// es, si vale para esa ruta y su dispositivo sigue vinculado.
fn enlace_valido(estado: &Estado, req: &Request) -> Option<Identidad> {
    let ruta = req
        .uri()
        .path()
        .strip_prefix(PREFIJO_VER)?
        .strip_prefix('/')?;
    let ruta = percent_encoding::percent_decode_str(ruta)
        .decode_utf8()
        .ok()?;
    let enlace = crate::firmas::leer_query(req.uri().query()?)?;
    if !estado.firmador.valido(&ruta, &enlace, aw_comun::ahora()) {
        return None;
    }
    match enlace.quien {
        0 => Some(Identidad::Maestro),
        id => estado
            .bd
            .existe_dispositivo(id)
            .ok()?
            .then_some(Identidad::Dispositivo(id)),
    }
}

#[derive(serde::Deserialize)]
struct PeticionEnlace {
    ruta: String,
}

#[derive(serde::Serialize)]
struct EnlaceFirmado {
    /// Ruta y query para añadir a la URL del servidor.
    url: String,
    caduca_en: u64,
}

/// Enlace a un vídeo que no necesita el token (para VLC y otros reproductores).
async fn enlace_firmado(
    State(estado): State<Arc<Estado>>,
    Extension(quien): Extension<Identidad>,
    Json(p): Json<PeticionEnlace>,
) -> Result<Response, ErrorApi> {
    if estado.bd.clave_de(&p.ruta)?.is_none() {
        return Ok((
            StatusCode::NOT_FOUND,
            "ese archivo no está en la biblioteca",
        )
            .into_response());
    }
    let query = estado.firmador.firmar(&p.ruta, quien, aw_comun::ahora());
    Ok(Json(EnlaceFirmado {
        url: format!(
            "{PREFIJO_VER}/{}?{query}",
            aw_comun::api::codificar_ruta(&p.ruta)
        ),
        caduca_en: crate::firmas::DURACION.as_secs(),
    })
    .into_response())
}

/// De quién es un token: el maestro de la configuración o el de un dispositivo vinculado.
fn identificar(estado: &Estado, token: &str) -> anyhow::Result<Option<Identidad>> {
    if dispositivos::iguales(token.as_bytes(), estado.config.token.as_bytes()) {
        return Ok(Some(Identidad::Maestro));
    }
    if !dispositivos::parece_token(token) {
        return Ok(None);
    }
    let Some((id, usado)) = estado
        .bd
        .dispositivo_por_huella(&dispositivos::huella(token))?
    else {
        return Ok(None);
    };
    // El último uso, con precisión de minutos: no escribir en cada petición.
    if usado.is_none_or(|u| aw_comun::ahora() - u >= 60) {
        estado.bd.anotar_uso_dispositivo(id)?;
    }
    Ok(Some(Identidad::Dispositivo(id)))
}

async fn sesion_anilist(
    State(estado): State<Arc<Estado>>,
) -> Result<Json<Option<SesionAnilist>>, ErrorApi> {
    let Some((_, usuario_id, usuario)) = estado.bd.sesion_anilist()? else {
        return Ok(Json(None));
    };
    Ok(Json(Some(SesionAnilist {
        usuario_id,
        usuario,
        pendientes: estado.bd.num_vistos_pendientes()?,
        error: estado.error_anilist(),
    })))
}

/// Guarda la sesión de AniList con la que el servidor anota lo visto, después de comprobar
/// con AniList que el token vale.
async fn guardar_sesion_anilist(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<PeticionSesionAnilist>,
) -> Result<Response, ErrorApi> {
    let token = p.token.trim().to_string();
    if token.is_empty() || token.len() > 4096 {
        return Ok((StatusCode::BAD_REQUEST, "token de AniList no válido").into_response());
    }
    let usuario = match estado.cliente_anilist(Some(token.clone())).yo().await {
        Ok(u) => u,
        Err(aw_comun::anilist::Error::NoAutorizado) => {
            return Ok((StatusCode::BAD_REQUEST, "AniList no acepta ese token").into_response());
        }
        Err(e) => return Err(anyhow::anyhow!("no se pudo comprobar el token: {e}").into()),
    };
    estado
        .bd
        .guardar_sesion_anilist(&token, usuario.id, &usuario.nombre)?;
    tracing::info!("sesión de AniList guardada: {}", usuario.nombre);
    estado.anotar_error_anilist(None);
    estado.aviso_vistos.notify_one();
    Ok(Json(SesionAnilist {
        usuario_id: usuario.id,
        usuario: usuario.nombre,
        pendientes: estado.bd.num_vistos_pendientes()?,
        error: None,
    })
    .into_response())
}

async fn borrar_sesion_anilist(State(estado): State<Arc<Estado>>) -> Result<StatusCode, ErrorApi> {
    estado.bd.borrar_sesion_anilist()?;
    estado.anotar_error_anilist(None);
    tracing::info!("sesión de AniList quitada");
    Ok(StatusCode::NO_CONTENT)
}

/// Un episodio visto: se apunta y se anota en AniList en segundo plano.
async fn visto(
    State(estado): State<Arc<Estado>>,
    Json(v): Json<Visto>,
) -> Result<Response, ErrorApi> {
    if v.media_id == 0 || !(1..=10_000).contains(&v.episodio) {
        return Ok((StatusCode::BAD_REQUEST, "anime o episodio no válido").into_response());
    }
    if estado.bd.sesion_anilist()?.is_none() {
        return Ok((
            StatusCode::CONFLICT,
            "el servidor no tiene sesión de AniList",
        )
            .into_response());
    }
    estado.bd.encolar_visto(v.media_id, v.episodio)?;
    estado.aviso_vistos.notify_one();
    Ok(StatusCode::ACCEPTED.into_response())
}

async fn vincular_dispositivo(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<PeticionVinculacion>,
) -> Result<Response, ErrorApi> {
    Ok(match nuevo_dispositivo(&estado, &p.nombre, &p.codigo)? {
        Ok(v) => Json(v).into_response(),
        Err(r) => r,
    })
}

/// Canjea `codigo` por un dispositivo nuevo llamado `nombre`; si no se puede, la respuesta
/// que hay que dar.
pub(crate) fn nuevo_dispositivo(
    estado: &Estado,
    nombre: &str,
    codigo: &str,
) -> anyhow::Result<Result<Vinculado, Response>> {
    // El nombre antes que el código, para no gastarlo por un nombre mal escrito.
    let Some(nombre) = dispositivos::limpiar_nombre(nombre) else {
        return Ok(Err((
            StatusCode::BAD_REQUEST,
            "falta el nombre del dispositivo",
        )
            .into_response()));
    };
    if !estado.codigos.canjear(codigo) {
        tracing::warn!("intento de vincular «{nombre}» con un código no válido");
        return Ok(Err(
            (StatusCode::FORBIDDEN, "código no válido o caducado").into_response()
        ));
    }
    let token = dispositivos::nuevo_token()?;
    let id = estado
        .bd
        .crear_dispositivo(&nombre, &dispositivos::huella(&token))?;
    tracing::info!("dispositivo vinculado: «{nombre}» ({id})");
    Ok(Ok(Vinculado { id, token }))
}

async fn codigo_vinculacion(
    State(estado): State<Arc<Estado>>,
    Extension(quien): Extension<Identidad>,
) -> Result<Json<CodigoVinculacion>, ErrorApi> {
    let codigo = estado.codigos.nuevo()?;
    tracing::info!("código de vinculación pedido por {quien:?}");
    Ok(Json(CodigoVinculacion {
        codigo,
        caduca_en: dispositivos::DURACION_CODIGO.as_secs(),
    }))
}

async fn dispositivos(
    State(estado): State<Arc<Estado>>,
    Extension(quien): Extension<Identidad>,
) -> Result<Json<Vec<Dispositivo>>, ErrorApi> {
    let mut v = estado.bd.dispositivos()?;
    for d in &mut v {
        d.actual = quien == Identidad::Dispositivo(d.id);
    }
    Ok(Json(v))
}

async fn quitar_dispositivo(
    State(estado): State<Arc<Estado>>,
    Path(id): Path<u64>,
) -> Result<StatusCode, ErrorApi> {
    Ok(if estado.bd.borrar_dispositivo(id)? {
        tracing::info!("dispositivo {id} revocado");
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    })
}

pub(crate) struct ErrorApi(pub anyhow::Error);

impl IntoResponse for ErrorApi {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", self.0)).into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for ErrorApi {
    fn from(e: E) -> Self {
        ErrorApi(e.into())
    }
}

async fn estado_api(State(estado): State<Arc<Estado>>) -> Result<Json<EstadoApi>, ErrorApi> {
    let archivos = estado.bd.biblioteca()?;
    Ok(Json(EstadoApi {
        version: env!("CARGO_PKG_VERSION").into(),
        archivos: archivos.len(),
        sin_identificar: archivos.iter().filter(|a| a.sin_identificar()).count(),
        nekobt: estado.buscador.estado_nekobt(),
        compilacion: Some(crate::compilacion()),
    }))
}

/// Los archivos de la biblioteca, con lo que qBittorrent aún está descargando marcado
/// (aunque no use la extensión .!qB), para que no cuente como disponible. Si qBittorrent no
/// responde, no pasa nada.
pub async fn archivos(estado: &Arc<Estado>) -> anyhow::Result<Vec<aw_comun::api::Archivo>> {
    let est = estado.clone();
    let mut archivos = tokio::task::spawn_blocking(move || est.bd.biblioteca()).await??;
    if let Ok(torrents) = estado.qbit.torrents().await {
        let incompletos: Vec<(&str, f32)> = torrents
            .iter()
            .filter(|t| !t.completo() && !t.content_path.is_empty())
            .map(|t| (t.content_path.as_str(), t.progress))
            .collect();
        for a in &mut archivos {
            let ruta = estado.config.biblioteca.join(&a.ruta);
            a.descargando = incompletos
                .iter()
                .find(|(c, _)| ruta.starts_with(c))
                .map(|(_, p)| *p);
        }
    }
    Ok(archivos)
}

async fn biblioteca(State(estado): State<Arc<Estado>>) -> Result<Json<Biblioteca>, ErrorApi> {
    let archivos = archivos(&estado).await?;
    let ffprobe = match estado.ffprobe.load(Ordering::Relaxed) {
        crate::pistas::FFPROBE_SI => Some(true),
        crate::pistas::FFPROBE_NO => Some(false),
        _ => None,
    };
    let raiz = estado.config.biblioteca.clone();
    let espacio = tokio::task::spawn_blocking(move || fs4::statvfs(raiz))
        .await?
        .ok()
        .map(|s| aw_comun::api::Espacio {
            libre: s.available_space(),
            total: s.total_space(),
        });
    Ok(Json(Biblioteca {
        archivos,
        emparejando: estado.emparejando.load(Ordering::Relaxed),
        ffprobe,
        seguimientos: estado.bd.seguimientos()?,
        terminados: estado.bd.terminados()?,
        qbit_interfaz_web: estado.qbit.interfaz_web(),
        espacio,
        totales: estado.bd.totales()?,
        compilacion: Some(crate::compilacion()),
    }))
}

#[derive(serde::Deserialize)]
struct ConsultaNyaa {
    q: String,
    #[serde(default)]
    c: Option<String>,
    /// Anime de AniList que se busca: en nekoBT se filtra por él y no por el texto.
    #[serde(default)]
    anilist: Option<u64>,
}

impl ConsultaNyaa {
    fn en_nekobt(&self) -> &str {
        match self.anilist {
            Some(_) => "",
            None => self.q.trim(),
        }
    }
}

/// En nekoBT y en nyaa.
async fn nyaa_buscar(
    State(estado): State<Arc<Estado>>,
    Query(c): Query<ConsultaNyaa>,
) -> Result<Response, ErrorApi> {
    let categoria = c.c.as_deref().unwrap_or(aw_comun::nyaa::CAT_ANIME);
    // Categorías de nyaa: «1_0», «1_2»… (va tal cual en la URL).
    let valida =
        matches!(categoria.as_bytes(), [a, b'_', b] if a.is_ascii_digit() && b.is_ascii_digit());
    if !valida {
        return Ok((StatusCode::BAD_REQUEST, "categoría de nyaa no válida").into_response());
    }
    let consulta = Consulta {
        en_nyaa: &c.q,
        categoria,
        en_nekobt: c.en_nekobt(),
        anilist: c.anilist,
        solo_nekobt: None,
    };
    Ok(Json(estado.buscador.buscar(&consulta).await?).into_response())
}

/// Solo en nekoBT, con los filtros de su API que vengan (`sub_lang=es-es&batch=false`…).
async fn nekobt_buscar(
    State(estado): State<Arc<Estado>>,
    Query(c): Query<ConsultaNyaa>,
    Query(parametros): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Resultado>>, ErrorApi> {
    let consulta = Consulta {
        en_nyaa: "",
        categoria: aw_comun::nyaa::CAT_ANIME,
        en_nekobt: c.en_nekobt(),
        anilist: c.anilist,
        solo_nekobt: Some(Filtros::leer(&parametros)),
    };
    Ok(Json(estado.buscador.buscar(&consulta).await?))
}

#[derive(serde::Deserialize)]
struct OpcionesComprobar {
    /// Volver a leer la página aunque ya se hubiera comprobado.
    #[serde(default)]
    forzar: bool,
    /// Si la página no confirma castellano, leer la cabecera del vídeo (bajando su
    /// principio con qBittorrent). Necesita el infohash.
    #[serde(default)]
    cabecera: bool,
    hash: Option<String>,
    /// De qué web es el id.
    #[serde(default)]
    fuente: Fuente,
}

async fn nyaa_comprobar(
    State(estado): State<Arc<Estado>>,
    Path(id): Path<u64>,
    Query(o): Query<OpcionesComprobar>,
) -> Result<Json<Option<aw_comun::subs::Comprobacion>>, ErrorApi> {
    let (pagina, url) = match o.fuente {
        Fuente::Nyaa => (
            estado.buscador.comprobar(&estado.bd, id, o.forzar).await?,
            aw_comun::nyaa::url_torrent(id),
        ),
        // Sus idiomas ya venían en la búsqueda.
        Fuente::Nekobt => (None, aw_comun::nekobt::url_torrent(id)),
    };
    let confirmada = pagina
        .as_ref()
        .is_some_and(|c| c.subs == aw_comun::subs::Subs::Castellano && c.confirmado);
    if !o.cabecera || confirmada {
        return Ok(Json(pagina));
    }
    let Some(hash) = o.hash.as_deref().filter(|h| cabecera::hash_valido(h)) else {
        return Err(anyhow::anyhow!("falta el infohash del torrent").into());
    };
    Ok(Json(Some(
        cabecera::comprobar(&estado, &url, hash, o.forzar).await?,
    )))
}

async fn descargas(
    State(estado): State<Arc<Estado>>,
) -> Result<Json<Vec<aw_comun::api::Descarga>>, ErrorApi> {
    if !estado.qbit.interfaz_web() {
        return Ok(Json(Vec::new()));
    }
    let mut ts: Vec<_> = estado
        .qbit
        .torrents()
        .await?
        .iter()
        // Las pruebas de cabecera no son descargas.
        .filter(|t| t.category != cabecera::CATEGORIA)
        .map(|t| t.a_descarga())
        .collect();
    ts.sort_by_key(|d| std::cmp::Reverse(d.añadido));
    Ok(Json(ts))
}

async fn descargar(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<aw_comun::api::PeticionDescarga>,
) -> Result<Response, ErrorApi> {
    if !crate::qbit::url_torrent_valida(p.url_torrent.trim()) {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    }
    match estado.descargar(&p).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(e) => match e.downcast::<aw_comun::api::Rechazo>() {
            Ok(r) => {
                tracing::warn!("torrent rechazado: {}: {r}", p.url_torrent);
                let texto = format!("torrent rechazado por seguridad: {r}");
                Ok((StatusCode::UNPROCESSABLE_ENTITY, texto).into_response())
            }
            Err(e) => Err(e.into()),
        },
    }
}

async fn seguimientos(
    State(estado): State<Arc<Estado>>,
) -> Result<Json<Vec<Seguimiento>>, ErrorApi> {
    Ok(Json(estado.bd.seguimientos()?))
}

async fn seguir(
    State(estado): State<Arc<Estado>>,
    Json(s): Json<Seguimiento>,
) -> Result<StatusCode, ErrorApi> {
    if s.grupo.trim().is_empty() || s.consulta.trim().is_empty() {
        return Ok(StatusCode::BAD_REQUEST);
    }
    if !estado.qbit.interfaz_web() {
        return Err(anyhow::anyhow!(crate::qbit::SIN_INTERFAZ_WEB).into());
    }
    estado.bd.guardar_seguimiento(&s)?;
    tracing::info!(
        "descarga automática de «{}» ({}) desde el ep {}",
        s.titulo_anime,
        s.grupo,
        s.desde_episodio
    );
    // Revisar ya, sin esperar al siguiente intervalo.
    estado.aviso_auto.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// Revisa ya las descargas automáticas, sin esperar al siguiente intervalo.
async fn revisar_seguimientos(State(estado): State<Arc<Estado>>) -> Result<StatusCode, ErrorApi> {
    if !estado.qbit.interfaz_web() {
        return Err(anyhow::anyhow!(crate::qbit::SIN_INTERFAZ_WEB).into());
    }
    // Hasta que acabe se ven como pendientes, no con lo de la vez anterior.
    estado.bd.seguimientos_por_revisar()?;
    estado.aviso_auto.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn dejar_de_seguir(
    State(estado): State<Arc<Estado>>,
    Path(id): Path<u64>,
) -> Result<StatusCode, ErrorApi> {
    Ok(if estado.bd.borrar_seguimiento(id)? {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    })
}

async fn vincular(
    State(estado): State<Arc<Estado>>,
    Json(v): Json<Vincular>,
) -> Result<Response, ErrorApi> {
    let Some(r) = estado.bd.vincular(&v)? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let (cambiados, a) = (r.cambiados, v.media_id);
    tracing::info!(
        "vinculado {} ({:?}) → {a:?}: {cambiados} archivo(s)",
        v.ruta,
        v.alcance
    );
    // Por si los episodios del archivo siguen la numeración de temporadas anteriores.
    estado.aviso_emparejar.notify_one();
    Ok(Json(r).into_response())
}

async fn borrar(
    State(estado): State<Arc<Estado>>,
    Json(b): Json<Borrar>,
) -> Result<Json<ResultadoBorrar>, ErrorApi> {
    let resultado = crate::borrado::ejecutar(&estado, b.rutas).await?;
    tracing::info!(
        "borrados {} archivo(s), {} error(es)",
        resultado.borrados.len(),
        resultado.errores.len()
    );
    crate::escaner::escanear(&estado).await?;
    Ok(Json(resultado))
}

async fn organizar_plan(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<aw_comun::api::PeticionOrganizar>,
) -> Result<Json<aw_comun::api::PlanOrganizar>, ErrorApi> {
    // Sin ver los torrents se moverían archivos a medio descargar.
    if !estado.qbit.interfaz_web() {
        return Err(anyhow::anyhow!(crate::qbit::SIN_INTERFAZ_WEB).into());
    }
    Ok(Json(crate::organizar::plan(&estado, &p.titulos).await?))
}

async fn organizar(
    State(estado): State<Arc<Estado>>,
    Json(p): Json<aw_comun::api::PeticionOrganizar>,
) -> Result<Json<aw_comun::api::ResultadoOrganizar>, ErrorApi> {
    if !estado.qbit.interfaz_web() {
        return Err(anyhow::anyhow!(crate::qbit::SIN_INTERFAZ_WEB).into());
    }
    Ok(Json(crate::organizar::ejecutar(&estado, &p.titulos).await?))
}

async fn escanear(State(estado): State<Arc<Estado>>) -> Result<StatusCode, ErrorApi> {
    crate::escaner::escanear(&estado).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Servicio, nekobt::pruebas::servir};

    /// A nekoBT le llegan los filtros de la petición, y nada más de lo que traiga.
    #[tokio::test]
    async fn los_filtros_llegan_a_nekobt() {
        let busqueda = include_str!("../../aw-comun/tests/datos/nekobt_busqueda.json");
        let (nekobt, pedido) = servir(busqueda.into(), vec![], 0).await;
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            nekobt,
            ..crate::tests::config(dir.path())
        };
        let rutas = rutas(Servicio::abrir(config).unwrap().estado);
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}{PREFIJO_API}", escucha.local_addr().unwrap());
        tokio::spawn(axum::serve(escucha, rutas).into_future());

        let buscar = "nekobt/buscar?q=lara&anilist=7&sub_lang=es-es&batch=false&limit=9&otro=1";
        let peticion = reqwest::Client::new().get(format!("{api}/{buscar}"));
        let r = peticion.bearer_auth("t").send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let rs: Vec<Resultado> = r.json().await.unwrap();
        assert!(!rs.is_empty() && rs.iter().all(|r| r.fuente == Fuente::Nekobt));
        assert_eq!(
            pedido.lock().unwrap().last().unwrap(),
            "/api/v1/torrents/search?limit=100&sort_by=latest&media_id=anilist-7\
             &sub_lang=es-es&batch=false"
        );
    }
}
