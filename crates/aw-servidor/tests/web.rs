//! La web: entrar con un código, la cookie, la protección contra otras webs y lo que se ve.

use std::sync::{Arc, Mutex};

use aw_servidor::{Config, ConfigQbit, Servicio};
use axum::{Json, Router, extract::State, routing::post};
use reqwest::{StatusCode, header};
use serde_json::{Value, json};

type Progreso = Arc<Mutex<u32>>;

/// AniList simulado: tú, y en tu lista el anime 7 (viendo, 12 eps) y el 8 (completado).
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
    let entrada = |id: u64, estado: &str, progreso: u32| {
        json!({
            "id": id, "status": estado, "progress": progreso, "score": 0, "updatedAt": id,
            "media": { "id": id, "episodes": 12, "siteUrl": "",
                "title": { "userPreferred": format!("Serie {id}") } }
        })
    };
    let siete = entrada(7, "CURRENT", *progreso.lock().unwrap());
    Json(if query.contains("MediaListCollection") {
        // Como AniList: con `status_in`, solo esos estados.
        let estados = p["variables"]["s"].as_array().cloned();
        let entradas: Vec<Value> = [siete, entrada(8, "COMPLETED", 12)]
            .into_iter()
            .filter(|e| estados.as_ref().is_none_or(|s| s.contains(&e["status"])))
            .collect();
        json!({ "data": { "MediaListCollection": { "lists": [{ "entries": entradas }] } } })
    } else if query.contains("SaveMediaListEntry") {
        json!({ "data": { "SaveMediaListEntry": siete } })
    } else {
        json!({ "data": { "MediaList": siete } })
    })
}

struct Prueba {
    base: String,
    token: String,
    progreso: Progreso,
    _dir: tempfile::TempDir,
}

async fn arrancar() -> Prueba {
    let progreso: Progreso = Arc::new(Mutex::new(3));
    let anilist = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_anilist = format!("http://{}/", anilist.local_addr().unwrap());
    let rutas = Router::new()
        .route("/", post(graphql))
        .with_state(progreso.clone());
    tokio::spawn(async move { axum::serve(anilist, rutas).await });

    let dir = tempfile::tempdir().unwrap();
    let biblioteca = dir.path().join("anime");
    std::fs::create_dir_all(&biblioteca).unwrap();
    let token = aw_servidor::generar_token().unwrap();
    let servicio = Servicio::abrir(Config {
        biblioteca,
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
    let base = format!("http://{}", escucha.local_addr().unwrap());
    tokio::spawn(servicio.servir(escucha));
    Prueba {
        base,
        token,
        progreso,
        _dir: dir,
    }
}

impl Prueba {
    async fn codigo(&self) -> String {
        let r: Value = reqwest::Client::new()
            .post(format!("{}/api/dispositivos/codigo", self.base))
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        r["codigo"].as_str().unwrap().to_string()
    }
}

#[tokio::test]
async fn entrar_y_usar_la_web() {
    let p = arrancar().await;
    let http = reqwest::Client::new();

    // La página se sirve sin token, con sus cabeceras de seguridad.
    let r = http.get(format!("{}/", p.base)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let csp = r.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert_eq!(r.headers()[header::X_FRAME_OPTIONS], "DENY");
    for ruta in ["/web/app.js", "/web/app.css", "/web/icono.svg"] {
        let r = http.get(format!("{}{ruta}", p.base)).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{ruta}");
    }
    // Pero los datos no.
    let r = http
        .get(format!("{}/api/web/inicio", p.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

    // Entrar desde otra web no vale, aunque el código sea bueno (y no se gasta).
    let codigo = p.codigo().await;
    let entrar = |sitio: &'static str, codigo: String| {
        http.post(format!("{}/web/entrar", p.base))
            .header("sec-fetch-site", sitio)
            .header(
                header::USER_AGENT,
                "Mozilla/5.0 (Windows NT 10.0) Firefox/140.0",
            )
            .json(&json!({ "codigo": codigo }))
            .send()
    };
    let r = entrar("cross-site", codigo.clone()).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = entrar("same-origin", "AAAA-AAAA".into()).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = entrar("same-origin", codigo).await.unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let galleta = r.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    for atributo in ["HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(galleta.contains(atributo), "{galleta}");
    }
    let galleta = galleta.split(';').next().unwrap().to_string();
    assert!(galleta.starts_with("aw=awd_"), "{galleta}");

    let con_galleta = |metodo: reqwest::Method, ruta: &str| {
        http.request(metodo, format!("{}{ruta}", p.base))
            .header(header::COOKIE, &galleta)
    };
    let dispositivos: Value = con_galleta(reqwest::Method::GET, "/api/dispositivos")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dispositivos[0]["nombre"], "Navegador (Firefox en Windows)");
    assert_eq!(dispositivos[0]["actual"], true);

    // Con la cookie, lo que cambia algo solo desde la propia página.
    let r = con_galleta(reqwest::Method::POST, "/api/dispositivos/codigo")
        .header("sec-fetch-site", "cross-site")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = con_galleta(reqwest::Method::POST, "/api/dispositivos/codigo")
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.status(),
        StatusCode::FORBIDDEN,
        "sin Sec-Fetch-Site ni Origin"
    );
    let mismo = |m, ruta| con_galleta(m, ruta).header("sec-fetch-site", "same-origin");

    // Sin sesión de AniList en el servidor, «viendo» lo dice; con ella, la lista.
    let r = mismo(reqwest::Method::GET, "/api/web/viendo")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let r = mismo(reqwest::Method::PUT, "/api/anilist")
        .json(&json!({ "token": "token-de-anilist" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let viendo: Value = mismo(reqwest::Method::GET, "/api/web/viendo")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let viendo = viendo.as_array().unwrap();
    assert_eq!(viendo.len(), 1, "el completado no se pide: {viendo:?}");
    assert_eq!(viendo[0]["media_id"], 7);
    assert_eq!(viendo[0]["progreso"], 3);
    assert_eq!(viendo[0]["descargados"], json!([]));

    let r: Value = mismo(reqwest::Method::POST, "/api/web/progreso")
        .json(&json!({ "media_id": 7, "progreso": 4 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["progreso"], 4);
    assert_eq!(*p.progreso.lock().unwrap(), 4);
    // Una página vieja: ya no va por el 3, así que no se toca nada y se dice por dónde va.
    let r: Value = mismo(reqwest::Method::POST, "/api/web/progreso")
        .json(&json!({ "media_id": 7, "progreso": 2, "desde": 3 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(r["progreso"], 4);
    let r = mismo(reqwest::Method::POST, "/api/web/progreso")
        .json(&json!({ "media_id": 7, "progreso": -1 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    let r = mismo(reqwest::Method::POST, "/api/web/nota")
        .json(&json!({ "media_id": 7, "nota": 8.5 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = mismo(reqwest::Method::POST, "/api/web/nota")
        .json(&json!({ "media_id": 7, "nota": 11 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    // Salir revoca este navegador.
    let r = mismo(reqwest::Method::POST, "/api/web/salir")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    assert!(
        r.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let r = con_galleta(reqwest::Method::GET, "/api/dispositivos")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}
