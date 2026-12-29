//! Teclas de cada sección: una sola lista para la ayuda (`?`) y la barra de abajo. Las teclas
//! salen del [`Teclado`](crate::tui::teclado::Teclado): si se cambian, aquí se ven las nuevas.

use super::*;
use crate::tui::teclado::{Accion as A, Contexto as C, Teclado};
use std::borrow::Cow;

pub(super) struct Tecla {
    pub teclas: String,
    /// Explicación para la ayuda.
    pub ayuda: String,
    /// Texto corto para la barra de abajo (si va en ella), en orden de importancia.
    pub barra: Option<String>,
}

/// Construye las filas de la ayuda con las teclas en uso.
struct Filas<'a>(&'a Teclado);

impl Filas<'_> {
    /// Una acción con todas sus teclas; en la barra, la principal y `barra`.
    fn una(&self, c: C, a: A, ayuda: impl Into<String>, barra: Option<Cow<'static, str>>) -> Tecla {
        Tecla {
            teclas: self.0.todas(c, a),
            ayuda: ayuda.into(),
            barra: barra.map(|b| format!("{} {b}", self.0.texto(c, a))),
        }
    }

    /// Varias acciones que van juntas («←/→  h/l»).
    fn juntas(
        &self,
        c: C,
        acciones: &[A],
        ayuda: impl Into<String>,
        barra: Option<Cow<'static, str>>,
    ) -> Tecla {
        Tecla {
            teclas: self.0.juntas(c, acciones),
            ayuda: ayuda.into(),
            barra: barra.map(|b| format!("{} {b}", self.0.principales(c, acciones))),
        }
    }

    /// Lo que no se puede cambiar (Esc).
    fn fija(&self, teclas: &str, ayuda: impl Into<String>) -> Tecla {
        Tecla {
            teclas: teclas.into(),
            ayuda: ayuda.into(),
            barra: None,
        }
    }

    fn moverse(&self) -> Tecla {
        let t = self.0;
        Tecla {
            teclas: format!(
                "{}  {}",
                t.juntas(C::Movimiento, &[A::Subir, A::Bajar]),
                t.juntas(C::Movimiento, &[A::Inicio, A::Final]),
            ),
            ayuda: t!("moverse (también al inicio / al final)").into(),
            barra: None,
        }
    }

    /// Lo que se puede hacer con un anime (en la Lista, la ficha y Buscar).
    fn de_un_anime(&self, en_lista: bool) -> Vec<Tecla> {
        vec![
            self.juntas(
                C::Anime,
                &[A::EpisodioSiguiente, A::EpisodioAnterior],
                t!("episodio siguiente / anterior"),
                Some(t!("episodio")),
            ),
            if en_lista {
                self.una(
                    C::Anime,
                    A::CambiarEstado,
                    t!("cambiar estado"),
                    Some(t!("estado")),
                )
            } else {
                self.una(
                    C::Anime,
                    A::CambiarEstado,
                    t!("añadir a tu lista / cambiar estado"),
                    Some(t!("añadir")),
                )
            },
            self.una(C::Anime, A::Puntuar, t!("puntuar (0-10)"), Some(t!("nota"))),
            self.una(
                C::Anime,
                A::Reproducir,
                t!("reproducir el siguiente episodio"),
                Some(t!("reproducir")),
            ),
            self.una(
                C::Anime,
                A::GestionarEpisodios,
                t!("gestionar episodios descargados: ver, marcar y borrar"),
                Some(t!("gestionar episodios")),
            ),
            self.una(
                C::Anime,
                A::BuscarTorrents,
                t!("buscar torrents del siguiente episodio"),
                Some(t!("torrents")),
            ),
            self.juntas(
                C::Anime,
                &[A::BorrarVistos, A::BorrarAnime],
                t!("borrar del servidor los episodios vistos / el anime entero"),
                None,
            ),
            self.una(C::Anime, A::AbrirAnilist, t!("abrir en AniList"), None),
        ]
    }
}

/// Nombre de lo que se ve y sus teclas.
pub(super) fn de_la_seccion(app: &App) -> (Cow<'static, str>, Vec<Tecla>) {
    let f = Filas(&app.teclado);
    if app.ficha().is_some() {
        let mut v = vec![
            Tecla {
                teclas: t!(
                    "Esc  %{valor}",
                    valor = app.teclado.todas(C::Ficha, A::Volver)
                )
                .to_string(),
                ayuda: t!("volver (al relacionado anterior, si lo hay)").into(),
                barra: Some(t!("Esc volver").into()),
            },
            f.una(
                C::Ficha,
                A::Cerrar,
                t!("cerrar la ficha del todo"),
                Some(t!("salir")),
            ),
            Tecla {
                teclas: app
                    .teclado
                    .principales(C::Movimiento, &[A::Subir, A::Bajar]),
                ayuda: t!("desplazar").into(),
                barra: None,
            },
            Tecla {
                teclas: format!(
                    "{} + {}",
                    app.teclado.juntas(C::Ficha, &[A::Anterior, A::Siguiente]),
                    app.teclado.todas(C::Ficha, A::Abrir)
                ),
                ayuda: t!("elegir un relacionado y abrirlo").into(),
                barra: None,
            },
        ];
        v.extend(f.de_un_anime(app.objetivo_en_lista()));
        return (t!("Ficha"), v);
    }
    let web = app.qbit_interfaz_web;
    match app.seccion {
        Seccion::Lista => {
            let mut pestañas = f.juntas(
                C::Lista,
                &[A::Anterior, A::Siguiente],
                t!("cambiar de pestaña"),
                Some(t!("pestaña")),
            );
            pestañas.teclas.push_str("  1-6");
            let mut v = vec![
                pestañas,
                f.moverse(),
                f.una(
                    C::Lista,
                    A::AbrirFicha,
                    t!("ver la ficha"),
                    Some(t!("ficha")),
                ),
            ];
            v.extend(f.de_un_anime(true));
            v.extend([
                f.una(
                    C::Lista,
                    A::Buscar,
                    t!("buscar por título (en todas las pestañas)"),
                    Some(t!("buscar")),
                ),
                f.una(
                    C::Lista,
                    A::Filtros,
                    t!("filtrar la pestaña (los mismos filtros que en Buscar)"),
                    Some(t!("filtros")),
                ),
                f.fija("Esc", t!("quitar la búsqueda; otra vez, los filtros")),
                f.una(C::Lista, A::Orden, t!("elegir el orden"), Some(t!("orden"))),
                f.una(C::Anime, A::Recargar, t!("recargar desde AniList"), None),
            ]);
            (t!("Lista"), v)
        }
        Seccion::Biblioteca => {
            let mut v = vec![
                f.una(
                    C::Biblioteca,
                    A::CambiarVista,
                    t!("sin identificar / todos"),
                    Some(t!("vista")),
                ),
                f.moverse(),
                f.una(
                    C::Biblioteca,
                    A::Vincular,
                    t!("vincular a un anime"),
                    Some(t!("vincular")),
                ),
                f.una(
                    C::Biblioteca,
                    A::Reproducir,
                    t!("reproducir el archivo"),
                    Some(t!("reproducir")),
                ),
                f.juntas(
                    C::Biblioteca,
                    &[A::Marcar, A::MarcarTodos],
                    t!("marcar uno / todos"),
                    Some(t!("marcar")),
                ),
                f.una(
                    C::Biblioteca,
                    A::Borrar,
                    t!("borrar los marcados (o el seleccionado)"),
                    Some(t!("borrar")),
                ),
                f.una(
                    C::Biblioteca,
                    A::BorrarAnime,
                    t!("borrar el anime entero"),
                    Some(t!("borrar anime")),
                ),
                f.una(
                    C::Biblioteca,
                    A::OrdenFecha,
                    t!("ordenar por fecha (lo último descargado primero) / por nombre"),
                    Some(t!("fecha")),
                ),
            ];
            if web {
                v.push(f.una(
                    C::Biblioteca,
                    A::Organizar,
                    t!("organizar en una carpeta por anime"),
                    Some(t!("organizar")),
                ));
            }
            v.extend([
                f.una(C::Biblioteca, A::Buscar, t!("filtrar"), Some(t!("filtrar"))),
                f.fija("Esc", t!("quitar el filtro")),
                f.una(C::Biblioteca, A::Recargar, t!("recargar"), None),
            ]);
            (t!("Biblioteca"), v)
        }
        Seccion::Torrents => {
            let mut v = vec![
                f.una(C::Torrents, A::Buscar, t!("búsqueda nueva"), Some(t!("buscar"))),
                f.una(
                    C::Torrents,
                    A::EditarBusqueda,
                    t!("editar la búsqueda"),
                    Some(t!("editar")),
                ),
                f.moverse(),
                f.una(C::Torrents, A::Descargar, t!("descargar"), Some(t!("descargar"))),
                f.una(
                    C::Torrents,
                    A::AbrirFicha,
                    t!("ficha del anime del torrent"),
                    Some(t!("ficha")),
                ),
                f.una(
                    C::Torrents,
                    A::AbrirNyaa,
                    t!("abrir la página del torrent (navegador)"),
                    Some(t!("web")),
                ),
                f.una(
                    C::Torrents,
                    A::Comprobar,
                    t!("volver a comprobar los subtítulos (y, si hace falta, la cabecera del vídeo)"),
                    Some(t!("comprobar")),
                ),
            ];
            if web {
                v.push(f.una(
                    C::Torrents,
                    A::Seguir,
                    t!("descarga automática del anime buscado"),
                    Some(t!("automática")),
                ));
                v.push(f.una(
                    C::Torrents,
                    A::GestionarAutomaticas,
                    t!("gestionar las descargas automáticas"),
                    None,
                ));
            }
            v.extend([
                f.una(
                    C::Torrents,
                    A::Orden,
                    t!("elegir el orden"),
                    Some(t!("orden")),
                ),
                f.una(
                    C::Torrents,
                    A::Grupos,
                    t!("tus grupos preferidos"),
                    Some(t!("grupos")),
                ),
                f.una(C::Torrents, A::Recargar, t!("repetir la búsqueda"), None),
                f.fija("Esc", t!("dejar de buscar para un anime concreto")),
            ]);
            (t!("Torrents"), v)
        }
        Seccion::Buscar => {
            let mut v = vec![
                f.una(
                    C::Buscar,
                    A::Buscar,
                    t!("buscar por nombre"),
                    Some(t!("buscar")),
                ),
                f.una(C::Buscar, A::Filtros, t!("filtros"), Some(t!("filtros"))),
                f.juntas(
                    C::Buscar,
                    &[A::Temporada, A::Orden],
                    t!("filtros: temporada / orden"),
                    None,
                ),
                f.moverse(),
                f.una(
                    C::Buscar,
                    A::AbrirFicha,
                    t!("ver la ficha"),
                    Some(t!("ficha")),
                ),
            ];
            v.extend(f.de_un_anime(app.objetivo_en_lista()));
            v.push(f.una(C::Buscar, A::Recargar, t!("repetir la búsqueda"), None));
            (t!("Buscar"), v)
        }
        Seccion::Calendario => (
            t!("Calendario"),
            vec![
                f.juntas(
                    C::Calendario,
                    &[A::Anterior, A::Siguiente],
                    t!("semana anterior / siguiente"),
                    Some(t!("semana")),
                ),
                f.una(
                    C::Calendario,
                    A::Hoy,
                    t!("volver a esta semana"),
                    Some(t!("hoy")),
                ),
                f.moverse(),
                f.una(
                    C::Calendario,
                    A::AbrirFicha,
                    t!("ver la ficha"),
                    Some(t!("ficha")),
                ),
                f.una(
                    C::Calendario,
                    A::BuscarTorrents,
                    t!("buscar torrents de ese episodio"),
                    Some(t!("torrents")),
                ),
                f.una(
                    C::Calendario,
                    A::Reproducir,
                    t!("reproducir ese episodio (si está en el servidor)"),
                    Some(t!("reproducir")),
                ),
                f.una(C::Calendario, A::AbrirAnilist, t!("abrir en AniList"), None),
                f.una(C::Calendario, A::Recargar, t!("recargar"), None),
            ],
        ),
        Seccion::Opciones if app.opciones.teclas.is_some() => (
            t!("Teclas"),
            vec![
                f.moverse(),
                f.una(
                    C::Teclas,
                    A::Añadir,
                    t!("añadir una tecla (se pulsa a continuación)"),
                    Some(t!("añadir")),
                ),
                f.una(
                    C::Teclas,
                    A::Quitar,
                    t!("quitar todas las teclas de la acción"),
                    Some(t!("quitar")),
                ),
                f.una(
                    C::Teclas,
                    A::PorDefecto,
                    t!("volver a las de fábrica"),
                    Some(t!("de fábrica")),
                ),
                f.fija("Esc", t!("volver a Opciones")),
            ],
        ),
        Seccion::Opciones => (
            t!("Opciones"),
            vec![
                f.moverse(),
                f.juntas(
                    C::Opciones,
                    &[A::Anterior, A::Siguiente],
                    t!("cambiar el valor (se guarda al momento)"),
                    Some(t!("cambiar")),
                ),
                f.una(
                    C::Opciones,
                    A::Elegir,
                    t!("editar el texto / abrir los grupos / valor siguiente"),
                    Some(t!("editar")),
                ),
                f.una(
                    C::Opciones,
                    A::PorDefecto,
                    t!("volver al valor por defecto"),
                    Some(t!("por defecto")),
                ),
            ],
        ),
    }
}

/// Contexto de la sección que se ve (para su tecla de salir).
fn contexto_seccion(s: Seccion) -> C {
    match s {
        Seccion::Lista => C::Lista,
        Seccion::Biblioteca => C::Biblioteca,
        Seccion::Torrents => C::Torrents,
        Seccion::Buscar => C::Buscar,
        Seccion::Calendario => C::Calendario,
        Seccion::Opciones => C::Opciones,
    }
}

/// Barra de abajo: las teclas que quepan en `ancho`, siempre con la ayuda al final.
pub(super) fn barra(app: &App, ancho: u16) -> Line<'static> {
    const SEP: &str = " · ";
    let fin = t!(
        "%{valor} ayuda",
        valor = app.teclado.texto(C::Global, A::Ayuda)
    )
    .to_string();
    let (_, teclas) = de_la_seccion(app);
    let primera = if app.ficha().is_some() {
        None
    } else {
        Some(
            t!(
                "%{valor} sección",
                valor = app.teclado.texto(C::Global, A::SeccionSiguiente)
            )
            .to_string(),
        )
    };
    let disponible = (ancho as usize).saturating_sub(1 + fin.chars().count());
    let mut texto = String::new();
    for p in primera
        .into_iter()
        .chain(teclas.into_iter().filter_map(|t| t.barra))
    {
        if texto.chars().count() + p.chars().count() + SEP.chars().count() > disponible {
            break;
        }
        texto.push_str(&p);
        texto.push_str(SEP);
    }
    Line::from(Span::styled(
        format!(" {texto}{fin}"),
        Style::new().dark_gray(),
    ))
}

/// Una línea de la ayuda: teclas y explicación, o una línea ya hecha (encabezados, leyenda).
enum Renglon {
    Tecla(String, String),
    Libre(Line<'static>),
}

/// Ventana de ayuda de lo que se ve ahora.
pub(super) fn dibujar_ayuda(f: &mut Frame, app: &App) {
    let (nombre, teclas) = de_la_seccion(app);
    let t = &app.teclado;
    let fila = |k: String, d: String| Renglon::Tecla(k, d);
    let vacia = || Renglon::Libre(Line::default());
    let encabezado =
        |s: String| Renglon::Libre(Line::from(Span::styled(s, Style::new().fg(ACENTO).bold())));
    let mut r: Vec<Renglon> = teclas
        .into_iter()
        .map(|t| fila(t.teclas, t.ayuda))
        .collect();
    r.push(vacia());
    r.push(encabezado(t!(" En todas las secciones").into()));
    r.push(fila(
        t.juntas(C::Global, &[A::SeccionSiguiente, A::SeccionAnterior]),
        t!("sección siguiente / anterior").into(),
    ));
    r.push(fila(
        t.principales(
            C::Global,
            &[
                A::IrLista,
                A::IrBiblioteca,
                A::IrTorrents,
                A::IrBuscar,
                A::IrCalendario,
                A::IrOpciones,
            ],
        ),
        t!("ir a cada sección").into(),
    ));
    r.push(fila(
        t.todas(C::Global, A::Deshacer),
        t!("deshacer el último cambio de episodio, estado o nota").into(),
    ));
    r.push(fila(
        t.todas(contexto_seccion(app.seccion), A::Salir),
        t!("salir (Ctrl+C desde cualquier sitio; otra vez, sin esperar)").into(),
    ));
    r.push(fila(
        t.principales(
            C::Campo,
            &[
                A::CursorIzquierda,
                A::CursorDerecha,
                A::CursorInicio,
                A::CursorFinal,
            ],
        ),
        t!(
            "al escribir: mover el cursor (%{valor} / %{valor2} borran)",
            valor = t.texto(C::Campo, A::BorrarPalabra),
            valor2 = t.texto(C::Campo, A::BorrarHastaInicio)
        )
        .to_string(),
    ));
    r.push(fila(
        t.juntas(C::Escribiendo, &[A::Subir, A::Bajar]),
        t!("al escribir: moverse por la lista").into(),
    ));
    if matches!(app.seccion, Seccion::Lista | Seccion::Buscar) && app.ficha().is_none() {
        let filtros = if app.seccion == Seccion::Lista {
            t.texto(C::Lista, A::Filtros)
        } else {
            t.texto(C::Buscar, A::Filtros)
        };
        r.push(vacia());
        r.push(encabezado(
            t!(" Filtrar (%{filtros})", filtros = filtros).to_string(),
        ));
        if app.seccion == Seccion::Buscar {
            r.push(fila(
                String::new(),
                t!("orden · ocultar los de tu lista").into(),
            ));
        }
        r.push(fila(
            String::new(),
            t!("temporada · año · formato · emisión · país · fuente · episodios").into(),
        ));
        r.push(fila(
            String::new(),
            t!("nota mínima · géneros · etiquetas").into(),
        ));
        r.push(fila(
            t.principales(C::Filtros, &[A::Abrir, A::Quitar, A::QuitarTodas]),
            t!(
                "abrir una fila / quitarla / quitar todas (%{valor}: temporada actual)",
                valor = t.texto(C::Filtros, A::Temporada)
            )
            .to_string(),
        ));
        r.push(fila(
            String::new(),
            t!(
                "géneros y etiquetas: %{valor} rota con ✓ → sin ✗ → nada; se escribe para buscar",
                valor = t.texto(C::Selector, A::Elegir)
            )
            .to_string(),
        ));
        r.push(fila(
            "Esc".into(),
            t!("cerrar el panel y aplicar los filtros").into(),
        ));
    }
    if app.seccion == Seccion::Lista && app.ficha().is_none() {
        r.push(vacia());
        r.extend(leyenda_lista().into_iter().map(Renglon::Libre));
    }

    // La columna de las teclas, tan ancha como la tecla más larga.
    let columna = r
        .iter()
        .filter_map(|x| match x {
            Renglon::Tecla(k, _) => Some(k.chars().count()),
            Renglon::Libre(_) => None,
        })
        .max()
        .unwrap_or(0)
        .max(14);
    let lineas: Vec<Line> = r
        .into_iter()
        .map(|x| match x {
            Renglon::Tecla(k, d) => Line::from(vec![
                Span::styled(format!(" {k:<columna$}  "), Style::new().fg(ACENTO).bold()),
                Span::raw(d),
            ]),
            Renglon::Libre(l) => l,
        })
        .collect();
    let titulo = t!(" Ayuda · %{nombre} ", nombre = nombre).to_string();
    let area = centrado(f.area(), columna as u16 + 82, lineas.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas).block(
            bloque(titulo.as_str())
                .title_bottom(Line::from(t!(" cualquier tecla para cerrar ")).right_aligned()),
        ),
        area,
    );
}

/// Qué significan los colores y marcas de la Lista.
fn leyenda_lista() -> Vec<Line<'static>> {
    vec![
        Line::from(vec![
            Span::raw(t!(" Títulos: ")),
            Span::styled(t!("verde"), Style::new().fg(COLOR_DESCARGADO)),
            Span::raw(t!(" siguiente episodio descargado")),
        ]),
        Line::from(vec![
            Span::raw("          "),
            Span::styled(t!("amarillo"), Style::new().fg(COLOR_DISPONIBLE)),
            Span::raw(t!(" episodios emitidos sin ver")),
        ]),
        Line::from(vec![
            Span::raw("          "),
            Span::styled(t!("magenta"), Style::new().fg(COLOR_REVIENDO)),
            Span::raw(t!(" reviendo")),
        ]),
        Line::from(vec![
            Span::raw(t!(" Emisión: ")),
            indicador(Emision::Emitiendo),
            Span::raw(t!("en emisión  ")),
            indicador(Emision::Finalizado),
            Span::raw(t!("finalizado  ")),
            indicador(Emision::PorEstrenar),
            Span::raw(t!("por estrenar  ")),
            indicador(Emision::Cancelado),
            Span::raw(t!("cancelado")),
        ]),
        Line::from(Span::styled(
            t!(" * cambio pendiente de enviar a AniList"),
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
