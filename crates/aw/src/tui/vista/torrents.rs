//! Dibujo de la sección «Torrents», del diálogo de descarga y de las descargas automáticas.

use super::*;
use crate::servidor::texto_tamaño;
use aw_comun::api::{Gravedad, Seguimiento};
use aw_comun::nyaa::{Fuente, Resultado};
use aw_comun::subs::{Comprobacion, Exigencia};

use crate::tui::app::{
    ConfirmarDescarga, ConfirmarSeguir, Duda, EditorGrupos, GestorAutomaticas, YaEsta,
    etiqueta_subs,
};

/// Marca de los torrents de anime que estás viendo: verde si es un episodio que aún no has
/// visto, gris si ya lo viste.
const MARCA_VIENDO: &str = "★ ";
/// Marca de los que ya están bajados.
const MARCA_BAJADO: &str = "✓ ";
const COLOR_LATINO: Color = Color::Rgb(250, 165, 60);

/// «Erai-raws 1080p · desde ep 5»
pub(super) fn texto_seguimiento(s: &Seguimiento) -> String {
    let mut t = s.grupo.clone();
    if let Some(r) = &s.resolucion {
        t.push(' ');
        t.push_str(r);
    }
    t.push_str(
        t!(
            " · desde ep %{desde_episodio}",
            desde_episodio = s.desde_episodio
        )
        .as_ref(),
    );
    t
}

/// «hace 3 h», «hace 2 d».
fn hace(ts: i64) -> String {
    let s = (aw_comun::ahora() - ts).max(0);
    match s {
        0..3600 => t!("%{n} min", n = (s / 60).max(1)).to_string(),
        3600..86400 => format!("{} h", s / 3600),
        86400..2_592_000 => format!("{} d", s / 86400),
        _ => t!("%{n} mes", n = s / 2_592_000).to_string(),
    }
}

fn estado_qbit(e: &str) -> Cow<'static, str> {
    match e {
        "downloading" | "forcedDL" => t!("descargando"),
        "metaDL" | "forcedMetaDL" => t!("metadatos"),
        "stalledDL" => t!("sin fuentes"),
        "pausedDL" | "stoppedDL" => t!("en pausa"),
        "queuedDL" => t!("en cola"),
        "checkingDL" | "checkingUP" | "checkingResumeData" => t!("comprobando"),
        "uploading" | "stalledUP" | "forcedUP" | "queuedUP" => t!("compartiendo"),
        "pausedUP" | "stoppedUP" => t!("completado"),
        "missingFiles" => t!("faltan archivos"),
        "moving" => t!("moviendo"),
        "error" => t!("error"),
        _ => t!("?"),
    }
}

pub(super) fn dibujar_torrents(f: &mut Frame, app: &mut App, area: Rect) {
    let num_descargas = app.torrents.descargas.len().min(5) as u16;
    let nada = num_descargas == 0 && app.torrents.error_descargas.is_none();
    // Sin sitio, que no lo ocupe un «No hay torrents».
    let alto_descargas = if !app.qbit_interfaz_web || (nada && area.height < 24) {
        0
    } else {
        num_descargas.max(1) + 2
    };
    let num_auto = app.seguimientos.len().min(4) as u16;
    let alto_auto = if num_auto == 0 || !app.qbit_interfaz_web {
        0
    } else {
        num_auto + 2
    };
    let [arriba, descargas, auto] = Layout::vertical([
        Constraint::Min(10),
        Constraint::Length(alto_descargas),
        Constraint::Length(alto_auto),
    ])
    .areas(area);
    let [tabla, detalle] = tabla_y_detalle(arriba);
    dibujar_resultados(f, app, tabla);
    dibujar_detalle(f, detalle_de(app, app.torrents.seleccionado()), detalle);
    if alto_descargas > 0 {
        dibujar_descargas(f, app, descargas);
    }
    if alto_auto > 0 {
        dibujar_automaticas(f, app, auto);
    }
}

/// Qué significan las etiquetas de subtítulos (según lo que se exija) y la estrella.
pub(super) fn marcas(subs: Exigencia) -> Vec<(Span<'static>, Cow<'static, str>)> {
    let mut v = if subs == Exigencia::Ingles {
        vec![
            (Span::raw("✔ ENG").green(), t!("confirmado")),
            (Span::raw("ENG?").green(), t!("por el título")),
            (Span::raw("ENG?").yellow(), t!("probable")),
            (Span::raw("✗").red(), t!("sin inglés")),
        ]
    } else {
        vec![
            (Span::raw("✔ CAST").green(), t!("confirmado")),
            (Span::raw("CAST?").green(), t!("por el título")),
            (Span::raw("MULTI?").yellow(), t!("probable")),
            (Span::raw("LAT").fg(COLOR_LATINO), t!("solo latino")),
            (Span::raw("✗").red(), t!("sin español")),
        ]
    };
    v.push((
        Span::raw(MARCA_VIENDO.trim_end()).green(),
        t!("lo estás viendo"),
    ));
    v.push((
        Span::raw(MARCA_BAJADO.trim_end()).green(),
        t!("ya lo tienes"),
    ));
    v
}

/// Qué pasó en la última revisión, y su color.
fn estado_seguimiento(s: &Seguimiento) -> (String, Color) {
    if s.pausado {
        return (t!("en pausa").into(), Color::DarkGray);
    }
    let texto = match (&s.estado, s.revisado) {
        (Some(e), Some(t)) => {
            t!("%{e} (hace %{valor})", e = e.texto(s.subs), valor = hace(t)).to_string()
        }
        (Some(e), None) => e.texto(s.subs),
        _ => t!("pendiente de revisar").into(),
    };
    let color = match s.estado.as_ref().map(|e| e.gravedad()) {
        Some(Gravedad::Error) => Color::Red,
        Some(Gravedad::Aviso) => Color::Yellow,
        _ => Color::Gray,
    };
    (texto, color)
}

/// Orden en el panel: errores, avisos, lo que va bien y lo que está en pausa.
fn urgencia(s: &Seguimiento) -> u8 {
    match s.estado.as_ref().map(|e| e.gravedad()) {
        _ if s.pausado => 3,
        Some(Gravedad::Error) => 0,
        Some(Gravedad::Aviso) => 1,
        _ => 2,
    }
}

/// Ventana de gestión: todas las descargas automáticas, el detalle de la elegida y las que se
/// han quitado solas hace poco.
pub(super) fn dibujar_gestor(f: &mut Frame, app: &App, g: &GestorAutomaticas) {
    let t = &app.teclado;
    let n = app.seguimientos.len();
    let terminados = app.terminados.len().min(5) as u16;
    let alto_terminados = if terminados == 0 { 0 } else { terminados + 2 };
    let total = f.area();
    let alto = (n.max(1) as u16 + 9 + alto_terminados).min(total.height.saturating_sub(2));
    let area = centrado(total, total.width.saturating_sub(4).min(110), alto);
    f.render_widget(Clear, area);
    let pistas = if g.quitar {
        Pistas::new(t)
            .peligrosa(C::Automaticas, A::Quitar, t!("otra vez para quitarla"))
            .otra_tecla(t!("cancelar"))
    } else if g.episodio.is_some() {
        Pistas::new(t)
            .una(C::Escribiendo, A::Confirmar, t!("guardar"))
            .esc(t!("cancelar"))
    } else if n == 0 {
        Pistas::new(t).esc(t!("cerrar"))
    } else {
        Pistas::new(t)
            .una(C::Automaticas, A::Pausar, t!("pausar"))
            .una(C::Automaticas, A::EpisodioInicial, t!("episodio"))
            .una(C::Automaticas, A::BuscarTorrents, t!("torrents"))
            .una(C::Automaticas, A::AbrirFicha, t!("ficha"))
            .una(C::Automaticas, A::Recargar, t!("revisar ya"))
            .una(C::Automaticas, A::Quitar, t!("quitar"))
            .esc(t!("cerrar"))
    };
    let marco =
        ventana(t!(" Descargas automáticas "), pistas, area.width).padding(Padding::uniform(1));
    let interior = marco.inner(area);
    f.render_widget(marco, area);
    let [lista, detalle, fin] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(5),
        Constraint::Length(alto_terminados),
    ])
    .areas(interior);

    if n == 0 {
        f.render_widget(
            Paragraph::new(t!(
                "Ninguna: busca un anime desde la Lista (%{b}) y pulsa %{s} en un torrent.",
                b = t.texto(C::Anime, A::BuscarTorrents),
                s = t.texto(C::Torrents, A::Seguir)
            ))
            .dark_gray(),
            lista,
        );
    }
    let sel = app
        .seguimientos
        .iter()
        .position(|s| Some(s.media_id) == g.media_id)
        .or((n > 0).then_some(0));
    let filas = app.seguimientos.iter().map(|s| {
        let (estado, color) = estado_seguimiento(s);
        vec![app.titulo_seguido(s).into(), Line::from(estado).fg(color)]
    });
    // Delante de cada una, el sitio de la marca de la elegida.
    let marca = "› ";
    let ancho = lista.width.saturating_sub(ancho_de(marca) as u16);
    let medidas = [Constraint::Fill(1), Constraint::Fill(1)];
    let tabla = tabla_a_medida(filas, &medidas, ancho)
        .row_highlight_style(estilo_seleccion())
        .highlight_symbol(Span::raw(marca).fg(ACENTO));
    f.render_stateful_widget(tabla, lista, &mut TableState::default().with_selected(sel));

    if let Some(s) = sel.map(|i| &app.seguimientos[i]) {
        // Lo que no cabe en la mitad de la fila se lee entero debajo.
        let cabe = |estado: &str| ancho_de(estado) < usize::from(ancho / 2);
        dibujar_detalle_seguimiento(f, s, g.episodio.as_ref(), cabe, detalle);
    }
    if alto_terminados > 0 {
        let mut lineas = vec![Line::default(), Line::from(t!("Terminadas")).fg(ACENTO)];
        lineas.extend(app.terminados.iter().take(terminados as usize).map(|x| {
            Line::from(t!(
                "✓ %{titulo}: %{motivo} (hace %{valor})",
                titulo = app.titulo_visible_o(x.media_id, &x.titulo_anime),
                motivo = x.motivo,
                valor = hace(x.fecha)
            ))
            .dark_gray()
        }));
        f.render_widget(Paragraph::new(lineas), fin);
    }
}

fn dibujar_detalle_seguimiento(
    f: &mut Frame,
    s: &Seguimiento,
    episodio: Option<&Campo>,
    ya_se_lee: impl Fn(&str) -> bool,
    area: Rect,
) {
    let desde = match episodio {
        Some(campo) => linea_campo(t!("Desde el episodio"), campo, area.width),
        None => dato(t!("Baja"), texto_seguimiento(s)),
    };
    let subs = if s.subs == Exigencia::Ninguna {
        t!("cualquiera")
    } else {
        textos::subs_exigidos(s.subs)
    };
    let bajados = if s.descargados.is_empty() {
        t!("ninguno todavía").into()
    } else {
        crate::servidor::rangos(s.descargados.iter().copied())
    };
    let mut subs_y_bajados = dato(t!("Subtítulos"), subs);
    subs_y_bajados.push_span(" · ");
    subs_y_bajados.extend(dato(t!("Bajados"), bajados));
    let mut lineas = vec![Line::default(), desde, subs_y_bajados];
    let (estado, color) = estado_seguimiento(s);
    if !ya_se_lee(&estado) {
        lineas.push(Line::from(estado).fg(color));
    }
    f.render_widget(Paragraph::new(lineas).wrap(Wrap { trim: true }), area);
}

/// Anime con descarga automática y qué pasó en la última revisión.
fn dibujar_automaticas(f: &mut Frame, app: &App, area: Rect) {
    let n = app.seguimientos.len();
    // Cada una guarda los suyos: se dicen aquí si todas coinciden.
    let exigencia = app
        .seguimientos
        .first()
        .map(|s| s.subs)
        .filter(|&e| app.seguimientos.iter().all(|s| s.subs == e))
        .unwrap_or(Exigencia::Ninguna);
    let titulo = if exigencia == Exigencia::Ninguna {
        t!(" Descargas automáticas · %{n} ", n = n)
    } else {
        t!(
            " Descargas automáticas · %{n} · solo con %{subs} confirmado ",
            n = n,
            subs = textos::subs_exigidos(exigencia)
        )
    };
    let marco = bloque(titulo);
    let interior = marco.inner(area);
    f.render_widget(marco, area);
    // Con poco ancho, solo de cuál es y cómo va; lo demás está en la ventana (`S`).
    let estrecho = area.width < ESTRECHO;
    // Si no caben todas, primero las que tienen algún problema.
    let mut seguimientos: Vec<&Seguimiento> = app.seguimientos.iter().collect();
    seguimientos.sort_by_key(|s| urgencia(s));
    let filas = seguimientos
        .into_iter()
        .take(interior.height as usize)
        .map(|s| {
            let descargados = if s.descargados.is_empty() {
                String::new()
            } else {
                let rangos = crate::servidor::rangos(s.descargados.iter().copied());
                t!("bajados: %{valor}", valor = rangos.replace(", ", ",")).into()
            };
            let (estado, color) = estado_seguimiento(s);
            let mut celdas = vec![
                format!(" {}", app.titulo_seguido(s)).into(),
                Line::from(texto_seguimiento(s)).fg(ACENTO),
                descargados.into(),
                Line::from(estado).fg(color),
            ];
            if estrecho {
                celdas.drain(1..3);
            }
            celdas
        });
    let (titulo, estado) = (Constraint::Fill(2), Constraint::Fill(3));
    let medidas = if estrecho {
        vec![titulo, estado]
    } else {
        vec![
            titulo,
            Constraint::Length(28),
            Constraint::Length(16),
            estado,
        ]
    };
    f.render_widget(tabla_a_medida(filas, &medidas, interior.width), interior);
}

pub(super) fn dibujar_editor_grupos(f: &mut Frame, t: &Teclado, ed: &mut EditorGrupos) {
    let para_editar = Pistas::new(t)
        .una(C::Grupos, A::Añadir, t!("añadir"))
        .una(C::Grupos, A::Quitar, t!("quitar"))
        .juntas(
            C::Grupos,
            &[A::MoverArriba, A::MoverAbajo],
            t!("cambiar de sitio"),
        )
        .esc(t!("guardar y cerrar"));
    // El mismo tamaño mientras se escribe uno nuevo, que sale debajo del último.
    let ancho = ancho_ventana(&para_editar, 72).min(f.area().width);
    let explicacion = Paragraph::new(t!(
        "Sus torrents salen primero (tras los de lo que estás viendo), en este orden."
    ));
    let explicacion = explicacion.gray().wrap(Wrap { trim: true });
    let alto_explicacion = explicacion.line_count(ancho.saturating_sub(4)) as u16 + 1;
    let alto = alto_explicacion + ed.grupos.len().max(1) as u16 + 5;
    let area = centrado(f.area(), ancho, alto);
    let pistas = if ed.nuevo.is_some() {
        Pistas::new(t)
            .una(C::Escribiendo, A::Confirmar, t!("añadir"))
            .esc(t!("cancelar"))
    } else {
        para_editar
    };
    let marco = ventana(t!(" Grupos preferidos "), pistas, area.width).padding(Padding::uniform(1));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);
    let [arriba, lista, entrada] = Layout::vertical([
        Constraint::Length(alto_explicacion),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(interior);
    f.render_widget(explicacion, arriba);
    if ed.grupos.is_empty() {
        f.render_widget(
            Paragraph::new(t!(
                "Ninguno todavía: pulsa %{valor} para añadir (p. ej. Erai-raws).",
                valor = t.texto(C::Grupos, A::Añadir)
            ))
            .dark_gray(),
            lista,
        );
    } else {
        let filas = ed
            .grupos
            .iter()
            .enumerate()
            .map(|(i, g)| Line::from(format!("{}. {g}", i + 1)));
        f.render_stateful_widget(lista_con_seleccion(filas), lista, &mut ed.lista);
    }
    if let Some(campo) = &ed.nuevo {
        let campo = linea_campo(t!("Nuevo"), campo, entrada.width);
        f.render_widget(campo, entrada);
    }
}

pub(super) fn dibujar_confirmar_seguir(f: &mut Frame, app: &App, c: &ConfirmarSeguir) {
    let t = &app.teclado;
    let id = c.nuevo.as_ref().or(c.actual.as_ref()).map(|s| s.media_id);
    let titulo = id.map_or_else(
        || c.titulo_anime.clone(),
        |id| app.titulo_visible_o(id, &c.titulo_anime),
    );
    let mut lineas = vec![Line::from(titulo).bold()];
    lineas.extend(linea_duda(app, c.duda.as_ref()));
    lineas.push(Line::default());
    if let Some(a) = &c.actual {
        lineas.push(dato(t!("Ahora"), texto_seguimiento(a)));
        if let Some(e) = &a.estado {
            lineas.push(Line::from(e.texto(a.subs)).gray());
        }
        lineas.push(Line::default());
    }
    match (&c.nuevo, &c.motivo) {
        (Some(n), _) => {
            let nombre = if c.actual.is_some() {
                t!("Cambiar a")
            } else {
                t!("Seguir con")
            };
            lineas.push(dato(nombre, texto_seguimiento(n).bold()));
            lineas.push(dato(
                t!("Búsqueda"),
                t!(
                    "«%{busqueda}»",
                    busqueda = format!("{} {}", n.grupo, n.consulta)
                ),
            ));
            let explicacion = if n.subs == Exigencia::Ninguna {
                t!(
                    "El servidor busca cada 15 min y descarga cada episodio nuevo de ese \
                 grupo. Lo que ya tengas no se vuelve a descargar."
                )
            } else {
                t!(
                    "El servidor busca cada 15 min y descarga cada episodio nuevo de ese \
                     grupo solo si se confirman subtítulos en %{subs}. Lo que ya \
                     tengas no se vuelve a descargar.",
                    subs = textos::subs_exigidos(n.subs)
                )
            };
            lineas.push(Line::from(explicacion).gray());
            if c.torrent.is_some_and(|id| app.torrents.comprobando(id)) {
                lineas.push(
                    Line::from(t!("Comprobando los subtítulos del torrent seleccionado…")).gray(),
                );
            } else if let Some(cmp) = &c.comprobacion
                && !n.subs.acepta(cmp)
            {
                let (texto, color) = etiqueta_subs(cmp, n.subs);
                lineas.push(Line::from(vec![
                    Span::raw(t!("⚠ El torrent seleccionado es ")).yellow(),
                    Span::raw(texto).fg(color).bold(),
                    Span::raw(t!(
                        ": si el grupo no publica %{subs}, no se descargará nada.",
                        subs = textos::subs_exigidos(n.subs)
                    ))
                    .yellow(),
                ]));
            }
        }
        (None, Some(m)) => lineas.push(Line::from(m.as_str()).red()),
        (None, None) => {}
    }
    let mut pistas = Pistas::new(t);
    if c.nuevo.is_some() {
        let que = if c.actual.is_some() {
            t!("cambiar")
        } else {
            t!("activar")
        };
        pistas = pistas.una(C::Seguir, A::Si, que);
    }
    if c.actual.is_some() {
        pistas = pistas.una(C::Seguir, A::Quitar, t!("quitar"));
    }
    let pistas = pistas.otra_tecla(t!("cancelar"));
    let ancho = ancho_dialogo(f);
    let marco = ventana(t!(" Descarga automática "), pistas, ancho);
    dibujar_dialogo(f, marco, lineas, ancho);
}

fn dibujar_resultados(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.torrents;
    let seleccion = t.tabla.selected();
    let filas: Vec<_> = t
        .resultados
        .iter()
        .enumerate()
        .map(|(pos, r)| {
            let tenue = tenue(seleccion == Some(pos));
            let c = t.comprobacion(r);
            let (texto, color) = if t.comprobando(r.id) && !c.confirmado {
                ("…", Color::Gray)
            } else {
                etiqueta_subs(&c, app.config_descargas().subs)
            };
            // El episodio que se busca, resaltado.
            let estilo_titulo = if t.tiene_episodio(r) {
                Style::new().fg(ACENTO)
            } else {
                Style::new()
            };
            let mut titulo = Vec::new();
            if let Some(e) = app.anime_de_torrent(r) {
                let episodios = t.episodios(r);
                let nuevo = episodios.is_none_or(|ep| *ep.end() > e.progreso);
                let color = if nuevo { Color::Green } else { Color::Gray };
                titulo.push(Span::raw(MARCA_VIENDO).fg(color).bold());
            }
            match app.ya_esta(r) {
                Some(YaEsta::Bajando(p)) => {
                    titulo.push(Span::raw(format!("⬇ {:.0}% ", p * 100.0)).fg(ACENTO));
                }
                Some(YaEsta::Bajado | YaEsta::EnServidor) => {
                    titulo.push(Span::raw(MARCA_BAJADO).green());
                }
                None => {}
            }
            // El grupo, resaltado si es uno de tus preferidos.
            match (app.grupo_preferido(r), r.titulo.find(']')) {
                (Some(_), Some(fin)) if r.titulo.starts_with('[') => {
                    titulo.push(Span::styled(
                        r.titulo[..=fin].to_string(),
                        estilo_titulo.fg(ACENTO).bold(),
                    ));
                    titulo.push(Span::styled(r.titulo[fin + 1..].to_string(), estilo_titulo));
                }
                _ => titulo.push(Span::styled(r.titulo.clone(), estilo_titulo)),
            }
            let semillas = if r.seeders > 0 {
                Color::Green
            } else {
                Color::Red
            };
            [
                Span::raw(texto).fg(color).bold().into(),
                titulo.into(),
                Span::styled(r.fuente.nombre(), tenue).into(),
                a_la_derecha(texto_tamaño(r.tamaño)),
                a_la_derecha(r.seeders.to_string()).fg(semillas),
                a_la_derecha(hace(r.fecha)).style(tenue),
            ]
        })
        .collect();

    let vacio = filas.is_empty();
    let solo_nekobt = app.solo_nekobt();
    let que = match (t.lo_ultimo(), solo_nekobt) {
        (true, false) => t!("Lo último publicado"),
        (true, true) => t!("Lo último en nekoBT"),
        (false, false) => t!("Resultados"),
        (false, true) => t!("Resultados en nekoBT"),
    };
    let titulo = match t.resultados.len() {
        0 => que.into_owned(),
        n => format!("{que} · {n}"),
    };
    let columnas = [
        // «✔ CAST», con la marca de la fila elegida.
        Columna::fija("Subs", 9),
        Columna::elastica(t!("Título"), 1),
        Columna::fija(t!("Web"), 6).sobra(1),
        Columna::fija(a_la_derecha(t!("Tamaño")), 8).sobra(3),
        Columna::fija(a_la_derecha(t!("Semillas")), 8).sobra(4),
        Columna::fija(a_la_derecha(t!("Hace")), 6).sobra(2),
    ];
    let marco = marco_tabla(app, &titulo, area.width);
    dibujar_tabla(f, area, marco, columnas, filas, &mut app.torrents.tabla);

    if vacio {
        let t = &app.torrents;
        let texto = if let Some(e) = &t.error {
            no_se_pudo(app, &t!("No se pudo buscar: %{e}", e = e)).into()
        } else if t.buscando {
            t!("Buscando…")
        } else if solo_nekobt && !app.con_filtros() {
            let tecla = app.teclado.texto(C::Torrents, A::Filtros);
            t!(
                "Nada en nekoBT.\nCon %{tecla} se puede buscar también en nyaa.",
                tecla = tecla
            )
        } else {
            nada_coincide(app).unwrap_or_else(|| t!("Sin resultados."))
        };
        mensaje_centrado(f, area, texto);
    }
}

/// De los idiomas que lista nekoBT («en, pt-br, es-419, es-es…», que pueden ser muchos), solo
/// el que interesa: el de los subtítulos exigidos en Opciones o, si no se exige ninguno, el de
/// la interfaz (`idioma`).
fn resumen_idiomas(
    idiomas: &str,
    exigencia: aw_comun::subs::Exigencia,
    idioma: &str,
) -> Cow<'static, str> {
    use aw_comun::subs::Exigencia;
    let hay = |codigo: &str| idiomas.split(',').any(|i| i.trim() == codigo);
    let ingles = match exigencia {
        Exigencia::Ingles => true,
        Exigencia::Castellano | Exigencia::Espanol => false,
        Exigencia::Ninguna => !idioma.starts_with("es"),
    };
    if ingles {
        return if hay("en") {
            t!("en inglés")
        } else {
            t!("el inglés no consta")
        };
    }
    match (hay("es-es"), hay("es-419")) {
        (true, true) => t!("español de España y latino"),
        (true, false) => t!("español de España"),
        (false, true) => t!("solo español latino"),
        (false, false) => t!("el español no consta"),
    }
}

/// De dónde sale lo que se sabe de los subtítulos de un torrent.
fn origen_subs(c: &Comprobacion, r: &Resultado) -> Cow<'static, str> {
    if c.cabecera {
        t!("según las pistas del vídeo")
    } else if r.fuente == Fuente::Nekobt {
        t!("según nekoBT")
    } else if c.confirmado {
        t!("según la página del torrent")
    } else {
        t!("estimado por el título")
    }
}

/// Lo que se sabe de un torrent, para el panel de debajo de la tabla: lo que no se ve en ella.
fn detalle_de(app: &App, r: Option<&Resultado>) -> Vec<Line<'static>> {
    let Some(r) = r else { return vec![] };
    let t = &app.torrents;
    let c = t.comprobacion(r);
    let subs = if t.comprobando(r.id) {
        Line::from(t!("comprobando la página del torrent…")).gray()
    } else {
        let exigencia = app.config_descargas().subs;
        let (texto, color) = etiqueta_subs(&c, exigencia);
        let idiomas = c.detalle.first().and_then(|d| d.strip_prefix("nekoBT: "));
        let detalle = match idiomas {
            Some(i) => resumen_idiomas(i, exigencia, &rust_i18n::locale()).into_owned(),
            None => c.detalle.join(" · "),
        };
        let mut linea = Line::from(vec![
            Span::raw(format!("{texto}  ")).bold(),
            Span::raw(origen_subs(&c, r)),
        ])
        .fg(color);
        if !detalle.is_empty() {
            linea.push_span(Span::raw(format!(" · {detalle}")).gray());
        }
        linea
    };
    let mut datos = Vec::new();
    if let Some(e) = app.anime_de_torrent(r) {
        datos.push(
            Span::raw(t!(
                "★ Lo estás viendo: %{titulo} · vas por el ep %{progreso}",
                titulo = e.media.titulo.visible(),
                progreso = e.progreso
            ))
            .green(),
        );
    } else if app.duda_de(r) == Some(Duda::EsDeOtro)
        && let Some(o) = app.objetivo_de(r)
    {
        let titulo = app.titulo_visible_o(o.media_id, &o.titulo);
        datos.push(Span::raw(t!("es de «%{titulo}»", titulo = titulo)).yellow());
    }
    datos.extend(app.ya_esta(r).map(texto_ya_esta));
    datos.push(Span::raw(t!("%{descargas} descargas", descargas = r.descargas)).gray());
    if r.trusted {
        datos.push(Span::raw(t!("uploader de confianza")).gray());
    }
    if r.remake {
        datos.push(Span::raw(t!("remake")).gray());
    }
    let separador = Span::raw(" · ").dark_gray();
    let datos: Vec<Span> = datos
        .into_iter()
        .flat_map(|d| [d, separador.clone()])
        .collect();
    let datos = Line::from(datos[..datos.len() - 1].to_vec());
    vec![Line::from(r.titulo.clone()).bold(), subs, datos]
}

fn texto_ya_esta(y: YaEsta) -> Span<'static> {
    match y {
        YaEsta::Bajando(_) => Span::raw(t!("se está bajando")).fg(ACENTO),
        YaEsta::Bajado => Span::raw(t!("✓ ya está en qBittorrent")).green(),
        YaEsta::EnServidor => Span::raw(t!("✓ ya lo tienes en el servidor")).green(),
    }
}

/// Aviso de que el torrent puede no ser del anime que se buscaba.
fn linea_duda(app: &App, duda: Option<&Duda>) -> Option<Line<'static>> {
    let texto = match duda? {
        Duda::EsDeOtro => {
            let o = app.torrents.objetivo.as_ref()?;
            t!(
                "⚠ No es «%{titulo}», el que buscabas: lo dice su título.",
                titulo = app.titulo_visible_o(o.media_id, &o.titulo)
            )
        }
        Duda::Temporada(n) => t!(
            "⚠ En su título pone temporada %{n}: comprueba que es este anime.",
            n = n
        ),
    };
    Some(Line::from(texto).yellow())
}

fn dibujar_descargas(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.torrents;
    let marco = bloque(t!(" Descargas en qBittorrent "));
    let interior = marco.inner(area);
    f.render_widget(marco, area);
    if let Some(e) = &t.error_descargas {
        f.render_widget(Line::from(format!(" {e}")).red(), interior);
        return;
    }
    if t.descargas.is_empty() {
        f.render_widget(Line::from(t!(" No hay torrents.")).dark_gray(), interior);
        return;
    }
    // Con poco ancho, sin la barra: basta el tanto por ciento.
    let estrecho = area.width < ESTRECHO;
    let filas = t.descargas.iter().take(interior.height as usize).map(|d| {
        let pct = (d.progreso * 100.0).round() as u16;
        let ancho = 16usize;
        let llenos = ((d.progreso.clamp(0.0, 1.0)) * ancho as f32).round() as usize;
        let barra = format!("{}{}", "█".repeat(llenos), "░".repeat(ancho - llenos));
        let color = if d.progreso >= 1.0 {
            Color::Green
        } else {
            ACENTO
        };
        let mut info = vec![estado_qbit(&d.estado).to_string()];
        if d.velocidad > 0 {
            info.push(format!("{}/s", texto_tamaño(d.velocidad)));
        }
        if let Some(eta) = d.eta.filter(|_| d.progreso < 1.0) {
            info.push(if eta >= 3600 {
                t!("%{n} h %{n2} min", n = eta / 3600, n2 = (eta % 3600) / 60).to_string()
            } else {
                t!("%{n} min", n = (eta / 60).max(1)).to_string()
            });
        }
        let mut celdas = vec![
            format!(" {}", d.nombre).into(),
            Line::from(barra).fg(color),
            a_la_derecha(format!("{pct}%")),
            Line::from(info.join(" · ")).gray(),
        ];
        if estrecho {
            celdas.remove(1);
        }
        celdas
    });
    let (nombre, pct) = (Constraint::Fill(1), Constraint::Length(4));
    let medidas = if estrecho {
        vec![nombre, pct, Constraint::Length(area.width / 3)]
    } else {
        vec![nombre, Constraint::Length(16), pct, Constraint::Length(30)]
    };
    f.render_widget(tabla_a_medida(filas, &medidas, interior.width), interior);
}

pub(super) fn dibujar_confirmar_descarga(f: &mut Frame, app: &App, c: &ConfirmarDescarga) {
    let r = &c.resultado;
    let (texto_subs, color_subs) = etiqueta_subs(&c.comprobacion, c.subs);
    let mut subs = dato(t!("Subtítulos"), texto_subs.fg(color_subs).bold());
    let origen = if !c.comprobacion.confirmado && app.torrents.comprobando(r.id) {
        t!("comprobando la página del torrent…")
    } else {
        origen_subs(&c.comprobacion, r)
    };
    subs.push_span(Span::raw(format!("  ({origen})")).gray());
    let mut lineas = vec![Line::from(r.titulo.as_str()).bold(), Line::default(), subs];
    if c.subs.descarta(&c.comprobacion) {
        lineas.push(
            Line::from(t!(
                "⚠ Este torrent no tiene subtítulos en %{subs}.",
                subs = textos::subs_exigidos(c.subs)
            ))
            .red(),
        );
    }
    lineas.push(dato(
        t!("Tamaño"),
        t!(
            "%{valor} · %{seeders} semillas",
            valor = texto_tamaño(r.tamaño),
            seeders = r.seeders
        ),
    ));
    lineas.push(dato(
        t!("Carpeta"),
        t!("biblioteca/%{carpeta}", carpeta = c.carpeta),
    ));
    if let Some(o) = &c.objetivo {
        lineas.push(dato(
            t!("Anime"),
            t!(
                "%{titulo} (la carpeta queda vinculada)",
                titulo = app.titulo_visible_o(o.media_id, &o.titulo)
            ),
        ));
    }
    lineas.extend(linea_duda(app, c.duda.as_ref()));
    if let Some(y) = app.ya_esta(r) {
        lineas.push(Line::default());
        lineas.push(texto_ya_esta(y).bold().into());
    }
    let pistas = Pistas::new(&app.teclado)
        .una(C::Descargar, A::Si, t!("descargar"))
        .una(C::Descargar, A::AbrirNyaa, t!("abrir su página"))
        .otra_tecla(t!("cancelar"));
    let ancho = ancho_dialogo(f);
    let marco = ventana(t!(" Descargar con qBittorrent "), pistas, ancho);
    dibujar_dialogo(f, marco, lineas, ancho);
}

#[cfg(test)]
mod tests_idiomas {
    use super::resumen_idiomas;
    use aw_comun::subs::Exigencia::*;

    #[test]
    fn el_idioma_que_interesa_sale_de_opciones() {
        let todos = "en, pt-br, es-419, es-es";
        assert_eq!(
            resumen_idiomas(todos, Castellano, "en"),
            "español de España y latino"
        );
        assert_eq!(
            resumen_idiomas("en, es-419", Espanol, "es"),
            "solo español latino"
        );
        assert_eq!(resumen_idiomas(todos, Ingles, "es"), "en inglés");
        // Sin exigir ninguno, el de la interfaz.
        assert_eq!(resumen_idiomas("en", Ninguna, "es"), "el español no consta");
        assert_eq!(resumen_idiomas("en", Ninguna, "en"), "en inglés");
    }
}
