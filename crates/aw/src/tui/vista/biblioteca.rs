//! Dibujo de la sección «Biblioteca» y del diálogo para vincular archivos.

use aw_comun::api::{Alcance, Archivo, Origen};

use super::*;
use crate::tui::app::{PasoVinculo, PestañaBiblioteca, Vinculo, etiqueta_subs};

pub(super) fn dibujar_biblioteca(f: &mut Frame, app: &mut App, area: Rect) {
    let [tabla, detalle] = tabla_y_detalle(area);
    dibujar_archivos(f, app, tabla);
    dibujar_detalle(f, detalle_de(app, app.archivo_seleccionado()), detalle);
}

/// Cuánto queda en el disco del servidor, si se sabe y cabe.
fn texto_del_espacio(app: &App, sitio: usize) -> Option<Cow<'static, str>> {
    let e = app.espacio?;
    let [libre, total] = [e.libre, e.total].map(crate::servidor::texto_tamaño);
    let textos = [
        t!(
            " %{libre} libres de %{total} ",
            libre = libre,
            total = total
        ),
        t!(" %{libre} libres ", libre = libre),
    ];
    textos.into_iter().find(|t| ancho_de(t) <= sitio)
}

/// A la derecha de las pestañas: lo marcado, lo que está haciendo el servidor o lo que le falta.
pub(super) fn estado(app: &App) -> Line<'static> {
    let marcados = &app.biblioteca.marcados;
    if !marcados.is_empty() {
        let bytes: u64 = app
            .archivos
            .iter()
            .filter(|a| marcados.contains(&a.ruta))
            .map(|a| a.tamaño)
            .sum();
        Line::from(plural!(
            "◆ %{n} marcado(s), %{valor} ",
            n = marcados.len(),
            valor = crate::servidor::texto_tamaño(bytes)
        ))
        .red()
    } else if app.emparejando > 0 {
        Line::from(plural!(
            "buscando %{n} serie(s) en AniList… ",
            n = app.emparejando
        ))
        .fg(ACENTO)
    } else if app.ffprobe == Some(false) {
        Line::from(if app.en_este_pc() {
            t!("instala ffmpeg para ver los subtítulos ")
        } else {
            t!("instala ffmpeg en el servidor para ver los subtítulos ")
        })
        .yellow()
    } else {
        Line::default()
    }
}

fn dibujar_archivos(f: &mut Frame, app: &mut App, area: Rect) {
    let seleccion = app.biblioteca.tabla.selected();
    let filas: Vec<_> = app
        .archivos_visibles()
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let a = &app.archivos[i];
            let tenue = tenue(seleccion == Some(pos));
            // Marcado para borrar: rombo rojo en lugar del icono y nombre en rojo.
            let marcado = app.biblioteca.marcados.contains(&a.ruta);
            let icono = if marcado {
                Span::raw("◆ ").red()
            } else if a.ignorado {
                Span::styled("· ", tenue)
            } else if a.media_id.is_none() {
                Span::raw("? ").yellow()
            } else {
                Span::raw("✓ ").green()
            };
            let nombre = Span::raw(a.nombre().to_string());
            let nombre = if marcado { nombre.red() } else { nombre };
            let anime = match (&a.titulo_anime, a.ignorado) {
                (_, true) if a.origen.is_none() => Span::styled(t!("extra"), tenue),
                (_, true) => Span::styled(t!("ignorado"), tenue),
                (Some(t), _) => Span::raw(match a.media_id {
                    Some(id) => app.titulo_visible_o(id, t),
                    None => t.clone(),
                }),
                (None, _) => {
                    Span::raw(t!("«%{busqueda}»", busqueda = a.analisis.busqueda())).yellow()
                }
            };
            // Subtítulos reales del archivo (ffprobe), o el progreso si aún se descarga.
            let subs = match (&a.descargando, &a.subs) {
                (Some(p), _) => Span::raw(format!("⬇ {:.0}%", p * 100.0)).fg(ACENTO),
                (None, Some(c)) => {
                    let (texto, color) = etiqueta_subs(c, app.config_descargas().subs);
                    Span::raw(texto).fg(color)
                }
                (None, None) if app.ffprobe != Some(false) && !a.ignorado => {
                    Span::styled("…", tenue)
                }
                _ => Span::raw(""),
            };
            let ep = Span::raw(a.episodio.map(|e| e.to_string()).unwrap_or_default());
            let ep = if app.se_pasa(a).is_some() {
                ep.yellow()
            } else {
                ep
            };
            [
                vec![icono, nombre].into(),
                subs.into(),
                anime.into(),
                a_la_derecha(ep),
                Span::styled(textos::fecha_hora(a.modificado), tenue).into(),
            ]
        })
        .collect();

    let vacio = filas.is_empty();
    let pestaña = app.biblioteca.pestaña.nombre();
    let mut marco = marco_tabla(app, &pestaña, area.width);
    // Sin tapar el título.
    let sitio = usize::from(area.width.saturating_sub(2)).saturating_sub(ancho_de(&pestaña) + 2);
    if let Some(espacio) = texto_del_espacio(app, sitio) {
        let color = if app.espacio_bajo() {
            Color::Red
        } else {
            Color::Gray
        };
        marco = marco.title_top(Line::from(espacio).fg(color).right_aligned());
    }
    let columnas = [
        Columna::elastica(titulo_con_indicador(t!("Archivo")), 3),
        Columna::fija("Subs", 6),
        Columna::elastica(t!("Anime"), 2),
        Columna::fija(a_la_derecha("Ep"), 4),
        Columna::fija(t!("Añadido"), 14).sobra(1),
    ];
    let tabla = &mut app.biblioteca.tabla;
    dibujar_tabla(f, area, marco, columnas, filas, tabla);

    if vacio {
        let texto = match (&app.estado_servidor, app.biblioteca.pestaña) {
            (EstadoServidor::SinConexion(e), _) => {
                no_se_pudo_aun(app, &primera_mayuscula(e)).into()
            }
            (EstadoServidor::Conectando, _) => t!("Conectando con el servidor…"),
            (_, pestaña) => nada_coincide(app).unwrap_or_else(|| match pestaña {
                PestañaBiblioteca::SinIdentificar => t!("Todo está identificado. ✓"),
                PestañaBiblioteca::Todos => t!("La biblioteca está vacía."),
            }),
        };
        mensaje_centrado(f, area, texto);
    }
}

/// Lo que se sabe de un archivo, para el panel de debajo de la tabla.
fn detalle_de(app: &App, a: Option<&Archivo>) -> Vec<Line<'static>> {
    let Some(a) = a else { return vec![] };
    let an = &a.analisis;
    let mut datos: Vec<Span> =
        vec![t!("título detectado «%{busqueda}»", busqueda = an.busqueda()).into()];
    if a.origen == Some(Origen::Automatico) {
        datos.push(t!("vinculado por el título").into());
    }
    datos.extend(episodio_de(app, a));
    if let Some(g) = &an.grupo {
        datos.push(t!("grupo %{g}", g = g).into());
    }
    if let Some(r) = &an.resolucion {
        datos.push(r.clone().into());
    }
    datos.push(crate::servidor::texto_tamaño(a.tamaño).into());
    let mut lineas = vec![
        Line::from(a.ruta.clone()).bold(),
        Line::from_iter(datos.into_iter().enumerate().flat_map(|(i, dato)| {
            let separador = (i > 0).then(|| Span::raw(" · "));
            separador.into_iter().chain([dato])
        })),
    ];
    if let Some(c) = &a.subs {
        let (texto, color) = etiqueta_subs(c, app.config_descargas().subs);
        let pistas = if c.detalle.is_empty() {
            t!("sin pistas de subtítulos").to_string()
        } else {
            c.detalle.join(" · ")
        };
        lineas.push(Line::from(vec![
            Span::raw(format!("{texto}  ")).fg(color),
            Span::raw(pistas).gray(),
        ]));
    }
    lineas
}

/// Qué episodio es un archivo: el de su nombre y, si es otro, el que le toca en AniList. En
/// amarillo si su anime no llega a él.
fn episodio_de(app: &App, a: &Archivo) -> Option<Span<'static>> {
    let en_nombre = a.analisis.episodio?;
    let mut texto = match a.analisis.episodio_fin {
        Some(fin) => t!("episodios %{e}-%{fin}", e = en_nombre, fin = fin),
        None => t!("episodio %{e}", e = en_nombre),
    }
    .into_owned();
    if let Some(ep) = a.episodio.filter(|&ep| ep != en_nombre) {
        texto.push_str(&t!(" en el nombre, %{ep} en AniList", ep = ep));
    }
    Some(match app.se_pasa(a) {
        Some(total) => {
            texto.push_str(&t!(", pero el anime solo tiene %{n}", n = total));
            Span::raw(texto).yellow()
        }
        None => Span::raw(texto),
    })
}

/// Diálogo de vincular: casi a pantalla completa, con la lista a la izquierda y una vista
/// previa (portada, títulos, sinopsis) del anime seleccionado a la derecha.
pub(super) fn dibujar_vincular(f: &mut Frame, app: &mut App, v: &mut Vinculo) {
    let pantalla = f.area();
    let ancho = pantalla.width.saturating_sub(6).min(150);
    let alto = pantalla.height.saturating_sub(2);
    let area = centrado(pantalla, ancho, alto);
    let t = &app.teclado;
    let (titulo, pistas) = match v.paso {
        PasoVinculo::Buscar => (
            t!(" Vincular archivo · 1/2: elegir anime "),
            Pistas::new(t).una(C::Escribiendo, A::Confirmar, t!("elegir")),
        ),
        PasoVinculo::Alcance => (
            t!(" Vincular archivo · 2/2: confirmar "),
            Pistas::new(t).una(C::Escribiendo, A::Confirmar, t!("vincular")),
        ),
    };
    let pistas = pistas
        .juntas(C::Escribiendo, &[A::Subir, A::Bajar], t!("moverse"))
        .una(C::Vincular, A::AbrirAnilist, t!("abrir en AniList"))
        .una(C::Vincular, A::VerArchivo, t!("ver el archivo"))
        .esc(match v.paso {
            PasoVinculo::Buscar => t!("cancelar"),
            PasoVinculo::Alcance => t!("volver"),
        });
    let marco = ventana(titulo, pistas, area.width).padding(Padding::new(2, 2, 1, 0));
    let interior = marco.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(marco, area);

    // Ruta completa (con la carpeta, que a menudo ayuda a saber qué es).
    let [cabecera, cuerpo] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(interior);
    let ruta = Span::raw(v.archivo.ruta.as_str()).gray();
    f.render_widget(
        Paragraph::new(dato(t!("Archivo"), ruta)).wrap(Wrap { trim: true }),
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
    dibujar_vista_previa(
        f,
        &app.picker,
        &mut app.portadas,
        &app.fichas,
        elegido,
        previa,
    );

    match v.paso {
        PasoVinculo::Buscar => {
            let [entrada, lista] =
                Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(cuerpo);
            let sin_candidatos = v.sin_candidatos();
            // Sin ninguno, ya se dice en su sitio que se está buscando.
            let buscando = v.buscando && sin_candidatos.is_none();
            let aviso = Line::from_iter(aviso_busqueda(buscando, v.error.as_deref()));
            let campo = |ancho| linea_campo(t!("Buscar"), &v.consulta, ancho);
            let [izq, der] = campo_y_aviso(entrada, campo(u16::MAX).width(), &aviso);
            f.render_widget(campo(izq.width), izq);
            f.render_widget(linea_recortada(aviso, der.width.into()), der);
            let mut lista = lista;
            if let Some(texto) = sin_candidatos {
                f.render_widget(Line::from(texto).dark_gray(), lista);
                lista = lista.inner(Margin::new(0, 1));
                lista.y += 1;
            }

            let elegido = v.lista.selected();
            let candidatos = v.candidatos.iter().enumerate().map(|(i, c)| {
                let marca = if c.en_lista { "★ " } else { "  " };
                let titulo = Span::raw(c.titulo.clone());
                let titulo = if c.media_id.is_none() {
                    titulo.gray().italic()
                } else {
                    titulo.bold()
                };
                opcion(marca, titulo, &c.detalle, elegido == Some(i), lista.width)
            });
            let filas: Vec<ListItem> = candidatos.collect();
            f.render_stateful_widget(lista_con_seleccion(filas), lista, &mut v.lista);
        }
        PasoVinculo::Alcance => {
            let Some(c) = v.elegido() else { return };
            let mut lineas = vec![match c.media_id {
                Some(_) => dato(t!("Anime"), c.titulo.as_str().bold()),
                None => dato(
                    t!("Ignorar"),
                    t!("no contarán como episodios ni aparecerán en «Sin identificar»"),
                ),
            }];
            if v.pide_episodio() {
                let en_nombre = v.archivo.analisis.episodio.unwrap_or(0);
                let mut campo = linea_campo(t!("Episodio en AniList"), &v.episodio, cuerpo.width);
                campo.push_span(
                    Span::raw(t!(
                        "  (en el nombre pone %{en_nombre})",
                        en_nombre = en_nombre
                    ))
                    .dark_gray(),
                );
                lineas.push(Line::default());
                lineas.push(campo);
                let secuela = c.media_id.and_then(|id| match app.fichas.get(&id) {
                    Some(Carga::Lista(f)) => f.relations.secuela(),
                    _ => None,
                });
                lineas.push(match (v.se_pasan(&app.archivos), secuela) {
                    (None, _) => Line::from(t!(
                        "Cámbialo si la serie sigue numerando desde la temporada anterior."
                    ))
                    .dark_gray(),
                    // El servidor los reparte.
                    (Some((_, total)), Some(secuela)) => Line::from(plural!(
                        "Solo tiene %{n} episodio(s): los que pasen de ahí contarán como de «%{secuela}».",
                        n = total,
                        secuela = secuela.title.visible()
                    ))
                    .gray(),
                    (Some((cuantos, total)), None) => Line::from(plural!(
                        "⚠ Solo tiene %{n} episodio(s), y %{n2} archivo(s) pasa(n) de ahí. ¿Es este el anime?",
                        n = total,
                        n2 = cuantos
                    ))
                    .yellow(),
                });
            }
            lineas.push(Line::default());
            lineas.push(dato(t!("Aplicar a"), ""));
            let texto = Paragraph::new(lineas).wrap(Wrap { trim: false });
            let alto = texto.line_count(cuerpo.width) as u16;
            let [arriba, opciones] =
                Layout::vertical([Constraint::Length(alto), Constraint::Min(1)]).areas(cuerpo);
            f.render_widget(texto, arriba);

            let ruta = &v.archivo.ruta;
            let descripcion = |a: Alcance| match a {
                Alcance::Titulo => plural!(
                    "%{n} archivo(s), y los que lleguen después",
                    n = v.cuantos(a, &app.archivos)
                ),
                Alcance::Carpeta => plural!(
                    "%{n} archivo(s): «%{carpeta}» y sus subcarpetas",
                    n = v.cuantos(a, &app.archivos),
                    carpeta = aw_comun::api::carpeta_de(ruta)
                ),
                Alcance::Archivo => String::new(),
            };
            let elegido = v.alcance.selected();
            let alcances = v.alcances().into_iter().enumerate().map(|(i, a)| {
                let nombre = Span::raw(a.nombre()).bold();
                let elegida = elegido == Some(i);
                opcion("", nombre, &descripcion(a), elegida, opciones.width)
            });
            let filas: Vec<ListItem> = alcances.collect();
            f.render_stateful_widget(lista_con_seleccion(filas), opciones, &mut v.alcance);
        }
    }
}

/// Una opción de dos líneas: lo que es y, debajo, los detalles.
fn opcion(
    marca: &'static str,
    nombre: Span<'static>,
    detalle: &str,
    elegida: bool,
    ancho: u16,
) -> ListItem<'static> {
    // Delante va la marca de la elegida.
    let ancho = usize::from(ancho).saturating_sub(2);
    let mut lineas = vec![Line::from(vec![Span::raw(marca).yellow(), nombre])];
    if !detalle.is_empty() {
        let sangria = " ".repeat(ancho_de(marca));
        lineas.push(Line::styled(format!("{sangria}{detalle}"), tenue(elegida)));
    }
    let lineas = lineas.into_iter().map(|l| linea_recortada(l, ancho));
    ListItem::new(lineas.collect::<Vec<_>>())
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
    for o in t.alternativos() {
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
        datos.push(plural!("%{n} ep(s)", n = n));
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
