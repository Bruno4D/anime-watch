//! Dibujo de los filtros (los de anime y los de Torrents): el panel, el submenú de cada uno y su
//! resumen en el título de la tabla.

use aw_comun::anilist::Filtros;
use aw_comun::nekobt::{self, Filtro};

use super::*;
use crate::tui::app::{
    EditorFiltros, EditorFiltrosTorrents, FilaFiltro, FilaTorrents, Selector, elegida, excluida,
    nombre_temporada, opciones_torrents, texto_nota_minima, texto_tramo_episodios,
};

/// Los filtros puestos en la sección que se ve, uno a uno.
pub(super) fn puestos(app: &App) -> Vec<String> {
    match app.filtros() {
        Some(f) => resumen(f),
        None => resumen_torrents(&app.torrents.filtros),
    }
}

fn texto_generos(generos: &[String]) -> String {
    generos
        .iter()
        .map(|g| textos::genero(g))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// «Otoño 2026», «TV», «Acción»…
fn resumen(f: &Filtros) -> Vec<String> {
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
        let fuente = textos::fuente(x).to_lowercase();
        v.push(t!("de %{fuente}", fuente = fuente).into());
    }
    if let Some(t) = texto_tramo_episodios(f.episodios_min, f.episodios_max) {
        v.push(t!("%{t} eps", t = t).into());
    }
    if let Some(n) = f.nota_minima {
        v.push(t!("nota %{valor}", valor = texto_nota_minima(n)).into());
    }
    if !f.generos.is_empty() {
        v.push(texto_generos(&f.generos));
    }
    if !f.generos_excluidos.is_empty() {
        v.push(t!("sin %{valor}", valor = texto_generos(&f.generos_excluidos)).into());
    }
    for e in &f.etiquetas {
        v.push(format!("#{e}"));
    }
    for e in &f.etiquetas_excluidas {
        v.push(t!("sin #%{e}", e = e).into());
    }
    if f.ocultar_en_lista {
        v.push(t!("sin los de tu lista").into());
    }
    v
}

fn nombre_fila(fila: FilaFiltro) -> Cow<'static, str> {
    match fila {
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

/// Lo elegido en una fila del panel (None si no se filtra por ella).
fn valor_fila(f: &Filtros, fila: FilaFiltro) -> Option<String> {
    let texto = |x: &Option<String>, nombre: fn(&str) -> Cow<'_, str>| {
        x.as_deref().map(|x| nombre(x).into_owned())
    };
    match fila {
        FilaFiltro::Temporada => f.temporada.map(|t| nombre_temporada(t).into()),
        FilaFiltro::Año => f.año.map(|a| a.to_string()),
        FilaFiltro::Formato => texto(&f.formato, textos::formato),
        FilaFiltro::Emision => texto(&f.emision, textos::emision),
        FilaFiltro::Pais => texto(&f.pais, textos::pais),
        FilaFiltro::Fuente => texto(&f.fuente, textos::fuente),
        FilaFiltro::Episodios => texto_tramo_episodios(f.episodios_min, f.episodios_max),
        FilaFiltro::NotaMinima => f.nota_minima.map(texto_nota_minima),
        FilaFiltro::Generos => con_excluidos(
            texto_generos(&f.generos),
            texto_generos(&f.generos_excluidos),
        ),
        FilaFiltro::Etiquetas => {
            con_excluidos(f.etiquetas.join(" + "), f.etiquetas_excluidas.join(", "))
        }
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista.then(|| t!("sí").into()),
    }
}

/// «Acción + Comedia, sin Harem».
fn con_excluidos(incluidos: String, excluidos: String) -> Option<String> {
    Some(match (incluidos.is_empty(), excluidos.is_empty()) {
        (true, true) => return None,
        (false, true) => incluidos,
        (true, false) => t!("sin %{valor}", valor = excluidos).into(),
        (false, false) => t!(
            "%{incluidos}, sin %{excluidos}",
            incluidos = incluidos,
            excluidos = excluidos
        )
        .into(),
    })
}

/// Panel de filtros (y, encima, el submenú de la fila si está abierto).
pub(super) fn dibujar_filtros(f: &mut Frame, app: &App, ed: &mut EditorFiltros) {
    dibujar_panel(f, &app.teclado, ed);
    if let Some(s) = &mut ed.selector {
        dibujar_selector(f, app, s, &ed.filtros);
    }
}

fn dibujar_panel(f: &mut Frame, t: &Teclado, ed: &mut EditorFiltros) {
    let elegida = ed.lista.selected();
    let filas = ed.filas().iter().enumerate().map(|(i, &fila)| {
        let valor = match valor_fila(&ed.filtros, fila) {
            Some(v) => Span::raw(v).bold(),
            None if fila == FilaFiltro::OcultarEnLista => {
                Span::styled(t!("no"), tenue(elegida == Some(i)))
            }
            None => Span::styled(t!("cualquiera"), tenue(elegida == Some(i))),
        };
        (nombre_fila(fila), valor.into())
    });
    let filas = filas.collect();
    let pistas = Pistas::new(t)
        .una(C::Filtros, A::Abrir, t!("elegir"))
        .una(C::Filtros, A::Temporada, t!("temporada actual"))
        .juntas(
            C::Filtros,
            &[A::Quitar, A::QuitarTodas],
            t!("quitar uno / todos"),
        )
        .esc(t!("aplicar y cerrar"));
    ventana_de_filtros(f, filas, pistas, &mut ed.lista);
}

/// La ventana de un panel: en cada fila, su nombre y lo elegido.
fn ventana_de_filtros(
    f: &mut Frame,
    filas: Vec<(Cow<'static, str>, Line<'static>)>,
    pistas: Pistas,
    lista: &mut ListState,
) {
    let ancho_nombre = filas.iter().map(|(nombre, _)| ancho_de(nombre)).max();
    let ancho_nombre = ancho_nombre.unwrap_or(0) + 3;
    let filas: Vec<Line> = filas
        .into_iter()
        .map(|(nombre, valor)| {
            let mut linea = Line::from(format!("{nombre:<ancho_nombre$}"));
            linea.extend(valor);
            linea
        })
        .collect();
    let ancho = ancho_ventana(&pistas, 84);
    let area = centrado(f.area(), ancho, filas.len() as u16 + 4);
    let marco = ventana(t!(" Filtros "), pistas, area.width).padding(Padding::uniform(1));
    f.render_widget(Clear, area);
    f.render_stateful_widget(lista_con_seleccion(filas).block(marco), area, lista);
}

fn dibujar_selector(f: &mut Frame, app: &App, s: &mut Selector, filtros: &Filtros) {
    let opciones = app.opciones_selector(s);
    let (multiple, se_escribe) = (s.multiple(), s.se_escribe());
    let nota = s.fila == FilaFiltro::NotaMinima;
    // Las listas largas, siempre del mismo alto: que no cambie al escribir.
    let alto = match (nota, se_escribe) {
        (true, _) => 6,
        (_, true) => 24,
        _ => opciones.len() as u16 + 4,
    };
    let area = centrado(f.area(), 64, alto.min(f.area().height.saturating_sub(4)));
    let que = nombre_fila(s.fila);
    let cuenta = match s.fila {
        FilaFiltro::Generos => (filtros.generos.len(), filtros.generos_excluidos.len()),
        FilaFiltro::Etiquetas => (filtros.etiquetas.len(), filtros.etiquetas_excluidas.len()),
        _ => (0, 0),
    };
    let titulo = match cuenta {
        (0, 0) => format!(" {que} "),
        (i, 0) => t!(" %{que} · %{i} con ", que = que, i = i).into(),
        (0, e) => t!(" %{que} · %{e} sin ", que = que, e = e).into(),
        (i, e) => t!(" %{que} · %{i} con, %{e} sin ", que = que, i = i, e = e).into(),
    };
    let elegir = if multiple {
        t!("con ✓ → sin ✗ → nada")
    } else {
        t!("elegir")
    };
    let pistas = Pistas::new(&app.teclado)
        .una(C::Selector, A::Elegir, elegir)
        .esc(t!("volver"));
    let marco = ventana(titulo, pistas, area.width).padding(Padding::uniform(1));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [campo, lista] = Layout::vertical([
        Constraint::Length(if se_escribe { 2 } else { 0 }),
        Constraint::Min(1),
    ])
    .areas(interior);
    if se_escribe {
        let nombre = if nota {
            t!("Nota (0–10)")
        } else {
            t!("Buscar")
        };
        f.render_widget(linea_campo(nombre, &s.consulta, campo.width), campo);
    }

    let aviso = match &app.buscar.catalogo {
        Some(Carga::Error(e)) if multiple => Some(t!("No se pudo cargar la lista: %{e}", e = e)),
        Some(Carga::Lista(_)) if multiple => None,
        _ if multiple => Some(t!("Cargando…")),
        _ => None,
    };
    let aviso = aviso.or_else(|| {
        opciones.is_empty().then(|| {
            if nota {
                t!("Escribe un número de 0 a 10, p. ej. 7.5.")
            } else {
                t!("Nada coincide.")
            }
        })
    });
    if let Some(texto) = aviso {
        f.render_widget(Paragraph::new(texto).dark_gray(), lista);
        return;
    }
    let en = s.lista.selected();
    let filas: Vec<Line> = opciones
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let con = elegida(filtros, s.fila, &o.valor);
            let marca = match (multiple, con) {
                (true, true) => Marca::Con,
                (true, _) if excluida(filtros, s.fila, &o.valor) => Marca::Sin,
                (true, _) => Marca::Nada,
                (false, true) => Marca::Puesta,
                (false, false) => Marca::Libre,
            };
            linea_menu(
                (!se_escribe).then_some(i + 1),
                marca,
                primera_mayuscula(&o.texto),
                o.detalle.as_deref().unwrap_or(""),
                en == Some(i),
            )
        })
        .collect();
    f.render_stateful_widget(lista_con_seleccion(filas), lista, &mut s.lista);
}

// ---------- Torrents ----------

fn nombre_fila_torrents(fila: FilaTorrents) -> Cow<'static, str> {
    let f = match fila {
        FilaTorrents::BuscarEn => return t!("Buscar en"),
        FilaTorrents::De(f) => f,
    };
    match f {
        Filtro::Audio => t!("Audio"),
        Filtro::Subs => t!("Subtítulos oficiales"),
        Filtro::Fansub => t!("Subtítulos de fansub"),
        Filtro::Video => t!("Vídeo"),
        Filtro::Codec => t!("Códec"),
        Filtro::Nivel => t!("Nivel de los subtítulos"),
        Filtro::Temporada => t!("Temporadas enteras"),
        Filtro::Incrustados => t!("Subtítulos incrustados"),
        Filtro::Automatica => t!("Traducción automática"),
        Filtro::Propia => t!("Traducción propia"),
        Filtro::Reemplazado => t!("Reemplazados por otro"),
    }
}

/// Cómo se llama la opción de una fila que tiene ese valor.
fn nombre_opcion(fila: FilaTorrents, valor: &str) -> Cow<'static, str> {
    let opcion = opciones_torrents(fila)
        .into_iter()
        .find(|o| o.valor == valor);
    opcion.map_or_else(|| valor.to_string().into(), |o| o.nombre)
}

/// «audio: japonés», «Blu-ray», «sin temporadas enteras»…
fn resumen_torrents(filtros: &nekobt::Filtros) -> Vec<String> {
    let puesto = |f: Filtro| {
        let valor = filtros.valor(f);
        if valor.is_empty() {
            return None;
        }
        let nombre = nombre_opcion(FilaTorrents::De(f), valor);
        // Un idioma solo no dice de qué es.
        Some(match f {
            Filtro::Audio => t!("audio: %{idioma}", idioma = nombre).into(),
            Filtro::Subs => t!("subtítulos: %{idioma}", idioma = nombre).into(),
            Filtro::Fansub => t!("fansub: %{idioma}", idioma = nombre).into(),
            _ => nombre.into(),
        })
    };
    Filtro::TODOS.into_iter().filter_map(puesto).collect()
}

/// Panel de los filtros de Torrents (y, encima, el menú de la fila si está abierto).
pub(super) fn dibujar_filtros_torrents(f: &mut Frame, t: &Teclado, ed: &mut EditorFiltrosTorrents) {
    let elegida = ed.lista.selected();
    let filas = FilaTorrents::todas().enumerate().map(|(i, fila)| {
        let tenue = tenue(elegida == Some(i));
        let valor = ed.valor(fila);
        let nombre = nombre_opcion(fila, valor);
        let valor: Line = match fila {
            FilaTorrents::BuscarEn if !ed.filtros.ninguno() && !ed.solo_nekobt => vec![
                Span::raw(t!("solo nekoBT")).bold(),
                Span::styled(t!(" · nyaa no tiene estos filtros"), tenue),
            ]
            .into(),
            FilaTorrents::De(_) if valor.is_empty() => Span::styled(nombre, tenue).into(),
            _ => Span::raw(nombre).bold().into(),
        };
        (nombre_fila_torrents(fila), valor)
    });
    let filas = filas.collect();
    let pistas = Pistas::new(t)
        .una(C::Filtros, A::Abrir, t!("elegir"))
        .juntas(
            C::Filtros,
            &[A::Quitar, A::QuitarTodas],
            t!("quitar uno / todos"),
        )
        .esc(t!("aplicar y cerrar"));
    ventana_de_filtros(f, filas, pistas, &mut ed.lista);

    let fila = ed.fila();
    let puesto = ed.valor(fila).to_string();
    let Some(menu) = &mut ed.menu else { return };
    let opciones: Vec<OpcionMenu> = opciones_torrents(fila)
        .into_iter()
        .map(|o| OpcionMenu {
            puesta: o.valor == puesto,
            nombre: match fila {
                // «nekoBT» se escribe así.
                FilaTorrents::BuscarEn => o.nombre,
                FilaTorrents::De(_) => primera_mayuscula(&o.nombre).into(),
            },
            detalle: o.detalle,
        })
        .collect();
    let pistas = Pistas::new(t)
        .una(C::Selector, A::Elegir, t!("elegir"))
        .esc(t!("volver"));
    let titulo = format!(" {} ", nombre_fila_torrents(fila));
    dibujar_opciones(f, pistas, titulo, &opciones, menu);
}
