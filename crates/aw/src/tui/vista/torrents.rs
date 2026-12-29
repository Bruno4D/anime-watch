//! Dibujo de la sección «Torrents» y del diálogo de descarga.

use super::*;
use crate::servidor::texto_tamaño;
use aw_comun::api::{Gravedad, Seguimiento};
use aw_comun::nyaa::Fuente;

use crate::tui::campo::Campo;
use ratatui::widgets::TableState;

use crate::tui::app::{ConfirmarDescarga, ConfirmarSeguir, EditorGrupos, Modo, etiqueta_subs};
use std::borrow::Cow;

/// Marca de los torrents de anime que estás viendo: verde si es un episodio que aún no has
/// visto, gris si ya lo viste.
const MARCA_VIENDO: &str = "★ ";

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
    if !app.tiene_servidor() {
        f.render_widget(bloque(" Torrents "), area);
        mensaje_centrado(
            f,
            area,
            t!("Configura [servidor] en ~/.config/aw/config.toml para buscar y descargar."),
        );
        return;
    }
    let num_descargas = app.torrents.descargas.len().min(5) as u16;
    let alto_descargas = if !app.qbit_interfaz_web {
        0
    } else if num_descargas == 0 && app.torrents.error_descargas.is_none() {
        3
    } else {
        num_descargas.max(1) + 2
    };
    let num_auto = app.seguimientos.len().min(4) as u16;
    let alto_auto = if num_auto == 0 || !app.qbit_interfaz_web {
        0
    } else {
        num_auto + 2
    };
    let [busqueda, tabla, detalle, descargas, auto] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(5),
        Constraint::Length(alto_descargas),
        Constraint::Length(alto_auto),
    ])
    .areas(area);

    dibujar_busqueda(f, app, busqueda);
    dibujar_resultados(f, app, tabla);
    dibujar_detalle_torrent(f, app, detalle);
    if alto_descargas > 0 {
        dibujar_descargas(f, app, descargas);
    }
    if alto_auto > 0 {
        dibujar_automaticas(f, app, auto);
    }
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
pub(super) fn dibujar_gestor(f: &mut Frame, app: &App) {
    let Modo::Automaticas(g) = &app.modo else {
        return;
    };
    let t = &app.teclado;
    let n = app.seguimientos.len();
    let terminados = app.terminados.len().min(5) as u16;
    let alto_terminados = if terminados == 0 { 0 } else { terminados + 2 };
    let total = f.area();
    let alto = (n.max(1) as u16 + 8 + alto_terminados).min(total.height.saturating_sub(2));
    let area = centrado(total, total.width.saturating_sub(4).min(110), alto);
    f.render_widget(Clear, area);
    let pie = if g.quitar {
        Line::from(Span::styled(
            t!(
                " ¿Quitarla? %{tecla} otra vez para confirmar · Esc cancelar ",
                tecla = t.texto(C::Automaticas, A::Quitar)
            )
            .to_string(),
            Style::new().fg(Color::Red).bold(),
        ))
    } else {
        Line::from(
            t!(
                " %{p} pausar · %{e} episodio · %{b} buscar · %{i} ficha · %{r} revisar ya · %{d} quitar · Esc cerrar ",
                p = t.texto(C::Automaticas, A::Pausar),
                e = t.texto(C::Automaticas, A::EpisodioInicial),
                b = t.texto(C::Automaticas, A::BuscarTorrents),
                i = t.texto(C::Automaticas, A::AbrirFicha),
                r = t.texto(C::Automaticas, A::Recargar),
                d = t.texto(C::Automaticas, A::Quitar)
            )
            .to_string(),
        )
    };
    let bloque = bloque(t!(" Descargas automáticas ")).title_bottom(pie.right_aligned());
    let interior = bloque.inner(area).inner(ratatui::layout::Margin::new(1, 0));
    f.render_widget(bloque, area);
    let [lista, detalle, fin] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(6),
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
        Row::new(vec![
            Cell::from(s.titulo_anime.clone()),
            Cell::from(Span::styled(estado, Style::new().fg(color))),
        ])
    });
    let tabla = Table::new(filas, [Constraint::Fill(1), Constraint::Fill(1)])
        .column_spacing(1)
        .row_highlight_style(Style::new().fg(ACENTO).bold().reversed())
        .highlight_symbol("› ");
    f.render_stateful_widget(tabla, lista, &mut TableState::default().with_selected(sel));

    if let Some(s) = sel.map(|i| &app.seguimientos[i]) {
        dibujar_detalle_seguimiento(f, app, s, g.episodio.as_ref(), detalle);
    }
    if alto_terminados > 0 {
        let mut lineas = vec![
            Line::default(),
            Line::from(Span::styled(t!("Terminadas"), Style::new().fg(ACENTO))),
        ];
        lineas.extend(app.terminados.iter().take(terminados as usize).map(|x| {
            Line::from(Span::styled(
                t!(
                    "✓ %{titulo}: %{motivo} (hace %{valor})",
                    titulo = x.titulo_anime,
                    motivo = x.motivo,
                    valor = hace(x.fecha)
                )
                .to_string(),
                Style::new().dark_gray(),
            ))
        }));
        f.render_widget(Paragraph::new(lineas), fin);
    }
}

fn dibujar_detalle_seguimiento(
    f: &mut Frame,
    app: &App,
    s: &Seguimiento,
    editando: Option<&Campo>,
    area: Rect,
) {
    let etiqueta = |x: Cow<'static, str>| Span::styled(x, Style::new().fg(ACENTO));
    let desde = match editando {
        Some(campo) => {
            let mut v = vec![etiqueta(t!("Desde el episodio: "))];
            v.extend(campo.spans(Style::new().bold(), Some(Style::new().fg(ACENTO))));
            v.push(Span::styled(
                t!(
                    "  %{valor} guardar · Esc cancelar",
                    valor = app.teclado.texto(C::Escribiendo, A::Confirmar)
                )
                .to_string(),
                Style::new().dark_gray(),
            ));
            v
        }
        None => vec![etiqueta(t!("Baja: ")), Span::raw(texto_seguimiento(s))],
    };
    let subs = if s.subs == aw_comun::subs::Exigencia::Ninguna {
        t!("cualquiera").to_string()
    } else {
        crate::textos::subs_exigidos(s.subs).to_string()
    };
    let bajados = if s.descargados.is_empty() {
        t!("ninguno todavía").to_string()
    } else {
        crate::servidor::rangos(s.descargados.iter().copied())
    };
    let (estado, color) = estado_seguimiento(s);
    f.render_widget(
        Paragraph::new(vec![
            Line::default(),
            Line::from(desde),
            Line::from(vec![
                etiqueta(t!("Subtítulos: ")),
                Span::raw(subs),
                etiqueta(t!(" · Bajados: ")),
                Span::raw(bajados),
            ]),
            Line::from(Span::styled(estado, Style::new().fg(color))),
        ])
        .wrap(Wrap { trim: true }),
        area,
    );
}

/// Anime con descarga automática y qué pasó en la última revisión.
fn dibujar_automaticas(f: &mut Frame, app: &App, area: Rect) {
    // Cada una guarda los suyos: se dicen aquí si todas coinciden.
    let exigencia = app
        .seguimientos
        .first()
        .map(|s| s.subs)
        .filter(|&e| app.seguimientos.iter().all(|s| s.subs == e))
        .unwrap_or(aw_comun::subs::Exigencia::Ninguna);
    let titulo = if exigencia == aw_comun::subs::Exigencia::Ninguna {
        t!(" Descargas automáticas ")
    } else {
        t!(
            " Descargas automáticas (solo con %{subs} confirmado) ",
            subs = crate::textos::subs_exigidos(exigencia)
        )
    };
    let bloque = bloque(titulo).title_bottom(
        Line::from(t!(
            " %{tecla}: anime buscado · %{tecla2}: gestionar todas (%{n}) ",
            tecla = app.teclado.texto(C::Torrents, A::Seguir),
            tecla2 = app.teclado.texto(C::Torrents, A::GestionarAutomaticas),
            n = app.seguimientos.len()
        ))
        .right_aligned(),
    );
    let interior = bloque.inner(area);
    f.render_widget(bloque, area);
    // Si no caben todas, primero las que tienen algún problema.
    let mut seguimientos: Vec<&Seguimiento> = app.seguimientos.iter().collect();
    seguimientos.sort_by_key(|s| urgencia(s));
    let filas: Vec<Row> = seguimientos
        .into_iter()
        .take(interior.height as usize)
        .map(|s| {
            let descargados = if s.descargados.is_empty() {
                String::new()
            } else {
                t!(
                    "bajados: %{valor}",
                    valor =
                        crate::servidor::rangos(s.descargados.iter().copied()).replace(", ", ",")
                )
                .to_string()
            };
            let (estado, color) = estado_seguimiento(s);
            Row::new(vec![
                Cell::from(format!(" {}", s.titulo_anime)),
                Cell::from(Span::styled(texto_seguimiento(s), Style::new().fg(ACENTO))),
                Cell::from(descargados),
                Cell::from(Span::styled(estado, Style::new().fg(color))),
            ])
        })
        .collect();
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(2),
            Constraint::Length(30),
            Constraint::Length(16),
            Constraint::Fill(3),
        ],
    )
    .column_spacing(1);
    f.render_widget(tabla, interior);
}

pub(super) fn dibujar_editor_grupos(f: &mut Frame, t: &Teclado, ed: &mut EditorGrupos) {
    let alto = (ed.grupos.len().max(1) as u16 + 8).min(f.area().height.saturating_sub(2));
    let area = centrado(f.area(), 64.min(f.area().width.saturating_sub(4)), alto);
    f.render_widget(Clear, area);
    let bloque = bloque(t!(" Grupos preferidos ")).title_bottom(
        Line::from(
            t!(
                " %{valor} añadir · %{valor2} quitar · %{valor3} mover · Esc guardar ",
                valor = t.texto(C::Grupos, A::Añadir),
                valor2 = t.texto(C::Grupos, A::Quitar),
                valor3 = t.principales(C::Grupos, &[A::MoverArriba, A::MoverAbajo])
            )
            .to_string(),
        )
        .right_aligned(),
    );
    let interior = bloque.inner(area);
    f.render_widget(bloque, area);
    let [explicacion, lista, entrada] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(interior.inner(ratatui::layout::Margin::new(1, 0)));
    f.render_widget(
        Paragraph::new(t!(
            "Sus torrents salen primero (tras los de lo que estás viendo), en este orden. \
             Se guardan en ~/.config/aw/config.toml."
        ))
        .style(Style::new().fg(Color::Gray))
        .wrap(Wrap { trim: true }),
        explicacion,
    );
    if ed.grupos.is_empty() {
        f.render_widget(
            Paragraph::new(
                t!(
                    "Ninguno todavía: pulsa %{valor} para añadir (p. ej. Erai-raws).",
                    valor = t.texto(C::Grupos, A::Añadir)
                )
                .to_string(),
            )
            .dark_gray(),
            lista,
        );
    } else {
        let items: Vec<ListItem> = ed
            .grupos
            .iter()
            .enumerate()
            .map(|(i, g)| ListItem::new(format!("{}. {g}", i + 1)))
            .collect();
        f.render_stateful_widget(
            List::new(items)
                .highlight_style(Style::new().fg(ACENTO).bold().reversed())
                .highlight_symbol("› "),
            lista,
            &mut ed.lista,
        );
    }
    if let Some(campo) = &ed.nuevo {
        let mut spans = vec![Span::styled(t!("Nuevo: "), Style::new().fg(ACENTO))];
        spans.extend(campo.spans(Style::new().bold(), Some(Style::new().fg(ACENTO))));
        spans.push(Span::styled(
            t!(
                "  %{valor} añadir · Esc cancelar",
                valor = t.texto(C::Escribiendo, A::Confirmar)
            )
            .to_string(),
            Style::new().dark_gray(),
        ));
        f.render_widget(Paragraph::new(Line::from(spans)), entrada);
    }
}

pub(super) fn dibujar_confirmar_seguir(
    f: &mut Frame,
    t: &Teclado,
    c: &ConfirmarSeguir,
    comprobando: bool,
) {
    let mut lineas = vec![
        Line::from(Span::styled(c.titulo_anime.clone(), Style::new().bold())),
        Line::default(),
    ];
    if let Some(a) = &c.actual {
        lineas.push(Line::from(vec![
            Span::styled(t!("Ahora: "), Style::new().fg(ACENTO)),
            Span::raw(texto_seguimiento(a)),
        ]));
        if let Some(e) = &a.estado {
            lineas.push(Line::from(Span::styled(
                format!("       {}", e.texto(a.subs)),
                Style::new().fg(Color::Gray),
            )));
        }
        lineas.push(Line::default());
    }
    match (&c.nuevo, &c.motivo) {
        (Some(n), _) => {
            let verbo = if c.actual.is_some() {
                t!("Cambiar a: ")
            } else {
                t!("Seguir con: ")
            };
            lineas.push(Line::from(vec![
                Span::styled(verbo, Style::new().fg(ACENTO)),
                Span::styled(texto_seguimiento(n), Style::new().bold()),
            ]));
            lineas.push(Line::from(vec![
                Span::styled(t!("Búsqueda: "), Style::new().fg(ACENTO)),
                Span::raw(
                    t!(
                        "«%{grupo} %{consulta}»",
                        grupo = n.grupo,
                        consulta = n.consulta
                    )
                    .to_string(),
                ),
            ]));
            let explicacion = if n.subs == aw_comun::subs::Exigencia::Ninguna {
                t!(
                    "El servidor busca cada 15 min y descarga cada episodio nuevo de ese \
                 grupo. Lo que ya tengas no se vuelve a descargar."
                )
            } else {
                t!(
                    "El servidor busca cada 15 min y descarga cada episodio nuevo de ese \
                     grupo solo si se confirman subtítulos en %{subs}. Lo que ya \
                     tengas no se vuelve a descargar.",
                    subs = crate::textos::subs_exigidos(n.subs)
                )
            };
            lineas.push(Line::from(Span::styled(
                explicacion,
                Style::new().fg(Color::Gray),
            )));
            if comprobando {
                lineas.push(Line::from(Span::styled(
                    t!("Comprobando los subtítulos del torrent seleccionado…"),
                    Style::new().fg(Color::Gray),
                )));
            } else if let Some(cmp) = &c.comprobacion
                && !n.subs.acepta(cmp)
            {
                let (texto, color) = etiqueta_subs(cmp, n.subs);
                lineas.push(Line::from(vec![
                    Span::styled(
                        t!("⚠ El torrent seleccionado es "),
                        Style::new().fg(Color::Yellow),
                    ),
                    Span::styled(texto, Style::new().fg(color).bold()),
                    Span::styled(
                        t!(
                            ": si el grupo no publica %{subs}, no se descargará nada.",
                            subs = crate::textos::subs_exigidos(n.subs)
                        ),
                        Style::new().fg(Color::Yellow),
                    ),
                ]));
            }
        }
        (None, Some(m)) => lineas.push(Line::from(Span::styled(
            m.clone(),
            Style::new().fg(Color::Red),
        ))),
        (None, None) => {}
    }
    let mut teclas = Vec::new();
    if c.nuevo.is_some() {
        let que = if c.actual.is_some() {
            t!("cambiar")
        } else {
            t!("activar")
        };
        teclas.push(format!("{} {que}", t.texto(C::Seguir, A::Si)));
    }
    if c.actual.is_some() {
        teclas.push(
            t!(
                "%{valor} desactivar",
                valor = t.texto(C::Seguir, A::Desactivar)
            )
            .to_string(),
        );
    }
    teclas.push(t!("otra tecla: cancelar").into());
    let alto = lineas.len() as u16 + 7;
    let bloque = bloque(t!(" Descarga automática "))
        .title_bottom(Line::from(format!(" {} ", teclas.join(" · "))).right_aligned());
    dibujar_dialogo(f, bloque, lineas, 100, alto, true);
}

fn dibujar_busqueda(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.torrents;
    let [izq, der] = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).areas(area);
    let mut spans = vec![Span::styled(
        t!(" Buscar: "),
        Style::new().fg(ACENTO).bold(),
    )];
    spans.extend(t.consulta.spans(
        Style::new().bold(),
        t.editando.then(|| Style::new().fg(ACENTO)),
    ));
    let k = &app.teclado;
    if t.editando {
        spans.push(Span::styled(
            t!(
                "   %{valor}: buscar · Esc: cancelar",
                valor = k.texto(C::Escribiendo, A::Confirmar)
            )
            .to_string(),
            Style::new().dark_gray(),
        ));
    } else if t.buscando {
        spans.push(Span::styled(t!("   buscando…"), Style::new().dark_gray()));
    } else if t.consulta.is_empty() {
        spans.push(Span::styled(
            t!(
                "lo último publicado · %{valor} buscar (o %{valor2} desde la Lista)",
                valor = k.texto(C::Torrents, A::Buscar),
                valor2 = k.texto(C::Anime, A::BuscarTorrents)
            )
            .to_string(),
            Style::new().dark_gray(),
        ));
    } else {
        spans.push(Span::styled(
            t!(
                "   %{valor} nueva búsqueda · %{valor2} editar",
                valor = k.texto(C::Torrents, A::Buscar),
                valor2 = k.texto(C::Torrents, A::EditarBusqueda)
            )
            .to_string(),
            Style::new().dark_gray(),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), izq);

    if let Some(o) = &t.objetivo {
        let mut texto = t!("para «%{titulo}»", titulo = o.titulo).to_string();
        if let Some(ep) = o.episodio {
            texto.push_str(&format!(" · ep {ep}"));
        }
        if let Some(s) = app.seguimiento(o.media_id) {
            texto.push_str(t!(" · auto: %{grupo}", grupo = s.grupo).as_ref());
        }
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(texto, Style::new().fg(ACENTO)),
                Span::styled(t!("  (Esc: quitar) "), Style::new().dark_gray()),
            ]))
            .alignment(Alignment::Right),
            der,
        );
    }
}

fn dibujar_resultados(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.torrents;
    let seleccion = t.tabla.selected();
    let filas: Vec<Row> = t
        .resultados
        .iter()
        .enumerate()
        .map(|(pos, r)| {
            let MarcasFila {
                apertura,
                cierre,
                tenue,
            } = marcas_fila(seleccion == Some(pos));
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
                let nuevo = r
                    .analisis
                    .episodio_fin
                    .or(r.analisis.episodio)
                    .is_none_or(|ep| ep > e.progreso);
                let color = if nuevo { Color::Green } else { Color::Gray };
                titulo.push(Span::styled(MARCA_VIENDO, Style::new().fg(color).bold()));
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
            Row::new(vec![
                Cell::from(Line::from(vec![
                    apertura,
                    Span::styled(texto, Style::new().fg(color).bold()),
                ])),
                Cell::from(Line::from(titulo)),
                Cell::from(Line::from(r.fuente.nombre()).style(tenue)),
                Cell::from(Line::from(texto_tamaño(r.tamaño)).alignment(Alignment::Right)),
                Cell::from(
                    Line::from(r.seeders.to_string())
                        .alignment(Alignment::Right)
                        .style(Style::new().fg(if r.seeders > 0 {
                            Color::Green
                        } else {
                            Color::Red
                        })),
                ),
                Cell::from(
                    Line::from(hace(r.fecha))
                        .alignment(Alignment::Right)
                        .style(tenue),
                ),
                cierre,
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from(" Subs"),
        Cell::from(t!("Título")),
        Cell::from(t!("Web")),
        Cell::from(Line::from(t!("Tamaño")).alignment(Alignment::Right)),
        Cell::from(Line::from(t!("Seed")).alignment(Alignment::Right)),
        Cell::from(Line::from(t!("Hace")).alignment(Alignment::Right)),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());
    let leyenda = if app.config_descargas().subs == aw_comun::subs::Exigencia::Ingles {
        Line::from(vec![
            Span::raw(" "),
            Span::styled("✔ ENG", Style::new().fg(Color::Green)),
            Span::styled(t!(" confirmado  "), Style::new().dark_gray()),
            Span::styled("ENG?", Style::new().fg(Color::Green)),
            Span::styled(t!(" por el título  "), Style::new().dark_gray()),
            Span::styled("ENG?", Style::new().fg(Color::Yellow)),
            Span::styled(t!(" probable  "), Style::new().dark_gray()),
            Span::styled("✗", Style::new().fg(Color::Red)),
            Span::styled(t!(" sin inglés "), Style::new().dark_gray()),
        ])
    } else {
        Line::from(vec![
            Span::raw(" "),
            Span::styled(t!("✔ CAST"), Style::new().fg(Color::Green)),
            Span::styled(t!(" confirmado  "), Style::new().dark_gray()),
            Span::styled(t!("CAST?"), Style::new().fg(Color::Green)),
            Span::styled(t!(" por el título  "), Style::new().dark_gray()),
            Span::styled(t!("MULTI?"), Style::new().fg(Color::Yellow)),
            Span::styled(t!(" probable  "), Style::new().dark_gray()),
            Span::styled("LAT", Style::new().fg(Color::Rgb(250, 165, 60))),
            Span::styled(t!(" solo latino  "), Style::new().dark_gray()),
            Span::styled("✗", Style::new().fg(Color::Red)),
            Span::styled(t!(" sin español "), Style::new().dark_gray()),
        ])
    };
    let vacio = filas.is_empty();
    let titulo = t!(
        " Resultados (%{n}) · por %{nombre} (%{valor}) ",
        n = t.resultados.len(),
        nombre = t.orden.nombre(),
        valor = app.teclado.texto(C::Torrents, A::Orden)
    )
    .to_string();
    let tabla = Table::new(
        filas,
        [
            Constraint::Length(10),
            Constraint::Fill(1),
            Constraint::Length(6),
            Constraint::Length(9),
            Constraint::Length(5),
            Constraint::Length(7),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(1)
    .block(bloque(titulo.as_str()).title_bottom(leyenda))
    .row_highlight_style(estilo_seleccion());
    f.render_stateful_widget(tabla, area, &mut app.torrents.tabla);

    if vacio {
        let t = &app.torrents;
        let texto = match (&t.error, t.buscando) {
            (Some(e), _) => t!("Error: %{e}", e = e).to_string(),
            (None, true) => t!("Buscando torrents…").into(),
            _ if t.consulta.is_empty() => t!("Pulsa / y escribe qué buscar.").into(),
            _ => t!("Sin resultados.").into(),
        };
        mensaje_centrado(f, area, &texto);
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

fn dibujar_detalle_torrent(f: &mut Frame, app: &App, area: Rect) {
    let bloque = bloque_detalle();
    let t = &app.torrents;
    let Some(r) = t.seleccionado() else {
        f.render_widget(bloque, area);
        return;
    };
    let c = t.comprobacion(r);
    let mut lineas = vec![Line::from(Span::styled(
        r.titulo.clone(),
        Style::new().bold(),
    ))];
    // Van en la línea de la etiqueta: el panel es bajo y otra línea más podría no caber.
    let idiomas = c.detalle.first().and_then(|d| d.strip_prefix("nekoBT: "));
    let subs = if t.comprobando(r.id) {
        Span::styled(
            t!("comprobando la página del torrent…"),
            Style::new().fg(Color::Gray),
        )
    } else {
        let (texto, color) = etiqueta_subs(&c, app.config_descargas().subs);
        let origen = if c.cabecera {
            t!("según las pistas del vídeo")
        } else if r.fuente == Fuente::Nekobt {
            t!("según nekoBT")
        } else if c.confirmado {
            t!("según la página del torrent")
        } else {
            t!(
                "estimado por el título (%{tecla} para comprobar la página)",
                tecla = app.teclado.texto(
                    crate::tui::teclado::Contexto::Torrents,
                    crate::tui::teclado::Accion::Comprobar
                )
            )
        };
        let que = idiomas.map_or(String::new(), |i| {
            format!(
                "{} · ",
                resumen_idiomas(i, app.config_descargas().subs, &rust_i18n::locale())
            )
        });
        Span::styled(format!("{texto}  {que}{origen}"), Style::new().fg(color))
    };
    lineas.push(Line::from(subs));
    if let Some(e) = app.anime_de_torrent(r) {
        lineas.push(Line::from(vec![
            Span::styled(MARCA_VIENDO, Style::new().fg(Color::Green).bold()),
            Span::styled(
                t!(
                    "Lo estás viendo: %{preferido} · vas por el ep %{progreso}",
                    preferido = e.media.titulo.visible(),
                    progreso = e.progreso
                )
                .to_string(),
                Style::new().fg(Color::Green),
            ),
        ]));
    }
    if !c.detalle.is_empty() && idiomas.is_none() {
        let mut detalle = c.detalle.join(" · ");
        if c.cabecera {
            detalle = format!("{} {detalle}", t!("pistas del vídeo (cabecera del .mkv):"));
        }
        lineas.push(Line::from(Span::styled(
            detalle,
            Style::new().fg(Color::Gray),
        )));
    }
    let mut datos = vec![
        r.fuente.nombre().to_string(),
        t!("%{seeders} semillas", seeders = r.seeders).to_string(),
        t!("%{descargas} descargas", descargas = r.descargas).to_string(),
    ];
    if r.trusted {
        datos.push(t!("uploader de confianza").into());
    }
    if r.remake {
        datos.push(t!("remake").into());
    }
    datos.push(
        t!(
            "%{valor} descargar · %{valor2} ver en su web",
            valor = app.teclado.texto(C::Torrents, A::Descargar),
            valor2 = app.teclado.texto(C::Torrents, A::AbrirNyaa)
        )
        .to_string(),
    );
    lineas.push(Line::from(Span::styled(
        datos.join(" · "),
        Style::new().dark_gray(),
    )));
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque)
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn dibujar_descargas(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.torrents;
    let bloque = bloque(t!(" Descargas en qBittorrent "));
    let interior = bloque.inner(area);
    f.render_widget(bloque, area);
    if let Some(e) = &t.error_descargas {
        f.render_widget(
            Paragraph::new(Span::styled(format!(" {e}"), Style::new().fg(Color::Red))),
            interior,
        );
        return;
    }
    if t.descargas.is_empty() {
        f.render_widget(
            Paragraph::new(Span::styled(
                t!(" No hay torrents."),
                Style::new().dark_gray(),
            )),
            interior,
        );
        return;
    }
    let filas: Vec<Row> = t
        .descargas
        .iter()
        .take(interior.height as usize)
        .map(|d| {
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
            Row::new(vec![
                Cell::from(format!(" {}", d.nombre)),
                Cell::from(Span::styled(barra, Style::new().fg(color))),
                Cell::from(Line::from(format!("{pct}%")).alignment(Alignment::Right)),
                Cell::from(Span::styled(info.join(" · "), Style::new().fg(Color::Gray))),
            ])
        })
        .collect();
    let tabla = Table::new(
        filas,
        [
            Constraint::Fill(1),
            Constraint::Length(16),
            Constraint::Length(4),
            Constraint::Length(30),
        ],
    )
    .column_spacing(1);
    f.render_widget(tabla, interior);
}

pub(super) fn dibujar_confirmar_descarga(
    f: &mut Frame,
    t: &Teclado,
    c: &ConfirmarDescarga,
    comprobando: bool,
) {
    let r = &c.resultado;
    let (texto_subs, color_subs) = etiqueta_subs(&c.comprobacion, c.subs);
    let mut lineas = vec![
        Line::from(Span::styled(r.titulo.clone(), Style::new().bold())),
        Line::default(),
        Line::from(vec![
            Span::styled(t!("Subtítulos: "), Style::new().fg(ACENTO)),
            Span::styled(texto_subs, Style::new().fg(color_subs).bold()),
            Span::styled(
                if c.comprobacion.confirmado {
                    t!("  (según la página del torrent)")
                } else if comprobando {
                    t!("  (comprobando la página del torrent…)")
                } else {
                    t!("  (sin confirmar, solo por el título)")
                },
                Style::new().fg(Color::Gray),
            ),
        ]),
    ];
    if c.subs.descarta(&c.comprobacion) {
        lineas.push(Line::from(Span::styled(
            t!(
                "⚠ Este torrent no tiene subtítulos en %{subs}.",
                subs = crate::textos::subs_exigidos(c.subs)
            ),
            Style::new().fg(Color::Red),
        )));
    }
    lineas.push(Line::from(vec![
        Span::styled(t!("Tamaño: "), Style::new().fg(ACENTO)),
        Span::raw(
            t!(
                "%{valor} · %{seeders} semillas",
                valor = texto_tamaño(r.tamaño),
                seeders = r.seeders
            )
            .to_string(),
        ),
    ]));
    lineas.push(Line::from(vec![
        Span::styled(t!("Carpeta: "), Style::new().fg(ACENTO)),
        Span::raw(t!("biblioteca/%{carpeta}", carpeta = c.carpeta).to_string()),
    ]));
    if let Some(o) = &c.objetivo {
        lineas.push(Line::from(vec![
            Span::styled(t!("Anime: "), Style::new().fg(ACENTO)),
            Span::raw(t!("%{titulo} (la carpeta queda vinculada)", titulo = o.titulo).to_string()),
        ]));
    }
    let alto = lineas.len() as u16 + 4;
    let bloque = bloque(t!(" Descargar con qBittorrent ")).title_bottom(
        Line::from(
            t!(
                " %{valor} descargar · %{valor2} ver en su web · cualquier otra tecla: cancelar ",
                valor = t.texto(C::Descargar, A::Si),
                valor2 = t.texto(C::Descargar, A::AbrirNyaa)
            )
            .to_string(),
        )
        .right_aligned(),
    );
    dibujar_dialogo(f, bloque, lineas, 110, alto, true);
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
