//! Dibujo de la sección «Buscar» (anime en AniList).

use aw_comun::anilist::ResultadoBusqueda;

use super::*;

pub(super) fn dibujar_buscar(f: &mut Frame, app: &mut App, area: Rect) {
    let [busqueda, tabla, detalle] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(5),
    ])
    .areas(area);
    dibujar_campo(f, app, busqueda);
    dibujar_resultados(f, app, tabla);
    dibujar_detalle_resultado(f, app, detalle);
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
            format!("{} {}", e.estado.nombre(), lista::texto_progreso(e)),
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
                indicador(lista::emision_de(r.status.as_deref())),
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
    let mut marco = bloque(" Buscar en AniList ");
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
            "Escribe el nombre de un anime para buscarlo en AniList.".into()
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
