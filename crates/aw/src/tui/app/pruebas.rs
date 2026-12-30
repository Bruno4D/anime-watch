//! Utilidades comunes de los tests de la interfaz.

use aw_comun::anilist::{Entrada, Estado, Media, Titulo};
use aw_comun::api::{Archivo, Biblioteca};
use aw_comun::nyaa::Resultado;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui_image::picker::Picker;

use super::App;
use crate::config::{Config, ConfigServidor, Sesion};

pub fn sesion() -> Sesion {
    Sesion {
        token: "x".into(),
        usuario_id: 1,
        usuario: "prueba".into(),
    }
}

/// App con esa configuración, sin nada cargado del disco. Las peticiones a AniList van a una
/// dirección que no responde.
pub fn app_con(config: Config) -> App {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut app = App::new(sesion(), config, tx, Picker::halfblocks());
    app.cliente = app.cliente.clone().con_api("http://127.0.0.1:9");
    app
}

/// Configuración con un servidor al que las peticiones no llegan.
pub fn config_con_servidor() -> Config {
    Config {
        servidor: Some(ConfigServidor {
            url: "http://127.0.0.1:9".into(),
            token: "t".into(),
        }),
        ..Default::default()
    }
}

pub fn pulsar(app: &mut App, codigo: KeyCode) {
    app.evento(Event::Key(codigo.into()));
}

/// Pulsa las letras de ese texto, una a una.
pub fn escribir(app: &mut App, texto: &str) {
    for c in texto.chars() {
        pulsar(app, KeyCode::Char(c));
    }
}

/// Pulsa Ctrl + esa letra.
pub fn pulsar_ctrl(app: &mut App, c: char) {
    app.evento(Event::Key(KeyEvent::new(
        KeyCode::Char(c),
        KeyModifiers::CONTROL,
    )));
}

/// Entrada «Viendo» sin progreso ni datos extra; los tests cambian lo que necesiten.
pub fn entrada(id: u64, titulo: &str) -> Entrada {
    Entrada {
        id,
        estado: Estado::Current,
        progreso: 0,
        puntuacion: 0.0,
        actualizado: 0,
        media: Media {
            id,
            titulo: Titulo {
                preferido: titulo.into(),
                romaji: None,
                english: None,
                native: None,
            },
            episodios: None,
            formato: None,
            emision: None,
            proximo: None,
            url: String::new(),
            synonyms: vec![],
            ..Default::default()
        },
    }
}

/// Archivo de la biblioteca sin identificar, con el análisis de su nombre.
pub fn archivo(ruta: &str) -> Archivo {
    let analisis = aw_comun::nombre::analizar(aw_comun::api::nombre_de(ruta));
    Archivo {
        ruta: ruta.into(),
        tamaño: 1,
        modificado: 0,
        episodio: analisis.episodio,
        analisis,
        media_id: None,
        titulo_anime: None,
        origen: None,
        ignorado: false,
        descargando: None,
        subs: None,
    }
}

/// Resultados de nyaa de ejemplo.
pub fn rss() -> Vec<Resultado> {
    aw_comun::nyaa::parsear_rss(include_str!(
        "../../../../aw-comun/tests/datos/nyaa_rss.xml"
    ))
}

/// Dibuja la interfaz en un terminal de prueba y devuelve lo que se ve.
pub fn pantalla(app: &mut App, ancho: u16, alto: u16) -> String {
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(ancho, alto)).unwrap();
    t.draw(|f| crate::tui::vista::dibujar(f, app)).unwrap();
    format!("{}", t.backend())
}

/// Archivo de 1 GiB ya vinculado a ese anime y episodio.
pub fn archivo_de(ruta: &str, media_id: u64, ep: u32) -> Archivo {
    Archivo {
        tamaño: 1_073_741_824,
        analisis: Default::default(),
        media_id: Some(media_id),
        episodio: Some(ep),
        ..archivo(ruta)
    }
}

/// La biblioteca con esos archivos, tal como la manda el servidor.
pub fn biblioteca(archivos: Vec<Archivo>) -> Biblioteca {
    Biblioteca {
        archivos,
        emparejando: 0,
        ffprobe: Some(true),
        seguimientos: vec![],
        terminados: vec![],
        qbit_interfaz_web: true,
        espacio: None,
        totales: Default::default(),
        compilacion: Some(aw_servidor::compilacion()),
    }
}

/// App con servidor configurado (las peticiones no llegan a hacerse) y un anime, «Serie»
/// (id 7, finalizado, visto hasta el 2), con los episodios 1-3 en el servidor.
pub fn app_con_servidor() -> App {
    let mut app = app_con(config_con_servidor());
    let mut e = entrada(7, "Serie");
    e.media.emision = Some("FINISHED".into());
    e.progreso = 2;
    app.mi_lista.entradas = vec![e];
    app.lista.tabla.select(Some(0));
    app.archivos = vec![
        archivo_de("Serie/01.mkv", 7, 1),
        archivo_de("Serie/02.mkv", 7, 2),
        archivo_de("Serie/03.mkv", 7, 3),
        archivo_de("Otra/01.mkv", 8, 1),
    ];
    app
}
