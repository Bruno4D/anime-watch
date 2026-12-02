//! Dibujo de la interfaz.

use aw_comun::anilist::{Entrada, Estado, Ficha};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect, Size},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, Clear, List, ListItem, Padding, Paragraph, Row, Table, Tabs, Wrap,
    },
};
use std::collections::HashMap;

use ratatui_image::picker::Picker;
use ratatui_image::{FilterType, Image, Resize};

use super::app::{App, Carga, EstadoServidor, Grupo, Modo, Orden, OrdenTorrents, Portada, Seccion};

mod biblioteca;
mod torrents;
use crate::lista::{self, Emision};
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
        Seccion::Lista | Seccion::Torrents if app.ficha().is_some() => {
            dibujar_ficha(f, app, cuerpo)
        }
        Seccion::Lista => dibujar_lista(f, app, cuerpo),
        Seccion::Biblioteca => biblioteca::dibujar_biblioteca(f, app, cuerpo),
        Seccion::Torrents => torrents::dibujar_torrents(f, app, cuerpo),
    }
    dibujar_barra(f, app, barra);

    match &mut app.modo {
        Modo::Estado(estado) => {
            let area = centrado(f.area(), 26, Estado::TODOS.len() as u16 + 2);
            let items: Vec<ListItem> = Estado::TODOS
                .iter()
                .map(|e| ListItem::new(e.nombre()))
                .collect();
            let lista = List::new(items)
                .block(bloque(" Cambiar estado "))
                .highlight_style(Style::new().bg(ACENTO).fg(Color::Black))
                .highlight_symbol("› ");
            f.render_widget(Clear, area);
            f.render_stateful_widget(lista, area, estado);
        }
        Modo::Orden(estado) => {
            let area = centrado(f.area(), 66, Orden::TODOS.len() as u16 + 2);
            let items: Vec<ListItem> = Orden::TODOS
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    ListItem::new(Line::from(vec![
                        Span::raw(format!("{} {:<18}", i + 1, primera_mayuscula(o.nombre()))),
                        Span::styled(o.descripcion(), Style::new().dark_gray()),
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
        Modo::OrdenTorrents(estado) => {
            let area = centrado(f.area(), 70, OrdenTorrents::TODOS.len() as u16 + 2);
            let items: Vec<ListItem> = OrdenTorrents::TODOS
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    ListItem::new(Line::from(vec![
                        Span::raw(format!("{} {:<14}", i + 1, primera_mayuscula(o.nombre()))),
                        Span::styled(o.descripcion(), Style::new().dark_gray()),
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
        Modo::Ayuda => dibujar_ayuda(f),
        Modo::Normal | Modo::Filtro => {}
    }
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

// ---------- lista ----------

fn dibujar_lista(f: &mut Frame, app: &mut App, area: Rect) {
    let [pestañas, tabla, detalle] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(5),
    ])
    .areas(area);

    let titulos: Vec<Line> = Grupo::TODOS
        .iter()
        .map(|&g| Line::from(format!("{} {}", g.nombre(), app.cuenta(g))))
        .collect();
    let indice = Grupo::TODOS.iter().position(|&g| g == app.grupo);
    let tabs = Tabs::new(titulos)
        .select(indice)
        .highlight_style(Style::new().fg(ACENTO).bold())
        .divider(Span::styled("·", Style::new().dark_gray()));
    f.render_widget(tabs, pestañas);

    dibujar_tabla(f, app, tabla);
    dibujar_detalle(f, app, detalle);
}

/// Estilo del título según el estado de sus episodios.
fn estilo_titulo(app: &App, grupo: Grupo, e: &Entrada) -> Style {
    let estilo = Style::new();
    if grupo != Grupo::Completado && app.siguiente_descargado(e) {
        estilo.fg(COLOR_DESCARGADO)
    } else if grupo == Grupo::Viendo && lista::episodios_disponibles(e).is_some_and(|n| n > 0) {
        estilo.fg(COLOR_DISPONIBLE)
    } else if e.estado == Estado::Repeating {
        estilo.fg(COLOR_REVIENDO)
    } else {
        estilo
    }
}

fn dibujar_tabla(f: &mut Frame, app: &mut App, area: Rect) {
    let visibles = app.visibles();
    let grupo = app.grupo;
    let seleccion = app.tabla.selected();
    let filas: Vec<Row> = visibles
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let e = &app.entradas[i];
            // En la fila seleccionada, el texto atenuado se aclara para que se lea sobre el fondo.
            let tenue = if seleccion == Some(pos) {
                Style::new().fg(Color::Gray)
            } else {
                Style::new().dark_gray()
            };
            // Solo la fila seleccionada se abre con «›» (y se cierra con «‹» al final);
            // el resto queda pegado a la izquierda.
            let apertura = if seleccion == Some(pos) {
                Span::styled(" › ", Style::new().fg(ACENTO))
            } else {
                Span::raw(" ")
            };
            let mut titulo = vec![apertura, indicador(lista::emision(e))];
            if e.estado == Estado::Repeating {
                titulo.push(Span::styled("↻ ", Style::new().fg(COLOR_REVIENDO)));
            }
            titulo.push(Span::styled(
                e.media.titulo.preferido.clone(),
                estilo_titulo(app, grupo, e),
            ));
            // Cambio aún no enviado a AniList.
            if app.sin_guardar(e.media.id) {
                titulo.push(Span::styled(" *", Style::new().fg(Color::Yellow).bold()));
            }
            let formato = textos::formato(e.media.formato.as_deref().unwrap_or(""));
            Row::new(vec![
                Cell::from(Line::from(titulo)),
                Cell::from(Line::from(lista::texto_progreso(e)).alignment(Alignment::Right)),
                Cell::from(texto_servidor(app, e)),
                Cell::from(Line::from(lista::texto_puntuacion(e)).alignment(Alignment::Right)),
                Cell::from(formato.to_string()),
                Cell::from(Span::styled(lista::texto_proximo(e), tenue)),
                // Cierre de la selección: › … ‹
                Cell::from(if seleccion == Some(pos) { "‹ " } else { "" })
                    .style(Style::new().fg(ACENTO)),
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from("   Título"),
        Cell::from(Line::from("Progreso").alignment(Alignment::Right)),
        Cell::from("Servidor"),
        Cell::from(Line::from("Nota").alignment(Alignment::Right)),
        Cell::from("Tipo"),
        Cell::from("Próximo"),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let mut titulo = format!(" {} ", grupo.nombre());
    if !app.filtro.is_empty() {
        titulo.push_str(&format!("· filtro «{}» ", app.filtro));
    }
    let leyenda = Line::from(vec![
        Span::raw(" "),
        Span::styled("■", Style::new().fg(COLOR_DESCARGADO)),
        Span::styled(" descargado  ", Style::new().dark_gray()),
        Span::styled("■", Style::new().fg(COLOR_DISPONIBLE)),
        Span::styled(" disponible  ", Style::new().dark_gray()),
        Span::styled("■", Style::new().fg(COLOR_REVIENDO)),
        Span::styled(" reviendo   ", Style::new().dark_gray()),
        indicador(Emision::Emitiendo),
        Span::styled("en emisión  ", Style::new().dark_gray()),
        indicador(Emision::Finalizado),
        Span::styled("finalizado  ", Style::new().dark_gray()),
        indicador(Emision::PorEstrenar),
        Span::styled("por estrenar  ", Style::new().dark_gray()),
        indicador(Emision::Cancelado),
        Span::styled("cancelado ", Style::new().dark_gray()),
    ]);
    let orden = Line::from(format!(" orden: {} ", app.orden.nombre())).right_aligned();

    let vacio = filas.is_empty();
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(1),
            Constraint::Length(9),
            Constraint::Length(ANCHO_SERVIDOR),
            Constraint::Length(5),
            Constraint::Length(9),
            Constraint::Length(16),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block(bloque(&titulo).title_bottom(leyenda).title_bottom(orden))
    .row_highlight_style(
        Style::new()
            .bg(FONDO_SELECCION)
            .add_modifier(Modifier::BOLD),
    );

    f.render_stateful_widget(tabla, area, &mut app.tabla);

    if vacio {
        let texto = if app.cargando && app.entradas.is_empty() {
            "Cargando lista de AniList…"
        } else if !app.filtro.is_empty() {
            "Nada coincide con el filtro."
        } else {
            "No hay nada aquí."
        };
        let area = centrado(area, texto.chars().count() as u16, 1);
        f.render_widget(Paragraph::new(texto).dark_gray(), area);
    }
}

const ANCHO_SERVIDOR: u16 = 12;

/// Episodios que hay en el servidor («1-5, 7» o «12 eps» si no cabe). En verde si está el
/// siguiente por ver; vacío si no hay ninguno.
fn texto_servidor<'a>(app: &App, e: &Entrada) -> Span<'a> {
    let Some(eps) = app.descargados.get(&e.media.id).filter(|m| !m.is_empty()) else {
        return Span::raw("");
    };
    let mut texto = crate::servidor::rangos(eps.keys().copied()).replace(", ", ",");
    if texto.chars().count() > ANCHO_SERVIDOR as usize {
        texto = format!("{} eps", eps.len());
    }
    let color = if app.siguiente_descargado(e) {
        COLOR_DESCARGADO
    } else {
        Color::Gray
    };
    Span::styled(texto, Style::new().fg(color))
}

fn dibujar_detalle(f: &mut Frame, app: &App, area: Rect) {
    let bloque = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().dark_gray())
        .padding(Padding::horizontal(1));
    let Some(e) = app.seleccionada() else {
        f.render_widget(bloque, area);
        return;
    };
    let t = &e.media.titulo;
    let mut alternativos: Vec<&str> = [
        t.romaji.as_deref(),
        t.english.as_deref(),
        t.native.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| *s != t.preferido)
    .collect();
    alternativos.dedup();

    let mut info = vec![
        textos::formato(e.media.formato.as_deref().unwrap_or("")).to_string(),
        texto_episodios(e.media.episodios),
        textos::emision(e.media.emision.as_deref().unwrap_or("")).to_string(),
    ];
    if let Some(n) = lista::episodios_disponibles(e).filter(|&n| n > 0) {
        info.push(format!("{n} sin ver"));
    }
    if let Some(d) = app.texto_descargados(e.media.id) {
        info.push(format!("en el servidor: {d}"));
    }
    if let Some(s) = app.seguimiento(e.media.id) {
        info.push(format!("descarga automática: {}", s.grupo));
    }
    let proximo = lista::texto_proximo(e);
    if !proximo.is_empty() {
        info.push(proximo);
    }

    let lineas = vec![
        Line::from(vec![
            Span::styled(t.preferido.clone(), Style::new().bold()),
            Span::styled("   Intro: ver ficha", Style::new().dark_gray()),
        ]),
        Line::from(Span::styled(
            alternativos.join(" · "),
            Style::new().dark_gray(),
        )),
        Line::from(info.join(" · ")),
    ];
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque)
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn texto_episodios(n: Option<u32>) -> String {
    match n {
        Some(1) => "1 episodio".into(),
        Some(n) => format!("{n} episodios"),
        None => "episodios: ?".into(),
    }
}

// ---------- ficha ----------

fn dibujar_ficha(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(vista) = app.ficha() else { return };
    let id = vista.media_id;
    let ficha = match app.fichas.get(&id) {
        Some(Carga::Lista(ficha)) => ficha.clone(),
        otro => {
            let texto = match otro {
                Some(Carga::Error(e)) => format!("No se pudo cargar la ficha: {e}"),
                _ => "Cargando ficha…".to_string(),
            };
            f.render_widget(bloque(" Ficha "), area);
            let area = centrado(area, texto.chars().count() as u16, 1);
            f.render_widget(Paragraph::new(texto).dark_gray(), area);
            return;
        }
    };

    let titulo = format!(" {} ", ficha.titulo.preferido);
    let exterior = bloque(&titulo)
        .title_bottom(
            Line::from(" Esc: volver · ↑/↓: desplazar · ←/→ + Intro: relacionados · a: AniList ")
                .right_aligned(),
        )
        .padding(Padding::new(2, 2, 1, 0));
    let interior = exterior.inner(area);
    f.render_widget(exterior, area);

    let ancho_portada = (interior.width / 4).clamp(16, 36);
    let [izq, _, der] = Layout::horizontal([
        Constraint::Length(ancho_portada),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(interior);

    // Columna izquierda: portada + datos.
    let alto_portada = dibujar_portada(f, &app.picker, &mut app.portadas, id, izq);
    let datos = Rect {
        y: izq.y + alto_portada + 1,
        height: izq.height.saturating_sub(alto_portada + 1),
        ..izq
    };
    f.render_widget(
        Paragraph::new(lineas_datos(&ficha)).wrap(Wrap { trim: true }),
        datos,
    );

    // Columna derecha: texto desplazable.
    let lineas = lineas_ficha(app, &ficha);
    let parrafo = Paragraph::new(lineas).wrap(Wrap { trim: false });
    let total = parrafo.line_count(der.width) as u16;
    let maximo = total.saturating_sub(der.height);
    let scroll = app.ficha().map(|v| v.scroll.min(maximo)).unwrap_or(0);
    f.render_widget(parrafo.scroll((scroll, 0)), der);
    if let Some(v) = app.ficha_mut().as_mut() {
        v.scroll = scroll;
    }
}

/// Dibuja la portada arriba del área y devuelve cuántas filas ocupa.
fn dibujar_portada(
    f: &mut Frame,
    picker: &Picker,
    portadas: &mut HashMap<u64, Carga<Portada>>,
    id: u64,
    area: Rect,
) -> u16 {
    let fuente = picker.font_size();
    let Some(Carga::Lista(portada)) = portadas.get_mut(&id) else {
        let texto = match portadas.get(&id) {
            Some(Carga::Cargando) => "cargando portada…",
            _ => "sin portada",
        };
        let alto = (area.width * 3 / 4).min(area.height);
        let hueco = Rect {
            height: alto,
            ..area
        };
        f.render_widget(
            Paragraph::new(texto)
                .dark_gray()
                .alignment(Alignment::Center)
                .block(Block::bordered().border_style(Style::new().dark_gray())),
            hueco,
        );
        return alto;
    };

    // Alto necesario para que la portada ocupe todo el ancho, sin pasarse del área.
    let (w, h) = (
        portada.imagen.width().max(1),
        portada.imagen.height().max(1),
    );
    let filas = (u32::from(area.width) * u32::from(fuente.width) * h)
        / (w * u32::from(fuente.height.max(1)));
    let tamaño = Size::new(area.width, (filas as u16).clamp(1, area.height.max(1)));

    let reutilizable = matches!(&portada.protocolo, Some((s, _)) if *s == tamaño);
    if !reutilizable {
        let nuevo = picker.new_protocol(
            portada.imagen.clone(),
            tamaño,
            Resize::Fit(Some(FilterType::Triangle)),
        );
        portada.protocolo = nuevo.ok().map(|p| (tamaño, p));
    }
    let Some((_, protocolo)) = &portada.protocolo else {
        return 0;
    };
    let real = protocolo.size();
    let destino = Rect {
        x: area.x + (area.width.saturating_sub(real.width)) / 2,
        y: area.y,
        width: real.width.min(area.width),
        height: real.height.min(area.height),
    };
    f.render_widget(Image::new(protocolo), destino);
    destino.height
}

fn dato(clave: &str, valor: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{clave}: "), Style::new().fg(ACENTO)),
        Span::raw(valor),
    ])
}

fn lineas_datos(ficha: &Ficha) -> Vec<Line<'static>> {
    let mut v = vec![];
    v.push(dato(
        "Formato",
        textos::formato(ficha.format.as_deref().unwrap_or("")).into(),
    ));
    let episodios = match ficha.episodes {
        Some(n) => n.to_string(),
        None => "?".into(),
    };
    v.push(dato("Episodios", episodios));
    if let Some(d) = ficha.duration {
        v.push(dato("Duración", format!("{d} min")));
    }
    v.push(dato(
        "Estado",
        textos::emision(ficha.status.as_deref().unwrap_or("")).into(),
    ));
    if let (Some(t), Some(a)) = (&ficha.season, ficha.season_year) {
        v.push(dato("Temporada", format!("{} {a}", textos::temporada(t))));
    }
    if let Some(i) = textos::fecha(&ficha.inicio) {
        v.push(dato("Inicio", i));
    }
    if let Some(fi) = textos::fecha(&ficha.fin) {
        v.push(dato("Fin", fi));
    }
    if let Some(s) = &ficha.source {
        v.push(dato("Fuente", textos::fuente(s).into()));
    }
    if !ficha.studios.nodes.is_empty() {
        let estudios: Vec<&str> = ficha
            .studios
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        v.push(dato("Estudio", estudios.join(", ")));
    }
    if let Some(n) = ficha.nota_media {
        v.push(dato("Nota media", format!("{:.1}", f64::from(n) / 10.0)));
    }
    if let Some(p) = ficha.popularity {
        v.push(dato("Popularidad", p.to_string()));
    }
    if let Some(p) = &ficha.proximo {
        v.push(dato("Próximo", format!("ep {}", p.episodio)));
    }
    v
}

fn encabezado(texto: &str) -> Line<'_> {
    Line::from(Span::styled(texto, Style::new().fg(ACENTO).bold()))
}

fn lineas_ficha<'a>(app: &'a App, ficha: &'a Ficha) -> Vec<Line<'a>> {
    let mut v: Vec<Line> = vec![];
    let t = &ficha.titulo;
    v.push(Line::from(Span::styled(
        t.preferido.as_str(),
        Style::new().bold(),
    )));
    for alt in [&t.english, &t.native].into_iter().flatten() {
        if *alt != t.preferido {
            v.push(Line::from(Span::styled(
                alt.as_str(),
                Style::new().dark_gray(),
            )));
        }
    }
    v.push(Line::default());

    // Mi lista
    let mi_lista = match app.entrada(ficha.id) {
        Some(e) => {
            let mut spans = vec![
                Span::styled("En tu lista: ", Style::new().fg(ACENTO)),
                Span::styled(e.estado.nombre(), Style::new().bold()),
                Span::raw(format!(" · {}", lista::texto_progreso(e))),
            ];
            if e.puntuacion > 0.0 {
                spans.push(Span::raw(format!(" · nota {}", lista::texto_puntuacion(e))));
            }
            spans.push(Span::styled(
                "   (+/- episodio · e estado · s nota)",
                Style::new().dark_gray(),
            ));
            Line::from(spans)
        }
        None => Line::from(Span::styled(
            "No está en tu lista",
            Style::new().dark_gray(),
        )),
    };
    v.push(mi_lista);
    if let Some(d) = app.texto_descargados(ficha.id) {
        v.push(Line::from(vec![
            Span::styled("En el servidor: ", Style::new().fg(ACENTO)),
            Span::raw(format!("episodios {d}")),
            Span::styled("   (p reproducir el siguiente)", Style::new().dark_gray()),
        ]));
    }
    if let Some(s) = app.seguimiento(ficha.id) {
        let mut spans = vec![
            Span::styled("Descarga automática: ", Style::new().fg(ACENTO)),
            Span::raw(torrents::texto_seguimiento(s)),
        ];
        if let Some(e) = &s.estado {
            spans.push(Span::styled(format!(" · {e}"), Style::new().dark_gray()));
        }
        v.push(Line::from(spans));
    }

    if !ficha.genres.is_empty() {
        let mut spans = vec![];
        for (i, g) in ficha.genres.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                format!(" {} ", textos::genero(g)),
                Style::new().fg(Color::Black).bg(Color::Gray),
            ));
        }
        v.push(Line::default());
        v.push(Line::from(spans));
    }

    v.push(Line::default());
    v.push(encabezado("Sinopsis"));
    match ficha.description.as_deref() {
        Some(d) if !d.trim().is_empty() => {
            for linea in textos::limpiar_descripcion(d).lines() {
                v.push(Line::from(linea.to_string()));
            }
        }
        _ => v.push(Line::from(Span::styled(
            "Sin sinopsis.",
            Style::new().dark_gray(),
        ))),
    }

    let mut alternativos: Vec<&str> = t
        .romaji
        .iter()
        .map(String::as_str)
        .filter(|r| *r != t.preferido)
        .collect();
    alternativos.extend(ficha.synonyms.iter().map(String::as_str));
    if !alternativos.is_empty() {
        v.push(Line::default());
        v.push(encabezado("Títulos alternativos"));
        for a in alternativos {
            v.push(Line::from(format!("• {a}")));
        }
    }

    let etiquetas: Vec<String> = ficha
        .tags
        .iter()
        .filter(|t| !t.spoiler)
        .take(12)
        .map(|t| match t.rank {
            Some(r) => format!("{} {r}%", t.name),
            None => t.name.clone(),
        })
        .collect();
    if !etiquetas.is_empty() {
        v.push(Line::default());
        v.push(encabezado("Etiquetas"));
        v.push(Line::from(Span::styled(
            etiquetas.join(" · "),
            Style::new().dark_gray(),
        )));
    }

    let relaciones = app.relaciones_ficha();
    if !relaciones.is_empty() {
        let sel = app.ficha().map(|f| f.relacion).unwrap_or(0);
        v.push(Line::default());
        v.push(encabezado("Relacionados"));
        for (i, r) in relaciones.iter().enumerate() {
            let elegida = i == sel;
            let estilo = if elegida {
                Style::new().fg(ACENTO).bold()
            } else {
                Style::new()
            };
            let formato = textos::formato(r.node.format.as_deref().unwrap_or(""));
            let mut spans = vec![
                Span::styled(if elegida { "› " } else { "  " }, Style::new().fg(ACENTO)),
                Span::styled(
                    format!("{}: ", textos::relacion(&r.tipo)),
                    Style::new().dark_gray(),
                ),
                Span::styled(r.node.title.preferido.clone(), estilo),
                Span::styled(format!(" ({formato})"), Style::new().dark_gray()),
            ];
            if let Some(e) = app.entrada(r.node.id) {
                spans.push(Span::styled(
                    format!("  [{}]", e.estado.nombre()),
                    Style::new().fg(Color::Green),
                ));
            }
            v.push(Line::from(spans));
        }
    }
    v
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
            (Seccion::Lista | Seccion::Torrents, true) => {
                " Esc volver · +/- episodio · e estado · s nota · ? ayuda"
            }
            (Seccion::Biblioteca, _) => {
                " Tab sección · ←/→ vista · / filtrar · Intro vincular · p reproducir · espacio marcar · d borrar · D borrar anime · o organizar · ? ayuda"
            }
            (Seccion::Torrents, _) => {
                " Tab sección · / nueva búsqueda · e editar · Intro descargar · i info · o orden · f grupos · s automática · c comprobar · a ver en nyaa · ? ayuda"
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
    } else if app.cargando || app.enviando > 0 {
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

fn dibujar_plan_organizar(f: &mut Frame, p: &aw_comun::api::PlanOrganizar) {
    // Cuántos archivos van a cada carpeta.
    let mut carpetas: Vec<(String, usize)> = Vec::new();
    for m in &p.movimientos {
        let c = m.hasta.rsplit_once('/').map_or("", |(c, _)| c).to_string();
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
    if !p.omitidos.is_empty() {
        let (ruta, motivo) = &p.omitidos[0];
        lineas.push(Line::from(Span::styled(
            format!(
                "No se moverán {} archivo(s) (p. ej. {}: {motivo}).",
                p.omitidos.len(),
                ruta.rsplit('/').next().unwrap_or(ruta)
            ),
            Style::new().fg(Color::Gray),
        )));
    }
    let ancho = f.area().width.saturating_sub(4).min(100);
    let alto = (lineas.len() as u16 + 6).min(f.area().height.saturating_sub(2));
    let area = centrado(f.area(), ancho, alto);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas)
            .block(
                bloque(" Organizar la biblioteca ")
                    .title_bottom(
                        Line::from(" s mover · cualquier otra tecla: cancelar ").right_aligned(),
                    )
                    .padding(Padding::new(2, 2, 1, 0)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn dibujar_confirmacion(f: &mut Frame, c: &super::app::Confirmacion) {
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
    let ancho = (f.area().width.saturating_sub(4)).min(100);
    let alto = lineas.len() as u16 + 4;
    let area = centrado(f.area(), ancho, alto);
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
        )
        .padding(Padding::new(2, 2, 1, 0));
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn dibujar_ayuda(f: &mut Frame) {
    let teclas = [
        ("Tab  F1/F2/F3", "cambiar de sección"),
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
        ("e", "cambiar estado · Torrents: editar la búsqueda"),
        ("s", "puntuar (0-10) · Torrents: descarga automática"),
        ("/", "filtrar · Torrents: búsqueda nueva"),
        (
            "←/→  Inicio/Fin",
            "al escribir: mover el cursor (Ctrl+W/U borra)",
        ),
        ("o", "elegir orden (también en Torrents)"),
        ("f", "Torrents: tus grupos preferidos"),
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
    let area = centrado(f.area(), 58, lineas.len() as u16 + 2);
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
    use super::*;
    use crate::config::Sesion;
    use aw_comun::anilist::{Media, ProximoEpisodio, Titulo};
    use crossterm::event::{Event, KeyCode};
    use ratatui::{Terminal, backend::TestBackend};
    use ratatui_image::picker::Picker;

    fn entrada(id: u64, titulo: &str, estado: Estado, progreso: u32) -> Entrada {
        Entrada {
            id,
            estado,
            progreso,
            puntuacion: 85.0,
            actualizado: 0,
            media: Media {
                id,
                titulo: Titulo {
                    preferido: titulo.into(),
                    romaji: Some(titulo.into()),
                    english: Some(format!("{titulo} (EN)")),
                    native: None,
                },
                episodios: Some(12),
                formato: Some("TV".into()),
                emision: Some("RELEASING".into()),
                proximo: Some(ProximoEpisodio {
                    episodio: 8,
                    emision: 0,
                }),
                url: String::new(),
                synonyms: vec![],
            },
        }
    }

    fn app() -> App {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let mut app = App::new(
            sesion,
            crate::config::Config::default(),
            tx,
            Picker::halfblocks(),
        );
        app.entradas = vec![
            entrada(1, "Sousou no Frieren", Estado::Current, 5),
            entrada(2, "Dandadan", Estado::Current, 7),
            entrada(3, "Kusuriya no Hitorigoto", Estado::Planning, 0),
            entrada(4, "Cowboy Bebop", Estado::Repeating, 3),
        ];
        app.tabla.select(Some(0));
        // Episodios en el servidor: Cowboy Bebop (progreso 3) tiene el 4 → verde;
        // Dandadan (progreso 7) tiene episodios sueltos pero no el 8.
        let archivo = |media_id: u64, ep: u32| aw_comun::api::Archivo {
            ruta: format!("{media_id}-{ep}.mkv"),
            tamaño: 1,
            modificado: 0,
            analisis: Default::default(),
            media_id: Some(media_id),
            titulo_anime: None,
            episodio: Some(ep),
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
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
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let config = crate::config::Config {
            servidor: Some(crate::config::ConfigServidor {
                url: "http://127.0.0.1:9".into(),
                token: "t".into(),
            }),
            ..Default::default()
        };
        let mut app = App::new(sesion, config, tx, Picker::halfblocks());
        let ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        let mut frieren = entrada(1, "Sousou no Frieren", Estado::Current, 5);
        frieren.media.id = ficha.id;
        app.entradas = vec![frieren];
        let ruta = "Carpeta de prueba/[Grupo] Sousou no Frieren - 06 [1080p].mkv";
        let analisis = aw_comun::nombre::analizar(ruta.rsplit('/').next().unwrap());
        app.archivos = vec![aw_comun::api::Archivo {
            ruta: ruta.into(),
            tamaño: 1,
            modificado: 0,
            episodio: None,
            analisis,
            media_id: None,
            titulo_anime: None,
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        }];
        app.seccion = Seccion::Biblioteca;
        app.tabla_biblioteca.select(Some(0));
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
        app.entradas[3].media.id = id;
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
