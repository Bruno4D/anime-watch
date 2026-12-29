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
            api_anilist: None,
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
