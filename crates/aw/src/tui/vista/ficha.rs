//! Dibujo de la ficha de un anime.

use super::*;

pub(super) fn dibujar_ficha(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(vista) = app.ficha() else { return };
    let (id, relacion) = (vista.media_id, vista.relacion);
    let (mut scroll, ir_al_relacionado) = (vista.scroll, vista.ir_al_relacionado);
    let ficha = match app.fichas.get(&id) {
        Some(Carga::Lista(ficha)) => ficha.clone(),
        otro => {
            let texto = match otro {
                Some(Carga::Error(e)) => {
                    no_se_pudo(app, &t!("No se pudo cargar la ficha: %{e}", e = e))
                }
                _ => t!("Cargando ficha…").to_string(),
            };
            f.render_widget(bloque(t!(" Ficha ")), area);
            mensaje_centrado(f, area, &texto);
            return;
        }
    };

    let marco = bloque(format!(" {} ", ficha.titulo.visible())).padding(Padding::new(2, 2, 1, 0));
    let interior = marco.inner(area);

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

    // Columna derecha: texto desplazable, con los relacionados al final.
    let mut lineas = lineas_ficha(app, &ficha);
    let relacionados = lineas_relacionados(app);
    let alto = |lineas: &[Line]| {
        let parrafo = Paragraph::new(lineas.to_vec()).wrap(Wrap { trim: false });
        parrafo.line_count(der.width) as u16
    };
    if ir_al_relacionado {
        // Lo que ocupa todo hasta el elegido, detrás de la línea en blanco y el encabezado.
        let mut antes = lineas.clone();
        antes.extend(relacionados.iter().take(relacion + 3).cloned());
        let hasta = alto(&antes);
        scroll = scroll.clamp(hasta.saturating_sub(der.height), hasta);
    }
    lineas.extend(relacionados);
    let maximo = alto(&lineas).saturating_sub(der.height);
    scroll = scroll.min(maximo);
    let parrafo = Paragraph::new(lineas).wrap(Wrap { trim: false });
    f.render_widget(parrafo.scroll((scroll, 0)), der);
    if let Some(v) = app.ficha_mut() {
        v.scroll = scroll;
        v.ir_al_relacionado = false;
    }
    let marco = if scroll < maximo {
        marco.title_bottom(Line::from(t!(" ↓ más ")).right_aligned())
    } else {
        marco
    };
    f.render_widget(marco, area);
}

/// Dibuja la portada arriba del área y devuelve cuántas filas ocupa.
pub(super) fn dibujar_portada(
    f: &mut Frame,
    picker: &Picker,
    portadas: &mut HashMap<u64, Carga<Portada>>,
    id: u64,
    area: Rect,
) -> u16 {
    if area.is_empty() {
        return 0;
    }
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

fn lineas_datos(ficha: &Ficha) -> Vec<Line<'_>> {
    let mut v = vec![];
    let formato = textos::formato(ficha.format.as_deref().unwrap_or(""));
    v.push(dato(t!("Formato"), formato));
    let episodios = match ficha.episodes {
        Some(n) => n.to_string(),
        None => "?".into(),
    };
    v.push(dato(t!("Episodios"), episodios));
    if let Some(d) = ficha.duration {
        v.push(dato(t!("Duración"), t!("%{d} min", d = d)));
    }
    let emision = textos::emision(ficha.status.as_deref().unwrap_or(""));
    v.push(dato(t!("Emisión"), emision));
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
        v.push(dato(t!("Fuente"), textos::fuente(s)));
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
        v.push(dato(t!("Nota media"), textos::nota_media(n)));
    }
    if let Some(p) = ficha.popularity {
        v.push(dato(t!("Popularidad"), p.to_string()));
    }
    if let Some(n) = entradas::ultimo_emitido(ficha.proximo.as_ref()) {
        v.push(dato(t!("Emitido"), t!("hasta el ep %{n}", n = n)));
    }
    if let Some(p) = entradas::texto_proximo(ficha.proximo.as_ref()) {
        v.push(dato(t!("Próximo"), p));
    }
    let plataformas = ficha.donde_se_emite();
    if !plataformas.is_empty() {
        v.push(Line::default());
        v.push(encabezado(t!("Emitido en")));
        for (web, idioma) in plataformas {
            v.push(Line::from(match idioma {
                Some(i) => format!("• {web} ({})", textos::idioma(i)),
                None => format!("• {web}"),
            }));
        }
    }
    v
}

fn encabezado(texto: Cow<'static, str>) -> Line<'static> {
    Line::from(texto).fg(ACENTO).bold()
}

fn lineas_ficha<'a>(app: &'a App, ficha: &'a Ficha) -> Vec<Line<'a>> {
    let mut v: Vec<Line> = vec![];
    let t = &ficha.titulo;
    v.push(Line::from(t.visible()).bold());
    let mut vistos = vec![t.visible()];
    for alt in [Some(&t.preferido), t.english.as_ref(), t.native.as_ref()]
        .into_iter()
        .flatten()
    {
        if !vistos.contains(&alt.as_str()) {
            vistos.push(alt.as_str());
            v.push(Line::from(alt.as_str()).dark_gray());
        }
    }
    v.push(Line::default());

    // Mi lista
    v.push(match app.entrada(ficha.id) {
        Some(e) => {
            let mut linea = dato(t!("En tu lista"), e.estado.nombre().bold());
            linea.push_span(Span::raw(format!(" · {}", entradas::texto_progreso(e))));
            if e.puntuacion > 0.0 {
                let nota = entradas::texto_puntuacion(e);
                linea.push_span(Span::raw(t!(" · nota %{valor}", valor = nota)));
            }
            linea
        }
        None if app.sin_guardar(ficha.id) => Line::from(t!("Añadiendo a tu lista…")).yellow(),
        None => Line::from(t!("No está en tu lista")).dark_gray(),
    });
    if let Some(d) = app.texto_descargados(ficha.id) {
        v.push(dato(t!("En el servidor"), t!("ep %{d}", d = d)));
    }
    if let Some(s) = app.seguimiento(ficha.id) {
        let mut linea = dato(t!("Descarga automática"), torrents::texto_seguimiento(s));
        if let Some(e) = &s.estado {
            linea.push_span(Span::raw(format!(" · {}", e.texto(s.subs))).dark_gray());
        }
        v.push(linea);
    }

    if !ficha.genres.is_empty() {
        let mut spans = vec![];
        for (i, g) in ficha.genres.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                format!(" {} ", textos::genero(g)),
                Style::new().bg(FONDO_SELECCION),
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
        _ => v.push(Line::from(t!("Sin sinopsis.")).dark_gray()),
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
        v.push(Line::from(etiquetas.join(" · ")).dark_gray());
    }

    v
}

/// Los relacionados: una línea en blanco, el encabezado y uno por línea.
fn lineas_relacionados(app: &App) -> Vec<Line<'static>> {
    let relaciones = app.relaciones_ficha();
    if relaciones.is_empty() {
        return Vec::new();
    }
    let sel = app.ficha().map(|f| f.relacion).unwrap_or(0);
    let mut v = vec![Line::default(), encabezado(t!("Relacionados"))];
    for (i, r) in relaciones.iter().enumerate() {
        let elegida = i == sel;
        let tenue = tenue(elegida);
        let formato = textos::formato(r.node.format.as_deref().unwrap_or(""));
        let mut spans = vec![
            Span::styled(if elegida { "› " } else { "  " }, Style::new().fg(ACENTO)),
            Span::styled(format!("{}: ", textos::relacion(&r.tipo)), tenue),
            Span::raw(r.node.title.visible().to_string()),
            Span::styled(format!(" ({formato})"), tenue),
        ];
        if let Some(e) = app.entrada(r.node.id) {
            let estado = format!("  {}", e.estado.nombre());
            spans.push(Span::raw(estado).fg(Color::Green));
        }
        if elegida {
            spans.push(Span::raw(" "));
        }
        let linea = Line::from(spans);
        v.push(match elegida {
            true => linea.style(estilo_seleccion()),
            false => linea,
        });
    }
    v
}
