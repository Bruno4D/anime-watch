//! Filtros de anime (temporada, formato, géneros…): el panel para elegirlos y lo que tienen
//! puesto la Lista y Buscar. Son los mismos en las dos: la Lista los aplica aquí y Buscar se los
//! pide a AniList.

use std::borrow::Cow;

use aw_comun::anilist::{Catalogo, Filtros, Media, Temporada};

use super::*;
use crate::entradas::Buscado;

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

/// Filas del panel de filtros.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilaFiltro {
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
    const TODAS: [FilaFiltro; 11] = [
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
        // Solo en Buscar.
        FilaFiltro::OcultarEnLista,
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
            &FilaFiltro::TODAS[..FilaFiltro::TODAS.len() - 1]
        } else {
            &FilaFiltro::TODAS
        }
    }

    pub(super) fn fila(&self) -> FilaFiltro {
        self.filas()[self.lista.selected().unwrap_or(0)]
    }
}

/// Submenú de una fila del panel de filtros.
pub struct Selector {
    pub fila: FilaFiltro,
    /// Texto para buscar en las listas largas (año, géneros y etiquetas), o la nota mínima.
    pub consulta: Campo,
    pub lista: ListState,
}

impl Selector {
    /// ¿Se puede elegir más de una opción?
    pub fn multiple(&self) -> bool {
        matches!(self.fila, FilaFiltro::Generos | FilaFiltro::Etiquetas)
    }

    /// ¿Se escribe? (Para buscar en las listas largas, o la nota mínima.)
    pub fn se_escribe(&self) -> bool {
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

/// ¿Es `valor` lo elegido ahora en esa fila?
pub fn elegida(f: &Filtros, fila: FilaFiltro, valor: &str) -> bool {
    let o = |x: &Option<String>| x.as_deref().unwrap_or("") == valor;
    match fila {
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

/// Los mismos filtros, todos quitados (el orden no es un filtro).
fn sin_filtros(f: &Filtros) -> Filtros {
    Filtros {
        orden: f.orden,
        ..Default::default()
    }
}

/// Pone la temporada actual; si ya estaba puesta, la quita.
fn poner_o_quitar_temporada(f: &mut Filtros) {
    let (temporada, año) = Temporada::actual();
    let puesta = f.temporada == Some(temporada) && f.año == Some(año);
    f.temporada = (!puesta).then_some(temporada);
    f.año = (!puesta).then_some(año);
}

/// ¿Cumple el anime los filtros? (Lo mismo que pide «Buscar» a AniList, pero en local.)
/// Si falta el dato que se filtra, no cumple.
pub(super) fn cumple(m: &Media, f: &Filtros) -> bool {
    let igual = |filtro: &Option<String>, dato: &Option<String>| {
        filtro.is_none() || filtro.as_deref() == dato.as_deref()
    };
    let tiene_etiqueta = |nombre: &String| m.etiquetas.iter().any(|t| &t.name == nombre);
    (f.temporada.is_none() || f.temporada == m.temporada)
        && (f.año.is_none() || f.año == m.año)
        && igual(&f.formato, &m.formato)
        && igual(&f.emision, &m.emision)
        && igual(&f.pais, &m.pais)
        && igual(&f.fuente, &m.fuente)
        && f.nota_minima
            .is_none_or(|n| m.nota_media.is_some_and(|x| x >= n))
        && f.episodios_min
            .is_none_or(|n| m.episodios.is_some_and(|x| x >= n))
        && f.episodios_max
            .is_none_or(|n| m.episodios.is_some_and(|x| x <= n))
        && f.generos.iter().all(|g| m.generos.contains(g))
        && !f.generos_excluidos.iter().any(|g| m.generos.contains(g))
        && f.etiquetas.iter().all(tiene_etiqueta)
        && !f.etiquetas_excluidas.iter().any(tiene_etiqueta)
}

impl App {
    fn pedir_catalogo(&mut self) {
        if matches!(
            self.buscar.catalogo,
            Some(Carga::Lista(_) | Carga::Cargando)
        ) {
            return;
        }
        self.buscar.catalogo = Some(Carga::Cargando);
        let cliente = self.cliente.clone();
        self.lanzar(async move {
            Mensaje::Catalogo(cliente.catalogo().await.map_err(|e| e.to_string()))
        });
    }

    pub(super) fn catalogo_recibido(&mut self, r: Result<Catalogo, String>) {
        self.buscar.catalogo = Some(match r {
            Ok(c) => Carga::Lista(c),
            Err(e) => Carga::Error(e),
        });
    }

    /// Opciones de un submenú (las que coinciden con lo escrito, si se escribe).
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
                return match leer_nota(&s.consulta) {
                    _ if s.consulta.trim().is_empty() => vec![cualquiera()],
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
        let buscado = Buscado::new(&s.consulta);
        v.retain(|o| buscado.esta_en(&o.texto) || buscado.esta_en(&o.valor));
        v
    }

    /// Los filtros de anime de la sección que se ve (None si no tiene).
    pub fn filtros(&self) -> Option<&Filtros> {
        match self.seccion {
            Seccion::Lista => Some(&self.lista.filtros),
            Seccion::Buscar => Some(&self.buscar.filtros),
            _ => None,
        }
    }

    /// ¿Hay algún filtro puesto en la sección que se ve?
    pub fn con_filtros(&self) -> bool {
        match self.seccion {
            Seccion::Torrents => !self.torrents.filtros.ninguno(),
            _ => self.filtros().is_some_and(|f| *f != sin_filtros(f)),
        }
    }

    /// Cambia los filtros (y el orden, en Buscar) de la sección que se ve.
    pub(super) fn poner_filtros(&mut self, f: Filtros) {
        match self.seccion {
            Seccion::Lista => self.conservando_fila(Seccion::Lista, |app| app.lista.filtros = f),
            Seccion::Buscar => {
                self.buscar.filtros = f;
                self.lanzar_busqueda();
            }
            _ => {}
        }
    }

    pub(super) fn quitar_filtros(&mut self) {
        if self.seccion == Seccion::Torrents {
            self.poner_filtros_torrents(Default::default());
        } else if let Some(f) = self.filtros().map(sin_filtros) {
            self.poner_filtros(f);
        }
    }

    /// Solo lo de esta temporada en la sección que se ve, o vuelta a todo.
    pub(super) fn alternar_temporada(&mut self) {
        if let Some(mut f) = self.filtros().cloned() {
            poner_o_quitar_temporada(&mut f);
            self.poner_filtros(f);
        }
    }

    /// Abre el panel con los filtros de la sección que se ve.
    pub(super) fn abrir_filtros(&mut self) {
        let Some(f) = self.filtros() else { return };
        self.modo = Modo::Filtros(Box::new(EditorFiltros {
            filtros: f.clone(),
            lista: ListState::default().with_selected(Some(0)),
            selector: None,
            en_lista: self.seccion == Seccion::Lista,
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
            // Cerrar aplica los cambios.
            Some(Accion::Cerrar) => return self.poner_filtros(ed.filtros),
            Some(Accion::Abrir) => {
                if fila == FilaFiltro::OcultarEnLista {
                    elegir(&mut ed.filtros, fila, "");
                } else {
                    self.abrir_selector(&mut ed, fila);
                }
            }
            Some(Accion::Temporada) => poner_o_quitar_temporada(&mut ed.filtros),
            Some(Accion::Quitar) => quitar_fila(&mut ed.filtros, fila),
            Some(Accion::QuitarTodas) => ed.filtros = sin_filtros(&ed.filtros),
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    mover_lista(&mut ed.lista, n, d);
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
        // La nota mínima se escribe: se empieza con la que hay.
        let texto = match (fila, ed.filtros.nota_minima) {
            (FilaFiltro::NotaMinima, Some(n)) => format!("{:.1}", f64::from(n) / 10.0),
            _ => String::new(),
        };
        let mut s = Selector {
            fila,
            consulta: Campo::con_valor(texto),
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
        let teclado = &self.teclado;
        let (se_escribe, accion) = (s.se_escribe(), teclado.accion(Contexto::Selector, &t));
        let desplazamiento = if se_escribe {
            teclado.desplazamiento_escribiendo(&t)
        } else {
            teclado.desplazamiento(&t)
        };
        let elegida = match t.code {
            KeyCode::Esc => {
                ed.selector = None;
                return;
            }
            _ if accion == Some(Accion::Volver) && !se_escribe => {
                ed.selector = None;
                return;
            }
            _ if accion == Some(Accion::Elegir) => s.lista.selected(),
            _ if let Some(d) = desplazamiento => {
                mover_lista(&mut s.lista, n, d);
                return;
            }
            // En las listas cortas, el número de la opción.
            KeyCode::Char(c @ '1'..='9') if !se_escribe => Some(c as usize - '1' as usize),
            _ if se_escribe => {
                let edicion = if s.fila == FilaFiltro::NotaMinima {
                    s.consulta.tecla_de(&t, teclado, 4, |c| {
                        c.is_ascii_digit() || c == '.' || c == ','
                    })
                } else {
                    s.consulta.tecla(&t, teclado)
                };
                if edicion == Edicion::Cambiado {
                    s.lista = ListState::default().with_selected(Some(0));
                }
                return;
            }
            _ => return,
        };
        let Some((i, o)) = elegida.and_then(|i| Some((i, opciones.get(i)?))) else {
            return;
        };
        elegir(&mut ed.filtros, s.fila, &o.valor);
        if s.multiple() {
            s.lista.select(Some(i));
        } else {
            ed.selector = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, entrada, escribir, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::EtiquetaCatalogo;

    /// App en Buscar con el panel de filtros abierto.
    fn app() -> App {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        pulsar(&mut app, KeyCode::Char('f'));
        app
    }

    fn editor(app: &App) -> &EditorFiltros {
        match &app.modo {
            Modo::Filtros(ed) => ed,
            _ => panic!("no está abierto el panel de filtros"),
        }
    }

    #[test]
    fn ocultar_los_de_tu_lista_sin_submenu() {
        let mut app = app();
        pulsar(&mut app, KeyCode::End);
        pulsar(&mut app, KeyCode::Enter);
        let ed = editor(&app);
        assert!(ed.selector.is_none());
        assert!(ed.filtros.ocultar_en_lista);
    }

    #[tokio::test]
    async fn la_misma_tecla_pone_y_quita_la_temporada() {
        let mut app = app_con(Config::default());
        app.mi_lista.entradas = vec![entrada(1, "Uno")];
        let (temporada, año) = Temporada::actual();
        for seccion in [Seccion::Lista, Seccion::Buscar] {
            app.seccion = seccion;
            // En la tabla…
            pulsar(&mut app, KeyCode::Char('t'));
            let f = app.filtros().unwrap();
            assert_eq!((f.temporada, f.año), (Some(temporada), Some(año)));
            pulsar(&mut app, KeyCode::Char('t'));
            assert!(!app.con_filtros());
            // …y en el panel.
            pulsar(&mut app, KeyCode::Char('f'));
            pulsar(&mut app, KeyCode::Char('t'));
            assert_eq!(editor(&app).filtros.temporada, Some(temporada));
            pulsar(&mut app, KeyCode::Char('t'));
            pulsar(&mut app, KeyCode::Esc);
            assert!(!app.con_filtros());
        }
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
        for _ in 0..4 {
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
        escribir(&mut app, "7,5");
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("7.5 o más"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Down);
        // Géneros: se filtra escribiendo, también en castellano; Intro marca y no cierra.
        pulsar(&mut app, KeyCode::Enter);
        escribir(&mut app, "comedia");
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Comedia") && !p.contains("Romance"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Géneros · 1 con"), "{p}");
        // Intro dos veces: excluido.
        for _ in 0.."comedia".len() {
            pulsar(&mut app, KeyCode::Backspace);
        }
        escribir(&mut app, "romance");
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
        let selector = editor(&app).selector.as_ref().unwrap();
        assert_eq!(app.opciones_selector(selector).len(), 1);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Esc);
        let f = &app.buscar.filtros;
        assert_eq!(f.generos, ["Comedy"]);
        assert_eq!(f.generos_excluidos, ["Romance"]);
        assert_eq!(f.etiquetas, ["Isekai"]);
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
}
