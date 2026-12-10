//! Teclas de cada sección: una sola lista para la ayuda (`?`) y la barra de abajo.

use super::*;

pub(super) struct Tecla {
    pub teclas: &'static str,
    /// Explicación para la ayuda.
    pub ayuda: &'static str,
    /// Texto corto para la barra de abajo (si va en ella), en orden de importancia.
    pub barra: Option<&'static str>,
}

const fn t(teclas: &'static str, ayuda: &'static str, barra: Option<&'static str>) -> Tecla {
    Tecla {
        teclas,
        ayuda,
        barra,
    }
}

/// Lo que se puede hacer con un anime (en la Lista, la ficha y Buscar).
fn de_un_anime(en_lista: bool) -> Vec<Tecla> {
    vec![
        t(
            "+  -",
            "episodio siguiente / anterior",
            Some("+/- episodio"),
        ),
        if en_lista {
            t("e", "cambiar estado", Some("e estado"))
        } else {
            t("e", "añadir a tu lista / cambiar estado", Some("e añadir"))
        },
        t("s", "puntuar (0-10)", Some("s nota")),
        t(
            "p",
            "reproducir el siguiente episodio",
            Some("p reproducir"),
        ),
        t(
            "v",
            "gestionar episodios descargados: ver, marcar (espacio) y borrar (d / x vistos)",
            Some("v gestionar episodios"),
        ),
        t(
            "b",
            "buscar torrents del siguiente episodio",
            Some("b torrents"),
        ),
        t(
            "x  X",
            "borrar del servidor los episodios vistos / el anime entero",
            None,
        ),
        t("a", "abrir en AniList", None),
    ]
}

const MOVERSE: Tecla = t("↑/↓  j/k  g/G", "moverse (g/G: inicio / final)", None);

/// Nombre de lo que se ve y sus teclas.
pub(super) fn de_la_seccion(app: &App) -> (&'static str, Vec<Tecla>) {
    if app.ficha().is_some() {
        let mut v = vec![
            t(
                "Esc",
                "volver (al relacionado anterior, si lo hay)",
                Some("Esc volver"),
            ),
            t("q", "cerrar la ficha del todo", Some("q salir")),
            t("↑/↓  j/k", "desplazar", None),
            t("←/→ + Intro", "elegir un relacionado y abrirlo", None),
        ];
        v.extend(de_un_anime(app.objetivo_en_lista()));
        return ("Ficha", v);
    }
    let web = app.qbit_interfaz_web;
    match app.seccion {
        Seccion::Lista => {
            let mut v = vec![
                t("←/→  h/l  1-6", "cambiar de pestaña", Some("←/→ pestaña")),
                MOVERSE,
                t("Intro  i", "ver la ficha", Some("Intro ficha")),
            ];
            v.extend(de_un_anime(true));
            v.extend([
                t(
                    "/",
                    "buscar por título (en todas las pestañas)",
                    Some("/ buscar"),
                ),
                t(
                    "f",
                    "filtrar la pestaña (los mismos filtros que en Buscar)",
                    Some("f filtros"),
                ),
                t("Esc", "quitar la búsqueda; otra vez, los filtros", None),
                t("o", "elegir el orden", Some("o orden")),
                t("r", "recargar desde AniList", None),
            ]);
            ("Lista", v)
        }
        Seccion::Biblioteca => {
            let mut v = vec![
                t("←/→", "sin identificar / todos", Some("←/→ vista")),
                MOVERSE,
                t("Intro  v", "vincular a un anime", Some("Intro vincular")),
                t("p", "reproducir el archivo", Some("p reproducir")),
                t("espacio  *", "marcar uno / todos", Some("espacio marcar")),
                t(
                    "d  Supr",
                    "borrar los marcados (o el seleccionado)",
                    Some("d borrar"),
                ),
                t("D", "borrar el anime entero", Some("D borrar anime")),
                t(
                    "f",
                    "ordenar por fecha (lo último descargado primero) / por nombre",
                    Some("f fecha"),
                ),
            ];
            if web {
                v.push(t(
                    "o",
                    "organizar en una carpeta por anime",
                    Some("o organizar"),
                ));
            }
            v.extend([
                t("/", "filtrar", Some("/ filtrar")),
                t("Esc", "quitar el filtro", None),
                t("r", "recargar", None),
            ]);
            ("Biblioteca", v)
        }
        Seccion::Torrents => {
            let mut v = vec![
                t("/", "búsqueda nueva", Some("/ buscar")),
                t("e", "editar la búsqueda", Some("e editar")),
                MOVERSE,
                t("Intro  d", "descargar", Some("Intro descargar")),
                t("i", "ficha del anime del torrent", Some("i ficha")),
                t(
                    "a",
                    "abrir la página del torrent en nyaa (navegador)",
                    Some("a nyaa"),
                ),
                t(
                    "c",
                    "volver a comprobar los subtítulos (y, si hace falta, la cabecera del vídeo)",
                    Some("c comprobar"),
                ),
            ];
            if web {
                v.push(t(
                    "s",
                    "descarga automática del anime buscado",
                    Some("s automática"),
                ));
            }
            v.extend([
                t("o", "elegir el orden", Some("o orden")),
                t("f", "tus grupos preferidos", Some("f grupos")),
                t("r", "repetir la búsqueda", None),
                t("Esc", "dejar de buscar para un anime concreto", None),
            ]);
            ("Torrents", v)
        }
        Seccion::Buscar => {
            let mut v = vec![
                t("/", "buscar por nombre", Some("/ buscar")),
                t("f", "filtros", Some("f filtros")),
                t("t  o", "filtros: temporada / orden", None),
                MOVERSE,
                t("Intro  i", "ver la ficha", Some("Intro ficha")),
            ];
            v.extend(de_un_anime(app.objetivo_en_lista()));
            v.push(t("r", "repetir la búsqueda", None));
            ("Buscar", v)
        }
        Seccion::Calendario => (
            "Calendario",
            vec![
                t(
                    "←/→  h/l",
                    "semana anterior / siguiente",
                    Some("←/→ semana"),
                ),
                t("t", "volver a esta semana", Some("t hoy")),
                MOVERSE,
                t("Intro  i", "ver la ficha", Some("Intro ficha")),
                t("b", "buscar torrents de ese episodio", Some("b torrents")),
                t(
                    "p",
                    "reproducir ese episodio (si está en el servidor)",
                    Some("p reproducir"),
                ),
                t("a", "abrir en AniList", None),
                t("r", "recargar", None),
            ],
        ),
    }
}

/// Barra de abajo: las teclas que quepan en `ancho`, siempre con «? ayuda» al final.
pub(super) fn barra(app: &App, ancho: u16) -> Line<'static> {
    const FIN: &str = "? ayuda";
    const SEP: &str = " · ";
    let (_, teclas) = de_la_seccion(app);
    let primera = if app.ficha().is_some() {
        None
    } else {
        Some("Tab sección")
    };
    let disponible = (ancho as usize).saturating_sub(1 + FIN.chars().count());
    let mut texto = String::new();
    for p in primera
        .into_iter()
        .chain(teclas.iter().filter_map(|t| t.barra))
    {
        if texto.chars().count() + p.chars().count() + SEP.chars().count() > disponible {
            break;
        }
        texto.push_str(p);
        texto.push_str(SEP);
    }
    Line::from(Span::styled(
        format!(" {texto}{FIN}"),
        Style::new().dark_gray(),
    ))
}

/// Ventana de ayuda de lo que se ve ahora.
pub(super) fn dibujar_ayuda(f: &mut Frame, app: &App) {
    let (nombre, teclas) = de_la_seccion(app);
    let fila = |k: &str, d: &str| {
        Line::from(vec![
            Span::styled(format!(" {k:<16}"), Style::new().fg(ACENTO).bold()),
            Span::raw(d.to_string()),
        ])
    };
    let mut lineas: Vec<Line> = teclas.iter().map(|t| fila(t.teclas, t.ayuda)).collect();
    lineas.push(Line::default());
    lineas.push(super::ficha::encabezado(" En todas las secciones"));
    lineas.push(fila("Tab  F1-F5", "cambiar de sección"));
    lineas.push(fila(
        "u",
        "deshacer el último cambio de episodio, estado o nota",
    ));
    lineas.push(fila("q", "salir"));
    lineas.push(fila(
        "←/→  Inicio/Fin",
        "al escribir: mover el cursor (Ctrl+W/U borra) · Ctrl+J/K moverse por la lista",
    ));
    if matches!(app.seccion, Seccion::Lista | Seccion::Buscar) && app.ficha().is_none() {
        lineas.push(Line::default());
        lineas.push(super::ficha::encabezado(" Filtrar (f)"));
        if app.seccion == Seccion::Buscar {
            lineas.push(fila("", "orden · ocultar los de tu lista"));
        }
        lineas.push(fila(
            "",
            "temporada · año · formato · emisión · país · fuente · episodios",
        ));
        lineas.push(fila("", "nota mínima · géneros · etiquetas"));
        lineas.push(fila(
            "Intro  x  X",
            "abrir una fila · quitarla · quitar todas (t: temporada actual)",
        ));
        lineas.push(fila(
            "",
            "géneros y etiquetas: Intro rota con ✓ → sin ✗ → nada; se escribe para buscar",
        ));
        lineas.push(fila("Esc", "cerrar el panel y aplicar los filtros"));
    }
    if app.seccion == Seccion::Lista && app.ficha().is_none() {
        lineas.push(Line::default());
        lineas.extend(leyenda_lista());
    }
    let titulo = format!(" Ayuda · {nombre} ");
    let area = centrado(f.area(), 86, lineas.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas).block(
            bloque(&titulo)
                .title_bottom(Line::from(" cualquier tecla para cerrar ").right_aligned()),
        ),
        area,
    );
}

/// Qué significan los colores y marcas de la Lista.
fn leyenda_lista() -> Vec<Line<'static>> {
    vec![
        Line::from(vec![
            Span::raw(" Títulos: "),
            Span::styled("verde", Style::new().fg(COLOR_DESCARGADO)),
            Span::raw(" siguiente episodio descargado"),
        ]),
        Line::from(vec![
            Span::raw("          "),
            Span::styled("amarillo", Style::new().fg(COLOR_DISPONIBLE)),
            Span::raw(" episodios emitidos sin ver"),
        ]),
        Line::from(vec![
            Span::raw("          "),
            Span::styled("magenta", Style::new().fg(COLOR_REVIENDO)),
            Span::raw(" reviendo"),
        ]),
        Line::from(vec![
            Span::raw(" Emisión: "),
            indicador(Emision::Emitiendo),
            Span::raw("en emisión  "),
            indicador(Emision::Finalizado),
            Span::raw("finalizado  "),
            indicador(Emision::PorEstrenar),
            Span::raw("por estrenar  "),
            indicador(Emision::Cancelado),
            Span::raw("cancelado"),
        ]),
        Line::from(Span::styled(
            " * cambio pendiente de enviar a AniList",
            Style::new().fg(Color::Yellow),
        )),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::super::app::pruebas::{app_con, config_con_servidor, pantalla, pulsar};
    use super::*;
    use crate::config::Config;
    use crossterm::event::KeyCode;

    fn texto(l: &Line) -> String {
        l.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn la_barra_cabe_y_termina_en_ayuda() {
        let mut app = app_con(config_con_servidor());
        for seccion in Seccion::TODAS {
            app.seccion = seccion;
            for ancho in [40u16, 70, 200] {
                let t = texto(&barra(&app, ancho));
                assert!(t.chars().count() <= ancho as usize, "{ancho}: «{t}»");
                assert!(t.ends_with("? ayuda"), "«{t}»");
            }
        }
        // Con sitio, se ven más teclas.
        app.seccion = Seccion::Torrents;
        assert!(texto(&barra(&app, 200)).contains("f grupos"));
        assert!(!texto(&barra(&app, 40)).contains("f grupos"));
    }

    #[test]
    fn la_ayuda_es_de_la_seccion() {
        let mut app = app_con(Config::default());
        app.mi_lista.entradas = vec![super::super::super::app::pruebas::entrada(1, "Uno")];
        pulsar(&mut app, KeyCode::Char('?'));
        let p = pantalla(&mut app, 120, 40);
        assert!(p.contains("Ayuda · Lista") && p.contains("amarillo"), "{p}");
        assert!(!p.contains("grupos preferidos"), "{p}");
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::F(3));
        pulsar(&mut app, KeyCode::Char('?'));
        let p = pantalla(&mut app, 120, 40);
        assert!(
            p.contains("Ayuda · Torrents") && p.contains("grupos preferidos"),
            "{p}"
        );
        assert!(!p.contains("amarillo"), "{p}");
    }
}
