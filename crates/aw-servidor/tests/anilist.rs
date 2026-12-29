//! La sesión de AniList en el servidor y los episodios vistos, contra un AniList simulado.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use aw_comun::api::SesionAnilist;
use aw_servidor::{Config, ConfigQbit, Servicio};
use axum::{Json, Router, extract::State, routing::post};
use reqwest::StatusCode;
use serde_json::{Value, json};

/// Progreso del anime 7 en el AniList simulado.
type Progreso = Arc<Mutex<u32>>;

async fn graphql(State(progreso): State<Progreso>, Json(p): Json<Value>) -> Json<Value> {
    let query = p["query"].as_str().unwrap_or_default();
    if query.contains("Viewer") {
        return Json(json!({ "data": { "Viewer": { "id": 5, "name": "Prueba" } } }));
    }
    if query.contains("SaveMediaListEntry")
        && let Some(n) = p["variables"]["p"].as_u64()
    {
        *progreso.lock().unwrap() = n as u32;
    }
    let entrada = json!({
        "id": 1, "status": "CURRENT", "progress": *progreso.lock().unwrap(), "score": 0,
        "updatedAt": 0,
        "media": { "id": 7, "episodes": 12, "siteUrl": "", "title": { "userPreferred": "Serie" } }
    });
    let clave = if query.contains("SaveMediaListEntry") {
        "SaveMediaListEntry"
    } else {
        "MediaList"
    };
    Json(json!({ "data": { clave: entrada } }))
}

#[tokio::test]
async fn sesion_y_episodios_vistos() {
    let progreso: Progreso = Arc::new(Mutex::new(3));
    let anilist = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_anilist = format!("http://{}/", anilist.local_addr().unwrap());
    let rutas = Router::new()
        .route("/", post(graphql))
        .with_state(progreso.clone());
    tokio::spawn(async move { axum::serve(anilist, rutas).await });

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("anime")).unwrap();
    let token = aw_servidor::generar_token().unwrap();
    let servicio = Servicio::abrir(Config {
        biblioteca: dir.path().join("anime"),
        escuchar: "127.0.0.1:0".into(),
        token: token.clone(),
        bd: dir.path().join("aw.db"),
        qbittorrent: ConfigQbit {
            url: "http://127.0.0.1:9".into(),
            ..ConfigQbit::default()
        },
        nekobt: Default::default(),
        seguridad: Default::default(),
        api_anilist: Some(api_anilist),
        nyaa: None,
    })
    .unwrap();
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", escucha.local_addr().unwrap());
    tokio::spawn(servicio.servir(escucha));
    let http = reqwest::Client::new();
    let visto = |episodio: u32| {
        http.post(format!("{base}/visto"))
            .bearer_auth(&token)
            .json(&json!({ "media_id": 7, "episodio": episodio }))
            .send()
    };

    // Sin sesión: no hay dónde anotarlo.
    let sesion: Option<SesionAnilist> = http
        .get(format!("{base}/anilist"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(sesion.is_none());
    assert_eq!(visto(5).await.unwrap().status(), StatusCode::CONFLICT);

    let r = http
        .put(format!("{base}/anilist"))
        .bearer_auth(&token)
        .json(&json!({ "token": "token-de-anilist" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.json::<SesionAnilist>().await.unwrap().usuario, "Prueba");

    assert_eq!(visto(0).await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert_eq!(visto(5).await.unwrap().status(), StatusCode::ACCEPTED);
    // Se anota en segundo plano.
    for _ in 0..50 {
        if *progreso.lock().unwrap() == 5 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*progreso.lock().unwrap(), 5);
    let sesion: Option<SesionAnilist> = http
        .get(format!("{base}/anilist"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sesion.unwrap().pendientes, 0);

    // La base de datos guarda el token de AniList: solo la puede leer el servicio.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = std::fs::metadata(dir.path().join("aw.db"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(modo & 0o077, 0, "{modo:o}");
    }
}
