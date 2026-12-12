//! Dibujo de la sección «Biblioteca» y del diálogo para vincular archivos.

use aw_comun::api::{Alcance, Origen};

use super::*;
use crate::tui::app::{PasoVinculo, PestañaBiblioteca, etiqueta_subs};

pub(super) fn dibujar_biblioteca(f: &mut Frame, app: &mut App, area: Rect) {
    if !app.tiene_servidor() {
        f.render_widget(bloque(t!(" Biblioteca ")), area);
        let lineas = vec![
            Line::from(Span::styled(
                t!("No hay servidor configurado"),
                Style::new().bold(),
            )),
            Line::default(),
            Line::from(Span::styled(
                t!("Añade esto a ~/.config/aw/config.toml y vuelve a abrir aw:"),
                Style::new().dark_gray(),
            )),
            Line::default(),
            Line::from("[servidor]"),
            Line::from("url = \"http://IP-DEL-SERVIDOR:8081\""),
            Line::from(t!("token = \"el mismo token que en aw-servidor\"")),
        ];
        let area = centrado(area, 60, lineas.len() as u16);
        f.render_widget(Paragraph::new(lineas), area);
        return;
    }

    let [pestañas, tabla, detalle] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(5),
    ])
    .areas(area);

    let [izq, der] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(46)]).areas(pestañas);
    let titulos: Vec<Line> = PestañaBiblioteca::TODAS
        .iter()
        .map(|&v| Line::from(format!("{} {}", v.nombre(), app.cuenta_biblioteca(v))))
        .collect();
    let indice = PestañaBiblioteca::TODAS
        .iter()
        .position(|&v| v == app.biblioteca.pestaña);
    f.render_widget(
        Tabs::new(titulos)
            .select(indice)
            .highlight_style(Style::new().fg(ACENTO).bold())
            .divider(Span::styled("·", Style::new().dark_gray())),
        izq,
    );
    let estado = if !app.biblioteca.marcados.is_empty() {
        let bytes: u64 = app
            .archivos
            .iter()
            .filter(|a| app.biblioteca.marcados.contains(&a.ruta))
            .map(|a| a.tamaño)
            .sum();
        Some(Span::styled(
            t!(
                "◆ %{n} marcado(s), %{valor} · %{valor2} borrar ",
                n = app.biblioteca.marcados.len(),
                valor = crate::servidor::texto_tamaño(bytes),
                valor2 = app.teclado.texto(C::Biblioteca, A::Borrar)
            )
            .to_string(),
            Style::new().fg(Color::Red),
        ))
    } else if app.emparejando > 0 {
        Some(Span::styled(
            t!(
                "buscando %{emparejando} serie(s) en AniList… ",
                emparejando = app.emparejando
            )
            .to_string(),
            Style::new().fg(ACENTO),
        ))
    } else if app.ffprobe == Some(false) {
        Some(Span::styled(
            t!("instala ffmpeg en el servidor para ver los subtítulos "),
            Style::new().fg(Color::Yellow),
        ))
    } else {
        None
    };
    if let Some(estado) = estado {
        f.render_widget(Paragraph::new(estado).alignment(Alignment::Right), der);
    }

    let visibles = app.archivos_visibles();
    let seleccion = app.biblioteca.tabla.selected();
    let filas: Vec<Row> = visibles
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let a = &app.archivos[i];
            let MarcasFila {
                apertura,
                cierre,
                tenue,
            } = marcas_fila(seleccion == Some(pos));
            let (icono, color) = if a.ignorado {
                ("· ", Color::DarkGray)
            } else if a.media_id.is_none() {
                ("? ", Color::Yellow)
            } else {
                ("✓ ", Color::Green)
            };
            let anime = match (&a.titulo_anime, a.ignorado) {
                (_, true) => Span::styled(t!("ignorado"), tenue),
                (Some(t), _) => {
                    let titulo = app
                        .entrada(a.media_id.unwrap_or(0))
                        .map(|e| e.media.titulo.visible().to_string())
                        .unwrap_or_else(|| t.clone());
                    Span::raw(titulo)
                }
                (None, _) => Span::styled(
                    t!("«%{busqueda}»", busqueda = a.analisis.busqueda()).to_string(),
                    Style::new().fg(Color::Yellow),
                ),
            };
            let origen = match a.origen {
                Some(Origen::Automatico) => "auto",
                Some(Origen::Regla) if !a.ignorado => "manual",
                _ => "",
            };
            // Marcado para borrar: rombo rojo en lugar del icono y nombre en rojo.
            let marcado = app.biblioteca.marcados.contains(&a.ruta);
            let (icono, color) = if marcado {
                ("◆ ", Color::Red)
            } else {
                (icono, color)
            };
            let estilo_nombre = if marcado {
                Style::new().fg(Color::Red)
            } else {
                Style::new()
            };
            // Subtítulos reales del archivo (ffprobe), o el progreso si aún se descarga.
            let subs = match (&a.descargando, &a.subs) {
                (Some(p), _) => {
                    Span::styled(format!("⬇ {:.0}%", p * 100.0), Style::new().fg(ACENTO))
                }
                (None, Some(c)) => {
                    let (texto, color) = etiqueta_subs(c);
                    Span::styled(texto, Style::new().fg(color))
                }
                (None, None) if app.ffprobe != Some(false) && !a.ignorado => {
                    Span::styled("…", tenue)
                }
                _ => Span::raw(""),
            };
            Row::new(vec![
                Cell::from(Line::from(vec![
                    apertura,
                    Span::styled(icono, Style::new().fg(color)),
                    Span::styled(a.nombre().to_string(), estilo_nombre),
                ])),
                Cell::from(subs),
                Cell::from(anime),
                Cell::from(
                    Line::from(a.episodio.map(|e| e.to_string()).unwrap_or_default())
                        .alignment(Alignment::Right),
                ),
                Cell::from(Span::styled(origen, tenue)),
                Cell::from(Span::styled(
                    crate::textos::fecha_hora(a.modificado),
                    if app.biblioteca.recientes {
                        Style::new()
                    } else {
                        tenue
                    },
                )),
                cierre,
            ])
        })
        .collect();

    let cabecera = Row::new(vec![
        Cell::from(t!("   Archivo")),
        Cell::from("Subs"),
        Cell::from(t!("Anime")),
        Cell::from(Line::from("Ep").alignment(Alignment::Right)),
        Cell::from(""),
        Cell::from(if app.biblioteca.recientes {
            t!("Añadido ▼")
        } else {
            t!("Añadido")
        }),
        Cell::from(""),
    ])
    .style(Style::new().fg(ACENTO).bold());
    let vacio = filas.is_empty();
    let leyenda = Line::from(vec![
        Span::raw(" "),
        Span::styled("✓", Style::new().fg(Color::Green)),
        Span::styled(t!(" vinculado  "), Style::new().dark_gray()),
        Span::styled("?", Style::new().fg(Color::Yellow)),
        Span::styled(t!(" sin identificar  "), Style::new().dark_gray()),
        Span::styled("·", Style::new().dark_gray()),
        Span::styled(t!(" ignorado "), Style::new().dark_gray()),
    ]);
    let mut titulo_tabla = format!(" {} ", app.biblioteca.pestaña.nombre());
    if app.biblioteca.recientes {
        titulo_tabla.push_str(&t!("· más recientes primero "));
    }
    if !app.biblioteca.filtro.is_empty() {
        titulo_tabla.push_str(t!("· filtro «%{filtro}» ", filtro = app.biblioteca.filtro).as_ref());
    }
    let tabla_w = Table::new(
        filas,
        [
            Constraint::Fill(3),
            Constraint::Length(7),
            Constraint::Fill(2),
            Constraint::Length(4),
            Constraint::Length(6),
            Constraint::Length(14),
            Constraint::Length(2),
        ],
    )
    .header(cabecera)
    .column_spacing(2)
    .block({
        let b = bloque(titulo_tabla.as_str()).title_bottom(leyenda);
        match app.espacio {
            Some(e) => {
                let color = if app.espacio_bajo() {
                    Color::Red
                } else {
                    Color::Gray
                };
                b.title_top(
                    Line::from(Span::styled(
                        t!(
                            " %{libre} libres de %{total} ",
                            libre = crate::servidor::texto_tamaño(e.libre),
                            total = crate::servidor::texto_tamaño(e.total)
                        )
                        .to_string(),
                        Style::new().fg(color),
                    ))
                    .right_aligned(),
                )
            }
            None => b,
        }
    })
    .row_highlight_style(estilo_seleccion());
    f.render_stateful_widget(tabla_w, tabla, &mut app.biblioteca.tabla);

    if vacio {
        let texto = match (&app.estado_servidor, app.biblioteca.pestaña) {
            (EstadoServidor::SinConexion(e), _) => {
                t!("Sin conexión con el servidor: %{e}", e = e).to_string()
            }
            (EstadoServidor::Conectando, _) => t!("Conectando con el servidor…").into(),
            _ if !app.biblioteca.filtro.is_empty() => t!("Nada coincide con el filtro.").into(),
            (_, PestañaBiblioteca::SinIdentificar) => t!("Todo está identificado. ✓").into(),
            _ => t!("La biblioteca está vacía.").into(),
        };
        mensaje_centrado(f, tabla, &texto);
    }

    // Detalle del archivo seleccionado.
    let seleccionado = seleccion
        .and_then(|s| visibles.get(s))
        .map(|&i| &app.archivos[i]);
    let lineas = match seleccionado {
        Some(a) => {
            let an = &a.analisis;
            let mut datos =
                vec![t!("título detectado «%{busqueda}»", busqueda = an.busqueda()).to_string()];
            if let Some(e) = an.episodio {
                datos.push(match an.episodio_fin {
                    Some(fin) => t!("episodios %{e}-%{fin}", e = e, fin = fin).to_string(),
                    None => t!("episodio %{e}", e = e).to_string(),
                });
            }
            if let Some(g) = &an.grupo {
                datos.push(t!("grupo %{g}", g = g).to_string());
            }
            if let Some(r) = &an.resolucion {
                datos.push(r.clone());
            }
            datos.push(crate::servidor::texto_tamaño(a.tamaño));
            let mut lineas = vec![
                Line::from(Span::styled(a.ruta.clone(), Style::new().dark_gray())),
                Line::from(datos.join(" · ")),
            ];
            if let Some(c) = &a.subs {
                let (texto, color) = etiqueta_subs(c);
                let pistas = if c.detalle.is_empty() {
                    t!("sin pistas de subtítulos").to_string()
                } else {
                    c.detalle.join(" · ")
                };
                lineas.push(Line::from(vec![
                    Span::styled(format!("{texto}  "), Style::new().fg(color)),
                    Span::styled(pistas, Style::new().fg(Color::Gray)),
                ]));
            }
            lineas
        }
        None => vec![],
    };
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque_detalle())
            .wrap(Wrap { trim: true }),
        detalle,
    );
}

/// Diálogo de vincular: casi a pantalla completa, con la lista a la izquierda y una vista
/// previa (portada, títulos, sinopsis) del anime seleccionado a la derecha.
pub(super) fn dibujar_vincular(f: &mut Frame, app: &mut App) {
    let App {
        modo,
        fichas,
        portadas,
        picker,
        ..
    } = app;
    let Modo::Vincular(v) = modo else { return };

    let pantalla = f.area();
    let ancho = pantalla.width.saturating_sub(6).min(150);
    let alto = pantalla.height.saturating_sub(2);
    let area = centrado(pantalla, ancho, alto);
    f.render_widget(Clear, area);
    let titulo = match v.paso {
        PasoVinculo::Buscar => t!(" Vincular archivo · 1/2: elegir anime "),
        PasoVinculo::Alcance => t!(" Vincular archivo · 2/2: confirmar "),
    };
    let t = &app.teclado;
    let confirmar = t.texto(C::Escribiendo, A::Confirmar);
    let ver_archivo = t.texto(C::Vincular, A::VerArchivo);
    let ayuda = match v.paso {
        PasoVinculo::Buscar => t!(" escribe para buscar · %{valor} elegir · %{confirmar} siguiente · %{valor2} ver en AniList · \
             %{ver_archivo} ver el archivo · Esc cancelar ", valor = t.principales(C::Escribiendo, &[A::Subir, A::Bajar]), confirmar = confirmar, valor2 = t.texto(C::Vincular, A::AbrirAnilist), ver_archivo = ver_archivo).to_string(),
        PasoVinculo::Alcance => t!(" %{valor} alcance · números: episodio · %{confirmar} vincular · %{ver_archivo} ver el \
             archivo · Esc volver ", valor = t.principales(C::Movimiento, &[A::Subir, A::Bajar]), confirmar = confirmar, ver_archivo = ver_archivo).to_string(),
    };
    let exterior = bloque(titulo)
        .title_bottom(Line::from(ayuda).right_aligned())
        .padding(Padding::new(2, 2, 1, 0));
    let interior = exterior.inner(area);
    f.render_widget(exterior, area);

    // Ruta completa (con la carpeta, que a menudo ayuda a saber qué es).
    let [cabecera, cuerpo] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(interior);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(t!("Archivo: "), Style::new().fg(ACENTO)),
            Span::styled(v.archivo.ruta.clone(), Style::new().fg(Color::Gray)),
        ]))
        .wrap(Wrap { trim: true }),
        cabecera,
    );

    let ancho_previa = (cuerpo.width * 2 / 5).max(30).min(cuerpo.width / 2);
    let [cuerpo, _, previa] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(2),
        Constraint::Length(ancho_previa),
    ])
    .areas(cuerpo);
    let elegido = v.elegido().map(|c| (c.media_id, c.titulo.clone()));
    dibujar_vista_previa(f, picker, portadas, fichas, elegido, previa);

    match v.paso {
        PasoVinculo::Buscar => {
            let [entrada, lista] =
                Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(cuerpo);
            let mut spans = vec![Span::styled(t!("Buscar: "), Style::new().fg(ACENTO))];
            spans.extend(
                v.consulta
                    .spans(Style::new().bold(), Some(Style::new().fg(ACENTO))),
            );
            if v.buscando {
                spans.push(Span::styled(t!("   buscando…"), Style::new().dark_gray()));
            } else if let Some(e) = &v.error {
                spans.push(Span::styled(format!("   {e}"), Style::new().fg(Color::Red)));
            }
            f.render_widget(Paragraph::new(Line::from(spans)), entrada);

            // Dos líneas por candidato: título (entero si cabe) y detalle debajo.
            let items: Vec<ListItem> = v
                .candidatos
                .iter()
                .map(|c| {
                    let marca = if c.en_lista {
                        Span::styled("★ ", Style::new().fg(Color::Yellow))
                    } else {
                        Span::raw("  ")
                    };
                    let estilo = if c.media_id.is_none() {
                        Style::new().fg(Color::Gray).italic()
                    } else {
                        Style::new().bold()
                    };
                    let mut lineas = vec![Line::from(vec![
                        marca,
                        Span::styled(c.titulo.clone(), estilo),
                    ])];
                    if !c.detalle.is_empty() {
                        lineas.push(Line::from(Span::styled(
                            format!("  {}", c.detalle),
                            Style::new().fg(Color::Gray),
                        )));
                    }
                    ListItem::new(lineas)
                })
                .collect();
            let lista_w = List::new(items)
                .highlight_style(Style::new().bg(FONDO_SELECCION).bold())
                .highlight_symbol(Span::styled("› ", Style::new().fg(ACENTO)));
            f.render_stateful_widget(lista_w, lista, &mut v.lista);
        }
        PasoVinculo::Alcance => {
            let Some(c) = v.elegido() else { return };
            let mut lineas = vec![match c.media_id {
                Some(_) => Line::from(vec![
                    Span::styled(t!("Anime: "), Style::new().fg(ACENTO)),
                    Span::styled(c.titulo.clone(), Style::new().bold()),
                ]),
                None => Line::from(vec![
                    Span::styled(t!("Ignorar: "), Style::new().fg(ACENTO)),
                    Span::raw(t!(
                        "no contarán como episodios ni aparecerán en «Sin identificar»"
                    )),
                ]),
            }];
            if v.pide_episodio() {
                let en_nombre = v.archivo.analisis.episodio.unwrap_or(0);
                lineas.push(Line::default());
                lineas.push(Line::from(vec![
                    Span::raw(t!("Este archivo es el episodio ")),
                    Span::styled(
                        format!(" {} ", v.episodio),
                        Style::new().fg(Color::Black).bg(ACENTO).bold(),
                    ),
                    Span::raw(t!(" en AniList")),
                    Span::styled(
                        t!("  (en el nombre pone %{en_nombre})", en_nombre = en_nombre).to_string(),
                        Style::new().dark_gray(),
                    ),
                ]));
                lineas.push(Line::from(Span::styled(
                    t!("Cámbialo si la serie sigue numerando desde la temporada anterior."),
                    Style::new().dark_gray(),
                )));
            }
            lineas.push(Line::default());
            lineas.push(Line::from(Span::styled(
                t!("Aplicar a:"),
                Style::new().fg(ACENTO),
            )));
            let alto = lineas.len() as u16;
            let [texto, opciones] =
                Layout::vertical([Constraint::Length(alto), Constraint::Min(1)]).areas(cuerpo);
            f.render_widget(Paragraph::new(lineas), texto);

            let descripcion = |a: Alcance| match a {
                Alcance::Titulo => t!("también los episodios que se descarguen en el futuro"),
                Alcance::Carpeta => t!("todo lo que haya en la misma carpeta"),
                Alcance::Archivo => t!("solo este"),
            };
            let items: Vec<ListItem> = Alcance::TODOS
                .iter()
                .map(|&a| {
                    ListItem::new(Line::from(vec![
                        Span::raw(a.nombre()),
                        Span::styled(
                            format!("  {}", descripcion(a)),
                            Style::new().fg(Color::Gray),
                        ),
                    ]))
                })
                .collect();
            let lista_w = List::new(items)
                .highlight_style(Style::new().bg(FONDO_SELECCION).bold())
                .highlight_symbol(Span::styled("› ", Style::new().fg(ACENTO)));
            f.render_stateful_widget(lista_w, opciones, &mut v.alcance);
        }
    }
}

/// Vista previa del candidato: portada a la izquierda y título completo, otros títulos,
/// formato, géneros y sinopsis a la derecha (o debajo si no hay sitio).
fn dibujar_vista_previa(
    f: &mut Frame,
    picker: &Picker,
    portadas: &mut HashMap<u64, Carga<Portada>>,
    fichas: &HashMap<u64, Carga<Ficha>>,
    elegido: Option<(Option<u64>, String)>,
    area: Rect,
) {
    let bloque = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().dark_gray())
        .title(t!(" Vista previa "))
        .padding(Padding::new(1, 1, 0, 0));
    let interior = bloque.inner(area);
    f.render_widget(bloque, area);

    let tenue = Style::new().fg(Color::Gray);
    let Some((media_id, titulo)) = elegido else {
        return;
    };
    let Some(id) = media_id else {
        let texto = vec![
            Line::from(Span::styled(t!("Ignorar"), Style::new().bold())),
            Line::default(),
            Line::from(Span::styled(
                t!(
                    "Para openings, endings, extras o archivos que no son de ningún anime. \
                 No contarán como episodios ni aparecerán en «Sin identificar»."
                ),
                tenue,
            )),
        ];
        f.render_widget(Paragraph::new(texto).wrap(Wrap { trim: true }), interior);
        return;
    };

    let ficha = match fichas.get(&id) {
        Some(Carga::Lista(ficha)) => ficha,
        otro => {
            let estado = match otro {
                Some(Carga::Error(e)) => t!("No se pudo cargar: %{e}", e = e).to_string(),
                _ => t!("cargando…").into(),
            };
            let texto = vec![
                Line::from(Span::styled(titulo, Style::new().bold())),
                Line::default(),
                Line::from(Span::styled(estado, tenue)),
            ];
            f.render_widget(Paragraph::new(texto).wrap(Wrap { trim: true }), interior);
            return;
        }
    };

    // Portada al lado del texto si hay anchura; si no, encima y más pequeña.
    let (area_portada, area_texto) = if interior.width >= 50 {
        let [p, _, t] = Layout::horizontal([
            Constraint::Length(interior.width * 2 / 5),
            Constraint::Length(2),
            Constraint::Fill(1),
        ])
        .areas(interior);
        (p, t)
    } else {
        let alto = (interior.height / 2).max(6);
        let [p, t] =
            Layout::vertical([Constraint::Length(alto), Constraint::Fill(1)]).areas(interior);
        let ancho = (interior.width / 2).max(12);
        (
            Rect { width: ancho, ..p },
            Rect {
                y: t.y + 1,
                height: t.height.saturating_sub(1),
                ..t
            },
        )
    };
    super::ficha::dibujar_portada(f, picker, portadas, id, area_portada);

    let t = &ficha.titulo;
    let mut lineas = vec![Line::from(Span::styled(
        t.visible().to_string(),
        Style::new().fg(ACENTO).bold(),
    ))];
    let mut otros: Vec<&str> = [
        Some(t.preferido.as_str()),
        t.romaji.as_deref(),
        t.english.as_deref(),
        t.native.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| *s != t.visible())
    .collect();
    let mut vistos = Vec::new();
    otros.retain(|s| {
        let nuevo = !vistos.contains(s);
        vistos.push(*s);
        nuevo
    });
    for o in otros {
        lineas.push(Line::from(Span::styled(o.to_string(), tenue)));
    }
    lineas.push(Line::default());

    let mut datos = vec![textos::formato(ficha.format.as_deref().unwrap_or("")).to_string()];
    if let (Some(tem), Some(año)) = (&ficha.season, ficha.season_year) {
        datos.push(format!("{} {año}", textos::temporada(tem)));
    } else if let Some(año) = ficha.inicio.year {
        datos.push(año.to_string());
    }
    if let Some(n) = ficha.episodes {
        datos.push(t!("%{n} eps", n = n).to_string());
    }
    datos.push(textos::emision(ficha.status.as_deref().unwrap_or("")).to_string());
    lineas.push(Line::from(datos.join(" · ")));
    if !ficha.studios.nodes.is_empty() {
        let estudios: Vec<&str> = ficha
            .studios
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        lineas.push(Line::from(Span::styled(estudios.join(", "), tenue)));
    }
    if !ficha.genres.is_empty() {
        let generos: Vec<_> = ficha.genres.iter().map(|g| textos::genero(g)).collect();
        lineas.push(Line::from(Span::styled(generos.join(" · "), tenue)));
    }
    if let Some(d) = ficha
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty())
    {
        lineas.push(Line::default());
        for l in textos::limpiar_descripcion(d).lines() {
            lineas.push(Line::from(l.to_string()));
        }
    }
    f.render_widget(Paragraph::new(lineas).wrap(Wrap { trim: true }), area_texto);
}
