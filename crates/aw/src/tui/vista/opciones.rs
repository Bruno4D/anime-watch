//! Dibujo de la sección «Opciones».

use super::*;
use crate::tui::app::{Conexion, EditorTeclas, Opcion};
use crate::tui::teclado::DEFS;

pub(super) fn dibujar_opciones(f: &mut Frame, app: &App, area: Rect) {
    let [arriba, detalle] =
        Layout::vertical([Constraint::Min(5), Constraint::Length(4)]).areas(area);
    if let Some(ed) = &app.opciones.teclas {
        return dibujar_editor_teclas(f, app, ed, arriba, detalle);
    }
    let elegida = app.opciones.seleccionada();
    let t = &app.teclado;

    let ancho_nombre = Opcion::TODAS
        .iter()
        .map(|o| o.nombre().chars().count())
        .max()
        .unwrap_or(0) as u16
        + 5;
    let encabezado_fila = |texto: Cow<'static, str>| {
        Row::new(vec![Cell::from(Span::styled(
            format!(" {texto}"),
            Style::new().fg(ACENTO).bold(),
        ))])
    };

    let mut filas = Vec::new();
    let mut fila_elegida = 0;
    let mut apartado = None;
    for o in Opcion::TODAS {
        if apartado != Some(o.apartado()) {
            if apartado.is_some() {
                filas.push(Row::new(vec![Cell::from("")]));
            }
            apartado = Some(o.apartado());
            filas.push(encabezado_fila(o.apartado().nombre()));
        }
        let sel = o == elegida;
        if sel {
            fila_elegida = filas.len();
        }
        let apertura = if sel {
            Span::styled(" › ", Style::new().fg(ACENTO))
        } else {
            Span::raw("   ")
        };
        let nombre = Line::from(vec![apertura, Span::raw(o.nombre())]);
        let estilo_valor = if app.opcion_por_defecto(o) {
            Style::new()
        } else {
            Style::new().fg(ACENTO)
        };
        let valor = match (&app.opciones.editando, sel) {
            (Some(campo), true) => {
                Line::from(campo.spans(Style::new(), Some(Style::new().reversed())))
            }
            _ if sel && !matches!(o, Opcion::Reproductor | Opcion::Grupos) => Line::from(vec![
                Span::styled("‹ ", Style::new().dark_gray()),
                Span::styled(app.valor_opcion(o), estilo_valor),
                Span::styled(" ›", Style::new().dark_gray()),
            ]),
            _ => Line::from(Span::styled(app.valor_opcion(o), estilo_valor)),
        };
        filas.push(Row::new(vec![Cell::from(nombre), Cell::from(valor)]));
    }
    filas.push(Row::new(vec![Cell::from("")]));
    filas.push(encabezado_fila(t!("Conexión")));
    let conexion = match &app.conexion {
        Conexion::Servidor(url) => t!("servidor en %{url}", url = url),
        Conexion::Local(ruta) => t!("biblioteca en este PC: %{ruta}", ruta = ruta),
        Conexion::Ninguna => t!("solo la lista de AniList"),
    };
    filas.push(Row::new(vec![
        Cell::from(format!("   {conexion}")),
        Cell::from(Span::styled(
            t!("se cambia con `aw configurar`"),
            Style::new().dark_gray(),
        )),
    ]));

    let tabla = Table::new(
        filas,
        [Constraint::Length(ancho_nombre), Constraint::Fill(1)],
    )
    .column_spacing(1)
    .block(bloque(t!(" Opciones ")).title_bottom(Line::from(
        t!(
            " %{cambiar} cambiar · %{editar} editar · %{defecto} por defecto · se guarda al momento ",
            cambiar = t.juntas(C::Opciones, &[A::Anterior, A::Siguiente]),
            editar = t.texto(C::Opciones, A::Elegir),
            defecto = t.texto(C::Opciones, A::PorDefecto)
        )
        .to_string(),
    )))
    .row_highlight_style(estilo_seleccion());
    let mut estado = ratatui::widgets::TableState::default().with_selected(Some(fila_elegida));
    f.render_stateful_widget(tabla, arriba, &mut estado);

    let texto = if app.opciones.editando.is_some() {
        t!(
            "%{aceptar}: aceptar · Esc: cancelar",
            aceptar = t.texto(C::Escribiendo, A::Confirmar)
        )
        .to_string()
    } else {
        elegida.ayuda().into()
    };
    f.render_widget(
        Paragraph::new(texto)
            .wrap(Wrap { trim: true })
            .block(bloque_detalle()),
        detalle,
    );
}

fn dibujar_editor_teclas(f: &mut Frame, app: &App, ed: &EditorTeclas, arriba: Rect, detalle: Rect) {
    let t = &app.teclado;
    let ancho = DEFS
        .iter()
        .map(|d| d.accion.descripcion().chars().count())
        .max()
        .unwrap_or(0) as u16
        + 5;
    let mut filas = Vec::new();
    let mut fila_elegida = 0;
    let mut contexto = None;
    for (i, d) in DEFS.iter().enumerate() {
        if contexto != Some(d.contexto) {
            if contexto.is_some() {
                filas.push(Row::new(vec![Cell::from("")]));
            }
            contexto = Some(d.contexto);
            filas.push(Row::new(vec![Cell::from(Span::styled(
                format!(" {}", d.contexto.nombre()),
                Style::new().fg(ACENTO).bold(),
            ))]));
        }
        let sel = i == ed.sel;
        if sel {
            fila_elegida = filas.len();
        }
        let apertura = if sel {
            Span::styled(" › ", Style::new().fg(ACENTO))
        } else {
            Span::raw("   ")
        };
        let estilo = if t.de_fabrica(d) {
            Style::new()
        } else {
            Style::new().fg(ACENTO)
        };
        let teclas = if sel && ed.capturando {
            Span::styled(t!("pulsa la tecla nueva…"), Style::new().fg(Color::Yellow))
        } else {
            Span::styled(t.todas(d.contexto, d.accion), estilo)
        };
        filas.push(Row::new(vec![
            Cell::from(Line::from(vec![
                apertura,
                Span::raw(d.accion.descripcion()),
            ])),
            Cell::from(teclas),
        ]));
    }
    let tabla = Table::new(filas, [Constraint::Length(ancho), Constraint::Fill(1)])
        .column_spacing(1)
        .block(bloque(t!(" Teclas ")).title_bottom(Line::from(
            t!(
                " %{anadir} añadir · %{quitar} quitar todas · %{defecto} de fábrica · Esc volver ",
                anadir = t.texto(C::Teclas, A::Añadir),
                quitar = t.texto(C::Teclas, A::Quitar),
                defecto = t.texto(C::Teclas, A::PorDefecto)
            )
            .to_string(),
        )))
        .row_highlight_style(estilo_seleccion());
    let mut estado = ratatui::widgets::TableState::default().with_selected(Some(fila_elegida));
    f.render_stateful_widget(tabla, arriba, &mut estado);

    let (texto, color) = match &ed.aviso {
        _ if ed.capturando => (
            t!("Pulsa la tecla (con Ctrl, Alt o Mayús si quieres). Esc: cancelar.").to_string(),
            Color::Yellow,
        ),
        Some((texto, error)) if !texto.is_empty() => (
            texto.clone(),
            if *error { Color::Red } else { Color::Gray },
        ),
        _ => (
            t!("Cambios al momento y en config.toml. Las flechas siempre mueven aquí; Esc, Ctrl+C y los números no se pueden asignar.")
                .to_string(),
            Color::Gray,
        ),
    };
    f.render_widget(
        Paragraph::new(Span::styled(texto, Style::new().fg(color)))
            .wrap(Wrap { trim: true })
            .block(bloque_detalle()),
        detalle,
    );
}
