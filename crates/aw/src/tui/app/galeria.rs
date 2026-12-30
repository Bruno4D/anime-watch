//! Todas las pantallas y ventanas, con datos de ejemplo: se dibujan a varios tamaños para
//! comprobar que ninguno rompe nada. Con `AW_VER=/una/carpeta` se guarda lo dibujado, para verlo
//! en un terminal al menos igual de grande: `cat /una/carpeta/lista-120.txt`.

use aw_comun::anilist::{
    Catalogo, Etiqueta, EtiquetaCatalogo, Programado, ProximoEpisodio, Temporada, Tramo,
};
use aw_comun::api::{Espacio, Motivo, Movimiento, Origen};
use aw_comun::subs::{Comprobacion, Ingles, Subs};
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::buffer::Buffer;

use super::pruebas::{app_con, archivo_de, config_con_servidor, entrada, escribir, pulsar};
use super::*;

const DIA: i64 = 86400;

fn anime(
    id: u64,
    titulo: &str,
    estado: Estado,
    (progreso, episodios): (u32, Option<u32>),
    emision: &str,
    proximo: Option<(u32, i64)>,
) -> Entrada {
    let mut e = entrada(id, titulo);
    e.estado = estado;
    e.progreso = progreso;
    e.actualizado = aw_comun::ahora() - id as i64 * DIA;
    let m = &mut e.media;
    m.titulo.romaji = Some(titulo.into());
    m.episodios = episodios;
    m.formato = Some("TV".into());
    m.emision = Some(emision.into());
    m.nota_media = Some(70 + id as u32 % 20);
    m.temporada = Some(Temporada::Fall);
    m.año = Some(2026);
    m.generos = vec!["Action".into(), "Fantasy".into()];
    m.proximo = proximo.map(|(episodio, faltan)| ProximoEpisodio {
        episodio,
        emision: aw_comun::ahora() + faltan,
    });
    e
}

fn mi_lista() -> Vec<Entrada> {
    use Estado::*;
    let mut v = vec![
        anime(
            154587,
            "Sousou no Frieren",
            Current,
            (6, Some(28)),
            "FINISHED",
            None,
        ),
        anime(
            2,
            "Dandadan 3rd Season",
            Current,
            (7, Some(12)),
            "RELEASING",
            Some((10, 2 * DIA + 11000)),
        ),
        anime(
            3,
            "Kusuriya no Hitorigoto 3rd Season",
            Current,
            (9, Some(24)),
            "RELEASING",
            Some((10, 5 * DIA + 3000)),
        ),
        anime(
            4,
            "Cowboy Bebop",
            Repeating,
            (3, Some(26)),
            "FINISHED",
            None,
        ),
        anime(
            5,
            "Tensei Shitara Dai Nana Ouji Datta node, Kimama ni Majutsu wo Kiwamemasu 2nd Season",
            Current,
            (11, Some(12)),
            "RELEASING",
            Some((12, 7200)),
        ),
        anime(
            6,
            "One Piece",
            Current,
            (1141, None),
            "RELEASING",
            Some((1150, 4 * DIA + 40000)),
        ),
        anime(
            7,
            "Sayonara Lara",
            Current,
            (0, Some(13)),
            "NOT_YET_RELEASED",
            Some((1, 12 * DIA)),
        ),
        anime(
            8,
            "Chainsaw Man: Rezeロ-hen",
            Current,
            (0, Some(1)),
            "FINISHED",
            None,
        ),
        anime(
            9,
            "Hunter x Hunter (2011)",
            Paused,
            (88, Some(148)),
            "FINISHED",
            None,
        ),
        anime(
            10,
            "Mushishi Zoku Shou",
            Planning,
            (0, Some(10)),
            "FINISHED",
            None,
        ),
        anime(
            11,
            "Vinland Saga Season 3",
            Planning,
            (0, None),
            "NOT_YET_RELEASED",
            None,
        ),
        anime(
            12,
            "Steins;Gate",
            Completed,
            (24, Some(24)),
            "FINISHED",
            None,
        ),
        anime(
            13,
            "Boku no Hero Academia",
            Dropped,
            (20, Some(25)),
            "CANCELLED",
            None,
        ),
    ];
    for (i, nota) in [(0, 95.0), (3, 100.0), (5, 70.0), (11, 90.0), (12, 45.0)] {
        v[i].puntuacion = nota;
    }
    v[7].media.formato = Some("MOVIE".into());
    v[0].media.titulo.english = Some("Frieren: Beyond Journey's End".into());
    v[0].media.etiquetas = vec![Etiqueta {
        name: "Elf".into(),
        rank: Some(90),
        spoiler: false,
    }];
    v
}

fn subs(subs: Subs, confirmado: bool) -> Comprobacion {
    Comprobacion {
        subs,
        confirmado,
        detalle: vec![],
        cabecera: confirmado,
        ingles: Ingles::Si,
    }
}

fn biblioteca() -> Vec<Archivo> {
    let titulo = |mut a: Archivo, t: &str, hace: i64| {
        a.titulo_anime = Some(t.into());
        a.modificado = aw_comun::ahora() - hace;
        a.origen = Some(Origen::Automatico);
        a.analisis = aw_comun::nombre::analizar(aw_comun::api::nombre_de(&a.ruta));
        a
    };
    let mut v = Vec::new();
    for ep in 5..=9 {
        let ruta = format!(
            "Sousou no Frieren/[SubsPlease] Sousou no Frieren - {ep:02} (1080p) [8C2A5F11].mkv"
        );
        v.push(titulo(
            archivo_de(&ruta, 154587, ep),
            "Sousou no Frieren",
            DIA * i64::from(ep),
        ));
    }
    for ep in [8, 9] {
        let ruta = format!(
            "Dandadan 3rd Season/[Erai-raws] Dandadan 3rd Season - {ep:02} [1080p CR WEB-DL AVC AAC][MultiSub][A1B2C3D4].mkv"
        );
        v.push(titulo(
            archivo_de(&ruta, 2, ep),
            "Dandadan 3rd Season",
            3600 * i64::from(ep),
        ));
    }
    v[0].subs = Some(subs(Subs::Castellano, true));
    v[5].subs = Some(subs(Subs::Castellano, true));
    v[6].subs = Some(subs(Subs::Latino, true));
    let mut raro =
        pruebas::archivo("descargas/Violet.Evergarden.S01E03.1080p.BluRay.x265-iAHD.mkv");
    raro.modificado = aw_comun::ahora() - 40 * DIA;
    raro.tamaño = 734_003_200;
    let mut bajando =
        pruebas::archivo("One Piece/[Erai-raws] One Piece - 1149 [1080p][MultiSub].mkv");
    bajando.descargando = Some(0.42);
    bajando.modificado = aw_comun::ahora() - 300;
    let mut extra = pruebas::archivo("Sousou no Frieren/Extras/NCOP 01.mkv");
    extra.ignorado = true;
    extra.modificado = aw_comun::ahora() - 20 * DIA;
    v.extend([raro, bajando, extra]);
    v
}

fn torrents() -> Vec<nyaa::Resultado> {
    let base = pruebas::rss().remove(0);
    let uno = |id: u64, titulo: &str, s: Comprobacion, dias: i64, seeders: u32| nyaa::Resultado {
        id,
        titulo: titulo.into(),
        analisis: aw_comun::nombre::analizar(titulo),
        comprobacion: s,
        fecha: aw_comun::ahora() - dias * 7000,
        seeders,
        leechers: seeders / 7,
        tamaño: 1_400_000_000 + id * 7_000_000,
        fuente: if id.is_multiple_of(3) {
            nyaa::Fuente::Nyaa
        } else {
            nyaa::Fuente::Nekobt
        },
        trusted: id.is_multiple_of(2),
        remake: false,
        anilist: None,
        ..base.clone()
    };
    vec![
        uno(
            1,
            "[Erai-raws] Dandadan 3rd Season - 08 [1080p CR WEB-DL AVC AAC][MultiSub][5A2B3C4D]",
            subs(Subs::Castellano, true),
            1,
            912,
        ),
        uno(
            2,
            "[SubsPlease] Dandadan 3rd Season - 08 (1080p) [ABCD1234].mkv",
            subs(Subs::No, false),
            2,
            2340,
        ),
        uno(
            3,
            "[Judas] Dandadan S03E08 [1080p][HEVC x265 10bit][Multi-Subs] (Weekly)",
            subs(Subs::Probable, false),
            3,
            310,
        ),
        uno(
            4,
            "[ToonsHub] DAN DA DAN S03E08 1080p NF WEB-DL DUAL AAC2.0 H.264 (Multi-Audio, Multi-Subs)",
            subs(Subs::Espanol, true),
            5,
            120,
        ),
        uno(
            5,
            "[Erai-raws] Sousou no Frieren - 01 ~ 28 [1080p][Multiple Subtitle] [ENG][POR-BR][SPA-LA][SPA]",
            subs(Subs::Castellano, false),
            40,
            87,
        ),
        uno(
            6,
            "[Anime Time] One Piece - 1149 [1080p][HEVC 10bit x265][AAC][Eng Sub]",
            subs(Subs::Latino, true),
            9,
            45,
        ),
        uno(
            7,
            "Violet Evergarden (2018) [BDRip 1920x1080 x264 FLAC]",
            subs(Subs::Desconocido, false),
            300,
            3,
        ),
    ]
}

fn resultados() -> Vec<ResultadoBusqueda> {
    let uno =
        |id: u64, titulo: &str, format: &str, eps: Option<u32>, status: &str, nota: Option<u32>| {
            ResultadoBusqueda {
                id,
                titulo: anilist::Titulo {
                    preferido: titulo.into(),
                    romaji: Some(titulo.into()),
                    english: Some(format!("{titulo} (EN)")),
                    native: None,
                },
                synonyms: vec![],
                format: Some(format.into()),
                episodes: eps,
                season_year: (id != 23).then_some(2026),
                status: Some(status.into()),
                nota_media: nota,
            }
        };
    vec![
        uno(
            154587,
            "Sousou no Frieren",
            "TV",
            Some(28),
            "FINISHED",
            Some(91),
        ),
        uno(
            2,
            "Dandadan 3rd Season",
            "TV",
            Some(12),
            "RELEASING",
            Some(83),
        ),
        uno(
            21,
            "Yano-kun no Futsuu no Hibi",
            "TV",
            Some(12),
            "RELEASING",
            Some(71),
        ),
        uno(
            22,
            "Kimetsu no Yaiba: Mugen Jou-hen Movie 2 - Akaza Sairai",
            "MOVIE",
            Some(1),
            "NOT_YET_RELEASED",
            None,
        ),
        uno(
            23,
            "Made in Abyss: Mezameru Shinpi",
            "TV",
            None,
            "NOT_YET_RELEASED",
            None,
        ),
        uno(
            24,
            "Ganbare! Nakamura-kun!!",
            "TV",
            Some(13),
            "HIATUS",
            Some(64),
        ),
        uno(12, "Steins;Gate", "TV", Some(24), "FINISHED", Some(90)),
    ]
}

/// Lo de esta semana.
fn emisiones(app: &App) -> Vec<Programado> {
    let semana = app.calendario.rango();
    [
        (154587, 7, 0),
        (2, 8, 1),
        (3, 9, 2),
        (5, 12, 4),
        (6, 1150, 6),
        (7, 1, 6),
    ]
    .into_iter()
    .map(|(media_id, episodio, dia)| Programado {
        media_id,
        episodio,
        emision: semana.desde + dia * DIA + 17 * 3600 + media_id as i64 % 7 * 1800,
    })
    .collect()
}

/// Llega la respuesta a la última búsqueda de torrents, y lo que dice la página de cada uno.
fn llegan_torrents(app: &mut App) {
    app.nyaa_recibido(app.busquedas, Ok(torrents()));
    for r in torrents() {
        app.comprobado_recibido(r.id, Ok(None));
    }
}

/// Algunos de los géneros y etiquetas de AniList.
fn catalogo() -> Catalogo {
    let etiqueta = |(nombre, categoria): (&str, &str)| EtiquetaCatalogo {
        name: nombre.into(),
        category: Some(categoria.into()),
        adulta: false,
    };
    let generos = [
        "Action",
        "Adventure",
        "Comedy",
        "Drama",
        "Fantasy",
        "Romance",
    ];
    let etiquetas = [
        ("Afterlife", "Setting-Universe"),
        ("Cold War", "Theme-Action"),
        ("Isekai", "Theme-Fantasy"),
        ("Male Protagonist", "Cast-Main Cast"),
        ("Otaku Culture", "Theme-Other"),
        ("Software Development", "Theme-Other"),
        ("Time Manipulation", "Theme-Sci-Fi"),
        ("War", "Theme-Action"),
    ];
    Catalogo {
        generos: generos.map(String::from).into(),
        etiquetas: etiquetas.map(etiqueta).into(),
    }
}

/// App con de todo, en esa sección.
fn app(seccion: Seccion) -> App {
    let mut config = config_con_servidor();
    config.descargas.grupos_preferidos = vec!["Erai-raws".into(), "SubsPlease".into()];
    let mut app = app_con(config);
    app.mi_lista.entradas = mi_lista();
    app.descargados = servidor::agrupar(&biblioteca(), Default::default());
    app.archivos = biblioteca();
    app.estado_servidor = EstadoServidor::Conectado;
    app.espacio = Some(Espacio {
        libre: 212 << 30,
        total: 931 << 30,
    });
    app.ffprobe = Some(true);
    let ficha: Ficha =
        serde_json::from_str(include_str!("../../../tests/ficha_frieren.json")).unwrap();
    app.fichas.insert(ficha.id, Carga::Lista(ficha));
    let imagen = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(230, 325, |x, y| {
        image::Rgb([40 + (x / 2) as u8, 60 + (y / 3) as u8, 120])
    }));
    app.portadas.insert(
        154587,
        Carga::Lista(Portada {
            imagen,
            protocolo: None,
        }),
    );
    app.buscar_torrents();
    llegan_torrents(&mut app);
    app.torrents.descargas = vec![Descarga {
        hash: "a".into(),
        nombre: "[Erai-raws] One Piece - 1149 [1080p][MultiSub].mkv".into(),
        progreso: 0.42,
        velocidad: 5_200_000,
        eta: Some(260),
        estado: "downloading".into(),
        tamaño: 1_400_000_000,
        añadido: 0,
    }];
    app.lanzar_busqueda();
    let pagina = anilist::PaginaBusqueda {
        resultados: resultados(),
        hay_mas: true,
    };
    app.busqueda_recibida(app.busquedas, 1, Ok(pagina));
    app.pedir_calendario();
    app.calendario_recibido(app.busquedas, Ok(emisiones(&app)));
    app.buscar.catalogo = Some(Carga::Lista(catalogo()));
    let seguido = |media_id, titulo: &str, grupo: &str, pausado| Seguimiento {
        media_id,
        titulo_anime: titulo.into(),
        consulta: titulo.into(),
        titulo_torrent: titulo.into(),
        temporada: None,
        grupo: grupo.into(),
        resolucion: Some("1080p".into()),
        desde_episodio: 8,
        descargados: vec![8, 9],
        revisado: Some(aw_comun::ahora() - 400),
        estado: Some(aw_comun::api::EstadoRevision::Revisado {
            descargando: vec![],
            sin_castellano: if pausado {
                vec![]
            } else {
                vec![(10, Subs::Latino)]
            },
            rechazados: vec![],
        }),
        subs: Default::default(),
        pausado,
    };
    app.seguimientos = vec![
        seguido(2, "Dandadan 3rd Season", "Erai-raws", false),
        seguido(6, "One Piece", "Erai-raws", true),
    ];
    app.seccion = seccion;
    for s in Seccion::TODAS {
        app.primera_fila(s);
    }
    app
}

/// Todas las pantallas: su nombre, la sección y lo que se pulsa para llegar.
fn escenas() -> Vec<(&'static str, App)> {
    use KeyCode::*;
    use Seccion::*;
    let con = |s: Seccion, teclas: &[KeyCode]| {
        let mut app = app(s);
        for &t in teclas {
            pulsar(&mut app, t);
        }
        app
    };
    let buscando = |s: Seccion, texto: &str| {
        let mut app = con(s, &[Char('/')]);
        escribir(&mut app, texto);
        app
    };
    let buscado = |s: Seccion, texto: &str| {
        let mut app = buscando(s, texto);
        pulsar(&mut app, Enter);
        app
    };
    let mut v = vec![
        ("lista", con(Lista, &[Down])),
        ("lista-todos", con(Lista, &[Char('6'), Down, Down])),
        ("lista-buscando", buscando(Lista, "season")),
        ("lista-buscado", buscado(Lista, "season")),
        ("lista-nada", buscado(Lista, "xyz")),
        ("lista-estado", con(Lista, &[Down, Char('e')])),
        ("lista-orden", con(Lista, &[Char('o')])),
        ("lista-nota", con(Lista, &[Down, Char('s')])),
        (
            "lista-episodios",
            con(Lista, &[End, Up, Char('v'), Char(' ')]),
        ),
        ("lista-borrar", con(Lista, &[End, Up, Char('X')])),
        ("lista-filtros", con(Lista, &[Char('f')])),
        ("ayuda-lista", con(Lista, &[Char('?')])),
        ("ficha", con(Lista, &[End, Up, Enter])),
        ("ficha-ayuda", con(Lista, &[End, Up, Enter, Char('?')])),
        ("biblioteca", con(Biblioteca, &[])),
        (
            "biblioteca-todos",
            con(
                Biblioteca,
                &[Char('2'), Down, Char(' '), Down, Down, Char(' ')],
            ),
        ),
        ("biblioteca-buscando", buscando(Biblioteca, "frieren")),
        ("biblioteca-orden", con(Biblioteca, &[Char('o')])),
        ("biblioteca-vincular", con(Biblioteca, &[Enter])),
        (
            "biblioteca-alcance",
            con(Biblioteca, &[Char('2'), Enter, Enter]),
        ),
        (
            "biblioteca-borrar",
            con(Biblioteca, &[Char('2'), Char('d')]),
        ),
        ("ayuda-biblioteca", con(Biblioteca, &[Char('?')])),
        ("torrents", con(Torrents, &[])),
        ("torrents-buscando", buscando(Torrents, "sayonara lara")),
        ("torrents-orden", con(Torrents, &[Char('o')])),
        ("torrents-descargar", con(Torrents, &[Enter])),
        ("torrents-filtros", con(Torrents, &[Char('f')])),
        (
            "torrents-filtros-audio",
            con(Torrents, &[Char('f'), Down, Enter]),
        ),
        ("torrents-grupos", con(Torrents, &[Char('P')])),
        (
            "torrents-grupo-nuevo",
            con(Torrents, &[Char('P'), Char('a')]),
        ),
        ("torrents-automaticas", con(Torrents, &[Char('S')])),
        (
            "torrents-automatica-episodio",
            con(Torrents, &[Char('S'), Char('e')]),
        ),
        ("ayuda-torrents", con(Torrents, &[Char('?')])),
        ("buscar", con(Buscar, &[Down, Down])),
        ("buscar-buscando", buscando(Buscar, "frieren")),
        ("buscar-orden", con(Buscar, &[Char('o')])),
        ("buscar-filtros", con(Buscar, &[Char('f')])),
        ("buscar-filtros-temporada", con(Buscar, &[Char('f'), Enter])),
        ("buscar-filtros-año", con(Buscar, &[Char('f'), Down])),
        (
            "buscar-filtros-episodios",
            con(
                Buscar,
                &[Char('f'), Down, Down, Down, Down, Down, Down, Char('2')],
            ),
        ),
        ("buscar-anadir", con(Buscar, &[Down, Down, Char('e')])),
        ("ayuda-buscar", con(Buscar, &[Char('?')])),
        ("calendario", con(Calendario, &[])),
        ("calendario-buscando", buscando(Calendario, "da")),
        ("ayuda-calendario", con(Calendario, &[Char('?')])),
        ("opciones", con(Opciones, &[Down, Down])),
        (
            "opciones-reproductor",
            con(Opciones, &[End, Up, Up, Up, Up, Up, Enter]),
        ),
        ("opciones-teclas", con(Opciones, &[End, Enter, Down, Down])),
        (
            "opciones-tecla-nueva",
            con(Opciones, &[End, Enter, Down, Down, Enter]),
        ),
        ("ayuda-opciones", con(Opciones, &[Char('?')])),
    ];

    let mut a = app(Torrents);
    a.buscar_torrents_episodio(2, None);
    llegan_torrents(&mut a);
    v.push(("torrents-objetivo", a));
    // Lo que se escribe no cabe junto al anime para el que se busca.
    let mut a = app(Torrents);
    a.buscar_torrents_episodio(2, None);
    llegan_torrents(&mut a);
    pulsar(&mut a, Char('e'));
    escribir(&mut a, " tercera temporada 1080p multisub web-dl");
    for _ in 0..14 {
        pulsar(&mut a, Left);
    }
    v.push(("torrents-corrigiendo", a));
    let mut a = app(Torrents);
    a.buscar_torrents_episodio(2, None);
    llegan_torrents(&mut a);
    pulsar(&mut a, Char('s'));
    v.push(("torrents-automatica", a));

    let mut a = app(Biblioteca);
    a.plan_organizar_recibido(Ok(PlanOrganizar {
        movimientos: (1..=5)
            .map(|n| Movimiento {
                desde: format!("descargas/{n}.mkv"),
                hasta: format!("Anime {}/{n}.mkv", n % 3),
            })
            .collect(),
        omitidos: vec![("descargas/One Piece - 1149.mkv".into(), Motivo::Descargando)],
        torrents: 3,
    }));
    v.push(("biblioteca-organizar", a));

    let mut a = app(Lista);
    a.modo = Modo::Puntuacion(Puntuando {
        terminado: true,
        ..Puntuando::new(2, String::new())
    });
    v.push(("lista-terminado", a));
    let mut a = app(Lista);
    a.reproduciendo = Some((2, 9));
    pulsar(&mut a, Char('q'));
    v.push(("lista-salir", a));
    let mut a = con(Lista, &[Down, Char('s')]);
    escribir(&mut a, "85");
    pulsar(&mut a, Enter);
    v.push(("lista-nota-mal", a));
    // AniList no responde: con la lista de la última vez y sin nada.
    let mut a = app(Lista);
    a.recibir(Mensaje::Lista(Err(anilist::Error::Caido(503))));
    pulsar(&mut a, Down);
    a.mi_lista.sumar_progreso(2, 1);
    a.avisar_error(
        "No se pudo descargar: qBittorrent no puede guardar en «Dandadan 3rd Season»: no hay \
         espacio en el disco del servidor (quedan 312 MB y el torrent ocupa 1.4 GB)"
            .into(),
    );
    v.push(("lista-anilist-caido", a));
    let mut a = app_con(Config::default());
    a.recibir(Mensaje::Lista(Err(anilist::Error::Caido(503))));
    a.aviso = None;
    v.push(("lista-sin-cargar", a));
    let mut a = app_con(Config::default());
    a.recibir(Mensaje::Lista(Err(anilist::Error::NoAutorizado)));
    a.aviso = None;
    v.push(("lista-sesion-caducada", a));
    let mut a = app_con(config_con_servidor());
    a.seccion = Biblioteca;
    a.biblioteca_recibida(Err("el servidor no responde: conexión rechazada".into()));
    v.push(("biblioteca-sin-conexion", a));
    let mut a = app(Lista);
    a.lista.filtros.formato = Some("TV".into());
    a.lista.filtros.generos = vec!["Action".into()];
    a.lista.filtros.generos_excluidos = vec!["Comedy".into()];
    a.avisar_error("No se pudo guardar: tiempo agotado; se reintentará".into());
    v.push(("lista-filtrada", a));
    // Los filtros, a medio elegir: años que no se entienden y varias etiquetas.
    let mut a = app(Buscar);
    a.buscar.filtros.años = Tramo {
        desde: Some(2015),
        hasta: Some(2020),
    };
    a.buscar.filtros.nota_minima = Some(75);
    a.buscar.filtros.generos = vec!["Action".into(), "Fantasy".into()];
    a.buscar.filtros.generos_excluidos = vec!["Romance".into()];
    a.buscar.filtros.etiquetas = vec!["Isekai".into(), "Time Manipulation".into()];
    for t in [Char('f'), Down, Enter] {
        pulsar(&mut a, t);
    }
    escribir(&mut a, "2015-20");
    pulsar(&mut a, Enter);
    v.push(("buscar-filtros-año-mal", a));
    let mut a = app(Buscar);
    a.buscar.filtros.etiquetas = vec!["Isekai".into()];
    a.buscar.filtros.etiquetas_excluidas = vec!["Otaku Culture".into()];
    for t in [Char('f'), End, Up, Enter] {
        pulsar(&mut a, t);
    }
    v.push(("buscar-filtros-etiquetas", a));
    let mut a = con(Buscar, &[Char('f'), End, Up, Enter]);
    escribir(&mut a, "war");
    pulsar(&mut a, Enter);
    v.push(("buscar-filtros-etiqueta-marcada", a));
    let mut a = app_con(Config::default());
    a.seccion = Biblioteca;
    v.push(("sin-servidor", a));
    let mut a = app_con(Config::default());
    a.seccion = Lista;
    v.push(("lista-vacia", a));
    v
}

fn guardar(carpeta: &str, nombre: &str, b: &Buffer) {
    let mut v = b"\x1b[2J".to_vec();
    let mut t = CrosstermBackend::new(&mut v);
    t.draw(Buffer::empty(b.area).diff(b).into_iter()).unwrap();
    t.set_cursor_position((0, b.area.height)).unwrap();
    std::fs::create_dir_all(carpeta).unwrap();
    std::fs::write(format!("{carpeta}/{nombre}.txt"), v).unwrap();
}

#[tokio::test]
async fn todo_se_dibuja_a_cualquier_tamaño() {
    let ver = std::env::var("AW_VER").ok();
    if std::env::var("AW_IDIOMA").as_deref() == Ok("en") {
        rust_i18n::set_locale("en");
    }
    for (nombre, mut app) in escenas() {
        for (ancho, alto) in [
            (160, 45),
            (120, 30),
            (80, 24),
            (60, 20),
            (40, 12),
            (12, 4),
            (1, 1),
        ] {
            let mut t =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| crate::tui::vista::dibujar(f, &mut app)).unwrap();
            if let Some(carpeta) = &ver
                && ancho >= 40
            {
                guardar(carpeta, &format!("{nombre}-{ancho}"), t.backend().buffer());
            }
        }
    }
}

/// En una terminal estrecha se van las columnas que menos importan, no el título ni el valor.
#[tokio::test]
async fn en_estrecho_queda_lo_importante() {
    let mut escenas: HashMap<_, _> = escenas().into_iter().collect();
    // En el calendario se empieza por hoy: al miércoles, sea el día que sea.
    let a = escenas.get_mut("calendario").unwrap();
    for t in [KeyCode::Home, KeyCode::Down, KeyCode::Down] {
        pulsar(a, t);
    }
    let emision = a.programado_seleccionado().unwrap().emision;
    let dia: &str = &a.calendario.reloj.dia_corto(emision, aw_comun::ahora());
    let mut se_ve = |escena: &str, ancho, alto, textos: &[&str]| {
        let app = escenas.get_mut(escena).unwrap();
        let p = super::pruebas::pantalla(app, ancho, alto);
        for t in textos {
            assert!(p.contains(t), "{escena} a {ancho}×{alto}, sin «{t}»:\n{p}");
        }
    };
    let torrent = "[Erai-raws] Dandadan 3rd";
    let bajando = ["[Erai-raws] One Piece", "42%", "descargando"];
    let automatica = ["Dandadan 3rd Season", "ep 10 salido"];
    se_ve("torrents", 60, 24, &[torrent, "912"]);
    se_ve("torrents", 60, 24, &bajando);
    se_ve("torrents", 60, 24, &automatica);
    se_ve("torrents", 40, 12, &["[Erai-raws] Dandad"]);
    se_ve(
        "calendario",
        60,
        20,
        &[dia, "18:30", "Kusuriya no Hitorigoto"],
    );
    se_ve("calendario", 40, 12, &[dia, "Kusuriya no"]);
    se_ve("buscar", 40, 12, &["Yano-kun no Futsuu"]);
    se_ve("lista", 40, 12, &["Cowboy Bebop", "3/26"]);
    se_ve("opciones", 40, 12, &["Sección al abrir aw", "Lista ›"]);
    se_ve("ayuda-lista", 40, 12, &["Inicio/Fin", "cambiar de pestaña"]);
}
