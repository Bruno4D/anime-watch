//! Dibujo de la sección «Calendario».

use super::*;
use crate::tui::app::SituacionEpisodio;

pub(super) fn dibujar_calendario(f: &mut Frame, app: &mut App, area: Rect) {
    let c = &app.calendario;
    let ahora = aw_comun::ahora();
    let rango = c.rango();
    let seleccion = c.tabla.selected();
    let programados = c.programados();

    let mut dia_anterior = None;
    let filas: Vec<Row> = programados
        .iter()
        .enumerate()
        .map(|(pos, p)| {
            let MarcasFila {
                apertura,
                cierre,
                tenue,
            } = marcas_fila(seleccion == Some(pos));
            // El día solo en la primera fila de cada uno.
            let dia = c.reloj.dia(p.emision);
            let texto_dia = if dia_anterior == Some(dia) {
                String::new()
            } else {
                c.reloj.nombre_dia(p.emision, ahora)
            };
            dia_anterior = Some(dia);
            let hoy = dia == c.reloj.dia(ahora);
            let estilo_dia = if hoy {
                Style::new().fg(ACENTO).bold()
            } else {
                Style::new().bold()
            };

            let entrada = app.entrada(p.media_id);
            let titulo = entrada.map_or_else(
                || t!("anime %{media_id}", media_id = p.media_id).to_string(),
                |e| e.media.titulo.visible().to_string(),
            );
            let (color, situacion) = match app.situacion_episodio(p) {
                SituacionEpisodio::EnServidor => (
                    Style::new().fg(COLOR_DESCARGADO),
                    Span::styled(t!("en el servidor"), Style::new().fg(COLOR_DESCARGADO)),
                ),
                SituacionEpisodio::SinDescargar => (
                    Style::new().fg(COLOR_DISPONIBLE),
                    Span::styled(t!("sin descargar"), Style::new().fg(COLOR_DISPONIBLE)),
                ),
                SituacionEpisodio::Visto => (tenue, Span::styled(t!("visto"), tenue)),
                SituacionEpisodio::PorEmitir => (Style::new(), Span::raw("")),
            };
            let mut anime = vec![apertura, Span::styled(titulo, color)];
            if entrada.is_some_and(|e| e.estado == Estado::Planning) {
                anime.push(Span::styled(t!("  pendiente"), tenue));
            }
            let hora_estilo = if p.emision <= ahora {
                tenue
            } else {
                Style::new()
            };
            Row::new(vec![
                Cell::from(Span::styled(texto_dia, estilo_dia)),
                Cell::from(Span::styled(c.reloj.hora(p.emision), hora_estilo)),
                Cell::from(Line::from(anime)),
                Cell::from(Line::from(p.episodio.to_string()).alignment(Alignment::Right)),
                Cell::from(situacion),
                cierre,
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from(t!("Día")),
        Cell::from(t!("Hora")),
        Cell::from(t!(" Anime")),
        Cell::from(Line::from("Ep").alignment(Alignment::Right)),
        Cell::from(""),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let semana = match c.semana {
        0 => t!("esta semana").to_string(),
        1 => t!("la semana que viene").to_string(),
        -1 => t!("la semana pasada").to_string(),
        _ => t!("semana").to_string(),
    };
    let titulo = t!(
        " Calendario · %{semana}, %{valor} ",
        semana = semana,
        valor = c.reloj.texto_semana(rango)
    )
    .to_string();
    let leyenda = Line::from(vec![
        Span::raw(" "),
        Span::styled("■", Style::new().fg(COLOR_DESCARGADO)),
        Span::styled(t!(" en el servidor  "), Style::new().dark_gray()),
        Span::styled("■", Style::new().fg(COLOR_DISPONIBLE)),
        Span::styled(t!(" emitido sin descargar "), Style::new().dark_gray()),
    ]);
    let t = &app.teclado;
    let pista = Line::from(
        t!(
            " %{valor} semana · %{valor2} hoy ",
            valor = t.principales(C::Calendario, &[A::Anterior, A::Siguiente]),
            valor2 = t.texto(C::Calendario, A::Hoy)
        )
        .to_string(),
    )
    .right_aligned();

    let mensaje = match &c.datos {
        None | Some(Carga::Cargando) => Some(t!("Cargando el calendario de AniList…").to_string()),
        Some(Carga::Error(e)) => {
            Some(t!("No se pudo cargar el calendario: %{e}", e = e).to_string())
        }
        Some(Carga::Lista(v)) if v.is_empty() => {
            Some(t!("Nada de lo que estás viendo se emite esta semana.").to_string())
        }
        Some(Carga::Lista(_)) => None,
    };

    let tabla = Table::new(
        filas,
        [
            Constraint::Length(20),
            Constraint::Length(5),
            Constraint::Fill(1),
            Constraint::Length(4),
            Constraint::Length(14),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block(
        bloque(titulo.as_str())
            .title_bottom(leyenda)
            .title_bottom(pista),
    )
    .row_highlight_style(estilo_seleccion());
    f.render_stateful_widget(tabla, area, &mut app.calendario.tabla);

    if let Some(m) = mensaje {
        mensaje_centrado(f, area, &m);
    }
}
