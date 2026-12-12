//! Dibujo de la sección «Opciones».

use super::*;
use crate::tui::app::{Conexion, Opcion};

pub(super) fn dibujar_opciones(f: &mut Frame, app: &App, area: Rect) {
    let [arriba, detalle] =
        Layout::vertical([Constraint::Min(5), Constraint::Length(4)]).areas(area);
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
            _ if sel && !matches!(o, Opcion::Mpv | Opcion::Grupos) => Line::from(vec![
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
            defecto = t.texto(C::Opciones, A::Quitar)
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
