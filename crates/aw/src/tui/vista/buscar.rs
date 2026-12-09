//! Dibujo de la sección «Buscar» (anime en AniList).

use aw_comun::anilist::{Filtros, ResultadoBusqueda};

use super::*;
use crate::tui::app::{
    EditorFiltros, FilaFiltro, Selector, descripcion_orden, elegida, nombre_orden, nombre_temporada,
};

pub(super) fn dibujar_buscar(f: &mut Frame, app: &mut App, area: Rect) {
    let [busqueda, filtros, tabla, detalle] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(5),
    ])
    .areas(area);
    dibujar_campo(f, app, busqueda);
    dibujar_resumen(f, app, filtros);
    dibujar_resultados(f, app, tabla);
    dibujar_detalle_resultado(f, app, detalle);
}

fn texto_generos(generos: &[String]) -> String {
    generos
        .iter()
        .map(|g| textos::genero(g))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Filtros activos en una línea («tendencia · Otoño 2026 · TV · Acción»).
fn resumen(f: &Filtros) -> Vec<String> {
    let mut v = vec![nombre_orden(f.orden).to_string()];
    match (f.temporada, f.año) {
        (Some(t), Some(a)) => v.push(format!("{} {a}", nombre_temporada(t))),
        (Some(t), None) => v.push(nombre_temporada(t).into()),
        (None, Some(a)) => v.push(a.to_string()),
        (None, None) => {}
    }
    if let Some(x) = &f.formato {
        v.push(textos::formato(x).into());
    }
    if let Some(x) = &f.emision {
        v.push(textos::emision(x).to_lowercase());
    }
    if let Some(x) = &f.pais {
        v.push(textos::pais(x).into());
    }
    if !f.generos.is_empty() {
        v.push(texto_generos(&f.generos));
    }
    for e in &f.etiquetas {
        v.push(format!("#{e}"));
    }
    if f.ocultar_en_lista {
        v.push("sin los de tu lista".into());
    }
    v
}

fn dibujar_resumen(f: &mut Frame, app: &App, area: Rect) {
    let linea = Line::from(vec![
        Span::styled(" Filtros: ", Style::new().fg(ACENTO).bold()),
        Span::raw(resumen(&app.buscar.filtros).join(" · ")),
        Span::styled(
            "   f: cambiar · t: temporada · o: orden",
            Style::new().dark_gray(),
        ),
    ]);
    f.render_widget(Paragraph::new(linea), area);
}

fn dibujar_campo(f: &mut Frame, app: &App, area: Rect) {
    let b = &app.buscar;
    let mut spans = vec![Span::styled(" AniList: ", Style::new().fg(ACENTO).bold())];
    spans.extend(b.consulta.spans(
        Style::new().bold(),
        b.editando.then(|| Style::new().fg(ACENTO)),
    ));
    let pista = if b.buscando {
        "   buscando…"
    } else if b.editando {
        "   Intro: ver resultados · ↑/↓: moverse · Esc: dejar de escribir"
    } else if b.consulta.is_empty() {
        "/ buscar por nombre"
    } else {
        "   / editar la búsqueda"
    };
    spans.push(Span::styled(pista, Style::new().dark_gray()));
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Estado en tu lista («Viendo 3/12»), en verde; vacío si no está.
fn texto_en_lista<'a>(app: &App, id: u64) -> Span<'a> {
    match app.entrada(id) {
        Some(e) => Span::styled(
            format!("{} {}", e.estado.nombre(), entradas::texto_progreso(e)),
            Style::new().fg(Color::Green),
        ),
        None if app.sin_guardar(id) => Span::styled("añadiendo…", Style::new().fg(Color::Yellow)),
        None => Span::raw(""),
    }
}

fn dibujar_resultados(f: &mut Frame, app: &mut App, area: Rect) {
    let seleccion = app.buscar.tabla.selected();
    let filas: Vec<Row> = app
        .buscar
        .resultados
        .iter()
        .enumerate()
        .map(|(pos, r)| {
            let MarcasFila {
                apertura,
                cierre,
                tenue,
            } = marcas_fila(seleccion == Some(pos));
            let titulo = Line::from(vec![
                apertura,
                indicador(entradas::emision_de(r.status.as_deref())),
                Span::raw(r.titulo.preferido.clone()),
            ]);
            let episodios = r.episodes.map(|n| n.to_string()).unwrap_or_default();
            let año = r.season_year.map(|a| a.to_string()).unwrap_or_default();
            let nota = r.nota_media.map(|n| format!("{n}%")).unwrap_or_default();
            Row::new(vec![
                Cell::from(titulo),
                Cell::from(textos::formato(r.format.as_deref().unwrap_or("")).to_string()),
                Cell::from(Line::from(episodios).alignment(Alignment::Right)),
                Cell::from(Span::styled(año, tenue)),
                Cell::from(Line::from(nota).alignment(Alignment::Right)),
                Cell::from(texto_en_lista(app, r.id)),
                cierre,
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from("   Título"),
        Cell::from("Tipo"),
        Cell::from(Line::from("Eps").alignment(Alignment::Right)),
        Cell::from("Año"),
        Cell::from(Line::from("Nota").alignment(Alignment::Right)),
        Cell::from("En tu lista"),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let vacio = filas.is_empty();
    let b = &app.buscar;
    let titulo = match b.resultados.len() {
        0 => " Buscar en AniList ".to_string(),
        n if b.hay_mas => format!(" Buscar en AniList · {n}+ resultados "),
        n => format!(" Buscar en AniList · {n} resultados "),
    };
    let mut marco = bloque(&titulo);
    if !vacio && b.buscando {
        marco = marco.title_bottom(Line::from(" cargando más… ").right_aligned());
    }
    if let (false, Some(e)) = (vacio, &app.buscar.error) {
        // Quedan los resultados de antes: el error, abajo.
        marco = marco.title_bottom(Line::from(Span::styled(
            format!(" No se pudo buscar: {e} "),
            Style::new().fg(Color::Red),
        )));
    }
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(1),
            Constraint::Length(9),
            Constraint::Length(4),
            Constraint::Length(4),
            Constraint::Length(5),
            Constraint::Length(18),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block(marco)
    .row_highlight_style(estilo_seleccion());
    f.render_stateful_widget(tabla, area, &mut app.buscar.tabla);

    if vacio {
        let b = &app.buscar;
        let texto = if let Some(e) = &b.error {
            format!("No se pudo buscar: {e}")
        } else if b.buscando {
            "Buscando…".into()
        } else if b.consulta.trim().is_empty() {
            "Pulsa / para buscar un anime por nombre.".into()
        } else {
            "Sin resultados.".into()
        };
        mensaje_centrado(f, area, &texto);
    }
}

fn dibujar_detalle_resultado(f: &mut Frame, app: &App, area: Rect) {
    let bloque = bloque_detalle();
    let Some(r) = app.buscar.seleccionado() else {
        f.render_widget(bloque, area);
        return;
    };
    let pista = if app.entrada(r.id).is_some() {
        "   Intro: ficha · e: estado · b: torrents"
    } else {
        "   Intro: ficha · e: añadir a tu lista · b: torrents"
    };
    let lineas = vec![
        Line::from(vec![
            Span::styled(r.titulo.preferido.clone(), Style::new().bold()),
            Span::styled(pista, Style::new().dark_gray()),
        ]),
        Line::from(Span::styled(
            titulos_alternativos(r).join(" · "),
            Style::new().dark_gray(),
        )),
        Line::from(info(r).join(" · ")),
    ];
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque)
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn titulos_alternativos(r: &ResultadoBusqueda) -> Vec<&str> {
    let mut v: Vec<&str> = Vec::new();
    for t in r.titulos().skip(1) {
        if t != r.titulo.preferido && !v.contains(&t) {
            v.push(t);
        }
    }
    v
}

fn info(r: &ResultadoBusqueda) -> Vec<String> {
    let mut v = vec![
        textos::formato(r.format.as_deref().unwrap_or("")).to_string(),
        texto_episodios(r.episodes),
        textos::emision(r.status.as_deref().unwrap_or("")).to_string(),
    ];
    if let Some(a) = r.season_year {
        v.push(a.to_string());
    }
    if let Some(n) = r.nota_media {
        v.push(format!("nota media {n}%"));
    }
    v.retain(|s| !s.is_empty());
    v
}

// ---------- panel de filtros ----------

fn valor_fila(f: &Filtros, fila: FilaFiltro) -> (String, Option<&'static str>) {
    let cualquiera = || "cualquiera".to_string();
    match fila {
        FilaFiltro::Orden => (
            nombre_orden(f.orden).into(),
            Some(descripcion_orden(f.orden)),
        ),
        FilaFiltro::Temporada => (
            f.temporada
                .map_or_else(cualquiera, |t| nombre_temporada(t).into()),
            Some("t: la de ahora"),
        ),
        FilaFiltro::Año => (f.año.map_or_else(cualquiera, |a| a.to_string()), None),
        FilaFiltro::Formato => (
            f.formato
                .as_deref()
                .map_or_else(cualquiera, |x| textos::formato(x).into()),
            None,
        ),
        FilaFiltro::Emision => (
            f.emision
                .as_deref()
                .map_or_else(cualquiera, |x| textos::emision(x).into()),
            None,
        ),
        FilaFiltro::Pais => (
            f.pais
                .as_deref()
                .map_or_else(cualquiera, |x| textos::pais(x).into()),
            None,
        ),
        FilaFiltro::Generos if f.generos.is_empty() => (cualquiera(), None),
        FilaFiltro::Generos => (texto_generos(&f.generos), None),
        FilaFiltro::Etiquetas if f.etiquetas.is_empty() => (cualquiera(), None),
        FilaFiltro::Etiquetas => (f.etiquetas.join(" + "), None),
        FilaFiltro::OcultarEnLista => (if f.ocultar_en_lista { "sí" } else { "no" }.into(), None),
    }
}

fn nombre_fila(fila: FilaFiltro) -> &'static str {
    match fila {
        FilaFiltro::Orden => "Orden",
        FilaFiltro::Temporada => "Temporada",
        FilaFiltro::Año => "Año",
        FilaFiltro::Formato => "Formato",
        FilaFiltro::Emision => "Emisión",
        FilaFiltro::Pais => "País",
        FilaFiltro::Generos => "Géneros",
        FilaFiltro::Etiquetas => "Etiquetas",
        FilaFiltro::OcultarEnLista => "Ocultar los de tu lista",
    }
}

/// Panel de filtros (y, encima, el submenú de la fila si está abierto).
pub(super) fn dibujar_filtros(f: &mut Frame, app: &mut App) {
    let Modo::Filtros(mut ed) = std::mem::replace(&mut app.modo, Modo::Normal) else {
        return;
    };
    dibujar_panel(f, &mut ed);
    if let Some(s) = ed.selector.as_mut() {
        dibujar_selector(f, app, s, &ed.filtros);
    }
    app.modo = Modo::Filtros(ed);
}

fn dibujar_panel(f: &mut Frame, ed: &mut EditorFiltros) {
    let filas = FilaFiltro::TODAS.len() as u16;
    let area = centrado(f.area(), 78, filas + 6);
    let marco = bloque(" Filtros ")
        .title_bottom(Line::from(" se aplican al cerrar (Esc) ").right_aligned())
        .padding(Padding::new(1, 1, 1, 0));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [lista, _, ayuda] = Layout::vertical([
        Constraint::Length(filas),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(interior);

    let items: Vec<ListItem> = FilaFiltro::TODAS
        .iter()
        .map(|&fila| {
            let (valor, nota) = valor_fila(&ed.filtros, fila);
            let estilo = if valor == "cualquiera" || valor == "no" {
                Style::new().dark_gray()
            } else {
                Style::new().bold()
            };
            let mut spans = vec![
                Span::raw(format!("{:<24}", nombre_fila(fila))),
                Span::styled(valor, estilo),
            ];
            if let Some(n) = nota {
                spans.push(Span::styled(format!("   {n}"), Style::new().dark_gray()));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let lista_w = List::new(items)
        .highlight_style(estilo_seleccion())
        .highlight_symbol("› ");
    f.render_stateful_widget(lista_w, lista, &mut ed.lista);
    f.render_widget(
        Paragraph::new("↑/↓ elegir · Intro abrir · x quitar · X quitar todos · t temporada actual")
            .dark_gray(),
        ayuda,
    );
}

fn dibujar_selector(f: &mut Frame, app: &App, s: &mut Selector, filtros: &Filtros) {
    let opciones = app.opciones_selector(s);
    let (multiple, filtrable) = (s.multiple(), s.filtrable());
    let campo_alto = if filtrable { 2 } else { 0 };
    let alto = if filtrable {
        24
    } else {
        opciones.len() as u16 + 3
    };
    let alto = alto.min(f.area().height.saturating_sub(4));
    let area = centrado(f.area(), 64, alto);
    let que = nombre_fila(s.fila);
    let titulo = match s.fila {
        FilaFiltro::Generos if !filtros.generos.is_empty() => {
            format!(" {que} · {} elegidos ", filtros.generos.len())
        }
        FilaFiltro::Etiquetas if !filtros.etiquetas.is_empty() => {
            format!(" {que} · {} elegidas ", filtros.etiquetas.len())
        }
        _ => format!(" {que} "),
    };
    let pie = match (multiple, filtrable) {
        (true, _) => " Intro: marcar/desmarcar · Esc: volver ",
        (false, true) => " escribe para filtrar · Intro: elegir · Esc: volver ",
        (false, false) => " número o Intro: elegir · Esc: volver ",
    };
    let marco = bloque(&titulo)
        .title_bottom(Line::from(pie).right_aligned())
        .padding(Padding::new(1, 1, u16::from(!filtrable), 0));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [campo, lista] =
        Layout::vertical([Constraint::Length(campo_alto), Constraint::Min(1)]).areas(interior);

    if filtrable {
        let mut spans = vec![Span::styled("Filtrar: ", Style::new().fg(ACENTO))];
        spans.extend(
            s.filtro
                .spans(Style::new().bold(), Some(Style::new().fg(ACENTO))),
        );
        f.render_widget(Paragraph::new(Line::from(spans)), campo);
    }

    if multiple {
        let aviso = match &app.buscar.catalogo {
            Some(Carga::Lista(_)) => None,
            Some(Carga::Error(e)) => Some(format!("No se pudo cargar la lista: {e}")),
            _ => Some("Cargando…".to_string()),
        };
        if let Some(texto) = aviso {
            f.render_widget(Paragraph::new(texto).dark_gray(), lista);
            return;
        }
    }
    if opciones.is_empty() {
        f.render_widget(Paragraph::new("Nada coincide.").dark_gray(), lista);
        return;
    }
    let items: Vec<ListItem> = opciones
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let marcado = elegida(filtros, s.fila, &o.valor);
            let mut spans = vec![];
            if !filtrable {
                spans.push(Span::styled(
                    format!("{} ", i + 1),
                    Style::new().dark_gray(),
                ));
            }
            let marca = match (multiple, marcado) {
                (true, true) => "[✓] ",
                (true, false) => "[ ] ",
                (false, true) => "● ",
                (false, false) => "○ ",
            };
            let color = if marcado {
                Color::Green
            } else {
                Color::DarkGray
            };
            spans.push(Span::styled(marca, Style::new().fg(color)));
            spans.push(Span::styled(
                o.texto.clone(),
                if marcado {
                    Style::new().fg(Color::Green).bold()
                } else {
                    Style::new()
                },
            ));
            if let Some(d) = &o.detalle {
                spans.push(Span::styled(format!("  {d}"), Style::new().dark_gray()));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    f.render_stateful_widget(
        List::new(items)
            .highlight_style(estilo_seleccion())
            .highlight_symbol("› "),
        lista,
        &mut s.lista,
    );
}
