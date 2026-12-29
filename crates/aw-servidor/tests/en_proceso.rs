//! El servicio arrancado dentro de otro proceso (como hace `aw` en modo local).

use aw_comun::api::Biblioteca;
use aw_servidor::{Config, ConfigQbit, Servicio};

#[tokio::test]
async fn sirve_la_biblioteca_en_un_puerto_local() {
    let dir = tempfile::tempdir().unwrap();
    let biblioteca = dir.path().join("anime");
    std::fs::create_dir_all(biblioteca.join("Serie")).unwrap();
    std::fs::write(
        biblioteca.join("Serie/[Grupo] Serie - 01 [1080p].mkv"),
        b"x",
    )
    .unwrap();
    let token = aw_servidor::generar_token().unwrap();
    let servicio = Servicio::abrir(Config {
        biblioteca,
        escuchar: "127.0.0.1:0".into(),
        token: token.clone(),
        // Carpeta que aún no existe: se crea.
        bd: dir.path().join("datos/aw.db"),
        qbittorrent: ConfigQbit::default(),
        nekobt: Default::default(),
        seguridad: Default::default(),
        api_anilist: None,
        nyaa: None,
    })
    .unwrap();
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/biblioteca", escucha.local_addr().unwrap());
    tokio::spawn(servicio.servir(escucha));

    let http = reqwest::Client::new();
    let sin_token = http.get(&url).send().await.unwrap();
    assert_eq!(sin_token.status(), reqwest::StatusCode::UNAUTHORIZED);
    let b: Biblioteca = http
        .get(&url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(b.archivos.len(), 1);
    assert_eq!(b.archivos[0].ruta, "Serie/[Grupo] Serie - 01 [1080p].mkv");
    // El espacio del disco de la biblioteca.
    let e = b.espacio.expect("sin espacio");
    assert!(e.total > 0 && e.libre <= e.total, "{e:?}");
}
