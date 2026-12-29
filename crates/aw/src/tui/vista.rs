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
use std::borrow::Cow;
use std::collections::HashMap;

use ratatui_image::picker::Picker;
use ratatui_image::{FilterType, Image, Resize};

use super::app::{
    App, Carga, Confirmacion, ElegirEpisodio, EstadoServidor, Grupo, Modo, Orden, OrdenTorrents,
    Portada, Seccion,
};
use super::teclado::{Accion as A, Contexto as C, Teclado};
use aw_comun::api::PlanOrganizar;

mod biblioteca;
mod buscar;
mod calendario;
mod ficha;
mod lista;
mod opciones;
mod teclas;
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
        Seccion::Lista | Seccion::Torrents | Seccion::Buscar | Seccion::Calendario
            if app.ficha().is_some() =>
        {
            ficha::dibujar_ficha(f, app, cuerpo)
        }
        Seccion::Lista => lista::dibujar_lista(f, app, cuerpo),
        Seccion::Biblioteca => biblioteca::dibujar_biblioteca(f, app, cuerpo),
        Seccion::Torrents => torrents::dibujar_torrents(f, app, cuerpo),
        Seccion::Buscar => buscar::dibujar_buscar(f, app, cuerpo),
        Seccion::Calendario => calendario::dibujar_calendario(f, app, cuerpo),
        Seccion::Opciones => opciones::dibujar_opciones(f, app, cuerpo),
    }
    dibujar_barra(f, app, barra);

    let en_lista = app.objetivo_en_lista();
    let teclado = app.teclado.clone();
    let t = &*teclado;
    match &mut app.modo {
        Modo::Estado(estado) => {
            let titulo = if en_lista {
                t!(" Cambiar estado ")
            } else {
                t!(" Añadir a tu lista ")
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
            dibujar_menu_orden(f, estado, &opciones, 18, 72);
        }
        Modo::OrdenTorrents(estado) => {
            let opciones = OrdenTorrents::TODOS.map(|o| (o.nombre(), o.descripcion()));
            dibujar_menu_orden(f, estado, &opciones, 14, 70);
        }
        Modo::Puntuacion(p) => {
            let campo = Line::from(vec![
                Span::raw(t!(" Nota (0-10): ")),
                Span::styled(p.texto.clone(), Style::new().bold()),
                Span::styled("▏", Style::new().fg(ACENTO)),
            ]);
            let (area, parrafo) = if p.terminado {
                let titulo = app
                    .mi_lista
                    .entrada(p.media_id)
                    .map(|e| e.media.titulo.visible().to_string())
                    .unwrap_or_default();
                let lineas = vec![
                    Line::from(Span::styled(format!(" {titulo}"), Style::new().bold())),
                    Line::raw(""),
                    campo,
                    Line::raw(""),
                    Line::from(Span::styled(
                        t!(" Esc: sin nota · se puede desactivar en Opciones"),
                        Style::new().dark_gray(),
                    )),
                ];
                (
                    centrado(f.area(), 56, 7),
                    Paragraph::new(lineas).block(bloque(t!(" Completado · Puntuar "))),
                )
            } else {
                (
                    centrado(f.area(), 30, 3),
                    Paragraph::new(campo).block(bloque(t!(" Puntuar "))),
                )
            };
            f.render_widget(Clear, area);
            f.render_widget(parrafo, area);
        }
        Modo::Vincular(_) => biblioteca::dibujar_vincular(f, app),
        Modo::Confirmar(c) => dibujar_confirmacion(f, t, c),
        Modo::Grupos(ed) => torrents::dibujar_editor_grupos(f, t, ed),
        Modo::Organizar(p) => dibujar_plan_organizar(f, t, p),
        Modo::Seguir(c) => {
            let comprobando = c.torrent.is_some_and(|id| app.torrents.comprobando(id));
            torrents::dibujar_confirmar_seguir(f, t, c, comprobando)
        }
        Modo::Descargar(c) => {
            let comprobando = app.torrents.comprobando(c.resultado.id);
            torrents::dibujar_confirmar_descarga(f, t, c, comprobando)
        }
        Modo::Filtros(_) => buscar::dibujar_filtros(f, app),
        Modo::Automaticas(_) => torrents::dibujar_gestor(f, app),
        Modo::Episodios(m) => dibujar_episodios(f, t, m),
        Modo::Ayuda => teclas::dibujar_ayuda(f, app),
        Modo::Normal | Modo::Filtro => {}
    }
}

/// Menú para gestionar los episodios descargados.
fn dibujar_episodios(f: &mut Frame, t: &Teclado, m: &mut ElegirEpisodio) {
    let total = f.area();
    let ancho = total.width.saturating_sub(4).min(110);
    let alto = (m.opciones.len() as u16 + 2).min(total.height.saturating_sub(4));
    let area = centrado(total, ancho, alto);
    let items: Vec<ListItem> = m
        .opciones
        .iter()
        .map(|o| {
            let (marca, estilo) = if let Some(s) = o.posicion {
                (
                    t!(
                        "sigue en %{valor}",
                        valor = crate::posiciones::texto_tiempo(s)
                    )
                    .to_string(),
                    Style::new().fg(COLOR_DISPONIBLE),
                )
            } else if o.visto {
                (t!("visto").to_string(), Style::new().dark_gray())
            } else {
                (t!("sin ver").to_string(), Style::new().fg(COLOR_DESCARGADO))
            };
            let marcado = m.marcados.contains(&o.episodio);
            let (icono, estilo) = if marcado {
                ("◆ ", Style::new().fg(Color::Red))
            } else {
                ("  ", estilo)
            };
            ListItem::new(Line::from(vec![
                Span::styled(icono, Style::new().fg(Color::Red)),
                Span::styled(format!("ep {:>3}  ", o.episodio), Style::new().bold()),
                Span::styled(format!("{marca:<16}"), estilo),
                Span::styled(o.archivo.nombre().to_string(), Style::new().dark_gray()),
            ]))
        })
        .collect();
    let mut titulo = t!(" %{titulo} · gestionar episodios ", titulo = m.titulo).to_string();
    if !m.marcados.is_empty() {
        titulo.push_str(t!("· ◆ %{n} marcado(s) ", n = m.marcados.len()).as_ref());
    }
    let lista = List::new(items)
        .block(
            bloque(titulo.as_str()).title_bottom(
                Line::from(t!(" %{valor} ver · %{valor2} marcar · %{valor3} borrar · %{valor4} borrar vistos · Esc cerrar ", valor = t.texto(C::Episodios, A::Reproducir), valor2 = t.principales(C::Episodios, &[A::Marcar, A::MarcarTodos]), valor3 = t.texto(C::Episodios, A::Borrar), valor4 = t.texto(C::Episodios, A::BorrarVistos)).to_string())
                .right_aligned(),
            ),
        )
        .highlight_style(Style::new().fg(ACENTO).bold().reversed())
        .highlight_symbol("› ");
    f.render_widget(Clear, area);
    f.render_stateful_widget(lista, area, &mut m.lista);
}

/// Menú «Ordenar por»: número, nombre (de `ancho_nombre`) y descripción de cada opción.
fn dibujar_menu_orden(
    f: &mut Frame,
    estado: &mut ListState,
    opciones: &[(Cow<'static, str>, Cow<'static, str>)],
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
                Span::styled(descripcion.clone(), Style::new().dark_gray()),
            ]))
        })
        .collect();
    let lista = List::new(items)
        .block(bloque(t!(" Ordenar por ")))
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
fn mensaje_centrado<'a>(f: &mut Frame, area: Rect, texto: impl Into<Cow<'a, str>>) {
    let texto = texto.into();
    let ancho = (texto.chars().count() as u16).min(area.width.saturating_sub(4));
    let area = centrado(area, ancho, 2);
    f.render_widget(
        Paragraph::new(texto.into_owned())
            .dark_gray()
            .wrap(Wrap { trim: true }),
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

fn bloque<'a>(titulo: impl Into<Line<'a>>) -> Block<'a> {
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

    let servidor = match &app.estado_servidor {
        EstadoServidor::NoConfigurado => Span::styled(t!("sin servidor"), Style::new().dark_gray()),
        EstadoServidor::Conectando => {
            Span::styled(t!("● servidor"), Style::new().fg(Color::Yellow))
        }
        EstadoServidor::Conectado => Span::styled(t!("● servidor"), Style::new().fg(Color::Green)),
        EstadoServidor::SinConexion(_) => {
            Span::styled(t!("● servidor sin conexión"), Style::new().fg(Color::Red))
        }
    };
    let derecha = Line::from(vec![
        servidor,
        Span::styled(
            format!("   {} ", app.sesion.usuario),
            Style::new().dark_gray(),
        ),
    ]);
    // Lo de la derecha ocupa lo que necesita; las secciones, el resto.
    let [izq, der] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(derecha.width() as u16),
    ])
    .areas(fila);
    f.render_widget(Paragraph::new(derecha).alignment(Alignment::Right), der);

    f.render_widget(Paragraph::new(Line::from(spans)), izq);

    let separador = "─".repeat(linea.width as usize);
    f.render_widget(Paragraph::new(separador).dark_gray(), linea);
}

fn texto_episodios(n: Option<u32>) -> String {
    match n {
        Some(1) => t!("1 episodio").into(),
        Some(n) => t!("%{n} episodios", n = n).to_string(),
        None => t!("episodios: ?").into(),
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
            t!(
                "   %{valor}: aceptar · Esc: borrar",
                valor = app.teclado.texto(C::Escribiendo, A::Confirmar)
            )
            .to_string(),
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
        teclas::barra(app, izq.width)
    };
    f.render_widget(Paragraph::new(izquierda), izq);

    let derecha = if app.saliendo() {
        Span::styled(t!("guardando… "), Style::new().fg(Color::Yellow))
    } else if let Some((_, ep)) = app.reproduciendo {
        let texto = if ep == 0 {
            t!("▶ vista previa ").to_string()
        } else {
            t!("▶ reproduciendo ep %{ep} ", ep = ep).to_string()
        };
        Span::styled(texto, Style::new().fg(ACENTO))
    } else if app.mi_lista.cargando || app.mi_lista.enviando > 0 {
        Span::styled(t!("⟳ sincronizando "), Style::new().fg(ACENTO))
    } else if app.num_pendientes() > 0 {
        Span::styled(
            t!(
                "* %{num_pendientes} sin guardar ",
                num_pendientes = app.num_pendientes()
            )
            .to_string(),
            Style::new().fg(Color::Yellow),
        )
    } else {
        Span::styled(t!("✓ sincronizado "), Style::new().fg(Color::Green))
    };
    f.render_widget(
        Paragraph::new(Line::from(derecha)).alignment(Alignment::Right),
        der,
    );
}

fn dibujar_plan_organizar(f: &mut Frame, t: &Teclado, p: &PlanOrganizar) {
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
            t!(
                "Se moverán %{n} archivo(s) a %{n2} carpeta(s), una por anime:",
                n = p.movimientos.len(),
                n2 = carpetas.len()
            )
            .to_string(),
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
            t!("  …y %{n} carpeta(s) más", n = carpetas.len() - max).to_string(),
            Style::new().dark_gray(),
        )));
    }
    lineas.push(Line::default());
    lineas.push(Line::from(Span::styled(
        t!(
            "Cada archivo se queda identificado igual (anime y episodio) y se mueve con sus \
         subtítulos externos. Las carpetas que queden vacías se borran. Lo que no está \
         identificado no se toca."
        ),
        Style::new().fg(Color::Gray),
    )));
    if p.torrents > 0 {
        lineas.push(Line::from(Span::styled(
            t!(
                "%{torrents} torrent(s) ya terminado(s) se quitarán de la lista de qBittorrent \
                 (sin borrar archivos), para que no se queden sin encontrar sus archivos.",
                torrents = p.torrents
            )
            .to_string(),
            Style::new().fg(Color::Yellow),
        )));
    }
    if let Some((ruta, motivo)) = p.omitidos.first() {
        lineas.push(Line::from(Span::styled(
            t!(
                "No se moverán %{n} archivo(s) (p. ej. %{valor}: %{motivo}).",
                n = p.omitidos.len(),
                valor = aw_comun::api::nombre_de(ruta),
                motivo = motivo
            )
            .to_string(),
            Style::new().fg(Color::Gray),
        )));
    }
    let alto = (lineas.len() as u16 + 6).min(f.area().height.saturating_sub(2));
    let bloque = bloque(t!(" Organizar la biblioteca ")).title_bottom(
        Line::from(
            t!(
                " %{valor} mover · cualquier otra tecla: cancelar ",
                valor = t.texto(C::Confirmar, A::Si)
            )
            .to_string(),
        )
        .right_aligned(),
    );
    dibujar_dialogo(f, bloque, lineas, 100, alto, true);
}

fn dibujar_confirmacion(f: &mut Frame, t: &Teclado, c: &Confirmacion) {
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
        t!("Se borran del disco del servidor (con sus subtítulos externos). No se puede deshacer."),
        Style::new().fg(Color::Red),
    )));
    let alto = lineas.len() as u16 + 4;
    let bloque = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::Red))
        .title(t!(" Borrar del servidor "))
        .title_bottom(
            Line::from(vec![
                Span::styled(
                    format!(" {} ", t.texto(C::Confirmar, A::Si)),
                    Style::new().fg(Color::Black).bg(Color::Red).bold(),
                ),
                Span::raw(t!(" borrar · cualquier otra tecla: cancelar ")),
            ])
            .right_aligned(),
        );
    dibujar_dialogo(f, bloque, lineas, 100, alto, false);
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
        assert!(
            texto.contains("ep 7 · 8 en"),
            "falta el emitido y el próximo episodio: {texto}"
        );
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
        let mut ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        ficha.enlaces = serde_json::from_str(
            r#"[{"site": "Crunchyroll", "type": "STREAMING", "language": null, "url": ""},
                {"site": "Twitter", "type": "SOCIAL", "language": "Japanese", "url": ""},
                {"site": "Netflix", "type": "STREAMING", "language": "Spanish", "url": ""}]"#,
        )
        .unwrap();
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
        for (ancho, alto) in [(120, 50), (50, 12), (10, 4)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let s = texto(&t);
                assert!(s.contains("Sinopsis"));
                assert!(s.contains("En tu lista"));
                assert!(s.contains("Emitido en") && s.contains("Netflix (español)"));
                assert!(!s.contains("Twitter"));
                println!("{}", t.backend());
            }
        }
    }
}
