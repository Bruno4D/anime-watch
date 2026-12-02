//! Dibujo de la interfaz.

use aw_comun::anilist::{Entrada, Estado, Ficha};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect, Size},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, Clear, List, ListItem, ListState, Padding, Paragraph, Row, Table,
        Tabs, Wrap,
    },
};
use std::collections::HashMap;

use ratatui_image::picker::Picker;
use ratatui_image::{FilterType, Image, Resize};

use super::app::{
    App, Carga, Confirmacion, EstadoServidor, Grupo, Modo, Orden, OrdenTorrents, Portada, Seccion,
};
use aw_comun::api::PlanOrganizar;

mod biblioteca;
mod buscar;
mod ficha;
mod lista;
mod torrents;
use crate::entradas::{self, Emision};
use crate::textos;

const ACENTO: Color = Color::Cyan;
/// Título: el siguiente episodio ya está descargado.
const COLOR_DESCARGADO: Color = Color::Green;
/// Título: hay episodios emitidos sin ver.
const COLOR_DISPONIBLE: Color = Color::Yellow;
/// Título: se está reviendo.
const COLOR_REVIENDO: Color = Color::Magenta;

/// Fondo de la fila seleccionada: lo bastante claro para distinguirla y lo bastante
/// oscuro para que se lean todos los colores encima.
const FONDO_SELECCION: Color = Color::Rgb(50, 58, 82);

/// Indicador a la izquierda del título según la emisión del anime.
fn indicador(emision: Emision) -> Span<'static> {
    let color = match emision {
        Emision::Emitiendo => Color::Rgb(90, 210, 110), // verde
        Emision::PorEstrenar => Color::Rgb(250, 165, 60), // naranja
        Emision::Finalizado => Color::Rgb(80, 150, 250), // azul
        Emision::Cancelado => Color::Rgb(235, 80, 80),  // rojo
        Emision::Desconocida => return Span::raw("  "),
    };
    Span::styled("● ", Style::new().fg(color))
}

pub fn dibujar(f: &mut Frame, app: &mut App) {
    let [nav, cuerpo, barra] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(f.area());

    dibujar_nav(f, app, nav);
    match app.seccion {
        Seccion::Lista | Seccion::Torrents | Seccion::Buscar if app.ficha().is_some() => {
            ficha::dibujar_ficha(f, app, cuerpo)
        }
        Seccion::Lista => lista::dibujar_lista(f, app, cuerpo),
        Seccion::Biblioteca => biblioteca::dibujar_biblioteca(f, app, cuerpo),
        Seccion::Torrents => torrents::dibujar_torrents(f, app, cuerpo),
        Seccion::Buscar => buscar::dibujar_buscar(f, app, cuerpo),
    }
    dibujar_barra(f, app, barra);

    let en_lista = app.objetivo_en_lista();
    match &mut app.modo {
        Modo::Estado(estado) => {
            let titulo = if en_lista {
                " Cambiar estado "
            } else {
                " Añadir a tu lista "
            };
            let area = centrado(f.area(), 26, Estado::TODOS.len() as u16 + 2);
            let items: Vec<ListItem> = Estado::TODOS
                .iter()
                .map(|e| ListItem::new(e.nombre()))
                .collect();
            let lista = List::new(items)
                .block(bloque(titulo))
                .highlight_style(Style::new().bg(ACENTO).fg(Color::Black))
                .highlight_symbol("› ");
            f.render_widget(Clear, area);
            f.render_stateful_widget(lista, area, estado);
        }
        Modo::Orden(estado) => {
            let opciones = Orden::TODOS.map(|o| (o.nombre(), o.descripcion()));
            dibujar_menu_orden(f, estado, &opciones, 18, 66);
        }
        Modo::OrdenTorrents(estado) => {
            let opciones = OrdenTorrents::TODOS.map(|o| (o.nombre(), o.descripcion()));
            dibujar_menu_orden(f, estado, &opciones, 14, 70);
        }
        Modo::Puntuacion(texto) => {
            let area = centrado(f.area(), 30, 3);
            let p = Paragraph::new(Line::from(vec![
                Span::raw(" Nota (0-10): "),
                Span::styled(texto.clone(), Style::new().bold()),
                Span::styled("▏", Style::new().fg(ACENTO)),
            ]))
            .block(bloque(" Puntuar "));
            f.render_widget(Clear, area);
            f.render_widget(p, area);
        }
        Modo::Vincular(_) => biblioteca::dibujar_vincular(f, app),
        Modo::Confirmar(c) => dibujar_confirmacion(f, c),
        Modo::Grupos(ed) => torrents::dibujar_editor_grupos(f, ed),
        Modo::Organizar(p) => dibujar_plan_organizar(f, p),
        Modo::Seguir(c) => {
            let comprobando = c.torrent.is_some_and(|id| app.torrents.comprobando(id));
            torrents::dibujar_confirmar_seguir(f, c, comprobando)
        }
        Modo::Descargar(c) => {
            let comprobando = app.torrents.comprobando(c.resultado.id);
            torrents::dibujar_confirmar_descarga(f, c, comprobando)
        }
        Modo::Filtros(_) => buscar::dibujar_filtros(f, app),
        Modo::Ayuda => dibujar_ayuda(f),
        Modo::Normal | Modo::Filtro => {}
    }
}

/// Menú «Ordenar por»: número, nombre (de `ancho_nombre`) y descripción de cada opción.
fn dibujar_menu_orden(
    f: &mut Frame,
    estado: &mut ListState,
    opciones: &[(&str, &str)],
    ancho_nombre: usize,
    ancho: u16,
) {
    let area = centrado(f.area(), ancho, opciones.len() as u16 + 2);
    let items: Vec<ListItem> = opciones
        .iter()
        .enumerate()
        .map(|(i, (nombre, descripcion))| {
            ListItem::new(Line::from(vec![
                Span::raw(format!(
                    "{} {:<ancho_nombre$}",
                    i + 1,
                    primera_mayuscula(nombre)
                )),
                Span::styled(*descripcion, Style::new().dark_gray()),
            ]))
        })
        .collect();
    let lista = List::new(items)
        .block(bloque(" Ordenar por "))
        .highlight_style(Style::new().fg(ACENTO).bold().reversed())
        .highlight_symbol("› ");
    f.render_widget(Clear, area);
    f.render_stateful_widget(lista, area, estado);
}

/// Marcas de una fila de tabla: la seleccionada se abre con «›» y se cierra con «‹», y en
/// ella el texto atenuado se aclara para que se lea sobre el fondo de la selección.
struct MarcasFila {
    apertura: Span<'static>,
    cierre: Cell<'static>,
    tenue: Style,
}

fn marcas_fila(elegida: bool) -> MarcasFila {
    MarcasFila {
        apertura: if elegida {
            Span::styled(" › ", Style::new().fg(ACENTO))
        } else {
            Span::raw(" ")
        },
        cierre: Cell::from(if elegida { "‹ " } else { "" }).style(Style::new().fg(ACENTO)),
        tenue: if elegida {
            Style::new().fg(Color::Gray)
        } else {
            Style::new().dark_gray()
        },
    }
}

/// Estilo de la fila seleccionada en las tablas.
fn estilo_seleccion() -> Style {
    Style::new()
        .bg(FONDO_SELECCION)
        .add_modifier(Modifier::BOLD)
}

/// Recuadro discreto del panel de detalle bajo las tablas.
fn bloque_detalle() -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().dark_gray())
        .padding(Padding::horizontal(1))
}

/// Mensaje gris centrado en `area` (tabla vacía, cargando…).
fn mensaje_centrado(f: &mut Frame, area: Rect, texto: &str) {
    let ancho = (texto.chars().count() as u16).min(area.width.saturating_sub(4));
    let area = centrado(area, ancho, 2);
    f.render_widget(
        Paragraph::new(texto).dark_gray().wrap(Wrap { trim: true }),
        area,
    );
}

/// Ventana emergente centrada con texto, de hasta `ancho_max` columnas y `alto` filas.
fn dibujar_dialogo(
    f: &mut Frame,
    bloque: Block,
    lineas: Vec<Line>,
    ancho_max: u16,
    alto: u16,
    recortar: bool,
) {
    let ancho = f.area().width.saturating_sub(4).min(ancho_max);
    let area = centrado(f.area(), ancho, alto);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque.padding(Padding::new(2, 2, 1, 0)))
            .wrap(Wrap { trim: recortar }),
        area,
    );
}

fn primera_mayuscula(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(p) => p.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn bloque(titulo: &str) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACENTO))
        .title(titulo)
}

fn centrado(area: Rect, ancho: u16, alto: u16) -> Rect {
    let ancho = ancho.min(area.width);
    let alto = alto.min(area.height);
    Rect {
        x: area.x + (area.width - ancho) / 2,
        y: area.y + (area.height - alto) / 2,
        width: ancho,
        height: alto,
    }
}

// ---------- barra de navegación ----------

fn dibujar_nav(f: &mut Frame, app: &App, area: Rect) {
    let [fila, linea] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let [izq, der] = Layout::horizontal([Constraint::Min(0), Constraint::Length(44)]).areas(fila);

    let mut spans = vec![Span::styled(
        " aw ",
        Style::new().fg(Color::Black).bg(ACENTO).bold(),
    )];
    spans.push(Span::raw("  "));
    for s in Seccion::TODAS {
        let estilo = if s == app.seccion {
            Style::new().fg(ACENTO).bold().underlined()
        } else {
            Style::new().dark_gray()
        };
        spans.push(Span::styled(format!(" {} ", s.nombre()), estilo));
        spans.push(Span::raw(" "));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), izq);

    let servidor = match &app.estado_servidor {
        EstadoServidor::NoConfigurado => Span::styled("sin servidor", Style::new().dark_gray()),
        EstadoServidor::Conectando => Span::styled("● servidor", Style::new().fg(Color::Yellow)),
        EstadoServidor::Conectado => Span::styled("● servidor", Style::new().fg(Color::Green)),
        EstadoServidor::SinConexion(_) => {
            Span::styled("● servidor sin conexión", Style::new().fg(Color::Red))
        }
    };
    let usuario = Paragraph::new(Line::from(vec![
        servidor,
        Span::styled(
            format!("   {} ", app.sesion.usuario),
            Style::new().dark_gray(),
        ),
    ]))
    .alignment(Alignment::Right);
    f.render_widget(usuario, der);

    let separador = "─".repeat(linea.width as usize);
    f.render_widget(Paragraph::new(separador).dark_gray(), linea);
}

fn texto_episodios(n: Option<u32>) -> String {
    match n {
        Some(1) => "1 episodio".into(),
        Some(n) => format!("{n} episodios"),
        None => "episodios: ?".into(),
    }
}

// ---------- barra inferior ----------

fn dibujar_barra(f: &mut Frame, app: &App, area: Rect) {
    let [izq, der] = Layout::horizontal([Constraint::Min(0), Constraint::Length(28)]).areas(area);

    let izquierda = if let Modo::Filtro = app.modo {
        let mut spans = vec![Span::styled(" / ", Style::new().fg(ACENTO).bold())];
        spans.extend(
            app.filtro_actual()
                .spans(Style::new(), Some(Style::new().fg(ACENTO))),
        );
        spans.push(Span::styled(
            "   Intro: aceptar · Esc: borrar",
            Style::new().dark_gray(),
        ));
        Line::from(spans)
    } else if let Some(aviso) = &app.aviso {
        let color = if aviso.error {
            Color::Red
        } else {
            Color::Green
        };
        Line::from(Span::styled(
            format!(" {}", aviso.texto),
            Style::new().fg(color),
        ))
    } else {
        let ayuda = match (app.seccion, app.ficha().is_some()) {
            (Seccion::Lista, false) => {
                " Tab sección · ←/→ lista · Intro ficha · +/- episodio · e estado · s nota · ? ayuda"
            }
            (Seccion::Lista | Seccion::Torrents | Seccion::Buscar, true) => {
                " Esc volver · +/- episodio · e estado · s nota · ? ayuda"
            }
            (Seccion::Biblioteca, _) if app.qbit_interfaz_web => {
                " Tab sección · ←/→ vista · / filtrar · Intro vincular · p reproducir · espacio marcar · d borrar · D borrar anime · o organizar · ? ayuda"
            }
            (Seccion::Biblioteca, _) => {
                " Tab sección · ←/→ vista · / filtrar · Intro vincular · p reproducir · espacio marcar · d borrar · D borrar anime · ? ayuda"
            }
            (Seccion::Torrents, _) if app.qbit_interfaz_web => {
                " Tab sección · / nueva búsqueda · e editar · Intro descargar · i info · o orden · f grupos · s automática · c comprobar · a ver en nyaa · ? ayuda"
            }
            (Seccion::Torrents, _) => {
                " Tab sección · / nueva búsqueda · e editar · Intro descargar · i info · o orden · f grupos · c comprobar · a ver en nyaa · ? ayuda"
            }
            (Seccion::Buscar, false) => {
                " Tab sección · / buscar · f filtros · Intro ficha · e añadir · b torrents · ? ayuda"
            }
        };
        Line::from(Span::styled(ayuda, Style::new().dark_gray()))
    };
    f.render_widget(Paragraph::new(izquierda), izq);

    let derecha = if app.saliendo() {
        Span::styled("guardando… ", Style::new().fg(Color::Yellow))
    } else if let Some((_, ep)) = app.reproduciendo {
        let texto = if ep == 0 {
            "▶ vista previa ".to_string()
        } else {
            format!("▶ reproduciendo ep {ep} ")
        };
        Span::styled(texto, Style::new().fg(ACENTO))
    } else if app.mi_lista.cargando || app.mi_lista.enviando > 0 {
        Span::styled("⟳ sincronizando ", Style::new().fg(ACENTO))
    } else if app.num_pendientes() > 0 {
        Span::styled(
            format!("* {} sin guardar ", app.num_pendientes()),
            Style::new().fg(Color::Yellow),
        )
    } else {
        Span::styled("✓ sincronizado ", Style::new().fg(Color::Green))
    };
    f.render_widget(
        Paragraph::new(Line::from(derecha)).alignment(Alignment::Right),
        der,
    );
}

fn dibujar_plan_organizar(f: &mut Frame, p: &PlanOrganizar) {
    // Cuántos archivos van a cada carpeta.
    let mut carpetas: Vec<(String, usize)> = Vec::new();
    for m in &p.movimientos {
        let c = aw_comun::api::carpeta_de(&m.hasta).to_string();
        match carpetas.iter_mut().find(|(x, _)| *x == c) {
            Some((_, n)) => *n += 1,
            None => carpetas.push((c, 1)),
        }
    }
    carpetas.sort();
    let mut lineas = vec![
        Line::from(Span::styled(
            format!(
                "Se moverán {} archivo(s) a {} carpeta(s), una por anime:",
                p.movimientos.len(),
                carpetas.len()
            ),
            Style::new().bold(),
        )),
        Line::default(),
    ];
    let max = (f.area().height as usize).saturating_sub(18).clamp(3, 14);
    for (c, n) in carpetas.iter().take(max) {
        lineas.push(Line::from(vec![
            Span::styled(format!("  {c}/"), Style::new().fg(ACENTO)),
            Span::styled(format!("  ({n})"), Style::new().dark_gray()),
        ]));
    }
    if carpetas.len() > max {
        lineas.push(Line::from(Span::styled(
            format!("  …y {} carpeta(s) más", carpetas.len() - max),
            Style::new().dark_gray(),
        )));
    }
    lineas.push(Line::default());
    lineas.push(Line::from(Span::styled(
        "Cada archivo se queda identificado igual (anime y episodio) y se mueve con sus \
         subtítulos externos. Las carpetas que queden vacías se borran. Lo que no está \
         identificado no se toca.",
        Style::new().fg(Color::Gray),
    )));
    if p.torrents > 0 {
        lineas.push(Line::from(Span::styled(
            format!(
                "{} torrent(s) ya terminado(s) se quitarán de la lista de qBittorrent \
                 (sin borrar archivos), para que no se queden sin encontrar sus archivos.",
                p.torrents
            ),
            Style::new().fg(Color::Yellow),
        )));
    }
    if let Some((ruta, motivo)) = p.omitidos.first() {
        lineas.push(Line::from(Span::styled(
            format!(
                "No se moverán {} archivo(s) (p. ej. {}: {motivo}).",
                p.omitidos.len(),
                aw_comun::api::nombre_de(ruta)
            ),
            Style::new().fg(Color::Gray),
        )));
    }
    let alto = (lineas.len() as u16 + 6).min(f.area().height.saturating_sub(2));
    let bloque = bloque(" Organizar la biblioteca ")
        .title_bottom(Line::from(" s mover · cualquier otra tecla: cancelar ").right_aligned());
    dibujar_dialogo(f, bloque, lineas, 100, alto, true);
}

fn dibujar_confirmacion(f: &mut Frame, c: &Confirmacion) {
    let mut lineas = vec![
        Line::from(Span::styled(c.titulo.clone(), Style::new().bold())),
        Line::default(),
    ];
    for l in &c.lineas {
        lineas.push(Line::from(Span::styled(
            format!("  {l}"),
            Style::new().fg(Color::Gray),
        )));
    }
    lineas.push(Line::default());
    lineas.push(Line::from(Span::styled(
        "Se borran del disco del servidor (con sus subtítulos externos). No se puede deshacer.",
        Style::new().fg(Color::Red),
    )));
    let alto = lineas.len() as u16 + 4;
    let bloque = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::Red))
        .title(" Borrar del servidor ")
        .title_bottom(
            Line::from(vec![
                Span::styled(" s ", Style::new().fg(Color::Black).bg(Color::Red).bold()),
                Span::raw(" borrar · cualquier otra tecla: cancelar "),
            ])
            .right_aligned(),
        );
    dibujar_dialogo(f, bloque, lineas, 100, alto, false);
}

fn dibujar_ayuda(f: &mut Frame) {
    let teclas = [
        ("Tab  F1-F4", "cambiar de sección"),
        ("←/→  h/l  1-5", "cambiar de lista"),
        ("↑/↓  j/k", "moverse"),
        ("g / G", "inicio / final"),
        (
            "Intro  i",
            "ver ficha / vincular archivo · Torrents: i ficha del anime",
        ),
        ("p", "reproducir el siguiente episodio"),
        ("b", "buscar torrents del siguiente episodio"),
        (
            "x  X",
            "borrar del servidor los episodios vistos / el anime entero",
        ),
        ("espacio  *", "biblioteca: marcar uno / todos"),
        (
            "d  Supr  D",
            "biblioteca: borrar marcados / el anime entero",
        ),
        ("o", "biblioteca: organizar en una carpeta por anime"),
        ("+  /  -", "episodio siguiente / anterior"),
        (
            "e",
            "cambiar estado / añadir a tu lista · Torrents: editar la búsqueda",
        ),
        ("s", "puntuar (0-10) · Torrents: descarga automática"),
        (
            "/",
            "filtrar · Torrents: búsqueda nueva · Buscar: buscar anime",
        ),
        (
            "←/→  Inicio/Fin",
            "al escribir: mover el cursor (Ctrl+W/U borra)",
        ),
        ("o", "elegir orden (también en Torrents)"),
        ("f", "Torrents: tus grupos preferidos · Buscar: filtros"),
        ("t", "Buscar: filtrar por temporada"),
        ("a", "abrir en AniList"),
        ("r", "recargar desde AniList"),
        ("q  Esc", "volver / salir"),
    ];
    let mut lineas: Vec<Line> = teclas
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(format!(" {k:<16}"), Style::new().fg(ACENTO).bold()),
                Span::raw(*d),
            ])
        })
        .collect();
    lineas.push(Line::default());
    lineas.push(Line::from(vec![
        Span::raw(" Títulos: "),
        Span::styled("verde", Style::new().fg(COLOR_DESCARGADO)),
        Span::raw(" siguiente episodio descargado"),
    ]));
    lineas.push(Line::from(vec![
        Span::raw("          "),
        Span::styled("amarillo", Style::new().fg(COLOR_DISPONIBLE)),
        Span::raw(" episodios emitidos sin ver"),
    ]));
    lineas.push(Line::from(vec![
        Span::raw("          "),
        Span::styled("magenta", Style::new().fg(COLOR_REVIENDO)),
        Span::raw(" reviendo"),
    ]));
    lineas.push(Line::default());
    lineas.push(Line::from(vec![
        Span::raw(" Emisión: "),
        indicador(Emision::Emitiendo),
        Span::raw("en emisión  "),
        indicador(Emision::Finalizado),
        Span::raw("finalizado"),
    ]));
    lineas.push(Line::from(vec![
        Span::raw("          "),
        indicador(Emision::PorEstrenar),
        Span::raw("por estrenar  "),
        indicador(Emision::Cancelado),
        Span::raw("cancelado"),
    ]));
    lineas.push(Line::from(Span::styled(
        " * cambio pendiente de enviar a AniList",
        Style::new().fg(Color::Yellow),
    )));
    let area = centrado(f.area(), 86, lineas.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas).block(
            bloque(" Ayuda ")
                .title_bottom(Line::from(" cualquier tecla para cerrar ").right_aligned()),
        ),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::super::app::Portada;
    use super::super::app::pruebas::{self, app_con, archivo, config_con_servidor};
    use super::*;
    use aw_comun::anilist::ProximoEpisodio;
    use crossterm::event::{Event, KeyCode};
    use ratatui::{Terminal, backend::TestBackend};

    fn entrada(id: u64, titulo: &str, estado: Estado, progreso: u32) -> Entrada {
        let mut e = pruebas::entrada(id, titulo);
        e.estado = estado;
        e.progreso = progreso;
        e.puntuacion = 85.0;
        let m = &mut e.media;
        m.titulo.romaji = Some(titulo.into());
        m.titulo.english = Some(format!("{titulo} (EN)"));
        m.episodios = Some(12);
        m.formato = Some("TV".into());
        m.emision = Some("RELEASING".into());
        m.proximo = Some(ProximoEpisodio {
            episodio: 8,
            emision: 0,
        });
        e
    }

    fn app() -> App {
        let mut app = app_con(crate::config::Config::default());
        app.mi_lista.entradas = vec![
            entrada(1, "Sousou no Frieren", Estado::Current, 5),
            entrada(2, "Dandadan", Estado::Current, 7),
            entrada(3, "Kusuriya no Hitorigoto", Estado::Planning, 0),
            entrada(4, "Cowboy Bebop", Estado::Repeating, 3),
        ];
        app.lista.tabla.select(Some(0));
        // Episodios en el servidor: Cowboy Bebop (progreso 3) tiene el 4 → verde;
        // Dandadan (progreso 7) tiene episodios sueltos pero no el 8.
        let archivo = |media_id: u64, ep: u32| aw_comun::api::Archivo {
            analisis: Default::default(),
            media_id: Some(media_id),
            episodio: Some(ep),
            ..archivo(&format!("{media_id}-{ep}.mkv"))
        };
        app.descargados = crate::servidor::agrupar(&[
            archivo(4, 4),
            archivo(4, 5),
            archivo(2, 1),
            archivo(2, 2),
            archivo(2, 3),
            archivo(2, 10),
        ]);
        app
    }

    #[test]
    fn columna_servidor() {
        let mut app = app();
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let s = texto(&t);
        assert!(s.contains("Servidor"));
        assert!(s.contains("4-5"), "Cowboy Bebop: eps 4-5");
        assert!(s.contains("1-3,10"), "Dandadan: eps 1-3 y 10");
    }

    fn texto(t: &Terminal<TestBackend>) -> String {
        t.backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn dibuja_lista_sin_paniquear() {
        let mut app = app();
        for (ancho, alto) in [(120, 30), (60, 15), (20, 6)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let s = texto(&t);
                // «Viendo» incluye lo que se está reviendo.
                assert!(s.contains("Viendo 3"));
                assert!(s.contains("Cowboy Bebop"));
                println!("{}", t.backend());
            }
        }
    }

    #[test]
    fn fila_seleccionada_legible() {
        let mut app = app();
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let buf = t.backend().buffer();
        let fila: Vec<_> = (0..120u16)
            .map(|x| &buf[(x, 5)])
            .filter(|c| c.bg == FONDO_SELECCION)
            .collect();
        assert!(!fila.is_empty(), "la fila 5 debería ser la seleccionada");
        let texto: String = fila.iter().map(|c| c.symbol()).collect();
        assert!(texto.contains("Ep 8"), "falta el próximo episodio: {texto}");
        assert!(
            texto.contains('●'),
            "falta el indicador de emisión: {texto}"
        );
        for c in fila.iter().filter(|c| c.symbol().trim() != "") {
            assert_ne!(
                c.fg,
                Color::DarkGray,
                "«{}» ilegible sobre la selección",
                c.symbol()
            );
        }
    }

    #[tokio::test]
    async fn dibuja_vincular_con_vista_previa() {
        let mut app = app_con(config_con_servidor());
        let ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        let mut frieren = entrada(1, "Sousou no Frieren", Estado::Current, 5);
        frieren.media.id = ficha.id;
        app.mi_lista.entradas = vec![frieren];
        app.archivos = vec![aw_comun::api::Archivo {
            episodio: None,
            ..archivo("Carpeta de prueba/[Grupo] Sousou no Frieren - 06 [1080p].mkv")
        }];
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.tabla.select(Some(0));
        app.fichas.insert(ficha.id, Carga::Lista(ficha));
        app.portadas.insert(
            154587,
            Carga::Lista(Portada {
                imagen: image::DynamicImage::new_rgb8(460, 650),
                protocolo: None,
            }),
        );
        app.evento(Event::Key(KeyCode::Enter.into()));
        assert!(matches!(app.modo, Modo::Vincular(_)));
        for (ancho, alto) in [(140, 40), (70, 20), (20, 8)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 140 {
                let s = texto(&t);
                assert!(s.contains("Vista previa"));
                assert!(
                    s.contains("Frieren: Beyond Journey"),
                    "falta el título inglés"
                );
                assert!(s.contains("Carpeta de prueba/"), "falta la ruta completa");
                println!("{}", t.backend());
            }
        }
    }

    #[test]
    fn dibuja_menu_de_orden() {
        let mut app = app();
        app.evento(Event::Key(KeyCode::Char('o').into()));
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let s = texto(&t);
        assert!(s.contains("Ordenar por"));
        assert!(s.contains("Emisión"));
        println!("{}", t.backend());
    }

    #[tokio::test]
    async fn dibuja_ficha_sin_paniquear() {
        let mut app = app();
        let ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        let id = ficha.id;
        app.fichas.insert(id, Carga::Lista(ficha));
        let imagen = image::DynamicImage::new_rgb8(460, 650);
        app.portadas.insert(
            id,
            Carga::Lista(Portada {
                imagen,
                protocolo: None,
            }),
        );
        // La primera fila (por título) es Cowboy Bebop: hacer que sea Frieren.
        app.mi_lista.entradas[3].media.id = id;
        app.evento(Event::Key(KeyCode::Enter.into()));
        assert!(app.ficha().is_some());
        for (ancho, alto) in [(120, 35), (50, 12), (10, 4)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let s = texto(&t);
                assert!(s.contains("Sinopsis"));
                assert!(s.contains("En tu lista"));
                println!("{}", t.backend());
            }
        }
    }
}
