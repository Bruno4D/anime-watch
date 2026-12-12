//! Dibujo de la sección «Buscar» (anime en AniList).

use aw_comun::anilist::{Filtros, ResultadoBusqueda};

use super::*;
use crate::tui::app::{
    EditorFiltros, FilaFiltro, Selector, descripcion_orden, elegida, excluida, nombre_orden,
    nombre_temporada, texto_nota_minima, texto_tramo_episodios,
};
use crate::tui::teclado::Teclado;
use std::borrow::Cow;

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
    v.extend(resumen_sin_orden(f));
    v
}

/// Lo mismo sin el orden (para la Lista, que tiene el suyo).
pub(super) fn resumen_sin_orden(f: &Filtros) -> Vec<String> {
    let mut v = vec![];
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
    if let Some(x) = &f.fuente {
        v.push(format!("de {}", textos::fuente(x).to_lowercase()));
    }
    if let Some(t) = texto_tramo_episodios(f.episodios_min, f.episodios_max) {
        v.push(t!("%{t} eps", t = t).to_string());
    }
    if let Some(n) = f.nota_minima {
        v.push(t!("nota %{valor}", valor = texto_nota_minima(n)).to_string());
    }
    if !f.generos.is_empty() {
        v.push(texto_generos(&f.generos));
    }
    if !f.generos_excluidos.is_empty() {
        v.push(t!("sin %{valor}", valor = texto_generos(&f.generos_excluidos)).to_string());
    }
    for e in &f.etiquetas {
        v.push(format!("#{e}"));
    }
    for e in &f.etiquetas_excluidas {
        v.push(t!("sin #%{e}", e = e).to_string());
    }
    if f.ocultar_en_lista {
        v.push(t!("sin los de tu lista").into());
    }
    v
}

fn dibujar_resumen(f: &mut Frame, app: &App, area: Rect) {
    let linea = Line::from(vec![
        Span::styled(t!(" Filtros: "), Style::new().fg(ACENTO).bold()),
        Span::raw(resumen(&app.buscar.filtros).join(" · ")),
        Span::styled(
            t!(
                "   %{valor}: cambiar · %{valor2}: temporada · %{valor3}: orden",
                valor = app.teclado.texto(C::Buscar, A::Filtros),
                valor2 = app.teclado.texto(C::Buscar, A::Temporada),
                valor3 = app.teclado.texto(C::Buscar, A::Orden)
            )
            .to_string(),
            Style::new().dark_gray(),
        ),
    ]);
    f.render_widget(Paragraph::new(linea), area);
}

fn dibujar_campo(f: &mut Frame, app: &App, area: Rect) {
    let b = &app.buscar;
    let mut spans = vec![Span::styled(
        t!(" AniList: "),
        Style::new().fg(ACENTO).bold(),
    )];
    spans.extend(b.consulta.spans(
        Style::new().bold(),
        b.editando.then(|| Style::new().fg(ACENTO)),
    ));
    let t = &app.teclado;
    let pista = if b.buscando {
        t!("   buscando…").to_string()
    } else if b.editando {
        t!(
            "   %{valor}: ver resultados · %{valor2}: moverse · Esc: dejar de escribir",
            valor = t.texto(C::Escribiendo, A::Confirmar),
            valor2 = t.principales(C::Escribiendo, &[A::Subir, A::Bajar])
        )
        .to_string()
    } else if b.consulta.is_empty() {
        t!(
            "%{valor} buscar por nombre",
            valor = t.texto(C::Buscar, A::Buscar)
        )
        .to_string()
    } else {
        t!(
            "   %{valor} editar la búsqueda",
            valor = t.texto(C::Buscar, A::Buscar)
        )
        .to_string()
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
        None if app.sin_guardar(id) => {
            Span::styled(t!("añadiendo…"), Style::new().fg(Color::Yellow))
        }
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
                Span::raw(r.titulo.visible().to_string()),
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
        Cell::from(t!("   Título")),
        Cell::from(t!("Tipo")),
        Cell::from(Line::from(t!("Eps")).alignment(Alignment::Right)),
        Cell::from(t!("Año")),
        Cell::from(Line::from(t!("Nota")).alignment(Alignment::Right)),
        Cell::from(t!("En tu lista")),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());

    let vacio = filas.is_empty();
    let b = &app.buscar;
    let titulo = match b.resultados.len() {
        0 => t!(" Buscar en AniList ").to_string(),
        n if b.hay_mas => t!(" Buscar en AniList · %{n}+ resultados ", n = n).to_string(),
        n => t!(" Buscar en AniList · %{n} resultados ", n = n).to_string(),
    };
    let mut marco = bloque(titulo.as_str());
    if !vacio && b.buscando {
        marco = marco.title_bottom(Line::from(t!(" cargando más… ")).right_aligned());
    }
    if let (false, Some(e)) = (vacio, &app.buscar.error) {
        // Quedan los resultados de antes: el error, abajo.
        marco = marco.title_bottom(Line::from(Span::styled(
            t!(" No se pudo buscar: %{e} ", e = e).to_string(),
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
            t!("No se pudo buscar: %{e}", e = e).to_string()
        } else if b.buscando {
            t!("Buscando…").into()
        } else if b.consulta.trim().is_empty() {
            t!("Pulsa / para buscar un anime por nombre.").into()
        } else {
            t!("Sin resultados.").into()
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
    let t = &app.teclado;
    let pista = t!(
        "   %{valor}: ficha · %{valor2}: %{valor3} · %{valor4}: torrents",
        valor = t.texto(C::Buscar, A::AbrirFicha),
        valor2 = t.texto(C::Anime, A::CambiarEstado),
        valor3 = if app.entrada(r.id).is_some() {
            "estado"
        } else {
            "añadir a tu lista"
        },
        valor4 = t.texto(C::Anime, A::BuscarTorrents)
    )
    .to_string();
    let lineas = vec![
        Line::from(vec![
            Span::styled(r.titulo.visible().to_string(), Style::new().bold()),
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
    for t in r.titulos() {
        if t != r.titulo.visible() && !v.contains(&t) {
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
        v.push(t!("nota media %{n}%", n = n).to_string());
    }
    v.retain(|s| !s.is_empty());
    v
}

// ---------- panel de filtros ----------

/// Valor de una fila del panel de filtros, si es el de por defecto (se ve atenuado) y una nota.
fn valor_fila(
    teclado: &Teclado,
    f: &Filtros,
    fila: FilaFiltro,
) -> (String, Option<Cow<'static, str>>) {
    let cualquiera = || t!("cualquiera").to_string();
    match fila {
        FilaFiltro::Orden => (
            nombre_orden(f.orden).into(),
            Some(descripcion_orden(f.orden)),
        ),
        FilaFiltro::Temporada => (
            f.temporada
                .map_or_else(cualquiera, |t| nombre_temporada(t).into()),
            Some(t!(
                "%{tecla}: la de ahora",
                tecla = teclado.texto(C::Filtros, A::Temporada)
            )),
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
        FilaFiltro::Fuente => (
            f.fuente
                .as_deref()
                .map_or_else(cualquiera, |x| textos::fuente(x).into()),
            None,
        ),
        FilaFiltro::Episodios => (
            texto_tramo_episodios(f.episodios_min, f.episodios_max).unwrap_or_else(cualquiera),
            None,
        ),
        FilaFiltro::NotaMinima => (
            f.nota_minima.map_or_else(cualquiera, texto_nota_minima),
            None,
        ),
        FilaFiltro::Generos => (
            con_excluidos(
                texto_generos(&f.generos),
                texto_generos(&f.generos_excluidos),
            ),
            None,
        ),
        FilaFiltro::Etiquetas => (
            con_excluidos(f.etiquetas.join(" + "), f.etiquetas_excluidas.join(", ")),
            None,
        ),
        FilaFiltro::OcultarEnLista => (
            if f.ocultar_en_lista {
                t!("sí")
            } else {
                t!("no")
            }
            .into(),
            None,
        ),
    }
}

/// «Acción + Comedia, sin Harem» (o «cualquiera» si no hay nada).
fn con_excluidos(incluidos: String, excluidos: String) -> String {
    match (incluidos.is_empty(), excluidos.is_empty()) {
        (true, true) => t!("cualquiera").into(),
        (false, true) => incluidos,
        (true, false) => t!("sin %{excluidos}", excluidos = excluidos).to_string(),
        (false, false) => t!(
            "%{incluidos}, sin %{excluidos}",
            incluidos = incluidos,
            excluidos = excluidos
        )
        .to_string(),
    }
}

fn nombre_fila(fila: FilaFiltro) -> Cow<'static, str> {
    match fila {
        FilaFiltro::Orden => t!("Orden"),
        FilaFiltro::Temporada => t!("Temporada"),
        FilaFiltro::Año => t!("Año"),
        FilaFiltro::Formato => t!("Formato"),
        FilaFiltro::Emision => t!("Emisión"),
        FilaFiltro::Pais => t!("País"),
        FilaFiltro::Fuente => t!("Fuente"),
        FilaFiltro::Episodios => t!("Episodios"),
        FilaFiltro::NotaMinima => t!("Nota mínima"),
        FilaFiltro::Generos => t!("Géneros"),
        FilaFiltro::Etiquetas => t!("Etiquetas"),
        FilaFiltro::OcultarEnLista => t!("Ocultar los de tu lista"),
    }
}

/// Panel de filtros (y, encima, el submenú de la fila si está abierto).
pub(super) fn dibujar_filtros(f: &mut Frame, app: &mut App) {
    let Modo::Filtros(mut ed) = std::mem::replace(&mut app.modo, Modo::Normal) else {
        return;
    };
    dibujar_panel(f, &app.teclado, &mut ed);
    if let Some(s) = ed.selector.as_mut() {
        dibujar_selector(f, app, s, &ed.filtros);
    }
    app.modo = Modo::Filtros(ed);
}

fn dibujar_panel(f: &mut Frame, teclado: &Teclado, ed: &mut EditorFiltros) {
    let filas = ed.filas().len() as u16;
    let area = centrado(f.area(), 78, filas + 6);
    let titulo = if ed.en_lista {
        t!(" Filtrar tu lista ")
    } else {
        t!(" Filtros ")
    };
    let marco = bloque(titulo)
        .title_bottom(Line::from(t!(" se aplican al cerrar (Esc) ")).right_aligned())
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

    let items: Vec<ListItem> = ed
        .filas()
        .iter()
        .map(|&fila| {
            let (valor, nota) = valor_fila(teclado, &ed.filtros, fila);
            let estilo = if valor == t!("cualquiera") || valor == t!("no") {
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
        Paragraph::new(t!("%{valor} elegir · %{valor2} abrir · %{valor3} quitar · %{valor4} quitar todos · %{valor5} temporada actual", valor = teclado.principales(C::Movimiento, &[A::Subir, A::Bajar]), valor2 = teclado.texto(C::Filtros, A::Abrir), valor3 = teclado.texto(C::Filtros, A::Quitar), valor4 = teclado.texto(C::Filtros, A::QuitarTodas), valor5 = teclado.texto(C::Filtros, A::Temporada)).to_string())
        .dark_gray(),
        ayuda,
    );
}

fn dibujar_selector(f: &mut Frame, app: &App, s: &mut Selector, filtros: &Filtros) {
    let opciones = app.opciones_selector(s);
    let (multiple, filtrable) = (s.multiple(), s.filtrable());
    let campo_alto = if filtrable { 2 } else { 0 };
    let nota = s.fila == FilaFiltro::NotaMinima;
    let alto = if nota {
        6
    } else if filtrable {
        24
    } else {
        opciones.len() as u16 + 3
    };
    let alto = alto.min(f.area().height.saturating_sub(4));
    let area = centrado(f.area(), 64, alto);
    let que = nombre_fila(s.fila);
    let cuenta = match s.fila {
        FilaFiltro::Generos => (filtros.generos.len(), filtros.generos_excluidos.len()),
        FilaFiltro::Etiquetas => (filtros.etiquetas.len(), filtros.etiquetas_excluidas.len()),
        _ => (0, 0),
    };
    let titulo = match cuenta {
        (0, 0) => format!(" {que} "),
        (i, 0) => t!(" %{que} · %{i} con ", que = que, i = i).to_string(),
        (0, e) => t!(" %{que} · %{e} sin ", que = que, e = e).to_string(),
        (i, e) => t!(" %{que} · %{i} con, %{e} sin ", que = que, i = i, e = e).to_string(),
    };
    let elegir = app.teclado.texto(C::Selector, A::Elegir);
    let pie = match (multiple, filtrable) {
        _ if nota => t!(
            " escribe la nota (p. ej. 7.5) · %{elegir}: aplicar · Esc: volver ",
            elegir = elegir
        )
        .to_string(),
        (true, _) => t!(
            " %{elegir}: con ✓ → sin ✗ → nada · Esc: volver ",
            elegir = elegir
        )
        .to_string(),
        (false, true) => t!(
            " escribe para filtrar · %{elegir}: elegir · Esc: volver ",
            elegir = elegir
        )
        .to_string(),
        (false, false) => t!(
            " número o %{elegir}: elegir · Esc: volver ",
            elegir = elegir
        )
        .to_string(),
    };
    let marco = bloque(titulo.as_str())
        .title_bottom(Line::from(pie).right_aligned())
        .padding(Padding::new(1, 1, u16::from(!filtrable), 0));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [campo, lista] =
        Layout::vertical([Constraint::Length(campo_alto), Constraint::Min(1)]).areas(interior);

    if filtrable {
        let etiqueta = if nota {
            t!("Nota (0–10): ")
        } else {
            t!("Filtrar: ")
        };
        let mut spans = vec![Span::styled(etiqueta, Style::new().fg(ACENTO))];
        spans.extend(
            s.filtro
                .spans(Style::new().bold(), Some(Style::new().fg(ACENTO))),
        );
        f.render_widget(Paragraph::new(Line::from(spans)), campo);
    }

    if multiple {
        let aviso = match &app.buscar.catalogo {
            Some(Carga::Lista(_)) => None,
            Some(Carga::Error(e)) => {
                Some(t!("No se pudo cargar la lista: %{e}", e = e).to_string())
            }
            _ => Some(t!("Cargando…").to_string()),
        };
        if let Some(texto) = aviso {
            f.render_widget(Paragraph::new(texto).dark_gray(), lista);
            return;
        }
    }
    if opciones.is_empty() {
        let texto = if nota {
            t!("Escribe un número de 0 a 10.")
        } else {
            t!("Nada coincide.")
        };
        f.render_widget(Paragraph::new(texto).dark_gray(), lista);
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
            let fuera = excluida(filtros, s.fila, &o.valor);
            let marca = match (multiple, marcado, fuera) {
                (true, true, _) => "[✓] ",
                (true, _, true) => "[✗] ",
                (true, _, _) => "[ ] ",
                (false, true, _) => "● ",
                (false, _, _) => "○ ",
            };
            let color = if marcado {
                Some(Color::Green)
            } else if fuera {
                Some(Color::Red)
            } else {
                None
            };
            spans.push(Span::styled(
                marca,
                Style::new().fg(color.unwrap_or(Color::DarkGray)),
            ));
            spans.push(Span::styled(
                o.texto.clone(),
                match color {
                    Some(c) => Style::new().fg(c).bold(),
                    None => Style::new(),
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
