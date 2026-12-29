//! Dibujo de la sección «Buscar» (anime en AniList).

use aw_comun::anilist::ResultadoBusqueda;

use super::*;

pub(super) fn dibujar_buscar(f: &mut Frame, app: &mut App, area: Rect) {
    let [tabla, detalle] = tabla_y_detalle(area);
    dibujar_resultados(f, app, tabla);
    dibujar_detalle(f, detalle_de(app.buscar.seleccionado()), detalle);
}

/// Estado en tu lista («Viendo 3/12»), en verde; vacío si no está.
fn texto_en_lista<'a>(app: &App, id: u64) -> Span<'a> {
    match app.entrada(id) {
        Some(e) => Span::raw(format!(
            "{} {}",
            e.estado.nombre(),
            entradas::texto_progreso(e)
        ))
        .green(),
        None if app.sin_guardar(id) => Span::raw(t!("añadiendo…")).yellow(),
        None => Span::raw(""),
    }
}

fn dibujar_resultados(f: &mut Frame, app: &mut App, area: Rect) {
    let b = &app.buscar;
    let seleccion = b.tabla.selected();
    let filas: Vec<_> = b
        .resultados
        .iter()
        .enumerate()
        .map(|(pos, r)| {
            let titulo = Line::from(vec![
                indicador(entradas::emision_de(r.status.as_deref())),
                Span::raw(r.titulo.visible().to_string()),
            ]);
            let formato = textos::formato(r.format.as_deref().unwrap_or(""));
            let episodios = r.episodes.map(|n| n.to_string()).unwrap_or_default();
            let año = r.season_year.map(|a| a.to_string()).unwrap_or_default();
            let nota = r.nota_media.map(textos::nota_media).unwrap_or_default();
            [
                titulo,
                formato.into_owned().into(),
                a_la_derecha(episodios),
                Span::styled(año, tenue(seleccion == Some(pos))).into(),
                a_la_derecha(nota),
                texto_en_lista(app, r.id).into(),
            ]
        })
        .collect();

    let vacio = filas.is_empty();
    let que = if b.tendencia() {
        t!("En tendencia")
    } else {
        t!("Resultados")
    };
    let titulo = match b.resultados.len() {
        0 => que.into_owned(),
        n if b.hay_mas => format!("{que} · {n}+"),
        n => format!("{que} · {n}"),
    };
    let columnas = [
        Columna::elastica(titulo_con_indicador(t!("Título")), 1),
        Columna::fija(t!("Formato"), 9).sobra(2),
        Columna::fija(a_la_derecha(t!("Eps")), 4).sobra(3),
        Columna::fija(t!("Año"), 4).sobra(1),
        Columna::fija(a_la_derecha(t!("Media")), 5).sobra(4),
        Columna::fija(t!("En tu lista"), 18).sobra(5),
    ];
    let marco = marco_tabla(app, &titulo, area.width);
    dibujar_tabla(f, area, marco, columnas, filas, &mut app.buscar.tabla);

    if vacio {
        let b = &app.buscar;
        let texto = if let Some(e) = &b.error {
            no_se_pudo(app, &t!("No se pudo buscar: %{e}", e = e)).into()
        } else if b.buscando {
            t!("Buscando…")
        } else {
            nada_coincide(app).unwrap_or_else(|| t!("Sin resultados."))
        };
        mensaje_centrado(f, area, texto);
    }
}

/// Lo que se sabe de un resultado, para el panel de debajo de la tabla.
fn detalle_de(r: Option<&ResultadoBusqueda>) -> Vec<Line<'static>> {
    let Some(r) = r else { return vec![] };
    let mut alternativos: Vec<&str> = Vec::new();
    for t in r.titulos() {
        if t != r.titulo.visible() && !alternativos.contains(&t) {
            alternativos.push(t);
        }
    }
    let mut info = vec![
        textos::formato(r.format.as_deref().unwrap_or("")).to_string(),
        texto_episodios(r.episodes),
        textos::emision(r.status.as_deref().unwrap_or("")).to_string(),
    ];
    if let Some(a) = r.season_year {
        info.push(a.to_string());
    }
    if let Some(n) = r.nota_media {
        info.push(t!("nota media %{n}", n = textos::nota_media(n)).into());
    }
    detalle_anime(r.titulo.visible(), &info, &alternativos)
}
