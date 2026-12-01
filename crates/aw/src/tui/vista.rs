//! Dibujo de la interfaz.

use aw_comun::anilist::Estado;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, Clear, List, ListItem, Padding, Paragraph, Row, Table, Tabs, Wrap,
    },
};

use super::app::{App, Modo};
use crate::lista;

const ACENTO: Color = Color::Cyan;

pub fn dibujar(f: &mut Frame, app: &mut App) {
    let [cabecera, tabla, detalle, barra] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(5),
        Constraint::Length(1),
    ])
    .areas(f.area());

    dibujar_pestañas(f, app, cabecera);
    dibujar_tabla(f, app, tabla);
    dibujar_detalle(f, app, detalle);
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
        Modo::Ayuda => dibujar_ayuda(f),
        Modo::Normal | Modo::Filtro => {}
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

fn dibujar_pestañas(f: &mut Frame, app: &App, area: Rect) {
    let [arriba, _] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let [izq, der] = Layout::horizontal([Constraint::Min(0), Constraint::Length(24)]).areas(arriba);
    let titulos: Vec<Line> = Estado::TODOS
        .iter()
        .map(|&e| Line::from(format!("{} {}", e.nombre(), app.cuenta(e))))
        .collect();
    let tabs = Tabs::new(titulos)
        .select(app.pestaña)
        .highlight_style(Style::new().fg(ACENTO).bold().underlined())
        .divider(Span::styled(" │ ", Style::new().dark_gray()));
    f.render_widget(tabs, izq);
    let usuario = Paragraph::new(Line::from(vec![
        Span::styled("aw", Style::new().fg(ACENTO).bold()),
        Span::styled(
            format!(" · {}", app.sesion.usuario),
            Style::new().dark_gray(),
        ),
    ]))
    .alignment(Alignment::Right);
    f.render_widget(usuario, der);
}

fn dibujar_tabla(f: &mut Frame, app: &mut App, area: Rect) {
    let visibles = app.visibles();
    let estado = app.estado_actual();
    let filas: Vec<Row> = visibles
        .iter()
        .map(|&i| {
            let e = &app.entradas[i];
            let mut progreso = Span::raw(lista::texto_progreso(e));
            // En «Viendo», resaltar si hay episodios emitidos sin ver.
            if matches!(estado, Estado::Current | Estado::Repeating)
                && lista::episodios_disponibles(e).is_some_and(|n| n > 0)
            {
                progreso = progreso.style(Style::new().fg(Color::Yellow).bold());
            }
            let marca = if app.sin_guardar(e.media.id) {
                Span::styled("●", Style::new().fg(Color::Yellow))
            } else {
                Span::raw(" ")
            };
            Row::new(vec![
                Cell::from(Line::from(vec![
                    marca,
                    Span::raw(" "),
                    Span::raw(e.media.titulo.preferido.clone()),
                ])),
                Cell::from(Line::from(progreso).alignment(Alignment::Right)),
                Cell::from(Line::from(lista::texto_puntuacion(e)).alignment(Alignment::Right)),
                Cell::from(lista::texto_formato(e)),
                Cell::from(Span::styled(
                    lista::texto_proximo(e),
                    Style::new().dark_gray(),
                )),
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from("  Título"),
        Cell::from(Line::from("Progreso").alignment(Alignment::Right)),
        Cell::from(Line::from("Nota").alignment(Alignment::Right)),
        Cell::from("Tipo"),
        Cell::from("Próximo"),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let mut titulo = format!(" {} ", estado.nombre());
    if !app.filtro.is_empty() {
        titulo.push_str(&format!("· filtro «{}» ", app.filtro));
    }
    let pie = format!(" orden: {} ", app.orden.nombre());

    let vacio = filas.is_empty();
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(1),
            Constraint::Length(9),
            Constraint::Length(5),
            Constraint::Length(9),
            Constraint::Length(16),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block(bloque(&titulo).title_bottom(Line::from(pie).right_aligned()))
    .row_highlight_style(
        Style::new()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("›");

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

    let episodios = match e.media.episodios {
        Some(1) => "1 episodio".to_string(),
        Some(n) => format!("{n} episodios"),
        None => "episodios: ?".to_string(),
    };
    let mut info = vec![
        lista::texto_formato(e).to_string(),
        episodios,
        lista::texto_emision(e).to_string(),
    ];
    if let Some(n) = lista::episodios_disponibles(e).filter(|&n| n > 0) {
        info.push(format!("{n} sin ver"));
    }
    let proximo = lista::texto_proximo(e);
    if !proximo.is_empty() {
        info.push(proximo);
    }

    let lineas = vec![
        Line::from(Span::styled(t.preferido.clone(), Style::new().bold())),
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

fn dibujar_barra(f: &mut Frame, app: &App, area: Rect) {
    let [izq, der] = Layout::horizontal([Constraint::Min(0), Constraint::Length(28)]).areas(area);

    let izquierda = if let Modo::Filtro = app.modo {
        Line::from(vec![
            Span::styled(" / ", Style::new().fg(ACENTO).bold()),
            Span::raw(app.filtro.clone()),
            Span::styled("▏", Style::new().fg(ACENTO)),
            Span::styled("   Intro: aceptar · Esc: borrar", Style::new().dark_gray()),
        ])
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
        Line::from(Span::styled(
            " +/- episodio · e estado · s nota · / filtrar · r recargar · ? ayuda · q salir",
            Style::new().dark_gray(),
        ))
    };
    f.render_widget(Paragraph::new(izquierda), izq);

    let derecha = if app.saliendo() {
        Span::styled("guardando… ", Style::new().fg(Color::Yellow))
    } else if app.cargando || app.enviando > 0 {
        Span::styled("⟳ sincronizando ", Style::new().fg(ACENTO))
    } else if app.num_pendientes() > 0 {
        Span::styled(
            format!("● {} sin guardar ", app.num_pendientes()),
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

fn dibujar_ayuda(f: &mut Frame) {
    let teclas = [
        ("←/→  h/l  Tab", "cambiar de lista"),
        ("1-6", "ir a una lista"),
        ("↑/↓  j/k", "moverse"),
        ("g / G", "inicio / final"),
        ("+  /  -", "episodio siguiente / anterior"),
        ("e", "cambiar estado"),
        ("s", "puntuar (0-10)"),
        ("/", "filtrar por título"),
        ("o", "cambiar orden"),
        ("a", "abrir en AniList"),
        ("r", "recargar desde AniList"),
        ("q  Esc", "salir"),
    ];
    let lineas: Vec<Line> = teclas
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(format!(" {k:<16}"), Style::new().fg(ACENTO).bold()),
                Span::raw(*d),
            ])
        })
        .collect();
    let area = centrado(f.area(), 52, teclas.len() as u16 + 2);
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
    use super::*;
    use crate::config::Sesion;
    use aw_comun::anilist::{Entrada, Media, ProximoEpisodio, Titulo};
    use ratatui::{Terminal, backend::TestBackend};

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

    #[test]
    fn dibuja_sin_paniquear() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let mut app = App::new(sesion, tx);
        app.entradas = vec![
            entrada(1, "Sousou no Frieren", Estado::Current, 5),
            entrada(2, "Dandadan", Estado::Current, 7),
            entrada(3, "Kusuriya no Hitorigoto", Estado::Planning, 0),
        ];
        app.tabla.select(Some(0));
        for (ancho, alto) in [(120, 30), (60, 15), (20, 6)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let texto: String = t
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect();
                assert!(texto.contains("Viendo 2"));
                assert!(texto.contains("Sousou no Frieren"));
                println!("{}", t.backend());
            }
        }
    }
}
