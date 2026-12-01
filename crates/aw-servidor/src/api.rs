//! API HTTP: JSON en `/api/*` y streaming de vídeo en `/ver/*`, todo con token.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use aw_comun::api::{Alcance, Biblioteca, Borrar, Estado as EstadoApi, ResultadoBorrar, Vincular};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::Estado;
use crate::bd::Regla;

pub fn rutas(estado: Arc<Estado>) -> Router {
    let api = Router::new()
        .route("/estado", get(estado_api))
        .route("/biblioteca", get(biblioteca))
        .route("/vincular", post(vincular))
        .route("/borrar", post(borrar))
        .route("/escanear", post(escanear));
    Router::new()
        .nest("/api", api)
        .nest_service("/ver", ServeDir::new(&estado.config.biblioteca))
        .layer(middleware::from_fn_with_state(estado.clone(), autenticar))
        .layer(TraceLayer::new_for_http())
        .with_state(estado)
}

/// Comparación en tiempo constante para no filtrar el token por tiempos de respuesta.
fn iguales(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn autenticar(State(estado): State<Arc<Estado>>, req: Request, next: Next) -> Response {
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match token {
        Some(t) if iguales(t.as_bytes(), estado.config.token.as_bytes()) => next.run(req).await,
        _ => (StatusCode::UNAUTHORIZED, "token no válido").into_response(),
    }
}

struct ErrorApi(anyhow::Error);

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
    }))
}

async fn biblioteca(State(estado): State<Arc<Estado>>) -> Result<Json<Biblioteca>, ErrorApi> {
    let est = estado.clone();
    let archivos = tokio::task::spawn_blocking(move || est.bd.biblioteca()).await??;
    Ok(Json(Biblioteca {
        archivos,
        emparejando: estado.emparejando.load(Ordering::Relaxed),
    }))
}

async fn vincular(
    State(estado): State<Arc<Estado>>,
    Json(v): Json<Vincular>,
) -> Result<StatusCode, ErrorApi> {
    let Some(clave) = estado.bd.clave_de(&v.ruta)? else {
        return Ok(StatusCode::NOT_FOUND);
    };
    let valor = match v.alcance {
        Alcance::Archivo => v.ruta.clone(),
        Alcance::Titulo => clave,
        Alcance::Carpeta => v
            .ruta
            .rsplit_once('/')
            .map(|(c, _)| c.to_string())
            .unwrap_or_default(),
    };
    estado.bd.guardar_regla(&Regla {
        alcance: v.alcance,
        valor,
        media_id: v.media_id,
        titulo: v.titulo_anime,
        desfase: v.desfase,
    })?;
    tracing::info!("vinculado {} ({:?}) → {:?}", v.ruta, v.alcance, v.media_id);
    // Por si los episodios del archivo siguen la numeración de temporadas anteriores.
    estado.completar_medios();
    Ok(StatusCode::NO_CONTENT)
}

async fn borrar(
    State(estado): State<Arc<Estado>>,
    Json(b): Json<Borrar>,
) -> Result<Json<ResultadoBorrar>, ErrorApi> {
    let est = estado.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        let indexados: std::collections::HashSet<String> =
            est.bd.biblioteca()?.into_iter().map(|a| a.ruta).collect();
        anyhow::Ok(crate::borrado::borrar(
            &est.config.biblioteca,
            &indexados,
            &b.rutas,
        ))
    })
    .await??;
    tracing::info!(
        "borrados {} archivo(s), {} error(es)",
        resultado.borrados.len(),
        resultado.errores.len()
    );
    crate::escaner::escanear(&estado).await?;
    Ok(Json(resultado))
}

async fn escanear(State(estado): State<Arc<Estado>>) -> Result<StatusCode, ErrorApi> {
    crate::escaner::escanear(&estado).await?;
    Ok(StatusCode::NO_CONTENT)
}
