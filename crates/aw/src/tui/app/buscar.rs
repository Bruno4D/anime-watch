//! Sección «Buscar»: explorar anime en AniList (texto y filtros), ver su ficha y añadirlo a
//! tu lista.

use aw_comun::anilist::{Catalogo, Filtros, OrdenBusqueda, PaginaBusqueda, Temporada};

use super::*;

/// Espera desde la última pulsación antes de buscar (búsqueda mientras se escribe).
const ESPERA_BUSQUEDA: Duration = Duration::from_millis(400);
/// Resultados por página.
const POR_PAGINA: u32 = 30;
/// Filas antes del final a las que se pide la página siguiente.
const MARGEN_PAGINA: usize = 5;

const FORMATOS: [&str; 7] = ["TV", "TV_SHORT", "MOVIE", "OVA", "ONA", "SPECIAL", "MUSIC"];
const EMISIONES: [&str; 5] = [
    "RELEASING",
    "NOT_YET_RELEASED",
    "FINISHED",
    "HIATUS",
    "CANCELLED",
];

#[derive(Default)]
pub struct VistaBuscar {
    pub consulta: Campo,
    pub editando: bool,
    /// Filtros elegidos (sin el texto, que está en `consulta`).
    pub filtros: Filtros,
    pub resultados: Vec<ResultadoBusqueda>,
    pub tabla: TableState,
    pub buscando: bool,
    pub error: Option<String>,
    pub hay_mas: bool,
    /// Géneros y etiquetas de AniList (se piden al abrir su selector).
    pub catalogo: Option<Carga<Catalogo>>,
    /// Última búsqueda lanzada y su última página pedida.
    buscado: Option<Filtros>,
    pagina: u32,
    peticion: u64,
    buscar_en: Option<Instant>,
}

impl VistaBuscar {
    pub fn seleccionado(&self) -> Option<&ResultadoBusqueda> {
        self.resultados.get(self.tabla.selected()?)
    }
}

/// Filas del panel de filtros.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilaFiltro {
    Orden,
    Temporada,
    Año,
    Formato,
    Emision,
    Generos,
    Etiquetas,
    OcultarEnLista,
}

impl FilaFiltro {
    pub const TODAS: [FilaFiltro; 8] = [
        FilaFiltro::Orden,
        FilaFiltro::Temporada,
        FilaFiltro::Año,
        FilaFiltro::Formato,
        FilaFiltro::Emision,
        FilaFiltro::Generos,
        FilaFiltro::Etiquetas,
        FilaFiltro::OcultarEnLista,
    ];
}

/// Panel de filtros abierto: se aplica al cerrarlo.
pub struct EditorFiltros {
    pub filtros: Filtros,
    pub lista: ListState,
    pub selector: Option<Selector>,
}

impl EditorFiltros {
    pub fn fila(&self) -> FilaFiltro {
        FilaFiltro::TODAS[self.lista.selected().unwrap_or(0)]
    }
}

/// Lista para elegir géneros o etiquetas, filtrable escribiendo.
pub struct Selector {
    pub etiquetas: bool,
    pub filtro: Campo,
    pub lista: ListState,
}

/// Una opción del selector: valor que se manda a AniList, texto y categoría.
pub struct Opcion {
    pub valor: String,
    pub texto: String,
    pub categoria: Option<String>,
}

/// Lo que se sabe de un anime, esté o no en tu lista.
pub(super) struct DatosAnime {
    pub titulo: String,
    pub romaji: Option<String>,
    pub episodios: Option<u32>,
}

/// Siguiente (o anterior) valor de una lista de opciones, pasando por «cualquiera» (`None`).
fn ciclar<T: Copy + PartialEq>(actual: Option<T>, opciones: &[T], delta: isize) -> Option<T> {
    let n = opciones.len() as isize + 1;
    let pos = actual
        .and_then(|a| opciones.iter().position(|o| *o == a))
        .map_or(0, |p| p as isize + 1);
    let nueva = (pos + delta).rem_euclid(n);
    (nueva > 0).then(|| opciones[nueva as usize - 1])
}

fn cambiar_fila(f: &mut Filtros, fila: FilaFiltro, delta: isize) {
    match fila {
        FilaFiltro::Orden => {
            let todos = OrdenBusqueda::TODOS;
            let pos = todos.iter().position(|&o| o == f.orden).unwrap_or(0) as isize;
            f.orden = todos[(pos + delta).rem_euclid(todos.len() as isize) as usize];
        }
        FilaFiltro::Temporada => {
            f.temporada = ciclar(f.temporada, &Temporada::TODAS, delta);
            // Una temporada sin año no dice mucho: el año en curso.
            if f.temporada.is_some() && f.año.is_none() {
                f.año = Some(Temporada::actual().1);
            }
        }
        FilaFiltro::Año => {
            f.año = Some(match f.año {
                Some(a) => a + delta as i32,
                None => Temporada::actual().1,
            })
        }
        FilaFiltro::Formato => {
            f.formato = ciclar(f.formato.as_deref(), &FORMATOS, delta).map(String::from)
        }
        FilaFiltro::Emision => {
            f.emision = ciclar(f.emision.as_deref(), &EMISIONES, delta).map(String::from)
        }
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista = !f.ocultar_en_lista,
        FilaFiltro::Generos | FilaFiltro::Etiquetas => {}
    }
}

fn quitar_fila(f: &mut Filtros, fila: FilaFiltro) {
    match fila {
        FilaFiltro::Orden => f.orden = OrdenBusqueda::default(),
        FilaFiltro::Temporada => f.temporada = None,
        FilaFiltro::Año => f.año = None,
        FilaFiltro::Formato => f.formato = None,
        FilaFiltro::Emision => f.emision = None,
        FilaFiltro::Generos => f.generos.clear(),
        FilaFiltro::Etiquetas => f.etiquetas.clear(),
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista = false,
    }
}

impl App {
    /// Al entrar en la sección sin haber buscado nada: se puede escribir directamente y,
    /// mientras, se ve lo que está en tendencia.
    pub(super) fn entrar_en_buscar(&mut self) {
        let b = &mut self.buscar;
        if b.consulta.is_empty() && b.resultados.is_empty() && self.ficha_buscar.is_none() {
            b.editando = true;
            if b.buscado.is_none() {
                b.buscar_en = Some(Instant::now());
            }
        }
    }

    /// Búsqueda completa: el texto escrito y los filtros.
    fn filtros_actuales(&self) -> Filtros {
        Filtros {
            texto: self.buscar.consulta.trim().to_string(),
            ..self.buscar.filtros.clone()
        }
    }

    fn lanzar_busqueda(&mut self) {
        self.buscar.buscar_en = None;
        let f = self.filtros_actuales();
        let b = &self.buscar;
        if b.buscado.as_ref() == Some(&f) && (b.buscando || b.error.is_none()) {
            return;
        }
        self.pedir_pagina(f, 1);
    }

    /// Pide la página siguiente de la búsqueda actual, si la hay.
    fn cargar_mas(&mut self) {
        let b = &self.buscar;
        if !b.hay_mas || b.buscando || b.error.is_some() {
            return;
        }
        if let Some(f) = b.buscado.clone() {
            self.pedir_pagina(f, b.pagina + 1);
        }
    }

    fn pedir_pagina(&mut self, f: Filtros, pagina: u32) {
        self.busquedas += 1;
        let n = self.busquedas;
        let b = &mut self.buscar;
        b.peticion = n;
        b.pagina = pagina;
        b.buscando = true;
        b.error = None;
        b.buscado = Some(f.clone());
        let (cliente, tx) = (self.cliente.clone(), self.tx.clone());
        tokio::spawn(async move {
            let r = cliente
                .explorar(&f, pagina, POR_PAGINA)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Busqueda(n, pagina, r));
        });
    }

    pub(super) fn busqueda_recibida(
        &mut self,
        n: u64,
        pagina: u32,
        r: Result<PaginaBusqueda, String>,
    ) {
        let b = &mut self.buscar;
        // Solo la respuesta de la última petición.
        if n != b.peticion {
            return;
        }
        b.buscando = false;
        match r {
            Ok(p) if pagina <= 1 => {
                b.resultados = p.resultados;
                b.hay_mas = p.hay_mas;
                b.tabla.select((!b.resultados.is_empty()).then_some(0));
                *b.tabla.offset_mut() = 0;
            }
            Ok(p) => {
                // AniList puede repetir alguno entre páginas si cambia el orden entretanto.
                let ids: HashSet<u64> = b.resultados.iter().map(|r| r.id).collect();
                b.resultados
                    .extend(p.resultados.into_iter().filter(|r| !ids.contains(&r.id)));
                b.hay_mas = p.hay_mas;
            }
            Err(e) => {
                if pagina > 1 {
                    // Que «r» o moverse no la vuelva a pedir sin parar.
                    b.pagina -= 1;
                }
                b.error = Some(e);
            }
        }
    }

    pub(super) fn tick_buscar(&mut self, ahora: Instant) {
        if self.buscar.buscar_en.is_some_and(|t| t <= ahora) {
            self.lanzar_busqueda();
        }
    }

    fn pedir_catalogo(&mut self) {
        if matches!(
            self.buscar.catalogo,
            Some(Carga::Lista(_) | Carga::Cargando)
        ) {
            return;
        }
        self.buscar.catalogo = Some(Carga::Cargando);
        let (cliente, tx) = (self.cliente.clone(), self.tx.clone());
        tokio::spawn(async move {
            let r = cliente.catalogo().await.map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Catalogo(r));
        });
    }

    pub(super) fn catalogo_recibido(&mut self, r: Result<Catalogo, String>) {
        self.buscar.catalogo = Some(match r {
            Ok(c) => Carga::Lista(c),
            Err(e) => Carga::Error(e),
        });
    }

    /// Opciones del selector de géneros o etiquetas que coinciden con lo escrito.
    pub fn opciones_selector(&self, s: &Selector) -> Vec<Opcion> {
        let Some(Carga::Lista(c)) = &self.buscar.catalogo else {
            return vec![];
        };
        let filtro = s.filtro.trim().to_lowercase();
        let coincide = |t: &str| filtro.is_empty() || t.to_lowercase().contains(&filtro);
        if s.etiquetas {
            c.etiquetas
                .iter()
                .filter(|e| !e.adulta && coincide(&e.name))
                .map(|e| Opcion {
                    valor: e.name.clone(),
                    texto: e.name.clone(),
                    categoria: e.category.clone(),
                })
                .collect()
        } else {
            // Se muestran en castellano, pero se puede buscar por los dos nombres.
            c.generos
                .iter()
                .filter(|g| coincide(g) || coincide(crate::textos::genero(g)))
                .map(|g| Opcion {
                    valor: g.clone(),
                    texto: crate::textos::genero(g).to_string(),
                    categoria: None,
                })
                .collect()
        }
    }

    /// Abre el panel de filtros en esa fila.
    fn abrir_filtros(&mut self, fila: FilaFiltro) {
        let pos = FilaFiltro::TODAS.iter().position(|&f| f == fila);
        self.modo = Modo::Filtros(Box::new(EditorFiltros {
            filtros: self.buscar.filtros.clone(),
            lista: ListState::default().with_selected(pos),
            selector: None,
        }));
    }

    pub(super) fn tecla_filtros(&mut self, t: KeyEvent, mut ed: Box<EditorFiltros>) {
        if ed.selector.is_some() {
            self.tecla_selector(t, &mut ed);
            self.modo = Modo::Filtros(ed);
            return;
        }
        let n = FilaFiltro::TODAS.len();
        let fila = ed.fila();
        match t.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('f') => {
                // Cerrar aplica los cambios.
                if ed.filtros != self.buscar.filtros {
                    self.buscar.filtros = ed.filtros;
                    self.lanzar_busqueda();
                }
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => ed
                .lista
                .select(Some((ed.lista.selected().unwrap_or(0) + 1) % n)),
            KeyCode::Up | KeyCode::Char('k') => ed
                .lista
                .select(Some((ed.lista.selected().unwrap_or(0) + n - 1) % n)),
            KeyCode::Right | KeyCode::Char('l') => cambiar_fila(&mut ed.filtros, fila, 1),
            KeyCode::Left | KeyCode::Char('h') => cambiar_fila(&mut ed.filtros, fila, -1),
            KeyCode::Enter | KeyCode::Char(' ') => match fila {
                FilaFiltro::Generos | FilaFiltro::Etiquetas => {
                    ed.selector = Some(Selector {
                        etiquetas: fila == FilaFiltro::Etiquetas,
                        filtro: Campo::default(),
                        lista: ListState::default().with_selected(Some(0)),
                    });
                    self.pedir_catalogo();
                }
                _ => cambiar_fila(&mut ed.filtros, fila, 1),
            },
            KeyCode::Char('t') => {
                let (temporada, año) = Temporada::actual();
                ed.filtros.temporada = Some(temporada);
                ed.filtros.año = Some(año);
            }
            KeyCode::Char('x') | KeyCode::Delete | KeyCode::Backspace => {
                quitar_fila(&mut ed.filtros, fila)
            }
            KeyCode::Char('X') => {
                ed.filtros = Filtros {
                    orden: ed.filtros.orden,
                    ..Default::default()
                }
            }
            _ => {}
        }
        self.modo = Modo::Filtros(ed);
    }

    fn tecla_selector(&mut self, t: KeyEvent, ed: &mut EditorFiltros) {
        let Some(s) = ed.selector.as_mut() else {
            return;
        };
        let opciones = self.opciones_selector(s);
        let n = opciones.len();
        let actual = s.lista.selected().unwrap_or(0);
        match t.code {
            KeyCode::Esc => ed.selector = None,
            KeyCode::Down => s.lista.select(Some((actual + 1).min(n.saturating_sub(1)))),
            KeyCode::Up => s.lista.select(Some(actual.saturating_sub(1))),
            KeyCode::PageDown => s.lista.select(Some((actual + 10).min(n.saturating_sub(1)))),
            KeyCode::PageUp => s.lista.select(Some(actual.saturating_sub(10))),
            KeyCode::Enter => {
                let Some(o) = opciones.get(actual) else {
                    return;
                };
                let elegidos = if s.etiquetas {
                    &mut ed.filtros.etiquetas
                } else {
                    &mut ed.filtros.generos
                };
                match elegidos.iter().position(|v| *v == o.valor) {
                    Some(i) => {
                        elegidos.remove(i);
                    }
                    None => elegidos.push(o.valor.clone()),
                }
            }
            _ => {
                if s.filtro.tecla(&t) == Edicion::Cambiado {
                    s.lista.select(Some(0));
                    *s.lista.offset_mut() = 0;
                }
            }
        }
    }

    /// Título, romaji y episodios de un anime: de tu lista, de su ficha o de los resultados.
    pub(super) fn datos_anime(&self, media_id: u64) -> Option<DatosAnime> {
        if let Some(e) = self.entrada(media_id) {
            let t = &e.media.titulo;
            return Some(DatosAnime {
                titulo: t.preferido.clone(),
                romaji: t.romaji.clone(),
                episodios: e.media.episodios,
            });
        }
        if let Some(Carga::Lista(f)) = self.fichas.get(&media_id) {
            return Some(DatosAnime {
                titulo: f.titulo.preferido.clone(),
                romaji: f.titulo.romaji.clone(),
                episodios: f.episodes,
            });
        }
        let r = self.buscar.resultados.iter().find(|r| r.id == media_id)?;
        Some(DatosAnime {
            titulo: r.titulo.preferido.clone(),
            romaji: r.titulo.romaji.clone(),
            episodios: r.episodes,
        })
    }

    /// Añade a tu lista el anime de la ficha o el resultado seleccionado, con ese estado.
    pub(super) fn añadir_a_lista(&mut self, estado: Estado) {
        let Some(id) = self.media_objetivo() else {
            return;
        };
        let datos = self.datos_anime(id);
        let mut cambios = Cambios {
            estado: Some(estado),
            ..Default::default()
        };
        // Igual que en la web de AniList: completar pone el progreso al total.
        if estado == Estado::Completed
            && let Some(total) = datos.as_ref().and_then(|d| d.episodios)
        {
            cambios.progreso = Some(total);
        }
        // La entrada aparece en la lista cuando AniList confirma el cambio (ver `guardado_ok`).
        self.encolar(id, cambios);
        let titulo = datos.map_or_else(|| format!("anime {id}"), |d| d.titulo);
        self.avisar(format!(
            "«{titulo}» se añade a tu lista: {}",
            estado.nombre()
        ));
    }

    fn mover_buscar(&mut self, delta: isize) {
        let n = self.buscar.resultados.len();
        if let Some(pos) = mover(&mut self.buscar.tabla, n, delta)
            && pos + MARGEN_PAGINA >= n
        {
            self.cargar_mas();
        }
    }

    pub(super) fn tecla_buscar(&mut self, t: KeyEvent) {
        if self.buscar.editando {
            match t.code {
                KeyCode::Enter => {
                    self.buscar.editando = false;
                    self.lanzar_busqueda();
                }
                KeyCode::Esc => self.buscar.editando = false,
                // Moverse por los resultados sin dejar de escribir.
                KeyCode::Down | KeyCode::Up | KeyCode::PageDown | KeyCode::PageUp => {
                    if let Some(d) = desplazamiento(&t) {
                        self.mover_buscar(d);
                    }
                }
                _ => {
                    if self.buscar.consulta.tecla(&t) == Edicion::Cambiado {
                        self.buscar.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                    }
                }
            }
            return;
        }
        if self.tecla_entrada(t) {
            return;
        }
        match t.code {
            KeyCode::Char('q') | KeyCode::Esc => self.salir(),
            KeyCode::Char('/') => self.buscar.editando = true,
            KeyCode::Char('f') => self.abrir_filtros(FilaFiltro::Orden),
            KeyCode::Char('o') => self.abrir_filtros(FilaFiltro::Orden),
            KeyCode::Char('t') => self.abrir_filtros(FilaFiltro::Temporada),
            _ if let Some(d) = desplazamiento(&t) => self.mover_buscar(d),
            KeyCode::Enter | KeyCode::Char('i') => {
                if let Some(id) = self.buscar.seleccionado().map(|r| r.id) {
                    self.abrir_ficha(id);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, entrada, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::{EtiquetaCatalogo, Titulo};

    fn resultado(id: u64, titulo: &str) -> ResultadoBusqueda {
        ResultadoBusqueda {
            id,
            titulo: Titulo {
                preferido: titulo.into(),
                romaji: Some(titulo.into()),
                english: Some(format!("{titulo} (EN)")),
                native: None,
            },
            synonyms: vec![],
            format: Some("TV".into()),
            episodes: Some(12),
            season_year: Some(2025),
            status: Some("FINISHED".into()),
            nota_media: Some(83),
        }
    }

    fn pagina(rs: Vec<ResultadoBusqueda>, hay_mas: bool) -> PaginaBusqueda {
        PaginaBusqueda {
            resultados: rs,
            hay_mas,
        }
    }

    /// Recibe la respuesta a la última petición.
    fn responder(app: &mut App, p: PaginaBusqueda) {
        let (n, pag) = (app.buscar.peticion, app.buscar.pagina);
        app.recibir(Mensaje::Busqueda(n, pag, Ok(p)));
    }

    /// App en la sección Buscar con dos resultados (el segundo ya en tu lista).
    fn app() -> App {
        let mut app = app_con(Config::default());
        app.entradas = vec![entrada(2, "Dos")];
        pulsar(&mut app, KeyCode::F(4));
        for c in "algo".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        pulsar(&mut app, KeyCode::Enter);
        responder(
            &mut app,
            pagina(vec![resultado(1, "Uno"), resultado(2, "Dos")], false),
        );
        app
    }

    #[tokio::test]
    async fn buscar_y_ver_resultados() {
        let mut app = app();
        assert!(app.seccion == Seccion::Buscar);
        assert!(!app.buscar.editando);
        assert_eq!(app.buscar.consulta, "algo");
        assert_eq!(app.buscar.tabla.selected(), Some(0));
        let p = pantalla(&mut app, 120, 30);
        for texto in ["AniList:", "Uno", "Dos", "83%", "Viendo", "Uno (EN)"] {
            assert!(p.contains(texto), "falta «{texto}»:\n{p}");
        }
        // Una respuesta antigua no pisa la última.
        app.recibir(Mensaje::Busqueda(0, 1, Ok(pagina(vec![], false))));
        assert_eq!(app.buscar.resultados.len(), 2);
    }

    #[tokio::test]
    async fn al_entrar_se_ve_la_tendencia() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        assert!(app.buscar.editando);
        app.tick();
        assert!(app.buscar.buscando);
        assert_eq!(app.buscar.buscado, Some(Filtros::default()));
        // Volver a entrar no repite la búsqueda.
        responder(&mut app, pagina(vec![resultado(1, "Uno")], false));
        let n = app.buscar.peticion;
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::F(1));
        pulsar(&mut app, KeyCode::F(4));
        app.tick();
        assert_eq!(app.buscar.peticion, n);
    }

    #[tokio::test]
    async fn mas_resultados_al_llegar_al_final() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        app.tick();
        let primeros: Vec<_> = (1..=10).map(|i| resultado(i, "x")).collect();
        responder(&mut app, pagina(primeros, true));
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Char('j'));
        assert!(!app.buscar.buscando, "aún lejos del final");
        pulsar(&mut app, KeyCode::Char('G'));
        assert!(app.buscar.buscando);
        assert_eq!(app.buscar.pagina, 2);
        // Llega la página 2 (con un repetido) y se añade.
        let segundos: Vec<_> = (10..=15).map(|i| resultado(i, "x")).collect();
        responder(&mut app, pagina(segundos, false));
        assert_eq!(app.buscar.resultados.len(), 15);
        assert_eq!(app.buscar.tabla.selected(), Some(9));
        // No hay más: no se pide nada.
        let n = app.buscar.peticion;
        pulsar(&mut app, KeyCode::Char('G'));
        assert_eq!(app.buscar.peticion, n);
    }

    #[tokio::test]
    async fn panel_de_filtros() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('f'));
        assert!(matches!(app.modo, Modo::Filtros(_)));
        // Orden: → tendencia.
        pulsar(&mut app, KeyCode::Right);
        // Temporada: → invierno (y el año en curso).
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Right);
        // Formato: ← la última opción (música).
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Left);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Filtros"), "{p}");
        assert!(p.contains("Invierno"), "{p}");
        // Aún no se ha aplicado.
        assert_eq!(app.buscar.filtros, Filtros::default());

        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        let f = &app.buscar.filtros;
        assert_eq!(f.orden, OrdenBusqueda::Tendencia);
        assert_eq!(f.temporada, Some(Temporada::Winter));
        assert_eq!(f.año, Some(Temporada::actual().1));
        assert_eq!(f.formato.as_deref(), Some("MUSIC"));
        // Se busca otra vez, con el texto y los filtros.
        assert!(app.buscar.buscando);
        let buscado = app.buscar.buscado.as_ref().unwrap();
        assert_eq!(buscado.texto, "algo");
        assert_eq!(buscado.formato.as_deref(), Some("MUSIC"));
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("tendencia · Invierno"), "{p}");

        // «X» quita todos menos el orden; «x», la fila elegida (el orden).
        pulsar(&mut app, KeyCode::Char('f'));
        pulsar(&mut app, KeyCode::Char('X'));
        pulsar(&mut app, KeyCode::Char('x'));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.buscar.filtros, Filtros::default());
    }

    #[tokio::test]
    async fn elegir_generos_y_etiquetas() {
        let mut app = app();
        app.buscar.catalogo = Some(Carga::Lista(Catalogo {
            generos: vec!["Action".into(), "Comedy".into(), "Romance".into()],
            etiquetas: vec![
                EtiquetaCatalogo {
                    name: "Isekai".into(),
                    category: Some("Theme-Fantasy".into()),
                    adulta: false,
                },
                EtiquetaCatalogo {
                    name: "Adulta".into(),
                    category: None,
                    adulta: true,
                },
            ],
        }));
        pulsar(&mut app, KeyCode::Char('f'));
        for _ in 0..5 {
            pulsar(&mut app, KeyCode::Down);
        }
        // Géneros: Intro abre el selector; se filtra en castellano.
        pulsar(&mut app, KeyCode::Enter);
        for c in "comedia".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Comedia") && !p.contains("Romance"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        // Etiquetas: sin las de adultos.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        let opciones = app.opciones_selector(ed.selector.as_ref().unwrap());
        assert_eq!(opciones.len(), 1);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.buscar.filtros.generos, ["Comedy"]);
        assert_eq!(app.buscar.filtros.etiquetas, ["Isekai"]);
    }

    #[tokio::test]
    async fn añadir_a_tu_lista() {
        let mut app = app();
        // «e» sobre un anime que no está en tu lista: menú con «Pendiente» elegido.
        pulsar(&mut app, KeyCode::Char('e'));
        let Modo::Estado(menu) = &app.modo else {
            panic!("debería abrir el menú de estado")
        };
        assert_eq!(Estado::TODOS[menu.selected().unwrap()], Estado::Planning);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Añadir a tu lista"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.sin_guardar(1));
        assert!(app.entrada(1).is_none());

        // Cuando AniList confirma, aparece en la lista.
        let mut nueva = entrada(1, "Uno");
        nueva.estado = Estado::Planning;
        app.enviando += 1;
        app.pendientes.clear();
        app.recibir(Mensaje::Guardado(
            1,
            Cambios::default(),
            Box::new(Ok(nueva)),
        ));
        assert_eq!(app.entrada(1).map(|e| e.estado), Some(Estado::Planning));
    }

    #[tokio::test]
    async fn ficha_desde_buscar() {
        let mut app = app();
        // Ya «cargando»: no se pide a AniList.
        app.fichas.insert(2, Carga::Cargando);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.ficha().map(|f| f.media_id), Some(2));
        // Cada sección tiene su ficha.
        app.seccion = Seccion::Lista;
        assert!(app.ficha().is_none());
        app.seccion = Seccion::Buscar;
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.ficha().is_none());
        assert!(!app.saliendo());
    }

    #[test]
    fn escribir_no_activa_atajos() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        assert!(app.buscar.editando);
        pulsar(&mut app, KeyCode::Char('q'));
        pulsar(&mut app, KeyCode::Char('f'));
        assert_eq!(app.buscar.consulta, "qf");
        assert!(!app.saliendo());
        assert!(matches!(app.modo, Modo::Normal));
        // Esc deja de escribir; «/» vuelve a la búsqueda.
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.buscar.editando);
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(app.buscar.editando);
    }

    #[test]
    fn ciclar_pasa_por_cualquiera() {
        let o = ["A", "B"];
        assert_eq!(ciclar(None, &o, 1), Some("A"));
        assert_eq!(ciclar(Some("B"), &o, 1), None);
        assert_eq!(ciclar(None, &o, -1), Some("B"));
    }
}
