//! Las teclas de lo que se ve: en la barra de abajo, en el marco de las ventanas y en la ayuda
//! (`?`). Todas salen del [`Teclado`]: si se cambian en Opciones, aquí se ven las nuevas.

use super::*;
use crate::tui::app::Capa;
use crate::tui::teclado::SIN_TECLA;

/// Teclas con lo que hacen, en una línea: «Intro elegir · Esc cancelar».
pub(super) struct Pistas<'a> {
    teclado: &'a Teclado,
    pistas: Vec<Pista>,
}

struct Pista {
    teclas: String,
    que: Cow<'static, str>,
    /// No se puede deshacer: la tecla, en rojo.
    peligrosa: bool,
}

impl Pista {
    /// La tecla, con un espacio a cada lado si va en rojo.
    fn tecla(&self) -> Span<'static> {
        if self.peligrosa {
            let texto = format!(" {} ", self.teclas);
            Span::raw(texto).black().on_red().bold()
        } else {
            Span::raw(self.teclas.clone()).fg(ACENTO)
        }
    }

    fn ancho(&self) -> usize {
        self.tecla().width() + 1 + ancho_de(&self.que)
    }
}

const SEPARADOR: &str = " · ";

impl<'a> Pistas<'a> {
    pub(super) fn new(teclado: &'a Teclado) -> Self {
        Pistas {
            teclado,
            pistas: Vec::new(),
        }
    }

    /// Una acción que no se puede deshacer, con la tecla en rojo.
    pub(super) fn peligrosa(self, c: C, a: A, que: Cow<'static, str>) -> Self {
        let mut p = self.una(c, a, que);
        if let Some(ultima) = p.pistas.last_mut() {
            ultima.peligrosa = true;
        }
        p
    }

    /// Una acción, con su tecla principal. Si se le han quitado todas, no sale.
    pub(super) fn una(self, c: C, a: A, que: Cow<'static, str>) -> Self {
        self.juntas(c, &[a], que)
    }

    /// Acciones que van juntas («←/→ pestaña»).
    pub(super) fn juntas(self, c: C, acciones: &[A], que: Cow<'static, str>) -> Self {
        let teclas = self.teclado.principales(c, acciones);
        self.fija(teclas, que)
    }

    pub(super) fn esc(self, que: Cow<'static, str>) -> Self {
        self.fija("Esc", que)
    }

    pub(super) fn otra_tecla(self, que: Cow<'static, str>) -> Self {
        self.fija(t!("otra tecla"), que)
    }

    fn fija(mut self, teclas: impl Into<String>, que: Cow<'static, str>) -> Self {
        let teclas = teclas.into();
        if teclas != SIN_TECLA {
            self.pistas.push(Pista {
                teclas,
                que,
                peligrosa: false,
            });
        }
        self
    }

    /// Lo que ocupan todas, con un espacio a cada lado.
    pub(super) fn ancho(&self) -> usize {
        self.linea(u16::MAX).width()
    }

    /// Las que quepan en `ancho`. La última (cómo salir, o la ayuda) sale siempre.
    pub(super) fn linea(&self, ancho: u16) -> Line<'static> {
        let Some((ultima, otras)) = self.pistas.split_last() else {
            return Line::default();
        };
        let mut libre = usize::from(ancho).saturating_sub(ultima.ancho() + 2);
        let caben = otras.iter().take_while(|p| {
            let n = p.ancho() + ancho_de(SEPARADOR);
            let cabe = n <= libre;
            libre = libre.saturating_sub(n);
            cabe
        });
        let tenue = Style::new().dark_gray();
        let mut linea = Line::from(" ");
        for p in caben.chain([ultima]) {
            if linea.spans.len() > 1 {
                linea.push_span(Span::styled(SEPARADOR, tenue));
            }
            linea.push_span(p.tecla());
            linea.push_span(Span::styled(format!(" {}", p.que), tenue));
        }
        linea.push_span(Span::raw(" "));
        linea
    }
}

/// Una acción de lo que se ve, o varias que van juntas.
struct Tecla {
    /// Todas sus teclas, para la ayuda.
    teclas: String,
    /// La principal, para la barra.
    principal: String,
    /// Lo que hace, para la ayuda.
    que: Cow<'static, str>,
    /// Lo mismo en una palabra, si va en la barra.
    corto: Option<Cow<'static, str>>,
}

impl Tecla {
    /// Que salga también en la barra de abajo.
    fn en_barra(&mut self, corto: Cow<'static, str>) {
        self.corto = Some(corto);
    }

    /// Lo mismo, si se cumple.
    fn en_barra_si(&mut self, se_cumple: bool, corto: Cow<'static, str>) {
        self.corto = se_cumple.then_some(corto);
    }
}

/// Las teclas de lo que se ve, de más a menos importantes: en la ayuda salen todas y en la
/// barra, las que quepan.
struct Teclas<'a> {
    app: &'a App,
    teclas: Vec<Tecla>,
}

impl Teclas<'_> {
    fn una(&mut self, c: C, a: A, que: Cow<'static, str>) -> &mut Tecla {
        let t = &self.app.teclado;
        let (teclas, principal) = (t.todas(c, a), t.texto(c, a));
        self.fija(teclas, principal, que)
    }

    fn juntas(&mut self, c: C, acciones: &[A], que: Cow<'static, str>) -> &mut Tecla {
        let t = &self.app.teclado;
        let (teclas, principal) = (t.juntas(c, acciones), t.principales(c, acciones));
        self.fija(teclas, principal, que)
    }

    fn fija(&mut self, teclas: String, principal: String, que: Cow<'static, str>) -> &mut Tecla {
        self.teclas.push(Tecla {
            teclas,
            principal,
            que,
            corto: None,
        });
        let ultima = self.teclas.len() - 1;
        &mut self.teclas[ultima]
    }

    fn esc(&mut self, que: Cow<'static, str>) {
        self.fija("Esc".into(), "Esc".into(), que);
    }

    fn moverse(&mut self) {
        let t = &self.app.teclado;
        let teclas = format!(
            "{}  {}",
            t.juntas(C::Movimiento, &[A::Subir, A::Bajar]),
            t.juntas(C::Movimiento, &[A::Inicio, A::Final]),
        );
        self.fija(
            teclas,
            String::new(),
            t!("moverse (también al inicio / al final)"),
        );
    }

    fn pestañas(&mut self, c: C) {
        let n = self.app.pestañas().0.len();
        let teclas = self.juntas(c, &[A::Anterior, A::Siguiente], t!("cambiar de pestaña"));
        teclas.teclas.push_str(&format!("  1-{n}"));
        teclas.en_barra(t!("pestaña"));
    }

    fn de_la_ficha(&mut self) {
        let t = &self.app.teclado;
        let teclas = format!("Esc  {}", t.todas(C::Ficha, A::Volver));
        self.fija(
            teclas,
            String::new(),
            t!("volver (al relacionado anterior, si lo hay)"),
        );
        self.una(C::Ficha, A::Cerrar, t!("cerrar la ficha del todo"));
        let teclas = t.juntas(C::Movimiento, &[A::Subir, A::Bajar]);
        self.fija(teclas, String::new(), t!("desplazar el texto"));
        let hay = !self.app.relaciones_ficha().is_empty();
        self.juntas(
            C::Ficha,
            &[A::Anterior, A::Siguiente],
            t!("elegir un relacionado"),
        )
        .en_barra_si(hay, t!("relacionados"));
        self.una(C::Ficha, A::Abrir, t!("abrir el relacionado elegido"))
            .en_barra_si(hay, t!("abrir"));
        self.de_un_anime(C::Ficha);
        self.una(C::Anime, A::Recargar, t!("recargar"));
    }

    fn de_la_seccion(&mut self) {
        let app = self.app;
        let web = app.qbit_interfaz_web;
        let servidor = app.tiene_servidor();
        // En la barra, lo de la fila elegida solo si la hay.
        let hay = app.hay_fila();
        let c = app.seccion.contexto();
        match app.seccion {
            Seccion::Lista => {
                self.pestañas(c);
                self.moverse();
                self.una(c, A::AbrirFicha, t!("ver la ficha"))
                    .en_barra_si(hay, t!("ficha"));
            }
            Seccion::Biblioteca => {
                self.pestañas(c);
                self.moverse();
                self.una(c, A::Vincular, t!("vincular el archivo a un anime"))
                    .en_barra_si(hay, t!("vincular"));
                self.una(c, A::Reproducir, t!("reproducir el archivo"))
                    .en_barra_si(hay, t!("reproducir"));
                self.una(c, A::AbrirFicha, t!("ver la ficha"))
                    .en_barra_si(app.media_objetivo().is_some(), t!("ficha"));
                self.juntas(c, &[A::Marcar, A::MarcarTodos], t!("marcar uno / todos"))
                    .en_barra_si(hay, t!("marcar"));
                self.una(c, A::Borrar, t!("borrar los marcados (o el seleccionado)"))
                    .en_barra_si(hay, t!("borrar"));
                if web {
                    self.una(c, A::Organizar, t!("organizar en una carpeta por anime"))
                        .en_barra_si(!app.archivos.is_empty(), t!("organizar"));
                }
            }
            Seccion::Torrents => {
                self.moverse();
                self.una(c, A::Descargar, t!("descargar"))
                    .en_barra_si(hay, t!("descargar"));
                self.una(c, A::AbrirFicha, t!("ficha del anime del torrent"))
                    .en_barra_si(hay, t!("ficha"));
                self.una(
                    c,
                    A::AbrirNyaa,
                    t!("abrir la página del torrent (navegador)"),
                )
                .en_barra_si(hay, t!("web"));
                self.una(
                    c,
                    A::Comprobar,
                    t!("volver a comprobar los subtítulos (si hace falta, en el vídeo)"),
                )
                .en_barra_si(hay, t!("comprobar"));
                if web {
                    self.una(c, A::Seguir, t!("descarga automática de ese anime"))
                        .en_barra_si(app.se_puede_seguir(), t!("automática"));
                    self.una(
                        c,
                        A::GestionarAutomaticas,
                        t!("gestionar las descargas automáticas"),
                    )
                    .en_barra(t!("automáticas"));
                }
            }
            Seccion::Buscar => {
                self.moverse();
                self.una(c, A::AbrirFicha, t!("ver la ficha"))
                    .en_barra_si(hay, t!("ficha"));
            }
            Seccion::Calendario => {
                self.juntas(
                    c,
                    &[A::Anterior, A::Siguiente],
                    t!("semana anterior / siguiente"),
                )
                .en_barra(t!("semana"));
                self.una(c, A::Hoy, t!("volver a esta semana"));
                self.moverse();
                self.una(c, A::AbrirFicha, t!("ver la ficha"))
                    .en_barra_si(hay, t!("ficha"));
                self.una(c, A::Reproducir, t!("reproducir ese episodio"))
                    .en_barra_si(hay && servidor, t!("reproducir"));
                self.una(c, A::BuscarTorrents, t!("buscar torrents de ese episodio"))
                    .en_barra_si(hay && servidor, t!("torrents"));
            }
            Seccion::Opciones if app.opciones.teclas.is_some() => {
                self.moverse();
                self.una(C::Teclas, A::Añadir, t!("añadir una tecla a la acción"))
                    .en_barra(t!("añadir"));
                self.una(C::Teclas, A::Quitar, t!("quitarle todas las teclas"))
                    .en_barra(t!("quitar"));
                self.una(C::Teclas, A::PorDefecto, t!("volver a las de fábrica"))
                    .en_barra(t!("de fábrica"));
                self.esc(t!("volver a Opciones"));
                return;
            }
            Seccion::Opciones => {
                self.moverse();
                let se_abre = app.opciones.seleccionada().se_abre();
                self.juntas(
                    c,
                    &[A::Anterior, A::Siguiente],
                    t!("cambiar el valor (se guarda al momento)"),
                )
                .en_barra_si(!se_abre, t!("cambiar"));
                self.una(
                    c,
                    A::Elegir,
                    t!("valor siguiente; en el reproductor, los grupos y las teclas, editarlos"),
                )
                .en_barra_si(se_abre, t!("editar"));
                self.una(c, A::PorDefecto, t!("volver al valor por defecto"))
                    .en_barra(t!("por defecto"));
                return;
            }
        }
        if app.seccion.de_animes() {
            self.de_un_anime(c);
        }
        self.de_la_tabla(c);
    }

    /// Lo que se puede hacer con un anime, esté donde esté. Lo que la sección hace a su manera
    /// ya ha salido con lo suyo.
    fn de_un_anime(&mut self, seccion: C) {
        let app = self.app;
        let hay = app.media_objetivo().is_some();
        let en_lista = app.entrada_objetivo().is_some();
        let servidor = app.tiene_servidor();
        let suya = |a: A| seccion.tiene(a);
        self.juntas(
            C::Anime,
            &[A::EpisodioSiguiente, A::EpisodioAnterior],
            t!("episodio siguiente / anterior"),
        )
        .en_barra_si(en_lista, t!("episodio"));
        self.una(
            C::Anime,
            A::CambiarEstado,
            t!("cambiar estado / añadir a tu lista"),
        )
        .en_barra_si(
            hay,
            if en_lista {
                t!("estado")
            } else {
                t!("añadir")
            },
        );
        self.una(C::Anime, A::Puntuar, t!("puntuar (0-10)"))
            .en_barra_si(en_lista, t!("nota"));
        if !suya(A::Reproducir) {
            self.una(
                C::Anime,
                A::Reproducir,
                t!("reproducir el siguiente episodio"),
            )
            .en_barra_si(en_lista && servidor, t!("reproducir"));
        }
        self.una(
            C::Anime,
            A::GestionarEpisodios,
            t!("gestionar episodios descargados: ver, marcar y borrar"),
        )
        .en_barra_si(hay && servidor, t!("gestionar episodios"));
        if !suya(A::BuscarTorrents) {
            self.una(
                C::Anime,
                A::BuscarTorrents,
                t!("buscar torrents del siguiente episodio"),
            )
            .en_barra_si(hay && servidor, t!("torrents"));
        }
        self.juntas(
            C::Anime,
            &[A::BorrarVistos, A::BorrarAnime],
            t!("borrar del servidor los episodios vistos / el anime entero"),
        );
        self.una(C::Anime, A::AbrirAnilist, t!("abrir en AniList"));
    }

    /// Lo que se puede hacer con la tabla de la sección.
    fn de_la_tabla(&mut self, c: C) {
        // La de buscar no va en la barra: ya se ve en la línea de búsqueda.
        self.una(c, A::Buscar, que_se_busca(self.app));
        if c.tiene(A::EditarBusqueda) {
            self.una(c, A::EditarBusqueda, t!("corregir la búsqueda"));
        }
        if c.tiene(A::Filtros) {
            let que = match self.app.seccion {
                Seccion::Torrents => {
                    t!("filtros de nekoBT: idiomas, vídeo, códec… (nyaa no los tiene)")
                }
                _ => t!("filtros: temporada, año, formato, géneros…"),
            };
            self.una(c, A::Filtros, que).en_barra(t!("filtros"));
        }
        if c.tiene(A::Temporada) {
            self.una(
                c,
                A::Temporada,
                t!("solo lo de esta temporada (otra vez: todo)"),
            );
        }
        if c.tiene(A::Orden) {
            self.una(c, A::Orden, t!("elegir el orden"))
                .en_barra(t!("orden"));
        }
        if c.tiene(A::Grupos) {
            self.una(
                c,
                A::Grupos,
                t!("tus grupos preferidos: salen los primeros"),
            )
            .en_barra(t!("grupos"));
        }
        self.esc(match self.app.seccion {
            Seccion::Lista | Seccion::Buscar => t!("quitar la búsqueda; después, los filtros"),
            Seccion::Biblioteca => t!("quitar la búsqueda; después, las marcas"),
            Seccion::Torrents => {
                t!("dejar de buscar para un anime; después, quitar la búsqueda y los filtros")
            }
            Seccion::Calendario => t!("quitar la búsqueda; después, volver a esta semana"),
            Seccion::Opciones => "".into(),
        });
        match self.app.seccion {
            Seccion::Torrents | Seccion::Buscar => {
                self.una(c, A::Recargar, t!("repetir la búsqueda"))
            }
            Seccion::Lista => self.una(C::Anime, A::Recargar, t!("recargar")),
            _ => self.una(c, A::Recargar, t!("recargar")),
        };
    }
}

/// Las teclas de lo que se ve ahora.
fn teclas(app: &App) -> Vec<Tecla> {
    let mut t = Teclas {
        app,
        teclas: Vec::new(),
    };
    if app.ficha().is_some() {
        t.de_la_ficha();
    } else if !app.falta_servidor() {
        t.de_la_seccion();
    }
    t.teclas
}

// ---------- barra de abajo ----------

/// Lo que se puede hacer ahora: las teclas que quepan, siempre con la ayuda al final. Con una
/// ventana abierta, nada: las suyas van en su marco.
pub(super) fn barra(app: &App, ancho: u16) -> Line<'static> {
    let t = &app.teclado;
    let mut p = Pistas::new(t);
    let o = &app.opciones;
    match &app.modo {
        Modo::Buscando(_) => return al_buscar(app).linea(ancho),
        Modo::Normal => {}
        _ => return Line::default(),
    }
    if app.seccion == Seccion::Opciones && app.ficha().is_none() {
        if o.editando.is_some() {
            return p
                .una(C::Escribiendo, A::Confirmar, t!("aceptar"))
                .esc(t!("cancelar"))
                .linea(ancho);
        }
        if let Some(ed) = &o.teclas {
            if ed.capturando {
                return p.esc(t!("cancelar")).linea(ancho);
            }
            for tecla in teclas(app) {
                if let Some(corto) = tecla.corto {
                    p = p.fija(tecla.principal, corto);
                }
            }
            return p.esc(t!("volver")).linea(ancho);
        }
    }
    // Primero, cómo salir de donde se está.
    if let Some(f) = app.ficha() {
        p = p.esc(t!("volver"));
        if f.hay_anterior() {
            p = p.una(C::Ficha, A::Cerrar, t!("cerrar"));
        }
    } else if let Some(capa) = app.capa() {
        p = p.esc(match capa {
            Capa::Busqueda => t!("quitar la búsqueda"),
            Capa::Filtros => t!("quitar los filtros"),
            Capa::Marcas => t!("desmarcar"),
            Capa::Objetivo => t!("quitar el anime"),
            Capa::Semana => t!("volver a esta semana"),
        });
    }
    p = p.una(C::Global, A::SeccionSiguiente, t!("sección"));
    for tecla in teclas(app) {
        if let Some(corto) = tecla.corto {
            p = p.fija(tecla.principal, corto);
        }
    }
    p.una(C::Global, A::Ayuda, t!("ayuda")).linea(ancho)
}

/// Mientras se escribe en la línea de búsqueda.
fn al_buscar(app: &App) -> Pistas<'_> {
    let aceptar = match app.seccion {
        Seccion::Torrents => t!("buscar"),
        _ => t!("aceptar"),
    };
    let mut p = Pistas::new(&app.teclado)
        .una(C::Escribiendo, A::Confirmar, aceptar)
        .juntas(C::Escribiendo, &[A::Subir, A::Bajar], t!("moverse"));
    // Con lo de antes seleccionado, lo que se escriba lo sustituye.
    if app.consulta().is_some_and(Campo::seleccionado) {
        p = p.juntas(
            C::Campo,
            &[A::CursorIzquierda, A::CursorDerecha],
            t!("corregir"),
        );
    }
    p.esc(t!("cancelar"))
}

// ---------- ayuda ----------

/// Un apartado de la ayuda: su título y, en cada fila, una tecla (o una marca) y lo que es.
type Apartado = (String, Vec<(Span<'static>, Cow<'static, str>)>);

/// Lo que se puede hacer en lo que se ve y lo que significan sus colores y marcas.
fn apartados(app: &App) -> Vec<Apartado> {
    let t = &app.teclado;
    let tecla = |teclas: String| Span::raw(teclas).fg(ACENTO).bold();
    let en_ficha = app.ficha().is_some();
    let c = app.seccion.contexto();
    let nombre = if en_ficha {
        t!("Ficha")
    } else {
        app.seccion.nombre()
    };
    let filas = teclas(app);
    let mut v: Vec<Apartado> = Vec::new();
    if !filas.is_empty() {
        let filas = filas.into_iter().map(|x| (tecla(x.teclas), x.que));
        v.push((nombre.into(), filas.collect()));
    }
    let con_tabla = !en_ficha && !app.falta_servidor() && app.consulta().is_some();
    if con_tabla && c.tiene(A::Filtros) {
        let filtros = t.texto(c, A::Filtros);
        // Los de Torrents no tienen géneros ni temporada.
        let de_anime = c.tiene(A::Temporada);
        let mut filas = vec![(
            tecla(t.texto(C::Filtros, A::Abrir)),
            if de_anime {
                t!("cambiar el elegido; en géneros y etiquetas: con él ✓, sin él ✗ o nada")
            } else {
                t!("cambiar el elegido")
            },
        )];
        if de_anime {
            filas.push((
                tecla("0-9".into()),
                t!(
                    "escribir el año, los episodios o la nota: 12, 14-26, 24+ (24 o más) o -13 \
                     (hasta 13)"
                ),
            ));
        }
        filas.push((
            tecla(t.principales(C::Filtros, &[A::Quitar, A::QuitarTodas])),
            t!("quitar el elegido / todos"),
        ));
        if de_anime {
            filas.push((
                tecla(t.texto(C::Filtros, A::Temporada)),
                t!("la temporada actual"),
            ));
        }
        filas.push((tecla("Esc".into()), t!("cerrar el panel y aplicarlos")));
        v.push((t!("Filtros (%{tecla})", tecla = filtros).into(), filas));
    }
    if con_tabla {
        let mover = [A::CursorIzquierda, A::CursorDerecha];
        let borrar = [A::BorrarPalabra, A::BorrarHastaInicio];
        v.push((
            t!("Al buscar").into(),
            vec![
                (
                    tecla(t.juntas(C::Campo, &mover)),
                    t!("corregir lo de antes (si se escribe, es una búsqueda nueva)"),
                ),
                (
                    tecla(t.juntas(C::Escribiendo, &[A::Subir, A::Bajar])),
                    t!("moverse por la tabla sin dejar de escribir"),
                ),
                (
                    tecla(t.principales(C::Campo, &borrar)),
                    t!("borrar la palabra / todo lo de delante"),
                ),
                (
                    tecla(t.texto(C::Escribiendo, A::Confirmar)),
                    match app.seccion {
                        Seccion::Torrents => t!("buscar"),
                        _ => t!("quedarse con lo encontrado"),
                    },
                ),
                (tecla("Esc".into()), t!("dejarlo todo como estaba")),
            ],
        ));
    }
    // Con la ficha o el editor de teclas abiertos, la de salir los cierra.
    let mut salir = vec!["Ctrl+C".to_string()];
    if !en_ficha && app.opciones.teclas.is_none() && t.texto(c, A::Salir) != SIN_TECLA {
        salir.insert(0, t.todas(c, A::Salir));
    }
    let secciones = [
        A::IrLista,
        A::IrBiblioteca,
        A::IrTorrents,
        A::IrBuscar,
        A::IrCalendario,
        A::IrOpciones,
    ];
    v.push((
        t!("En todas las secciones").into(),
        vec![
            (
                tecla(t.juntas(C::Global, &[A::SeccionSiguiente, A::SeccionAnterior])),
                t!("sección siguiente / anterior"),
            ),
            (
                tecla(t.principales(C::Global, &secciones)),
                t!("ir a cada sección"),
            ),
            (
                tecla(t.todas(C::Global, A::Deshacer)),
                t!("deshacer el último cambio de episodio, estado o nota"),
            ),
            (
                tecla(salir.join("  ")),
                t!("salir (si está guardando, Ctrl+C otra vez para no esperar)"),
            ),
        ],
    ));
    if con_tabla {
        v.push((t!("Colores y marcas").into(), marcas(app)));
    }
    v
}

/// Ventana de ayuda de lo que se ve ahora. Si no cabe, se puede mover: `scroll` es la primera
/// línea que se ve.
pub(super) fn dibujar_ayuda(f: &mut Frame, app: &App, scroll: &mut u16) {
    let apartados = apartados(app);
    // La primera columna, tan ancha como la tecla más larga o, en una terminal estrecha, solo
    // una parte: las que no quepan van en su propia línea.
    let interior = usize::from(f.area().width).saturating_sub(4);
    let columna = apartados
        .iter()
        .flat_map(|(_, filas)| filas)
        .map(|(tecla, _)| tecla.width())
        .max()
        .unwrap_or(0);
    let columna = if interior < 2 * columna {
        interior / 3
    } else {
        columna
    };
    // Lo que hace cada una, en las columnas que quedan: detrás de la tecla y un hueco. Con un
    // mínimo, aunque se corte.
    let sangria = 2 + columna + 2;
    let libre = interior.saturating_sub(sangria).max(12);
    let mut lineas: Vec<Line> = Vec::new();
    for (titulo, filas) in apartados {
        if !lineas.is_empty() {
            lineas.push(Line::default());
        }
        lineas.push(Line::from(titulo).fg(ACENTO).bold());
        for (tecla, que) in filas {
            let mut que = en_lineas(&que, libre).into_iter().map(Span::raw);
            let mut linea = Line::from(vec![Span::raw("  "), tecla]);
            if let Some(hueco) = (sangria - 2).checked_sub(linea.width()) {
                linea.push_span(" ".repeat(hueco + 2));
                linea.push_span(que.next().unwrap_or_default());
            }
            lineas.push(linea);
            let sangria = Span::raw(" ".repeat(sangria));
            lineas.extend(que.map(|resto| Line::from(vec![sangria.clone(), resto])));
        }
    }
    let ancho = lineas.iter().map(Line::width).max().unwrap_or(0) as u16 + 4;
    let ancho = ancho.min(f.area().width);
    let alto = lineas.len() as u16 + 2;
    let area = centrado(f.area(), ancho, alto);
    let maximo = alto - area.height;
    *scroll = (*scroll).min(maximo);
    let mut pistas = Pistas::new(&app.teclado);
    if maximo > 0 {
        pistas = pistas.juntas(C::Movimiento, &[A::Subir, A::Bajar], t!("moverse"));
    }
    let marco = ventana(t!(" Ayuda "), pistas.esc(t!("cerrar")), area.width)
        .padding(Padding::horizontal(1));
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lineas).scroll((*scroll, 0)).block(marco),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::super::super::app::pruebas::{
        app_con, config_con_servidor, entrada, pantalla, pulsar,
    };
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
                assert!(t.trim_end().ends_with("? ayuda"), "«{t}»");
            }
        }
        // Con sitio, se ven más teclas.
        app.seccion = Seccion::Torrents;
        assert!(texto(&barra(&app, 200)).contains("P grupos"));
        assert!(!texto(&barra(&app, 40)).contains("P grupos"));
    }

    #[tokio::test]
    async fn la_barra_dice_lo_que_hace_esc() {
        let mut app = app_con(config_con_servidor());
        app.mi_lista.entradas = vec![entrada(1, "Uno")];
        let t = |app: &App| texto(&barra(app, 100));
        assert!(!t(&app).contains("Esc"), "{}", t(&app));
        // Escribiendo: lo de la búsqueda, y Esc para dejarlo.
        pulsar(&mut app, KeyCode::Char('/'));
        assert_eq!(t(&app), " Intro aceptar · ↑/↓ moverse · Esc cancelar ");
        pulsar(&mut app, KeyCode::Char('u'));
        pulsar(&mut app, KeyCode::Enter);
        assert!(t(&app).starts_with(" Esc quitar la búsqueda · Tab sección"));
        // Con lo de antes seleccionado se puede corregir.
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(t(&app).contains("←/→ corregir"), "{}", t(&app));
        pulsar(&mut app, KeyCode::Esc);
        // Con una ventana abierta, sus teclas van en su marco.
        pulsar(&mut app, KeyCode::Char('o'));
        assert_eq!(t(&app), "");
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Enter);
        assert!(t(&app).starts_with(" Esc volver · Tab sección"));
    }

    #[test]
    fn la_ayuda_es_de_la_seccion() {
        let mut app = app_con(config_con_servidor());
        app.mi_lista.entradas = vec![entrada(1, "Uno")];
        pulsar(&mut app, KeyCode::Char('?'));
        let p = pantalla(&mut app, 120, 60);
        assert!(p.contains("emitido sin ver"), "{p}");
        assert!(!p.contains("grupos preferidos"), "{p}");
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::F(3));
        pulsar(&mut app, KeyCode::Char('?'));
        let p = pantalla(&mut app, 120, 60);
        assert!(p.contains("grupos preferidos"), "{p}");
        assert!(!p.contains("emitido sin ver"), "{p}");
    }

    #[test]
    fn la_ayuda_no_se_corta_por_la_derecha() {
        let mut app = app_con(config_con_servidor());
        pulsar(&mut app, KeyCode::F(3));
        pulsar(&mut app, KeyCode::Char('?'));
        for ancho in [60, 80, 120] {
            let p = pantalla(&mut app, ancho, 200);
            let texto = p.replace(['"', '│', '\n'], " ");
            let texto: Vec<&str> = texto.split_whitespace().collect();
            let texto = texto.join(" ");
            for que in [
                "volver a comprobar los subtítulos (si hace falta, en el vídeo)",
                "dejar de buscar para un anime; después, quitar la búsqueda",
                "salir (si está guardando, Ctrl+C otra vez para no esperar)",
            ] {
                assert!(texto.contains(que), "{ancho}: falta «{que}»\n{p}");
            }
        }
    }

    #[test]
    fn la_ayuda_se_mueve_si_no_cabe() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::Char('?'));
        let p = pantalla(&mut app, 100, 20);
        assert!(p.contains("cambiar de pestaña") && !p.contains("sin guardar"));
        assert!(p.contains("moverse · Esc cerrar"), "{p}");
        // Hasta el final y vuelta al principio.
        pulsar(&mut app, KeyCode::End);
        let p = pantalla(&mut app, 100, 20);
        assert!(!p.contains("cambiar de pestaña") && p.contains("sin guardar"));
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Home);
        let p = pantalla(&mut app, 100, 20);
        assert!(p.contains("cambiar de pestaña"), "{p}");
        // Cualquier otra tecla la cierra.
        pulsar(&mut app, KeyCode::Char('?'));
        assert!(matches!(app.modo, Modo::Normal));
    }
}
