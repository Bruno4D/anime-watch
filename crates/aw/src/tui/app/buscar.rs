//! Sección «Buscar»: explorar anime en AniList (texto y filtros), ver su ficha y añadirlo a
//! tu lista.

use aw_comun::anilist::{Catalogo, Filtros, OrdenBusqueda, PaginaBusqueda, Temporada};

use super::*;
use std::borrow::Cow;

/// Espera desde la última pulsación antes de buscar (búsqueda mientras se escribe).
const ESPERA_BUSQUEDA: Duration = Duration::from_millis(400);
/// Resultados por página.
const POR_PAGINA: u32 = 30;
/// Filas antes del final a las que se pide la página siguiente.
const MARGEN_PAGINA: usize = 5;

const FORMATOS: [&str; 7] = ["TV", "TV_SHORT", "MOVIE", "OVA", "ONA", "SPECIAL", "MUSIC"];
/// Países de origen que tiene el anime en AniList.
const PAISES: [&str; 4] = ["JP", "CN", "KR", "TW"];
/// Material original (los más comunes; el resto queda en «otra»).
const FUENTES: [&str; 8] = [
    "ORIGINAL",
    "MANGA",
    "LIGHT_NOVEL",
    "WEB_NOVEL",
    "NOVEL",
    "VISUAL_NOVEL",
    "VIDEO_GAME",
    "OTHER",
];
/// Un tramo de episodios: mínimo, máximo y aclaración. El texto es el de
/// [`texto_tramo_episodios`].
type Tramo = (Option<u32>, Option<u32>, Option<Cow<'static, str>>);

fn tramos_episodios() -> [Tramo; 4] {
    [
        (None, Some(13), Some(t!("una temporada o menos"))),
        (Some(14), Some(26), Some(t!("unas dos temporadas"))),
        (Some(27), Some(60), None),
        (Some(61), None, Some(t!("series largas"))),
    ]
}
const EMISIONES: [&str; 5] = [
    "RELEASING",
    "NOT_YET_RELEASED",
    "FINISHED",
    "HIATUS",
    "CANCELLED",
];

#[derive(Default)]
pub struct VistaBuscar {
    pub(super) ficha: Option<VistaFicha>,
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
    Pais,
    Fuente,
    Episodios,
    NotaMinima,
    Generos,
    Etiquetas,
    OcultarEnLista,
}

impl FilaFiltro {
    pub const TODAS: [FilaFiltro; 12] = [
        FilaFiltro::Orden,
        FilaFiltro::Temporada,
        FilaFiltro::Año,
        FilaFiltro::Formato,
        FilaFiltro::Emision,
        FilaFiltro::Pais,
        FilaFiltro::Fuente,
        FilaFiltro::Episodios,
        FilaFiltro::NotaMinima,
        FilaFiltro::Generos,
        FilaFiltro::Etiquetas,
        FilaFiltro::OcultarEnLista,
    ];

    /// Las de la Lista: sin el orden (tiene el suyo) ni «ocultar los de tu lista».
    pub const DE_LA_LISTA: [FilaFiltro; 10] = [
        FilaFiltro::Temporada,
        FilaFiltro::Año,
        FilaFiltro::Formato,
        FilaFiltro::Emision,
        FilaFiltro::Pais,
        FilaFiltro::Fuente,
        FilaFiltro::Episodios,
        FilaFiltro::NotaMinima,
        FilaFiltro::Generos,
        FilaFiltro::Etiquetas,
    ];
}

/// Panel de filtros abierto: se aplica al cerrarlo.
pub struct EditorFiltros {
    pub filtros: Filtros,
    pub lista: ListState,
    pub selector: Option<Selector>,
    /// Filtra tu lista (en local) en vez de la búsqueda en AniList.
    pub en_lista: bool,
}

impl EditorFiltros {
    pub fn filas(&self) -> &'static [FilaFiltro] {
        if self.en_lista {
            &FilaFiltro::DE_LA_LISTA
        } else {
            &FilaFiltro::TODAS
        }
    }

    pub fn fila(&self) -> FilaFiltro {
        self.filas()[self.lista.selected().unwrap_or(0)]
    }
}

/// Submenú de una fila del panel de filtros.
pub struct Selector {
    pub fila: FilaFiltro,
    /// Texto para filtrar (solo en las listas largas: año, géneros y etiquetas).
    pub filtro: Campo,
    pub lista: ListState,
}

impl Selector {
    /// ¿Se puede elegir más de una opción?
    pub fn multiple(&self) -> bool {
        matches!(self.fila, FilaFiltro::Generos | FilaFiltro::Etiquetas)
    }

    /// ¿Se escribe? (Para filtrar las listas largas, o la nota mínima.)
    pub fn filtrable(&self) -> bool {
        matches!(
            self.fila,
            FilaFiltro::Año | FilaFiltro::Generos | FilaFiltro::Etiquetas | FilaFiltro::NotaMinima
        )
    }
}

/// Una opción de un submenú: el valor (vacío = cualquiera), su texto y una aclaración.
pub struct Opcion {
    pub valor: String,
    pub texto: String,
    pub detalle: Option<String>,
}

pub fn nombre_orden(o: OrdenBusqueda) -> Cow<'static, str> {
    match o {
        OrdenBusqueda::Relevancia => t!("relevancia"),
        OrdenBusqueda::Tendencia => t!("tendencia"),
        OrdenBusqueda::Popularidad => t!("popularidad"),
        OrdenBusqueda::Nota => t!("nota media"),
        OrdenBusqueda::Recientes => t!("más recientes"),
    }
}

pub fn descripcion_orden(o: OrdenBusqueda) -> Cow<'static, str> {
    match o {
        OrdenBusqueda::Relevancia => t!("lo más parecido; sin texto, tendencia"),
        OrdenBusqueda::Tendencia => t!("lo que más se está viendo ahora"),
        OrdenBusqueda::Popularidad => t!("más usuarios lo tienen en su lista"),
        OrdenBusqueda::Nota => t!("mejor nota media primero"),
        OrdenBusqueda::Recientes => t!("estrenados más recientemente"),
    }
}

pub fn nombre_temporada(t: Temporada) -> Cow<'static, str> {
    match t {
        Temporada::Winter => t!("Invierno"),
        Temporada::Spring => t!("Primavera"),
        Temporada::Summer => t!("Verano"),
        Temporada::Fall => t!("Otoño"),
    }
}

/// «7.5 o más» (la nota de AniList va sobre 100; se muestra sobre 10, como en la ficha).
pub fn texto_nota_minima(n: u32) -> String {
    t!("%{nota} o más", nota = f64::from(n) / 10.0 : {:.1}).into()
}

/// Nota escrita por el usuario, sobre 100: «7», «7.5» y «7,5» van sobre 10; «75», sobre 100.
pub fn leer_nota(texto: &str) -> Option<u32> {
    let x: f64 = texto.trim().replace(',', ".").parse().ok()?;
    let x = match x {
        x if (0.0..=10.0).contains(&x) => x * 10.0,
        x if (10.0..=100.0).contains(&x) => x,
        _ => return None,
    };
    Some(x.round() as u32)
}

/// Texto del tramo de episodios elegido.
pub fn texto_tramo_episodios(min: Option<u32>, max: Option<u32>) -> Option<String> {
    Some(match (min, max) {
        (None, None) => return None,
        (None, Some(b)) => t!("hasta %{b}", b = b).into(),
        (Some(a), None) => t!("más de %{a}", a = a.saturating_sub(1)).into(),
        (Some(a), Some(b)) => t!("de %{a} a %{b}", a = a, b = b).into(),
    })
}

fn clave_temporada(t: Temporada) -> String {
    format!("{t:?}")
}

/// Primer año que se ofrece en el submenú de año.
const PRIMER_AÑO: i32 = 1940;

/// Lo que se sabe de un anime, esté o no en tu lista.
pub(super) struct DatosAnime {
    pub titulo: String,
    pub romaji: Option<String>,
    pub episodios: Option<u32>,
}

/// ¿Es `valor` lo elegido ahora en esa fila?
pub fn elegida(f: &Filtros, fila: FilaFiltro, valor: &str) -> bool {
    let o = |x: &Option<String>| x.as_deref().unwrap_or("") == valor;
    match fila {
        FilaFiltro::Orden => OrdenBusqueda::TODOS
            .iter()
            .position(|&x| x == f.orden)
            .is_some_and(|i| i.to_string() == valor),
        FilaFiltro::Temporada => o(&f.temporada.map(clave_temporada)),
        FilaFiltro::Año => o(&f.año.map(|a| a.to_string())),
        FilaFiltro::Formato => o(&f.formato),
        FilaFiltro::Emision => o(&f.emision),
        FilaFiltro::Pais => o(&f.pais),
        FilaFiltro::Fuente => o(&f.fuente),
        FilaFiltro::Episodios => clave_episodios(f.episodios_min, f.episodios_max) == valor,
        FilaFiltro::NotaMinima => o(&f.nota_minima.map(|n| n.to_string())),
        FilaFiltro::Generos => f.generos.iter().any(|g| g == valor),
        FilaFiltro::Etiquetas => f.etiquetas.iter().any(|e| e == valor),
        FilaFiltro::OcultarEnLista => false,
    }
}

/// ¿Está `valor` excluido en esa fila? (Solo géneros y etiquetas.)
pub fn excluida(f: &Filtros, fila: FilaFiltro, valor: &str) -> bool {
    match fila {
        FilaFiltro::Generos => f.generos_excluidos.iter().any(|g| g == valor),
        FilaFiltro::Etiquetas => f.etiquetas_excluidas.iter().any(|e| e == valor),
        _ => false,
    }
}

/// Valor de la opción de episodios con ese mínimo y máximo («14-26», «61-»; vacío = cualquiera).
fn clave_episodios(min: Option<u32>, max: Option<u32>) -> String {
    if min.is_none() && max.is_none() {
        return String::new();
    }
    let n = |x: Option<u32>| x.map(|x| x.to_string()).unwrap_or_default();
    format!("{}-{}", n(min), n(max))
}

/// Elige `valor` en esa fila. En géneros y etiquetas va rotando: incluido → excluido → nada.
fn elegir(f: &mut Filtros, fila: FilaFiltro, valor: &str) {
    let opcional = || (!valor.is_empty()).then(|| valor.to_string());
    let rotar = |incluidos: &mut Vec<String>, excluidos: &mut Vec<String>| {
        if let Some(i) = incluidos.iter().position(|x| x == valor) {
            incluidos.remove(i);
            excluidos.push(valor.to_string());
        } else if let Some(i) = excluidos.iter().position(|x| x == valor) {
            excluidos.remove(i);
        } else {
            incluidos.push(valor.to_string());
        }
    };
    match fila {
        FilaFiltro::Orden => {
            let i: usize = valor.parse().unwrap_or(0);
            f.orden = OrdenBusqueda::TODOS.get(i).copied().unwrap_or_default();
        }
        FilaFiltro::Temporada => {
            f.temporada = Temporada::TODAS
                .into_iter()
                .find(|&t| clave_temporada(t) == valor);
            // Una temporada sin año no dice mucho: el año en curso.
            if f.temporada.is_some() && f.año.is_none() {
                f.año = Some(Temporada::actual().1);
            }
        }
        FilaFiltro::Año => f.año = valor.parse().ok(),
        FilaFiltro::Formato => f.formato = opcional(),
        FilaFiltro::Emision => f.emision = opcional(),
        FilaFiltro::Pais => f.pais = opcional(),
        FilaFiltro::Fuente => f.fuente = opcional(),
        FilaFiltro::Episodios => {
            let (min, max) = valor.split_once('-').unwrap_or(("", ""));
            f.episodios_min = min.parse().ok();
            f.episodios_max = max.parse().ok();
        }
        FilaFiltro::NotaMinima => f.nota_minima = valor.parse().ok(),
        FilaFiltro::Generos => rotar(&mut f.generos, &mut f.generos_excluidos),
        FilaFiltro::Etiquetas => rotar(&mut f.etiquetas, &mut f.etiquetas_excluidas),
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista = !f.ocultar_en_lista,
    }
}

fn quitar_fila(f: &mut Filtros, fila: FilaFiltro) {
    match fila {
        FilaFiltro::Orden => f.orden = OrdenBusqueda::default(),
        FilaFiltro::Temporada => f.temporada = None,
        FilaFiltro::Año => f.año = None,
        FilaFiltro::Formato => f.formato = None,
        FilaFiltro::Emision => f.emision = None,
        FilaFiltro::Pais => f.pais = None,
        FilaFiltro::Fuente => f.fuente = None,
        FilaFiltro::Episodios => (f.episodios_min, f.episodios_max) = (None, None),
        FilaFiltro::NotaMinima => f.nota_minima = None,
        FilaFiltro::Generos => {
            f.generos.clear();
            f.generos_excluidos.clear();
        }
        FilaFiltro::Etiquetas => {
            f.etiquetas.clear();
            f.etiquetas_excluidas.clear();
        }
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista = false,
    }
}

impl App {
    /// Al entrar en la sección sin haber buscado nada: se puede escribir directamente y,
    /// mientras, se ve lo que está en tendencia.
    pub(super) fn entrar_en_buscar(&mut self) {
        let b = &mut self.buscar;
        if b.buscado.is_none() && b.buscar_en.is_none() {
            b.buscar_en = Some(Instant::now());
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

    /// Opciones de un submenú (las que coinciden con lo escrito, si se filtra).
    pub fn opciones_selector(&self, s: &Selector) -> Vec<Opcion> {
        let op = |valor: String, texto: &str, detalle: Option<&str>| Opcion {
            valor,
            texto: texto.to_string(),
            detalle: detalle.map(String::from),
        };
        let cualquiera = || op(String::new(), &t!("cualquiera"), None);
        let catalogo = match &self.buscar.catalogo {
            Some(Carga::Lista(c)) => Some(c),
            _ => None,
        };
        let mut v: Vec<Opcion> = match s.fila {
            FilaFiltro::Orden => OrdenBusqueda::TODOS
                .iter()
                .enumerate()
                .map(|(i, &o)| {
                    op(
                        i.to_string(),
                        &nombre_orden(o),
                        Some(descripcion_orden(o).as_ref()),
                    )
                })
                .collect(),
            FilaFiltro::Temporada => std::iter::once(cualquiera())
                .chain(Temporada::TODAS.map(|t| op(clave_temporada(t), &nombre_temporada(t), None)))
                .collect(),
            FilaFiltro::Año => std::iter::once(cualquiera())
                .chain(
                    (PRIMER_AÑO..=Temporada::actual().1 + 1)
                        .rev()
                        .map(|a| op(a.to_string(), &a.to_string(), None)),
                )
                .collect(),
            FilaFiltro::Formato => std::iter::once(cualquiera())
                .chain(
                    FORMATOS
                        .iter()
                        .map(|x| op(x.to_string(), &crate::textos::formato(x), None)),
                )
                .collect(),
            FilaFiltro::Emision => std::iter::once(cualquiera())
                .chain(
                    EMISIONES
                        .iter()
                        .map(|x| op(x.to_string(), &crate::textos::emision(x), None)),
                )
                .collect(),
            FilaFiltro::Pais => std::iter::once(cualquiera())
                .chain(
                    PAISES
                        .iter()
                        .map(|x| op(x.to_string(), &crate::textos::pais(x), None)),
                )
                .collect(),
            FilaFiltro::Fuente => std::iter::once(cualquiera())
                .chain(
                    FUENTES
                        .iter()
                        .map(|x| op(x.to_string(), &crate::textos::fuente(x), None)),
                )
                .collect(),
            FilaFiltro::Episodios => std::iter::once(cualquiera())
                .chain(tramos_episodios().into_iter().map(|(min, max, detalle)| {
                    op(
                        clave_episodios(min, max),
                        &texto_tramo_episodios(min, max).unwrap_or_default(),
                        detalle.as_deref(),
                    )
                }))
                .collect(),
            // La nota se escribe: la única opción es lo escrito (vacío = cualquiera).
            FilaFiltro::NotaMinima => {
                return match leer_nota(&s.filtro) {
                    _ if s.filtro.trim().is_empty() => vec![cualquiera()],
                    Some(n) => vec![op(n.to_string(), &texto_nota_minima(n), None)],
                    None => vec![],
                };
            }
            // Los géneros se muestran en castellano; se pueden buscar por los dos nombres.
            FilaFiltro::Generos => catalogo.map_or_else(Vec::new, |c| {
                c.generos
                    .iter()
                    .map(|g| op(g.clone(), &crate::textos::genero(g), None))
                    .collect()
            }),
            FilaFiltro::Etiquetas => catalogo.map_or_else(Vec::new, |c| {
                c.etiquetas
                    .iter()
                    .filter(|e| !e.adulta)
                    .map(|e| op(e.name.clone(), &e.name, e.category.as_deref()))
                    .collect()
            }),
            FilaFiltro::OcultarEnLista => vec![],
        };
        let filtro = s.filtro.trim().to_lowercase();
        if !filtro.is_empty() {
            v.retain(|o| {
                o.texto.to_lowercase().contains(&filtro) || o.valor.to_lowercase().contains(&filtro)
            });
        }
        v
    }

    /// Abre el panel de filtros de Buscar en esa fila.
    fn abrir_filtros(&mut self, fila: FilaFiltro) {
        let pos = FilaFiltro::TODAS.iter().position(|&f| f == fila);
        self.modo = Modo::Filtros(Box::new(EditorFiltros {
            filtros: self.buscar.filtros.clone(),
            lista: ListState::default().with_selected(pos),
            selector: None,
            en_lista: false,
        }));
    }

    /// Abre el panel de filtros de la Lista.
    pub(super) fn abrir_filtros_lista(&mut self) {
        self.modo = Modo::Filtros(Box::new(EditorFiltros {
            filtros: self.lista.filtros.clone(),
            lista: ListState::default().with_selected(Some(0)),
            selector: None,
            en_lista: true,
        }));
    }

    pub(super) fn tecla_filtros(&mut self, t: KeyEvent, mut ed: Box<EditorFiltros>) {
        if ed.selector.is_some() {
            self.tecla_selector(t, &mut ed);
            self.modo = Modo::Filtros(ed);
            return;
        }
        let n = ed.filas().len();
        let fila = ed.fila();
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Cerrar)
        } else {
            self.teclado.accion(Contexto::Filtros, &t)
        };
        match accion {
            Some(Accion::Cerrar) if ed.en_lista => {
                // Cerrar aplica los cambios.
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.lista.filtros = ed.filtros;
                self.reseleccionar(id_sel);
                return;
            }
            Some(Accion::Cerrar) => {
                // Cerrar aplica los cambios.
                if ed.filtros != self.buscar.filtros {
                    self.buscar.filtros = ed.filtros;
                    self.lanzar_busqueda();
                }
                return;
            }
            Some(Accion::Abrir) => {
                if fila == FilaFiltro::OcultarEnLista {
                    elegir(&mut ed.filtros, fila, "");
                } else {
                    self.abrir_selector(&mut ed, fila);
                }
            }
            Some(Accion::Temporada) => {
                let (temporada, año) = Temporada::actual();
                ed.filtros.temporada = Some(temporada);
                ed.filtros.año = Some(año);
            }
            Some(Accion::Quitar) => quitar_fila(&mut ed.filtros, fila),
            Some(Accion::QuitarTodas) => {
                ed.filtros = Filtros {
                    orden: ed.filtros.orden,
                    ..Default::default()
                }
            }
            _ => {
                // La lista de filas da la vuelta.
                if let Some(d) = self.teclado.arriba_abajo(&t) {
                    let i = ed.lista.selected().unwrap_or(0);
                    ed.lista.select(Some((i + n).saturating_add_signed(d) % n));
                }
            }
        }
        self.modo = Modo::Filtros(ed);
    }

    /// Abre el submenú de esa fila, con lo elegido ahora seleccionado.
    fn abrir_selector(&mut self, ed: &mut EditorFiltros, fila: FilaFiltro) {
        if matches!(fila, FilaFiltro::Generos | FilaFiltro::Etiquetas) {
            self.pedir_catalogo();
        }
        // La nota mínima se edita: se empieza con la que hay.
        let texto = match (fila, ed.filtros.nota_minima) {
            (FilaFiltro::NotaMinima, Some(n)) => format!("{:.1}", f64::from(n) / 10.0),
            _ => String::new(),
        };
        let mut s = Selector {
            fila,
            filtro: Campo::new(texto),
            lista: ListState::default(),
        };
        let pos = if s.multiple() {
            0
        } else {
            self.opciones_selector(&s)
                .iter()
                .position(|o| elegida(&ed.filtros, fila, &o.valor))
                .unwrap_or(0)
        };
        s.lista.select(Some(pos));
        ed.selector = Some(s);
    }

    fn tecla_selector(&mut self, t: KeyEvent, ed: &mut EditorFiltros) {
        let Some(s) = ed.selector.as_mut() else {
            return;
        };
        let opciones = self.opciones_selector(s);
        let n = opciones.len();
        let actual = s.lista.selected().unwrap_or(0);
        let (multiple, filtrable) = (s.multiple(), s.filtrable());
        let teclado = self.teclado.clone();
        let accion = teclado.accion(Contexto::Selector, &t);
        let elegido = match t.code {
            KeyCode::Esc => {
                ed.selector = None;
                return;
            }
            _ if accion == Some(Accion::Volver) && !filtrable => {
                ed.selector = None;
                return;
            }
            _ if let Some(d) = teclado.desplazamiento_escribiendo(&t) => {
                Err(actual.saturating_add_signed(d).min(n.saturating_sub(1)))
            }
            _ if let Some(d) = teclado.arriba_abajo(&t)
                && !filtrable =>
            {
                Err(actual.saturating_add_signed(d).min(n.saturating_sub(1)))
            }
            _ if accion == Some(Accion::Elegir) => Ok(actual),
            // En las listas cortas, el número de la opción.
            KeyCode::Char(c @ '1'..='9') if !filtrable && (c as usize - '1' as usize) < n => {
                Ok(c as usize - '1' as usize)
            }
            _ if filtrable => {
                if s.filtro.tecla(&t, &teclado) == Edicion::Cambiado {
                    s.lista.select(Some(0));
                    *s.lista.offset_mut() = 0;
                }
                return;
            }
            _ => return,
        };
        match elegido {
            Err(pos) => s.lista.select(Some(pos)),
            Ok(i) => {
                let Some(o) = opciones.get(i) else { return };
                let fila = s.fila;
                elegir(&mut ed.filtros, fila, &o.valor);
                if multiple {
                    s.lista.select(Some(i));
                } else {
                    ed.selector = None;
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
                KeyCode::Esc => self.buscar.editando = false,
                _ if self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) => {
                    self.buscar.editando = false;
                    self.lanzar_busqueda();
                }
                // Moverse por los resultados sin dejar de escribir.
                _ if let Some(d) = self.teclado.desplazamiento_escribiendo(&t) => {
                    self.mover_buscar(d)
                }
                _ => {
                    if self.buscar.consulta.tecla(&t, &self.teclado) == Edicion::Cambiado {
                        self.buscar.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                    }
                }
            }
            return;
        }
        // Las teclas de Buscar van antes que las de un anime: «r» repite la búsqueda (como en
        // Torrents) en vez de recargar tu lista.
        let accion = self.teclado.accion(Contexto::Buscar, &t);
        if accion.is_none() && self.tecla_entrada(t) {
            return;
        }
        match accion {
            Some(Accion::Recargar) => {
                self.buscar.buscado = None;
                self.lanzar_busqueda();
            }
            Some(Accion::Salir) => self.salir(),
            Some(Accion::Buscar) => self.buscar.editando = true,
            Some(Accion::Filtros | Accion::Orden) => self.abrir_filtros(FilaFiltro::Orden),
            Some(Accion::Temporada) => self.abrir_filtros(FilaFiltro::Temporada),
            Some(Accion::AbrirFicha) => {
                if let Some(id) = self.buscar.seleccionado().map(|r| r.id) {
                    self.abrir_ficha(id);
                }
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    self.mover_buscar(d);
                }
            }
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
        app.mi_lista.entradas = vec![entrada(2, "Dos")];
        pulsar(&mut app, KeyCode::F(4));
        pulsar(&mut app, KeyCode::Char('/'));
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
        // Las teclas siguen siendo atajos hasta pulsar «/».
        assert!(!app.buscar.editando);
        app.tick();
        assert!(app.buscar.buscando);
        assert_eq!(app.buscar.buscado, Some(Filtros::default()));
        // Volver a entrar no repite la búsqueda.
        responder(&mut app, pagina(vec![resultado(1, "Uno")], false));
        let n = app.buscar.peticion;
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
        // Orden: Intro abre el submenú y el número elige (2 = tendencia).
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("lo que más se está viendo ahora"), "{p}");
        pulsar(&mut app, KeyCode::Char('2'));
        // Temporada: → abre; bajar de «cualquiera» a invierno y elegir (pone el año en curso).
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Right);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        // Año: se escribe para filtrar.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        for c in "2019".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        pulsar(&mut app, KeyCode::Enter);
        // Formato: 8 = música. Esc en un submenú vuelve al panel sin cambiar nada.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('8'));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Filtros") && p.contains("Invierno"), "{p}");
        // Aún no se ha aplicado.
        assert_eq!(app.buscar.filtros, Filtros::default());

        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        let f = &app.buscar.filtros;
        assert_eq!(f.orden, OrdenBusqueda::Tendencia);
        assert_eq!(f.temporada, Some(Temporada::Winter));
        assert_eq!(f.año, Some(2019));
        assert_eq!(f.formato.as_deref(), Some("MUSIC"));
        assert_eq!(f.emision, None);
        // Se busca otra vez, con el texto y los filtros.
        assert!(app.buscar.buscando);
        let buscado = app.buscar.buscado.as_ref().unwrap();
        assert_eq!(buscado.texto, "algo");
        assert_eq!(buscado.formato.as_deref(), Some("MUSIC"));
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("tendencia · Invierno 2019"), "{p}");

        // Al volver a abrir un submenú, sale seleccionado lo elegido; «cualquiera» lo quita.
        pulsar(&mut app, KeyCode::Char('f'));
        for _ in 0..3 {
            pulsar(&mut app, KeyCode::Down);
        }
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        assert_eq!(ed.selector.as_ref().unwrap().lista.selected(), Some(7));
        pulsar(&mut app, KeyCode::Char('1'));
        // «X» quita todos menos el orden; «x», la fila elegida.
        pulsar(&mut app, KeyCode::Char('X'));
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Char('x'));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.buscar.filtros, Filtros::default());
    }

    #[tokio::test]
    async fn ocultar_los_de_tu_lista_sin_submenu() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('f'));
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        assert!(ed.selector.is_none());
        assert!(ed.filtros.ocultar_en_lista);
    }

    #[test]
    fn leer_la_nota_minima() {
        assert_eq!(leer_nota("7"), Some(70));
        assert_eq!(leer_nota(" 7,5 "), Some(75));
        assert_eq!(leer_nota("8.25"), Some(83));
        assert_eq!(leer_nota("10"), Some(100));
        assert_eq!(leer_nota("82"), Some(82));
        assert_eq!(leer_nota("101"), None);
        assert_eq!(leer_nota("-1"), None);
        assert_eq!(leer_nota("siete"), None);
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
        // País: 3 = China.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('3'));
        // Fuente: 4 = novela ligera; episodios: 2 = hasta 13.
        for tecla in ['4', '2'] {
            pulsar(&mut app, KeyCode::Down);
            pulsar(&mut app, KeyCode::Enter);
            pulsar(&mut app, KeyCode::Char(tecla));
        }
        // Nota mínima: se escribe (con coma también vale).
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        for c in "7,5".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("7.5 o más"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Down);
        // Géneros: se filtra escribiendo, también en castellano; Intro marca y no cierra.
        pulsar(&mut app, KeyCode::Enter);
        for c in "comedia".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Comedia") && !p.contains("Romance"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Géneros · 1 con"), "{p}");
        // Intro dos veces: excluido.
        for _ in 0.."comedia".len() {
            pulsar(&mut app, KeyCode::Backspace);
        }
        for c in "romance".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Géneros · 1 con, 1 sin") && p.contains("[✗]"),
            "{p}"
        );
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
        let f = &app.buscar.filtros;
        assert_eq!(f.generos_excluidos, ["Romance"]);
        assert_eq!(f.pais.as_deref(), Some("CN"));
        assert_eq!(f.fuente.as_deref(), Some("LIGHT_NOVEL"));
        assert_eq!((f.episodios_min, f.episodios_max), (None, Some(13)));
        assert_eq!(f.nota_minima, Some(75));
        let p = pantalla(&mut app, 200, 30);
        assert!(
            p.contains(
                "China · de novela ligera · hasta 13 eps · nota 7.5 o más · Comedia · sin Romance"
            ),
            "{p}"
        );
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
        let mas_tarde = Instant::now() + Duration::from_secs(60);
        let (id, cambios) = app.mi_lista.por_enviar(mas_tarde, false).remove(0);
        assert_eq!(cambios.estado, Some(Estado::Planning));
        app.recibir(Mensaje::Guardado(id, cambios, Box::new(Ok(nueva))));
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
        // Sin «/», «j» mueve por los resultados en vez de escribir.
        pulsar(&mut app, KeyCode::Char('j'));
        assert!(app.buscar.consulta.is_empty());
        pulsar(&mut app, KeyCode::Char('/'));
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
}
