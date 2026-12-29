//! Vincular, usar y revocar dispositivos contra el servidor de verdad (en un puerto local).

use aw_comun::api::{CodigoVinculacion, Dispositivo, Vinculado};
use aw_servidor::{Config, ConfigQbit, Servicio};
use reqwest::StatusCode;
use serde_json::json;

struct Prueba {
    _dir: tempfile::TempDir,
    base: String,
    maestro: String,
    http: reqwest::Client,
}

impl Prueba {
    async fn nueva() -> Prueba {
        let dir = tempfile::tempdir().unwrap();
        let biblioteca = dir.path().join("anime");
        std::fs::create_dir_all(&biblioteca).unwrap();
        let maestro = aw_servidor::generar_token().unwrap();
        let servicio = Servicio::abrir(Config {
            biblioteca,
            escuchar: "127.0.0.1:0".into(),
            token: maestro.clone(),
            bd: dir.path().join("aw.db"),
            // Nadie escucha ahí: qBittorrent no hace falta para esto.
            qbittorrent: ConfigQbit {
                url: "http://127.0.0.1:9".into(),
                ..ConfigQbit::default()
            },
            nekobt: Default::default(),
            seguridad: Default::default(),
            api_anilist: None,
            nyaa: None,
        })
        .unwrap();
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/api", escucha.local_addr().unwrap());
        tokio::spawn(servicio.servir(escucha));
        Prueba {
            _dir: dir,
            base,
            maestro,
            http: reqwest::Client::new(),
        }
    }

    async fn get(&self, ruta: &str, token: &str) -> reqwest::Response {
        let url = format!("{}{ruta}", self.base);
        self.http.get(url).bearer_auth(token).send().await.unwrap()
    }

    async fn codigo(&self, token: &str) -> String {
        let url = format!("{}/dispositivos/codigo", self.base);
        let r = self.http.post(url).bearer_auth(token).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        r.json::<CodigoVinculacion>().await.unwrap().codigo
    }

    async fn vincular(&self, codigo: &str, nombre: &str) -> reqwest::Response {
        let url = format!("{}/dispositivos/vincular", self.base);
        let cuerpo = json!({ "codigo": codigo, "nombre": nombre });
        self.http.post(url).json(&cuerpo).send().await.unwrap()
    }
}

#[tokio::test]
async fn vincular_usar_y_revocar() {
    let p = Prueba::nueva().await;

    // Sin token no se puede pedir un código.
    let r = p
        .http
        .post(format!("{}/dispositivos/codigo", p.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

    let codigo = p.codigo(&p.maestro).await;
    // Un nombre vacío no gasta el código.
    assert_eq!(
        p.vincular(&codigo, "  ").await.status(),
        StatusCode::BAD_REQUEST
    );
    let r = p.vincular(&codigo, "PC de prueba").await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: Vinculado = r.json().await.unwrap();
    // El código ya está gastado.
    assert_eq!(
        p.vincular(&codigo, "Otro").await.status(),
        StatusCode::FORBIDDEN
    );

    // El token del dispositivo sirve para la API y para pedir más códigos.
    assert_eq!(p.get("/estado", &v.token).await.status(), StatusCode::OK);
    let lista: Vec<Dispositivo> = p.get("/dispositivos", &v.token).await.json().await.unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].nombre, "PC de prueba");
    assert!(lista[0].actual);
    let segundo: Vinculado = p
        .vincular(&p.codigo(&v.token).await, "Navegador")
        .await
        .json()
        .await
        .unwrap();

    // Revocar uno no afecta al otro ni al maestro.
    let r = p
        .http
        .delete(format!("{}/dispositivos/{}", p.base, v.id))
        .bearer_auth(&p.maestro)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        p.get("/estado", &v.token).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        p.get("/estado", &segundo.token).await.status(),
        StatusCode::OK
    );
    assert_eq!(p.get("/estado", &p.maestro).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn adivinar_codigos_los_anula() {
    let p = Prueba::nueva().await;
    let codigo = p.codigo(&p.maestro).await;
    for _ in 0..10 {
        assert_eq!(
            p.vincular("ZZZZ-ZZZZ", "Intruso").await.status(),
            StatusCode::FORBIDDEN
        );
    }
    // El bueno ya no vale: hay que pedir otro.
    assert_eq!(
        p.vincular(&codigo, "PC").await.status(),
        StatusCode::FORBIDDEN
    );
    let nuevo = p.codigo(&p.maestro).await;
    assert_eq!(p.vincular(&nuevo, "PC").await.status(), StatusCode::OK);
}

#[tokio::test]
async fn tokens_falsos_no_entran() {
    let p = Prueba::nueva().await;
    let falso = format!("awd_{}", "0".repeat(64));
    for t in [falso.as_str(), "awd_", "", "Bearer"] {
        assert_eq!(p.get("/estado", t).await.status(), StatusCode::UNAUTHORIZED);
    }
}

/// Enlaces firmados (para VLC y otros reproductores que no mandan el token).
#[tokio::test]
async fn enlaces_firmados_a_un_video() {
    let p = Prueba::nueva().await;
    let carpeta = p._dir.path().join("anime").join("Serie Rara");
    std::fs::create_dir_all(&carpeta).unwrap();
    std::fs::write(carpeta.join("[G] Serie Rara - 01.mkv"), b"0123456789").unwrap();
    std::fs::write(carpeta.join("[G] Serie Rara - 02.mkv"), b"otro").unwrap();
    let r = p
        .http
        .post(format!("{}/escanear", p.base))
        .bearer_auth(&p.maestro)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    let raiz = p.base.trim_end_matches("/api").to_string();

    let codigo = p.codigo(&p.maestro).await;
    let disp: Vinculado = p.vincular(&codigo, "VLC").await.json().await.unwrap();
    let pedir = |ruta: &str| {
        p.http
            .post(format!("{}/enlace", p.base))
            .bearer_auth(&disp.token)
            .json(&json!({ "ruta": ruta }))
            .send()
    };
    assert_eq!(
        pedir("Serie Rara/no existe.mkv").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let r: serde_json::Value = pedir("Serie Rara/[G] Serie Rara - 01.mkv")
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let url = r["url"].as_str().unwrap().to_string();
    assert!(
        url.starts_with("/ver/Serie%20Rara/") && url.contains("firma="),
        "{url}"
    );
    assert!(!url.contains(&disp.token));

    // Sin token, con rangos (como piden los reproductores).
    let r = p
        .http
        .get(format!("{raiz}{url}"))
        .header("range", "bytes=2-5")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.text().await.unwrap(), "2345");

    // La misma firma no vale para otro archivo, ni tocada.
    let otro = url.replace("-%2001.mkv", "-%2002.mkv");
    assert_ne!(otro, url);
    let r = p.http.get(format!("{raiz}{otro}")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let tocada = url.replace("quien=", "quien=9");
    let r = p.http.get(format!("{raiz}{tocada}")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    // Ni para la API.
    let q = url.split_once('?').unwrap().1;
    let r = p
        .http
        .get(format!("{}/dispositivos?{q}", p.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

    // Quitar el dispositivo anula sus enlaces.
    let r = p
        .http
        .delete(format!("{}/dispositivos/{}", p.base, disp.id))
        .bearer_auth(&p.maestro)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let r = p.http.get(format!("{raiz}{url}")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}
