//! Dibujo de la sección «Lista».

use super::*;

pub(super) fn dibujar_lista(f: &mut Frame, app: &mut App, area: Rect) {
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
    // Filtrando se busca en todas: se marca «Todos».
    let grupo = if app.filtrando() {
        Grupo::Todos
    } else {
        app.lista.grupo
    };
    let indice = Grupo::TODOS.iter().position(|&g| g == grupo);
    let tabs = Tabs::new(titulos)
        .select(indice)
        .highlight_style(Style::new().fg(ACENTO).bold())
        .divider(Span::styled("·", Style::new().dark_gray()));
    f.render_widget(tabs, pestañas);

    dibujar_tabla(f, app, tabla);
    dibujar_detalle(f, app, detalle);
}

/// Estilo del título según el estado de sus episodios.
pub(super) fn estilo_titulo(app: &App, grupo: Grupo, e: &Entrada) -> Style {
    let estilo = Style::new();
    if grupo != Grupo::Completado && app.siguiente_descargado(e) {
        estilo.fg(COLOR_DESCARGADO)
    } else if grupo == Grupo::Viendo && entradas::episodios_disponibles(e).is_some_and(|n| n > 0) {
        estilo.fg(COLOR_DISPONIBLE)
    } else if e.estado == Estado::Repeating {
        estilo.fg(COLOR_REVIENDO)
    } else {
        estilo
    }
}

pub(super) fn dibujar_tabla(f: &mut Frame, app: &mut App, area: Rect) {
    let visibles = app.visibles();
    let grupo = app.lista.grupo;
    let todas = app.viendo_todas();
    let seleccion = app.lista.tabla.selected();
    let filas: Vec<Row> = visibles
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let e = &app.mi_lista.entradas[i];
            let MarcasFila {
                apertura,
                cierre,
                tenue,
            } = marcas_fila(seleccion == Some(pos));
            let mut titulo = vec![apertura, indicador(entradas::emision(e))];
            if e.estado == Estado::Repeating {
                titulo.push(Span::styled("↻ ", Style::new().fg(COLOR_REVIENDO)));
            }
            // Viendo todas, cada una con los colores (y el nombre) de su pestaña.
            let de = if todas { Grupo::de(e.estado) } else { grupo };
            titulo.push(Span::styled(
                e.media.titulo.visible().to_string(),
                estilo_titulo(app, de, e),
            ));
            if todas {
                titulo.push(Span::styled(
                    format!("  {}", e.estado.nombre()),
                    Style::new().dark_gray(),
                ));
            }
            // Cambio aún no enviado a AniList.
            if app.sin_guardar(e.media.id) {
                titulo.push(Span::styled(" *", Style::new().fg(Color::Yellow).bold()));
            }
            let formato = textos::formato(e.media.formato.as_deref().unwrap_or(""));
            Row::new(vec![
                Cell::from(Line::from(titulo)),
                Cell::from(Line::from(entradas::texto_progreso(e)).alignment(Alignment::Right)),
                Cell::from(texto_emitido(e, tenue)),
                Cell::from(texto_servidor(app, e)),
                Cell::from(Line::from(entradas::texto_puntuacion(e)).alignment(Alignment::Right)),
                Cell::from(formato.to_string()),
                Cell::from(Span::styled(entradas::texto_proximo(e), tenue)),
                cierre,
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from(t!("   Título")),
        Cell::from(Line::from(t!("Progreso")).alignment(Alignment::Right)),
        Cell::from(Line::from(t!("Emitido")).alignment(Alignment::Right)),
        Cell::from(t!("Servidor")),
        Cell::from(Line::from(t!("Nota")).alignment(Alignment::Right)),
        Cell::from(t!("Tipo")),
        Cell::from(t!("Próximo")),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let mut titulo = if todas {
        t!(" Todas las listas ").to_string()
    } else {
        format!(" {} ", grupo.nombre())
    };
    if !app.lista.filtro.is_empty() {
        titulo.push_str(t!("· búsqueda «%{filtro}» ", filtro = app.lista.filtro).as_ref());
    }
    if app.con_filtros() {
        let r = super::buscar::resumen_sin_orden(&app.lista.filtros).join(" · ");
        titulo.push_str(t!("· filtros: %{r} ", r = r).as_ref());
    }
    let leyenda = Line::from(vec![
        Span::raw(" "),
        Span::styled("■", Style::new().fg(COLOR_DESCARGADO)),
        Span::styled(t!(" descargado  "), Style::new().dark_gray()),
        Span::styled("■", Style::new().fg(COLOR_DISPONIBLE)),
        Span::styled(t!(" disponible  "), Style::new().dark_gray()),
        Span::styled("■", Style::new().fg(COLOR_REVIENDO)),
        Span::styled(t!(" reviendo   "), Style::new().dark_gray()),
        indicador(Emision::Emitiendo),
        Span::styled(t!("en emisión  "), Style::new().dark_gray()),
        indicador(Emision::Finalizado),
        Span::styled(t!("finalizado  "), Style::new().dark_gray()),
        indicador(Emision::PorEstrenar),
        Span::styled(t!("por estrenar  "), Style::new().dark_gray()),
        indicador(Emision::Cancelado),
        Span::styled(t!("cancelado "), Style::new().dark_gray()),
    ]);
    let orden = Line::from(t!(" orden: %{nombre} ", nombre = app.lista.orden.nombre()).to_string())
        .right_aligned();

    let vacio = filas.is_empty();
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(1),
            Constraint::Length(9),
            Constraint::Length(7),
            Constraint::Length(ANCHO_SERVIDOR),
            Constraint::Length(5),
            Constraint::Length(9),
            Constraint::Length(16),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block(
        bloque(titulo.as_str())
            .title_bottom(leyenda)
            .title_bottom(orden),
    )
    .row_highlight_style(estilo_seleccion());

    f.render_stateful_widget(tabla, area, &mut app.lista.tabla);

    if vacio {
        let texto = if app.mi_lista.cargando && app.mi_lista.entradas.is_empty() {
            t!("Cargando lista de AniList…")
        } else if !app.lista.filtro.is_empty() || app.con_filtros() {
            t!("Nada coincide con la búsqueda o los filtros.")
        } else {
            t!("No hay nada aquí.")
        };
        mensaje_centrado(f, area, texto);
    }
}

const ANCHO_SERVIDOR: u16 = 12;

/// Último episodio emitido de lo que está en emisión: en amarillo si no lo has visto.
fn texto_emitido(e: &Entrada, tenue: Style) -> Line<'static> {
    let Some(n) = entradas::ultimo_emitido(e.media.proximo.as_ref()) else {
        return Line::default();
    };
    let estilo = if n > e.progreso {
        Style::new().fg(COLOR_DISPONIBLE)
    } else {
        tenue
    };
    Line::from(Span::styled(format!("ep {n}"), estilo)).alignment(Alignment::Right)
}

/// Episodios que hay en el servidor («1-5, 7» o «12 eps» si no cabe). En verde si está el
/// siguiente por ver; vacío si no hay ninguno.
pub(super) fn texto_servidor<'a>(app: &App, e: &Entrada) -> Span<'a> {
    let Some(eps) = app.descargados.get(&e.media.id).filter(|m| !m.is_empty()) else {
        return Span::raw("");
    };
    let mut texto = crate::servidor::rangos(eps.keys().copied()).replace(", ", ",");
    if texto.chars().count() > ANCHO_SERVIDOR as usize {
        texto = t!("%{n} eps", n = eps.len()).to_string();
    }
    let color = if app.siguiente_descargado(e) {
        COLOR_DESCARGADO
    } else {
        Color::Gray
    };
    Span::styled(texto, Style::new().fg(color))
}

pub(super) fn dibujar_detalle(f: &mut Frame, app: &App, area: Rect) {
    let bloque = bloque_detalle();
    let Some(e) = app.seleccionada() else {
        f.render_widget(bloque, area);
        return;
    };
    let t = &e.media.titulo;
    let mut alternativos: Vec<&str> = [
        Some(t.preferido.as_str()),
        t.romaji.as_deref(),
        t.english.as_deref(),
        t.native.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| *s != t.visible())
    .collect();
    let mut vistos = Vec::new();
    alternativos.retain(|s| {
        let nuevo = !vistos.contains(s);
        vistos.push(*s);
        nuevo
    });

    let mut info = vec![
        textos::formato(e.media.formato.as_deref().unwrap_or("")).to_string(),
        texto_episodios(e.media.episodios),
        textos::emision(e.media.emision.as_deref().unwrap_or("")).to_string(),
    ];
    if let Some(n) = entradas::ultimo_emitido(e.media.proximo.as_ref()) {
        info.push(t!("emitido hasta el ep %{n}", n = n).to_string());
    }
    if let Some(n) = entradas::episodios_disponibles(e).filter(|&n| n > 0) {
        info.push(t!("%{n} sin ver", n = n).to_string());
    }
    if let Some(d) = app.texto_descargados(e.media.id) {
        info.push(t!("en el servidor: %{d}", d = d).to_string());
    }
    if let Some(s) = app.seguimiento(e.media.id) {
        info.push(t!("descarga automática: %{grupo}", grupo = s.grupo).to_string());
    }
    let proximo = entradas::texto_proximo(e);
    if !proximo.is_empty() {
        info.push(proximo);
    }

    let lineas = vec![
        Line::from(vec![
            Span::styled(t.visible().to_string(), Style::new().bold()),
            Span::styled(
                t!(
                    "   %{valor}: ver ficha",
                    valor = app.teclado.texto(C::Lista, A::AbrirFicha)
                )
                .to_string(),
                Style::new().dark_gray(),
            ),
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
