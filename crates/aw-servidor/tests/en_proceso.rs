//! El servicio arrancado dentro de otro proceso (como hace `aw` en modo local).

use aw_comun::api::{Alcance, Biblioteca, ResultadoVincular, Vincular};
use aw_servidor::{Config, ConfigQbit, Servicio};
use reqwest::StatusCode;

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
        // Nadie escucha ahí.
        api_anilist: Some("http://127.0.0.1:9".into()),
        nyaa: Some("http://127.0.0.1:9".into()),
    })
    .unwrap();
    let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", escucha.local_addr().unwrap());
    let url = format!("{api}/biblioteca");
    tokio::spawn(servicio.servir(escucha));

    let http = reqwest::Client::new();
    let sin_token = http.get(&url).send().await.unwrap();
    assert_eq!(sin_token.status(), StatusCode::UNAUTHORIZED);
    let biblioteca = async || -> Biblioteca {
        let r = http.get(&url).bearer_auth(&token).send().await.unwrap();
        r.json().await.unwrap()
    };
    let b = biblioteca().await;
    assert_eq!(b.archivos.len(), 1);
    assert_eq!(b.archivos[0].ruta, "Serie/[Grupo] Serie - 01 [1080p].mkv");
    // El espacio del disco de la biblioteca.
    let e = b.espacio.expect("sin espacio");
    assert!(e.total > 0 && e.libre <= e.total, "{e:?}");
    // De qué código es, para saber si es de antes que el `aw` que le pregunta.
    let c = b.compilacion.expect("no dice de qué código es");
    assert_eq!(c, aw_servidor::compilacion());
    assert!(c.huella.len() == 16 && c.fecha > 1_798_000_000, "{c:?}");

    // Buscar solo en nekoBT sin su clave no acaba en nyaa: se dice lo que falta.
    let buscar = format!("{api}/nekobt/buscar?q=lara&sub_lang=es-es");
    let r = http.get(buscar).bearer_auth(&token).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(r.text().await.unwrap().contains("[nekobt]"));

    // Al vincular se dice cuántos han cambiado.
    let vincular = async |ruta: &str| {
        let v = Vincular {
            ruta: ruta.into(),
            alcance: Alcance::Titulo,
            media_id: Some(7),
            titulo_anime: Some("Serie".into()),
            desfase: 0,
        };
        let peticion = http.post(format!("{api}/vincular")).bearer_auth(&token);
        peticion.json(&v).send().await.unwrap()
    };
    let r = vincular(&b.archivos[0].ruta).await;
    let hecho = ResultadoVincular {
        cambiados: 1,
        aparte: 0,
    };
    assert_eq!(r.json::<ResultadoVincular>().await.unwrap(), hecho);
    assert_eq!(biblioteca().await.archivos[0].media_id, Some(7));
    let r = vincular("Serie/no está.mkv").await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}
