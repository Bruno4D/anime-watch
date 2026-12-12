//! Dibujo de la ficha de un anime.

use super::*;

pub(super) fn dibujar_ficha(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(vista) = app.ficha() else { return };
    let id = vista.media_id;
    let ficha = match app.fichas.get(&id) {
        Some(Carga::Lista(ficha)) => ficha.clone(),
        otro => {
            let texto = match otro {
                Some(Carga::Error(e)) => t!("No se pudo cargar la ficha: %{e}", e = e).to_string(),
                _ => t!("Cargando ficha…").to_string(),
            };
            f.render_widget(bloque(t!(" Ficha ")), area);
            mensaje_centrado(f, area, &texto);
            return;
        }
    };

    let titulo = format!(" {} ", ficha.titulo.visible());
    let exterior = bloque(titulo.as_str())
        .title_bottom(
            Line::from(t!(" Esc: volver · %{valor}: salir · %{valor2}: desplazar · %{valor3} + %{valor4}: relacionados · %{valor5}: AniList ", valor = app.teclado.texto(C::Ficha, A::Cerrar), valor2 = app.teclado .principales(C::Movimiento, &[A::Subir, A::Bajar]), valor3 = app.teclado .principales(C::Ficha, &[A::Anterior, A::Siguiente]), valor4 = app.teclado.texto(C::Ficha, A::Abrir), valor5 = app.teclado.texto(C::Anime, A::AbrirAnilist)).to_string())
            .right_aligned(),
        )
        .padding(Padding::new(2, 2, 1, 0));
    let interior = exterior.inner(area);
    f.render_widget(exterior, area);

    let ancho_portada = (interior.width / 4).clamp(16, 36);
    let [izq, _, der] = Layout::horizontal([
        Constraint::Length(ancho_portada),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(interior);

    // Columna izquierda: portada + datos.
    let alto_portada = dibujar_portada(f, &app.picker, &mut app.portadas, id, izq);
    let datos = Rect {
        y: izq.y + alto_portada + 1,
        height: izq.height.saturating_sub(alto_portada + 1),
        ..izq
    };
    f.render_widget(
        Paragraph::new(lineas_datos(&ficha)).wrap(Wrap { trim: true }),
        datos,
    );

    // Columna derecha: texto desplazable.
    let lineas = lineas_ficha(app, &ficha);
    let parrafo = Paragraph::new(lineas).wrap(Wrap { trim: false });
    let total = parrafo.line_count(der.width) as u16;
    let maximo = total.saturating_sub(der.height);
    let scroll = app.ficha().map(|v| v.scroll.min(maximo)).unwrap_or(0);
    f.render_widget(parrafo.scroll((scroll, 0)), der);
    if let Some(v) = app.ficha_mut().as_mut() {
        v.scroll = scroll;
    }
}

/// Dibuja la portada arriba del área y devuelve cuántas filas ocupa.
pub(super) fn dibujar_portada(
    f: &mut Frame,
    picker: &Picker,
    portadas: &mut HashMap<u64, Carga<Portada>>,
    id: u64,
    area: Rect,
) -> u16 {
    let fuente = picker.font_size();
    let Some(Carga::Lista(portada)) = portadas.get_mut(&id) else {
        let texto = match portadas.get(&id) {
            Some(Carga::Cargando) => t!("cargando portada…"),
            _ => t!("sin portada"),
        };
        let alto = (area.width * 3 / 4).min(area.height);
        let hueco = Rect {
            height: alto,
            ..area
        };
        f.render_widget(
            Paragraph::new(texto)
                .dark_gray()
                .alignment(Alignment::Center)
                .block(Block::bordered().border_style(Style::new().dark_gray())),
            hueco,
        );
        return alto;
    };

    // Alto necesario para que la portada ocupe todo el ancho, sin pasarse del área.
    let (w, h) = (
        portada.imagen.width().max(1),
        portada.imagen.height().max(1),
    );
    let filas = (u32::from(area.width) * u32::from(fuente.width) * h)
        / (w * u32::from(fuente.height.max(1)));
    let tamaño = Size::new(area.width, (filas as u16).clamp(1, area.height.max(1)));

    let reutilizable = matches!(&portada.protocolo, Some((s, _)) if *s == tamaño);
    if !reutilizable {
        let nuevo = picker.new_protocol(
            portada.imagen.clone(),
            tamaño,
            Resize::Fit(Some(FilterType::Triangle)),
        );
        portada.protocolo = nuevo.ok().map(|p| (tamaño, p));
    }
    let Some((_, protocolo)) = &portada.protocolo else {
        return 0;
    };
    let real = protocolo.size();
    let destino = Rect {
        x: area.x + (area.width.saturating_sub(real.width)) / 2,
        y: area.y,
        width: real.width.min(area.width),
        height: real.height.min(area.height),
    };
    f.render_widget(Image::new(protocolo), destino);
    destino.height
}

pub(super) fn dato(clave: impl std::fmt::Display, valor: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{clave}: "), Style::new().fg(ACENTO)),
        Span::raw(valor),
    ])
}

pub(super) fn lineas_datos(ficha: &Ficha) -> Vec<Line<'static>> {
    let mut v = vec![];
    v.push(dato(
        t!("Formato"),
        textos::formato(ficha.format.as_deref().unwrap_or("")).into(),
    ));
    let episodios = match ficha.episodes {
        Some(n) => n.to_string(),
        None => "?".into(),
    };
    v.push(dato(t!("Episodios"), episodios));
    if let Some(d) = ficha.duration {
        v.push(dato(t!("Duración"), t!("%{d} min", d = d).to_string()));
    }
    v.push(dato(
        t!("Estado"),
        textos::emision(ficha.status.as_deref().unwrap_or("")).into(),
    ));
    if let (Some(t), Some(a)) = (&ficha.season, ficha.season_year) {
        v.push(dato(
            t!("Temporada"),
            format!("{} {a}", textos::temporada(t)),
        ));
    }
    if let Some(i) = textos::fecha(&ficha.inicio) {
        v.push(dato(t!("Inicio"), i));
    }
    if let Some(fi) = textos::fecha(&ficha.fin) {
        v.push(dato(t!("Fin"), fi));
    }
    if let Some(s) = &ficha.source {
        v.push(dato(t!("Fuente"), textos::fuente(s).into()));
    }
    if !ficha.studios.nodes.is_empty() {
        let estudios: Vec<&str> = ficha
            .studios
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        v.push(dato(t!("Estudio"), estudios.join(", ")));
    }
    if let Some(n) = ficha.nota_media {
        v.push(dato(
            t!("Nota media"),
            format!("{:.1}", f64::from(n) / 10.0),
        ));
    }
    if let Some(p) = ficha.popularity {
        v.push(dato(t!("Popularidad"), p.to_string()));
    }
    if let Some(n) = crate::entradas::ultimo_emitido(ficha.proximo.as_ref()) {
        v.push(dato(
            t!("Emitido"),
            t!("hasta el ep %{n}", n = n).to_string(),
        ));
    }
    if let Some(p) = &ficha.proximo {
        v.push(dato(
            t!("Próximo"),
            t!("ep %{n}", n = p.episodio).to_string(),
        ));
    }
    let plataformas = ficha.donde_se_emite();
    if !plataformas.is_empty() {
        v.push(Line::default());
        v.push(encabezado(t!("Emitido en")).to_owned());
        for (web, idioma) in plataformas {
            v.push(Line::from(match idioma {
                Some(i) => format!("• {web} ({})", textos::idioma(i)),
                None => format!("• {web}"),
            }));
        }
    }
    v
}

pub(super) fn encabezado<'a>(texto: impl Into<Cow<'a, str>>) -> Line<'a> {
    Line::from(Span::styled(texto, Style::new().fg(ACENTO).bold()))
}

pub(super) fn lineas_ficha<'a>(app: &'a App, ficha: &'a Ficha) -> Vec<Line<'a>> {
    let mut v: Vec<Line> = vec![];
    let t = &ficha.titulo;
    v.push(Line::from(Span::styled(t.visible(), Style::new().bold())));
    let mut vistos = vec![t.visible()];
    for alt in [Some(&t.preferido), t.english.as_ref(), t.native.as_ref()]
        .into_iter()
        .flatten()
    {
        if !vistos.contains(&alt.as_str()) {
            vistos.push(alt.as_str());
            v.push(Line::from(Span::styled(
                alt.as_str(),
                Style::new().dark_gray(),
            )));
        }
    }
    v.push(Line::default());

    // Mi lista
    let mi_lista = match app.entrada(ficha.id) {
        Some(e) => {
            let mut spans = vec![
                Span::styled(t!("En tu lista: "), Style::new().fg(ACENTO)),
                Span::styled(e.estado.nombre(), Style::new().bold()),
                Span::raw(format!(" · {}", entradas::texto_progreso(e))),
            ];
            if e.puntuacion > 0.0 {
                spans.push(Span::raw(
                    t!(" · nota %{valor}", valor = entradas::texto_puntuacion(e)).to_string(),
                ));
            }
            spans.push(Span::styled(
                t!(
                    "   (%{valor} episodio · %{valor2} estado · %{valor3} nota)",
                    valor = app
                        .teclado
                        .principales(C::Anime, &[A::EpisodioSiguiente, A::EpisodioAnterior]),
                    valor2 = app.teclado.texto(C::Anime, A::CambiarEstado),
                    valor3 = app.teclado.texto(C::Anime, A::Puntuar)
                )
                .to_string(),
                Style::new().dark_gray(),
            ));
            Line::from(spans)
        }
        None if app.sin_guardar(ficha.id) => Line::from(Span::styled(
            t!("Añadiendo a tu lista…"),
            Style::new().fg(Color::Yellow),
        )),
        None => Line::from(vec![
            Span::styled(t!("No está en tu lista"), Style::new().dark_gray()),
            Span::styled(
                t!(
                    "   (%{valor} añadir · %{valor2} torrents)",
                    valor = app.teclado.texto(C::Anime, A::CambiarEstado),
                    valor2 = app.teclado.texto(C::Anime, A::BuscarTorrents)
                )
                .to_string(),
                Style::new().dark_gray(),
            ),
        ]),
    };
    v.push(mi_lista);
    if let Some(d) = app.texto_descargados(ficha.id) {
        v.push(Line::from(vec![
            Span::styled(t!("En el servidor: "), Style::new().fg(ACENTO)),
            Span::raw(t!("episodios %{d}", d = d).to_string()),
            Span::styled(
                t!(
                    "   (%{tecla} reproducir el siguiente)",
                    tecla = app.teclado.texto(
                        crate::tui::teclado::Contexto::Anime,
                        crate::tui::teclado::Accion::Reproducir
                    )
                ),
                Style::new().dark_gray(),
            ),
        ]));
    }
    if let Some(s) = app.seguimiento(ficha.id) {
        let mut spans = vec![
            Span::styled(t!("Descarga automática: "), Style::new().fg(ACENTO)),
            Span::raw(torrents::texto_seguimiento(s)),
        ];
        if let Some(e) = &s.estado {
            spans.push(Span::styled(
                format!(" · {}", e.texto()),
                Style::new().dark_gray(),
            ));
        }
        v.push(Line::from(spans));
    }

    if !ficha.genres.is_empty() {
        let mut spans = vec![];
        for (i, g) in ficha.genres.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                format!(" {} ", textos::genero(g)),
                Style::new().fg(Color::Black).bg(Color::Gray),
            ));
        }
        v.push(Line::default());
        v.push(Line::from(spans));
    }

    v.push(Line::default());
    v.push(encabezado(t!("Sinopsis")));
    match ficha.description.as_deref() {
        Some(d) if !d.trim().is_empty() => {
            for linea in textos::limpiar_descripcion(d).lines() {
                v.push(Line::from(linea.to_string()));
            }
        }
        _ => v.push(Line::from(Span::styled(
            t!("Sin sinopsis."),
            Style::new().dark_gray(),
        ))),
    }

    let mut alternativos: Vec<&str> = t
        .romaji
        .iter()
        .map(String::as_str)
        .filter(|r| *r != t.visible() && *r != t.preferido)
        .collect();
    alternativos.extend(ficha.synonyms.iter().map(String::as_str));
    if !alternativos.is_empty() {
        v.push(Line::default());
        v.push(encabezado(t!("Títulos alternativos")));
        for a in alternativos {
            v.push(Line::from(format!("• {a}")));
        }
    }

    let etiquetas: Vec<String> = ficha
        .tags
        .iter()
        .filter(|t| !t.spoiler)
        .take(12)
        .map(|t| match t.rank {
            Some(r) => format!("{} {r}%", t.name),
            None => t.name.clone(),
        })
        .collect();
    if !etiquetas.is_empty() {
        v.push(Line::default());
        v.push(encabezado(t!("Etiquetas")));
        v.push(Line::from(Span::styled(
            etiquetas.join(" · "),
            Style::new().dark_gray(),
        )));
    }

    let relaciones = app.relaciones_ficha();
    if !relaciones.is_empty() {
        let sel = app.ficha().map(|f| f.relacion).unwrap_or(0);
        v.push(Line::default());
        v.push(encabezado(t!("Relacionados")));
        for (i, r) in relaciones.iter().enumerate() {
            let elegida = i == sel;
            let estilo = if elegida {
                Style::new().fg(ACENTO).bold()
            } else {
                Style::new()
            };
            let formato = textos::formato(r.node.format.as_deref().unwrap_or(""));
            let mut spans = vec![
                Span::styled(if elegida { "› " } else { "  " }, Style::new().fg(ACENTO)),
                Span::styled(
                    format!("{}: ", textos::relacion(&r.tipo)),
                    Style::new().dark_gray(),
                ),
                Span::styled(r.node.title.visible().to_string(), estilo),
                Span::styled(format!(" ({formato})"), Style::new().dark_gray()),
            ];
            if let Some(e) = app.entrada(r.node.id) {
                spans.push(Span::styled(
                    format!("  [{}]", e.estado.nombre()),
                    Style::new().fg(Color::Green),
                ));
            }
            v.push(Line::from(spans));
        }
    }
    v
}
