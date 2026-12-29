//! Dibujo de la sección «Calendario».

use super::*;
use crate::tui::app::SituacionEpisodio;

pub(super) fn dibujar_calendario(f: &mut Frame, app: &mut App, area: Rect) {
    let [tabla, detalle] = tabla_y_detalle(area);
    dibujar_emisiones(f, app, tabla);
    let entrada = app
        .programado_seleccionado()
        .and_then(|p| app.entrada(p.media_id));
    dibujar_detalle(f, lista::detalle_de(app, entrada), detalle);
}

fn dibujar_emisiones(f: &mut Frame, app: &mut App, area: Rect) {
    let c = &app.calendario;
    let ahora = aw_comun::ahora();
    let seleccion = c.tabla.selected();
    let estrecho = area.width < ESTRECHO;
    let mut dia_anterior = None;
    let filas: Vec<_> = app
        .programados_visibles()
        .iter()
        .enumerate()
        .map(|(pos, p)| {
            let tenue = tenue(seleccion == Some(pos));
            // El día solo en la primera fila de cada uno.
            let dia = c.reloj.dia(p.emision);
            let texto_dia = if dia_anterior == Some(dia) {
                String::new()
            } else if estrecho {
                c.reloj.dia_corto(p.emision, ahora)
            } else {
                c.reloj.nombre_dia(p.emision, ahora)
            };
            dia_anterior = Some(dia);
            let estilo_dia = if dia == c.reloj.dia(ahora) {
                Style::new().fg(ACENTO).bold()
            } else {
                Style::new().bold()
            };
            let (estilo, situacion) = match app.situacion_episodio(p) {
                SituacionEpisodio::EnServidor => {
                    (Style::new().fg(COLOR_DESCARGADO), t!("descargado"))
                }
                SituacionEpisodio::SinDescargar => {
                    (Style::new().fg(COLOR_DISPONIBLE), t!("sin descargar"))
                }
                SituacionEpisodio::Visto => (tenue, t!("visto")),
                SituacionEpisodio::PorEmitir => (Style::new(), "".into()),
            };
            let mut anime = vec![Span::styled(app.titulo_visible(p.media_id), estilo)];
            if app
                .entrada(p.media_id)
                .is_some_and(|e| e.estado == Estado::Planning)
            {
                anime.push(Span::styled(t!("  pendiente"), tenue));
            }
            let estilo_hora = if p.emision <= ahora {
                tenue
            } else {
                Style::new()
            };
            [
                Span::styled(texto_dia, estilo_dia).into(),
                Span::styled(c.reloj.hora(p.emision), estilo_hora).into(),
                anime.into(),
                a_la_derecha(p.episodio.to_string()),
                Span::styled(situacion, estilo).into(),
            ]
        })
        .collect();

    let semana = c.reloj.texto_semana(c.rango());
    let titulo = match c.semana {
        0 => t!("Esta semana · %{semana}", semana = semana),
        1 => t!("La semana que viene · %{semana}", semana = semana),
        -1 => t!("La semana pasada · %{semana}", semana = semana),
        _ => t!("Semana %{semana}", semana = semana),
    };
    let mensaje = match &c.datos {
        None | Some(Carga::Cargando) => Some(t!("Cargando el calendario de AniList…")),
        Some(Carga::Error(e)) => {
            let que = t!("No se pudo cargar el calendario: %{e}", e = e);
            Some(no_se_pudo(app, &que).into())
        }
        Some(Carga::Lista(v)) if v.is_empty() => Some(match c.semana {
            0 => t!("Nada de lo que estás viendo se emite esta semana."),
            _ => t!("Nada de lo que estás viendo se emite esa semana."),
        }),
        Some(Carga::Lista(_)) if filas.is_empty() => nada_coincide(app),
        Some(Carga::Lista(_)) => None,
    };
    let columnas = [
        // «mañana · miércoles 31» o «tomorrow · Wednesday 31», con la marca de la elegida.
        Columna::fija(t!("Día"), if estrecho { 11 } else { 26 }),
        Columna::fija(t!("Hora"), 5).sobra(2),
        Columna::elastica(t!("Anime"), 1),
        Columna::fija(a_la_derecha("Ep"), 4),
        Columna::fija(t!("Estado"), 13).sobra(1),
    ];
    let marco = marco_tabla(app, &titulo, area.width);
    dibujar_tabla(f, area, marco, columnas, filas, &mut app.calendario.tabla);

    if let Some(m) = mensaje {
        mensaje_centrado(f, area, m);
    }
}
