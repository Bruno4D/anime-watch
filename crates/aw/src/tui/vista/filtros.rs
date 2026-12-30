//! Dibujo de los filtros (los de anime y los de Torrents): el panel, el submenú de cada uno y su
//! resumen en el título de la tabla.

use aw_comun::anilist::Filtros;
use aw_comun::nekobt::{self, Filtro};

use super::*;
use crate::tui::app::{
    EditorFiltros, EditorFiltrosTorrents, Escribiendo, FilaFiltro, FilaTorrents, OpcionFiltro,
    Selector, nombre_temporada, opciones_torrents, poner_escrito, puesta, texto_años,
    texto_nota_minima, texto_tramo_episodios, varias,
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
    match (f.temporada, texto_años(&f.años)) {
        (Some(t), Some(años)) => v.push(format!("{} {años}", nombre_temporada(t))),
        (Some(t), None) => v.push(nombre_temporada(t).into()),
        (None, Some(años)) => v.push(años),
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
    if let Some(t) = texto_tramo_episodios(&f.episodios) {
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
        FilaFiltro::Año => texto_años(&f.años),
        FilaFiltro::Formato => texto(&f.formato, textos::formato),
        FilaFiltro::Emision => texto(&f.emision, textos::emision),
        FilaFiltro::Pais => texto(&f.pais, textos::pais),
        FilaFiltro::Fuente => texto(&f.fuente, textos::fuente),
        FilaFiltro::Episodios => texto_tramo_episodios(&f.episodios),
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

/// Cómo se escribe el número de una fila, con ejemplos.
fn ejemplos(fila: FilaFiltro) -> Cow<'static, str> {
    match fila {
        FilaFiltro::Año => t!("escribe 2019, 2015-2020, 2020+ o -1999"),
        FilaFiltro::Episodios => t!("escribe 12, 14-26, 24+ o -13"),
        _ => t!("escribe una de 0 a 10, como 7.5"),
    }
}

/// Panel de filtros (y, encima, el menú de la fila si está abierto).
pub(super) fn dibujar_filtros(f: &mut Frame, app: &App, ed: &mut EditorFiltros) {
    dibujar_panel(f, &app.teclado, ed);
    let fila = ed.fila();
    let Some(s) = &mut ed.selector else { return };
    let mut titulo = format!(" {} ", nombre_fila(fila));
    let elegidas = varias(&ed.filtros, fila);
    if let Some(cuantas) = elegidas.map(|v| v.map(<[String]>::len)) {
        titulo.push_str(&match cuantas {
            [0, 0] => "".into(),
            [i, 0] => t!("· %{i} con ", i = i),
            [0, e] => t!("· %{e} sin ", e = e),
            [i, e] => t!("· %{i} con, %{e} sin ", i = i, e = e),
        });
    }
    let sin_opciones = match &app.buscar.catalogo {
        Some(Carga::Error(e)) => t!("No se pudo cargar la lista: %{e}", e = e),
        Some(Carga::Lista(_)) if fila == FilaFiltro::Etiquetas => {
            t!("Nada coincide. En AniList las etiquetas están en inglés.")
        }
        Some(Carga::Lista(_)) => t!("Nada coincide."),
        _ => t!("Cargando…"),
    };
    let puesta = puesta(&ed.filtros, fila);
    let marca = |valor: &str| match elegidas {
        Some([con, _]) if con.iter().any(|x| x == valor) => Marca::Con,
        Some([_, sin]) if sin.iter().any(|x| x == valor) => Marca::Sin,
        Some(_) => Marca::Nada,
        None => Marca::de_una(puesta == valor),
    };
    let mut opciones = app.opciones_filtro(fila);
    con_mayuscula(&mut opciones);
    dibujar_selector(f, &app.teclado, titulo, s, opciones, marca, sin_opciones);
}

fn dibujar_panel(f: &mut Frame, t: &Teclado, ed: &mut EditorFiltros) {
    let pistas = Pistas::new(t)
        .una(C::Filtros, A::Abrir, t!("cambiar"))
        .una(C::Filtros, A::Temporada, t!("temporada actual"))
        .juntas(
            C::Filtros,
            &[A::Quitar, A::QuitarTodas],
            t!("quitar uno / todos"),
        )
        .esc(t!("aplicar y cerrar"));
    // Que no cambie de ancho al ponerse a escribir.
    let ancho = ancho_ventana(&pistas, ANCHO_PANEL);
    let pistas = match ed.escribiendo {
        None => pistas,
        Some(_) => Pistas::new(t)
            .una(C::Escribiendo, A::Confirmar, t!("aceptar"))
            .juntas(C::Escribiendo, &[A::Subir, A::Bajar], t!("moverse"))
            .esc(t!("cancelar")),
    };
    let filas = ed.filas();
    let elegida = ed.lista.selected();
    let (filtros, escribiendo) = (&ed.filtros, &ed.escribiendo);
    let valor = |i: usize, libre: usize| -> Line<'static> {
        let (fila, elegida) = (filas[i], elegida == Some(i));
        let tenue = tenue(elegida);
        match (escribiendo, valor_fila(filtros, fila)) {
            (Some(e), _) if elegida => linea_escribiendo(e, filtros, fila, libre),
            (_, Some(v)) => Span::raw(v).bold().into(),
            (_, None) if fila == FilaFiltro::OcultarEnLista => Span::styled(t!("no"), tenue).into(),
            (_, None) if elegida && fila.se_escribe() => {
                let texto = format!("{} · {}", t!("cualquiera"), ejemplos(fila));
                Span::styled(texto, tenue).into()
            }
            (_, None) => Span::styled(t!("cualquiera"), tenue).into(),
        }
    };
    let nombres = filas.iter().map(|&fila| nombre_fila(fila)).collect();
    ventana_de_filtros(f, nombres, valor, (pistas, ancho), &mut ed.lista);
}

/// Lo que se está escribiendo en una fila y, detrás, lo que se entiende o cómo se escribe.
fn linea_escribiendo(
    e: &Escribiendo,
    filtros: &Filtros,
    fila: FilaFiltro,
    ancho: usize,
) -> Line<'static> {
    let cursor = Style::new().fg(ACENTO);
    let (escrito, detras) = if e.no_vale {
        (
            Style::new().fg(Color::Red).bold(),
            Style::new().fg(Color::Red),
        )
    } else {
        (Style::new().bold(), tenue(true))
    };
    let mut linea = Line::from(e.campo.spans(escrito, Some(cursor), ancho));
    let mut filtros = filtros.clone();
    let vale = poner_escrito(&mut filtros, fila, &e.campo);
    let texto = match valor_fila(&filtros, fila).filter(|_| vale) {
        // Un número solo ya se entiende.
        Some(valor) if valor == e.campo.trim() => return linea,
        Some(valor) => valor,
        None => ejemplos(fila).into(),
    };
    // Si no cabe casi nada, solo taparía el cursor.
    if linea.width() + 6 < ancho {
        linea.push_span(Span::styled(format!("  {texto}"), detras));
    }
    linea
}

/// Ancho de los dos paneles de filtros, si caben sus teclas.
const ANCHO_PANEL: u16 = 84;

/// La ventana de un panel: en cada fila, su nombre y su valor, en las columnas que le quedan. Las
/// teclas, con el ancho de la ventana.
fn ventana_de_filtros(
    f: &mut Frame,
    nombres: Vec<Cow<'static, str>>,
    valor: impl Fn(usize, usize) -> Line<'static>,
    (pistas, ancho): (Pistas, u16),
    lista: &mut ListState,
) {
    let area = centrado(f.area(), ancho, nombres.len() as u16 + 4);
    let marco = ventana(t!(" Filtros "), pistas, area.width).padding(Padding::uniform(1));
    let ancho_nombre = nombres.iter().map(|n| ancho_de(n)).max().unwrap_or(0) + 3;
    // Detrás de la marca de la elegida.
    let libre = usize::from(marco.inner(area).width).saturating_sub(2 + ancho_nombre);
    let filas = nombres.into_iter().enumerate().map(|(i, nombre)| {
        let mut linea = Line::from(format!("{nombre:<ancho_nombre$}"));
        linea.extend(linea_recortada(valor(i, libre), libre));
        linea
    });
    let filas: Vec<Line> = filas.collect();
    f.render_widget(Clear, area);
    f.render_stateful_widget(lista_con_seleccion(filas).block(marco), area, lista);
}

/// Los nombres de las opciones, como se ven en un menú.
fn con_mayuscula(opciones: &mut [OpcionFiltro]) {
    for o in opciones {
        o.nombre = primera_mayuscula(&o.nombre).into();
    }
}

/// Alto de los menús en los que se eligen varias: siempre el mismo, que no cambie cuando llega la
/// lista.
const ALTO_VARIAS: u16 = 24;

/// El menú de una fila, igual en los dos paneles: los cortos, como los demás de aw; los largos,
/// con una línea para buscar. `sin_opciones`, lo que se dice si no se ve ninguna.
fn dibujar_selector(
    f: &mut Frame,
    t: &Teclado,
    titulo: String,
    s: &mut Selector,
    opciones: Vec<OpcionFiltro>,
    marca: impl Fn(&str) -> Marca,
    sin_opciones: Cow<'static, str>,
) {
    let elegir = if s.varias {
        t!("con ✓ → sin ✗ → nada")
    } else {
        t!("elegir")
    };
    let pistas = Pistas::new(t)
        .una(C::Selector, A::Elegir, elegir)
        .esc(t!("volver"));
    // Del tamaño que pidan todas, para que no cambie al buscar.
    let mayor = |texto: fn(&OpcionFiltro) -> &str| {
        let anchos = opciones.iter().map(|o| ancho_de(texto(o)));
        anchos.max().unwrap_or(0)
    };
    let (ancho_nombre, cuantas) = (mayor(|o| &o.nombre), opciones.len());
    let ancho = 12 + ancho_nombre + mayor(|o| &o.detalle);
    let alto = if s.varias {
        ALTO_VARIAS
    } else {
        cuantas as u16 + 6
    };
    let visibles = s.visibles(opciones).into_iter().map(|o| OpcionMenu {
        marca: marca(&o.valor),
        nombre: o.nombre,
        detalle: o.detalle,
    });
    let visibles: Vec<OpcionMenu> = visibles.collect();
    let Some(consulta) = &s.consulta else {
        return dibujar_opciones(f, pistas, titulo, &visibles, &mut s.lista);
    };
    let area = centrado(
        f.area(),
        ancho.max(64) as u16,
        alto.min(f.area().height.saturating_sub(4)),
    );
    let marco = ventana(titulo, pistas, area.width).padding(Padding::uniform(1));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [campo, lista] =
        Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(interior);
    f.render_widget(linea_campo(t!("Buscar"), consulta, campo.width), campo);
    if visibles.is_empty() {
        let texto = Paragraph::new(sin_opciones).wrap(Wrap { trim: true });
        return f.render_widget(texto.dark_gray(), lista);
    }
    let lineas = lineas_de_menu(&visibles, !s.varias, ancho_nombre, s.lista.selected());
    f.render_stateful_widget(lista_con_seleccion(lineas), lista, &mut s.lista);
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
    let filas: Vec<FilaTorrents> = FilaTorrents::todas().collect();
    let elegida = ed.lista.selected();
    let valores: Vec<Line> = filas
        .iter()
        .enumerate()
        .map(|(i, &fila)| {
            let tenue = tenue(elegida == Some(i));
            let valor = ed.valor(fila);
            let nombre = nombre_opcion(fila, valor);
            match fila {
                FilaTorrents::BuscarEn if !ed.filtros.ninguno() && !ed.solo_nekobt => vec![
                    Span::raw(t!("solo nekoBT")).bold(),
                    Span::styled(t!(" · nyaa no tiene estos filtros"), tenue),
                ]
                .into(),
                FilaTorrents::De(_) if valor.is_empty() => Span::styled(nombre, tenue).into(),
                _ => Span::raw(nombre).bold().into(),
            }
        })
        .collect();
    let pistas = Pistas::new(t)
        .una(C::Filtros, A::Abrir, t!("cambiar"))
        .juntas(
            C::Filtros,
            &[A::Quitar, A::QuitarTodas],
            t!("quitar uno / todos"),
        )
        .esc(t!("aplicar y cerrar"));
    let ancho = ancho_ventana(&pistas, ANCHO_PANEL);
    let nombres = filas.iter().map(|&f| nombre_fila_torrents(f)).collect();
    let valor = |i: usize, _| valores[i].clone();
    ventana_de_filtros(f, nombres, valor, (pistas, ancho), &mut ed.lista);

    let fila = ed.fila();
    let puesto = ed.valor(fila).to_string();
    let Some(s) = &mut ed.selector else { return };
    let marca = |valor: &str| Marca::de_una(valor == puesto);
    let titulo = format!(" {} ", nombre_fila_torrents(fila));
    let mut opciones = opciones_torrents(fila);
    // «nekoBT» se escribe así.
    if fila != FilaTorrents::BuscarEn {
        con_mayuscula(&mut opciones);
    }
    dibujar_selector(f, t, titulo, s, opciones, marca, t!("Nada coincide."));
}
