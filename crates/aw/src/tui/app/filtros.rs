//! Filtros de anime (temporada, formato, géneros…): el panel para elegirlos y lo que tienen
//! puesto la Lista y Buscar. Son los mismos en las dos: la Lista los aplica aquí y Buscar se los
//! pide a AniList.
//!
//! Lo que se elige, en un menú; los números (año, episodios y nota) se escriben en su fila.

use std::borrow::Cow;
use std::fmt::Display;
use std::ops::RangeInclusive;
use std::str::FromStr;

use aw_comun::anilist::{Catalogo, Filtros, Media, Temporada, Tramo};

use super::selector::{Eleccion, OpcionFiltro, Selector};
use super::*;
use crate::textos;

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
const EMISIONES: [&str; 5] = [
    "RELEASING",
    "NOT_YET_RELEASED",
    "FINISHED",
    "HIATUS",
    "CANCELLED",
];
/// Los años y los episodios que se pueden escribir.
const AÑOS: RangeInclusive<i32> = 1900..=2100;
const EPISODIOS: RangeInclusive<u32> = 1..=9999;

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

    /// ¿Es un número? Se escribe en la propia fila, en vez de elegirlo en un menú.
    pub fn se_escribe(self) -> bool {
        matches!(
            self,
            FilaFiltro::Año | FilaFiltro::Episodios | FilaFiltro::NotaMinima
        )
    }
}

/// Panel de filtros abierto: se aplica al cerrarlo.
pub struct EditorFiltros {
    pub filtros: Filtros,
    pub lista: ListState,
    /// El menú de la fila elegida, si está abierto.
    pub selector: Option<Selector>,
    /// Lo que se está escribiendo en la fila elegida.
    pub escribiendo: Option<Escribiendo>,
    /// Filtra tu lista (en local) en vez de la búsqueda en AniList.
    pub en_lista: bool,
}

/// El número de una fila mientras se escribe.
pub struct Escribiendo {
    pub campo: Campo,
    /// Se ha querido aceptar, y no se entiende.
    pub no_vale: bool,
}

impl Escribiendo {
    fn new(campo: Campo) -> Self {
        Self {
            campo,
            no_vale: false,
        }
    }

    /// Una tecla del campo de esa fila, que solo admite lo que puede llevar.
    fn tecla(&mut self, fila: FilaFiltro, t: &KeyEvent, teclado: &Teclado) -> Edicion {
        let (maximo, signos) = match fila {
            FilaFiltro::NotaMinima => (4, ".,"),
            // «2015 - 2020»
            _ => (11, "-+ "),
        };
        let admite = |c: char| c.is_ascii_digit() || signos.contains(c);
        let edicion = self.campo.tecla_de(t, teclado, maximo, admite);
        if edicion != Edicion::Ignorada {
            self.no_vale = false;
        }
        edicion
    }
}

impl EditorFiltros {
    pub fn filas(&self) -> &'static [FilaFiltro] {
        if self.en_lista {
            &FilaFiltro::TODAS[..FilaFiltro::TODAS.len() - 1]
        } else {
            &FilaFiltro::TODAS
        }
    }

    pub fn fila(&self) -> FilaFiltro {
        self.filas()[self.lista.selected().unwrap_or(0)]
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
    t!("%{n} o más", n = f64::from(n) / 10.0 : {:.1}).into()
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

/// Lee «12», «14-26», «24+» (24 o más) y «-13» (hasta 13). None si no es nada de eso o si algún
/// número no es de los `validos`.
fn leer_tramo<T: Copy + PartialOrd + FromStr>(
    texto: &str,
    validos: RangeInclusive<T>,
) -> Option<Tramo<T>> {
    let numero = |t: &str| t.trim().parse().ok().filter(|n| validos.contains(n));
    let texto = texto.trim();
    if let Some(n) = texto.strip_suffix('+').or(texto.strip_prefix('+')) {
        return Some(Tramo {
            desde: Some(numero(n)?),
            hasta: None,
        });
    }
    let Some((a, b)) = texto.split_once('-') else {
        return numero(texto).map(Tramo::solo);
    };
    let extremo = |t: &str| match t.trim() {
        "" => Some(None),
        t => numero(t).map(Some),
    };
    let (desde, hasta) = (extremo(a)?, extremo(b)?);
    let al_reves = desde.zip(hasta).is_some_and(|(a, b)| a > b);
    let tramo = if al_reves {
        Tramo {
            desde: hasta,
            hasta: desde,
        }
    } else {
        Tramo { desde, hasta }
    };
    (!tramo.vacio()).then_some(tramo)
}

/// Al revés que [`leer_tramo`].
fn escribir_tramo<T: Display + PartialEq>(t: &Tramo<T>) -> String {
    match (&t.desde, &t.hasta) {
        (None, None) => String::new(),
        (Some(a), Some(b)) if a == b => a.to_string(),
        (Some(a), Some(b)) => format!("{a}-{b}"),
        (Some(a), None) => format!("{a}+"),
        (None, Some(b)) => format!("-{b}"),
    }
}

/// «12», «de 14 a 26» o «hasta 13»; abierto por arriba, según de qué sea.
fn texto_tramo<T: Display + PartialEq>(
    t: &Tramo<T>,
    o_mas: impl Fn(&T) -> Cow<'static, str>,
) -> Option<String> {
    Some(match (&t.desde, &t.hasta) {
        (None, None) => return None,
        (Some(a), Some(b)) if a == b => a.to_string(),
        (Some(a), Some(b)) => t!("de %{a} a %{b}", a = a, b = b).into(),
        (Some(a), None) => o_mas(a).into(),
        (None, Some(b)) => t!("hasta %{b}", b = b).into(),
    })
}

/// «2019», «de 2015 a 2020», «desde 2020»…
pub fn texto_años(t: &Tramo<i32>) -> Option<String> {
    texto_tramo(t, |a| t!("desde %{a}", a = a))
}

/// «12», «de 14 a 26», «24 o más»…
pub fn texto_tramo_episodios(t: &Tramo<u32>) -> Option<String> {
    texto_tramo(t, |n| t!("%{n} o más", n = n))
}

/// Lo puesto en una fila de las que se escriben, como se escribiría.
fn escrito(f: &Filtros, fila: FilaFiltro) -> String {
    match fila {
        FilaFiltro::Año => escribir_tramo(&f.años),
        FilaFiltro::Episodios => escribir_tramo(&f.episodios),
        FilaFiltro::NotaMinima => f
            .nota_minima
            .map(|n| (f64::from(n) / 10.0).to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// Pone lo escrito en esa fila; si no hay nada, la quita. ¿Se entiende? Si no, se queda como
/// estaba.
pub fn poner_escrito(f: &mut Filtros, fila: FilaFiltro, texto: &str) -> bool {
    if texto.trim().is_empty() {
        quitar_fila(f, fila);
        return true;
    }
    let puesto = match fila {
        FilaFiltro::Año => leer_tramo(texto, AÑOS).map(|t| f.años = t),
        FilaFiltro::Episodios => leer_tramo(texto, EPISODIOS).map(|t| f.episodios = t),
        FilaFiltro::NotaMinima => leer_nota(texto).map(|n| f.nota_minima = Some(n)),
        _ => None,
    };
    puesto.is_some()
}

fn clave_temporada(t: Temporada) -> String {
    format!("{t:?}")
}

/// El valor de la opción puesta en una fila de las que solo admiten una (vacío: cualquiera).
pub fn puesta(f: &Filtros, fila: FilaFiltro) -> String {
    let valor = match fila {
        FilaFiltro::Temporada => return f.temporada.map(clave_temporada).unwrap_or_default(),
        FilaFiltro::Formato => &f.formato,
        FilaFiltro::Emision => &f.emision,
        FilaFiltro::Pais => &f.pais,
        FilaFiltro::Fuente => &f.fuente,
        _ => &None,
    };
    valor.clone().unwrap_or_default()
}

/// Lo que se pide y lo que se excluye en una fila de las que admiten varias opciones.
pub fn varias(f: &Filtros, fila: FilaFiltro) -> Option<[&[String]; 2]> {
    match fila {
        FilaFiltro::Generos => Some([&f.generos, &f.generos_excluidos]),
        FilaFiltro::Etiquetas => Some([&f.etiquetas, &f.etiquetas_excluidas]),
        _ => None,
    }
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
            if f.temporada.is_some() && f.años.vacio() {
                f.años = Tramo::solo(Temporada::actual().1);
            }
        }
        FilaFiltro::Formato => f.formato = opcional(),
        FilaFiltro::Emision => f.emision = opcional(),
        FilaFiltro::Pais => f.pais = opcional(),
        FilaFiltro::Fuente => f.fuente = opcional(),
        FilaFiltro::Generos => rotar(&mut f.generos, &mut f.generos_excluidos),
        FilaFiltro::Etiquetas => rotar(&mut f.etiquetas, &mut f.etiquetas_excluidas),
        FilaFiltro::OcultarEnLista => f.ocultar_en_lista = !f.ocultar_en_lista,
        // Se escriben: ver `poner_escrito`.
        FilaFiltro::Año | FilaFiltro::Episodios | FilaFiltro::NotaMinima => {}
    }
}

fn quitar_fila(f: &mut Filtros, fila: FilaFiltro) {
    match fila {
        FilaFiltro::Temporada => f.temporada = None,
        FilaFiltro::Año => f.años = Tramo::default(),
        FilaFiltro::Formato => f.formato = None,
        FilaFiltro::Emision => f.emision = None,
        FilaFiltro::Pais => f.pais = None,
        FilaFiltro::Fuente => f.fuente = None,
        FilaFiltro::Episodios => f.episodios = Tramo::default(),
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
    let suyo = Tramo::solo(año);
    let puesta = f.temporada == Some(temporada) && f.años == suyo;
    f.temporada = (!puesta).then_some(temporada);
    f.años = if puesta { Tramo::default() } else { suyo };
}

/// ¿Cumple el anime los filtros? (Lo mismo que pide «Buscar» a AniList, pero en local.)
/// Si falta el dato que se filtra, no cumple.
pub(super) fn cumple(m: &Media, f: &Filtros) -> bool {
    let igual = |filtro: &Option<String>, dato: &Option<String>| {
        filtro.is_none() || filtro.as_deref() == dato.as_deref()
    };
    let tiene_etiqueta = |nombre: &String| m.etiquetas.iter().any(|t| &t.name == nombre);
    (f.temporada.is_none() || f.temporada == m.temporada)
        && f.años.contiene(m.año)
        && igual(&f.formato, &m.formato)
        && igual(&f.emision, &m.emision)
        && igual(&f.pais, &m.pais)
        && igual(&f.fuente, &m.fuente)
        && f.nota_minima
            .is_none_or(|n| m.nota_media.is_some_and(|x| x >= n))
        && f.episodios.contiene(m.episodios)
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

    /// Las opciones del menú de una fila. Los géneros y las etiquetas, los que haya en AniList.
    pub fn opciones_filtro(&self, fila: FilaFiltro) -> Vec<OpcionFiltro> {
        let opcion = |valor: Cow<'static, str>, nombre: Cow<'static, str>| OpcionFiltro {
            valor,
            nombre,
            detalle: "".into(),
        };
        let catalogo = match &self.buscar.catalogo {
            Some(Carga::Lista(c)) => c,
            _ => &Catalogo::default(),
        };
        let fijas = |valores: &[&'static str], nombre: fn(&'static str) -> Cow<'static, str>| {
            valores
                .iter()
                .map(|&x| opcion(x.into(), nombre(x)))
                .collect()
        };
        let mut v: Vec<OpcionFiltro> = match fila {
            FilaFiltro::Temporada => Temporada::TODAS
                .map(|t| opcion(clave_temporada(t).into(), nombre_temporada(t)))
                .into(),
            FilaFiltro::Formato => fijas(&FORMATOS, textos::formato),
            FilaFiltro::Emision => fijas(&EMISIONES, textos::emision),
            FilaFiltro::Pais => fijas(&PAISES, textos::pais),
            FilaFiltro::Fuente => fijas(&FUENTES, textos::fuente),
            FilaFiltro::Generos => {
                let generos = catalogo.generos.iter();
                return generos
                    .map(|g| opcion(g.clone().into(), textos::genero(g).into_owned().into()))
                    .collect();
            }
            FilaFiltro::Etiquetas => {
                let etiquetas = catalogo.etiquetas.iter().filter(|e| !e.adulta);
                return etiquetas
                    .map(|e| OpcionFiltro {
                        detalle: e.category.clone().unwrap_or_default().into(),
                        ..opcion(e.name.clone().into(), e.name.clone().into())
                    })
                    .collect();
            }
            // Se escriben, o son sí o no.
            FilaFiltro::Año
            | FilaFiltro::Episodios
            | FilaFiltro::NotaMinima
            | FilaFiltro::OcultarEnLista => return Vec::new(),
        };
        v.insert(0, opcion("".into(), t!("cualquiera")));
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
            escribiendo: None,
            en_lista: self.seccion == Seccion::Lista,
        }));
    }

    pub(super) fn tecla_filtros(&mut self, t: KeyEvent, mut ed: Box<EditorFiltros>) {
        if ed.selector.is_some() {
            self.tecla_selector(t, &mut ed);
        } else if ed.escribiendo.is_some() {
            self.tecla_escribiendo(t, &mut ed);
        } else if self.tecla_panel(t, &mut ed) {
            // Cerrar aplica los cambios.
            return self.poner_filtros(ed.filtros);
        }
        self.modo = Modo::Filtros(ed);
    }

    /// En el panel, sin ningún menú abierto ni nada a medio escribir. ¿Se cierra?
    fn tecla_panel(&mut self, t: KeyEvent, ed: &mut EditorFiltros) -> bool {
        let (fila, n) = (ed.fila(), ed.filas().len());
        match self.teclado.accion(Contexto::Filtros, &t) {
            _ if t.code == KeyCode::Esc => return true,
            Some(Accion::Cerrar) => return true,
            Some(Accion::Abrir) if fila.se_escribe() => {
                let campo = Campo::con_valor(escrito(&ed.filtros, fila));
                ed.escribiendo = Some(Escribiendo::new(campo));
            }
            Some(Accion::Abrir) if fila == FilaFiltro::OcultarEnLista => {
                elegir(&mut ed.filtros, fila, "");
            }
            Some(Accion::Abrir) => self.abrir_selector(ed, fila),
            Some(Accion::Temporada) => poner_o_quitar_temporada(&mut ed.filtros),
            Some(Accion::Quitar) => quitar_fila(&mut ed.filtros, fila),
            Some(Accion::QuitarTodas) => ed.filtros = sin_filtros(&ed.filtros),
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    mover_lista(&mut ed.lista, n, d);
                } else if fila.se_escribe() {
                    // Una cifra empieza a escribir, sin tener que abrirla antes.
                    let mut e = Escribiendo::new(Campo::default());
                    if e.tecla(fila, &t, &self.teclado) == Edicion::Cambiado {
                        ed.escribiendo = Some(e);
                    }
                }
            }
        }
        false
    }

    /// Escribiendo un número en su fila. Intro lo acepta, y las flechas también, al irse a otra;
    /// Esc deja el que había.
    fn tecla_escribiendo(&mut self, t: KeyEvent, ed: &mut EditorFiltros) {
        let (fila, n) = (ed.fila(), ed.filas().len());
        let Some(e) = &mut ed.escribiendo else {
            return;
        };
        let aceptar = self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar);
        let desplazamiento = self.teclado.desplazamiento_escribiendo(&t);
        if t.code == KeyCode::Esc {
            ed.escribiendo = None;
        } else if !aceptar && desplazamiento.is_none() {
            e.tecla(fila, &t, &self.teclado);
        } else if poner_escrito(&mut ed.filtros, fila, &e.campo) {
            ed.escribiendo = None;
            mover_lista(&mut ed.lista, n, desplazamiento.unwrap_or(0));
        } else {
            e.no_vale = true;
        }
    }

    /// Abre el menú de esa fila, con lo puesto elegido o, si admite varias, delante.
    fn abrir_selector(&mut self, ed: &mut EditorFiltros, fila: FilaFiltro) {
        ed.selector = Some(match varias(&ed.filtros, fila) {
            Some(elegidas) => {
                self.pedir_catalogo();
                Selector::de_varias(elegidas.concat())
            }
            None => Selector::de_una(&self.opciones_filtro(fila), &puesta(&ed.filtros, fila)),
        });
    }

    fn tecla_selector(&mut self, t: KeyEvent, ed: &mut EditorFiltros) {
        let fila = ed.fila();
        let Some(s) = &mut ed.selector else { return };
        let opciones = s.visibles(self.opciones_filtro(fila));
        match s.tecla(&t, &self.teclado, opciones.len()) {
            Eleccion::Abierto => {}
            Eleccion::Buscando => {
                let elegidas = varias(&ed.filtros, fila).map(|v| v.concat());
                s.elegidas_delante(elegidas.unwrap_or_default());
            }
            Eleccion::Elegida(i) => {
                elegir(&mut ed.filtros, fila, &opciones[i].valor);
                if s.varias {
                    s.buscar_otra();
                } else {
                    ed.selector = None;
                }
            }
            Eleccion::Volver => ed.selector = None,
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
            assert_eq!((f.temporada, f.años), (Some(temporada), Tramo::solo(año)));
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

    #[test]
    fn leer_y_escribir_tramos() {
        let t = |desde, hasta| Some(Tramo { desde, hasta });
        for (texto, tramo) in [
            ("12", t(Some(12), Some(12))),
            ("14-26", t(Some(14), Some(26))),
            ("24+", t(Some(24), None)),
            ("-13", t(None, Some(13))),
        ] {
            assert_eq!(leer_tramo(texto, EPISODIOS), tramo, "{texto}");
            assert_eq!(escribir_tramo(&tramo.unwrap()), texto);
        }
        for (texto, tramo) in [
            (" 14 - 26 ", t(Some(14), Some(26))),
            ("26-14", t(Some(14), Some(26))),
            ("12-12", t(Some(12), Some(12))),
            ("24-", t(Some(24), None)),
            ("+24", t(Some(24), None)),
        ] {
            assert_eq!(leer_tramo(texto, EPISODIOS), tramo, "{texto}");
        }
        for texto in ["", "-", "+", "0", "1-2-3", "12+5", "14 26", "99999"] {
            assert_eq!(leer_tramo(texto, EPISODIOS), None, "{texto}");
        }
        // A medio escribir, un año todavía no lo es.
        for texto in ["20", "2015-20", "20155", "-19"] {
            assert_eq!(leer_tramo(texto, AÑOS), None, "{texto}");
        }
        let hasta = Tramo {
            desde: None,
            hasta: Some(1999),
        };
        assert_eq!(leer_tramo("-1999", AÑOS), Some(hasta));
        let textos = |texto: &str| {
            let años = leer_tramo(texto, AÑOS).and_then(|t| texto_años(&t));
            let eps = leer_tramo(texto, EPISODIOS).and_then(|t| texto_tramo_episodios(&t));
            [años, eps].map(Option::unwrap)
        };
        assert_eq!(textos("2019"), ["2019", "2019"]);
        assert_eq!(textos("2015-2020"), ["de 2015 a 2020"; 2]);
        assert_eq!(textos("2020+"), ["desde 2020", "2020 o más"]);
        assert_eq!(textos("-1999"), ["hasta 1999"; 2]);
    }

    /// La línea del panel de filtros con ese nombre.
    fn linea(app: &mut App, nombre: &str) -> String {
        let p = pantalla(app, 120, 30);
        let linea = p.lines().find(|l| l.contains(nombre));
        linea
            .unwrap_or_else(|| panic!("no está «{nombre}»:\n{p}"))
            .into()
    }

    #[test]
    fn los_numeros_se_escriben_en_su_fila() {
        let mut app = app();
        // Al llegar a la fila se dice cómo.
        assert!(!linea(&mut app, "Año").contains("escribe"));
        pulsar(&mut app, KeyCode::Down);
        let l = linea(&mut app, "› Año");
        assert!(
            l.contains("cualquiera · escribe 2019, 2015-2020, 2020+ o -1999"),
            "{l}"
        );
        // Con la primera cifra ya se escribe, y se ve lo que se entiende.
        escribir(&mut app, "2015");
        assert!(editor(&app).selector.is_none());
        let l = linea(&mut app, "› Año");
        assert!(l.contains(" 2015▏ ") && !l.contains("escribe"), "{l}");
        escribir(&mut app, "-2020");
        let l = linea(&mut app, "› Año");
        assert!(l.contains("2015-2020▏  de 2015 a 2020"), "{l}");
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Intro aceptar · ↑/↓ moverse · Esc cancelar"),
            "{p}"
        );
        assert!(editor(&app).filtros.años.vacio());
        // Las letras no son atajos, y no se escriben.
        for c in ['x', 'q', 't', 'f'] {
            pulsar(&mut app, KeyCode::Char(c));
        }
        pulsar(&mut app, KeyCode::Enter);
        let tramo = |desde, hasta| Tramo { desde, hasta };
        let años = |app: &App| editor(app).filtros.años;
        assert_eq!(años(&app), tramo(Some(2015), Some(2020)));
        assert_eq!(editor(&app).filtros.temporada, None);

        // Intro lo abre seleccionado: escribir lo sustituye, y Esc deja el que había.
        pulsar(&mut app, KeyCode::Enter);
        escribir(&mut app, "1999");
        assert!(linea(&mut app, "› Año").contains(" 1999▏ "));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(años(&app), tramo(Some(2015), Some(2020)));
        // Mover el cursor lo corrige.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Left);
        pulsar(&mut app, KeyCode::Backspace);
        pulsar(&mut app, KeyCode::Char('1'));
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(años(&app), tramo(Some(2010), Some(2015)));

        // La barra espaciadora la abre como Intro: aceptar sin escribir deja lo que había.
        pulsar(&mut app, KeyCode::Char(' '));
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(años(&app), tramo(Some(2010), Some(2015)));

        // Lo que no se entiende no se acepta, ni se pierde: se dice cómo se escribe.
        escribir(&mut app, "201");
        for tecla in [KeyCode::Enter, KeyCode::Down] {
            pulsar(&mut app, tecla);
            let ed = editor(&app);
            assert!(ed.fila() == FilaFiltro::Año && ed.escribiendo.as_ref().unwrap().no_vale);
            assert!(linea(&mut app, "› Año").contains("201▏  escribe 2019,"));
        }
        pulsar(&mut app, KeyCode::Char('9'));
        assert!(!editor(&app).escribiendo.as_ref().unwrap().no_vale);
        // Las flechas lo aceptan y van a otra fila.
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(años(&app), Tramo::solo(2019));
        assert_eq!(editor(&app).fila(), FilaFiltro::Formato);
        // Donde se elige en un menú, las cifras no escriben nada.
        pulsar(&mut app, KeyCode::Char('2'));
        assert!(editor(&app).escribiendo.is_none() && editor(&app).selector.is_none());

        // Borrarlo todo es quitarlo.
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Backspace);
        pulsar(&mut app, KeyCode::Enter);
        assert!(años(&app).vacio());
    }

    /// El panel de Buscar con estos géneros y etiquetas, en la fila de los géneros.
    fn app_con_catalogo(generos: &[&str], etiquetas: &[(&str, bool)]) -> App {
        let mut app = app();
        let etiqueta = |&(nombre, adulta): &(&str, bool)| EtiquetaCatalogo {
            name: nombre.into(),
            category: Some("Theme-Fantasy".into()),
            adulta,
        };
        app.buscar.catalogo = Some(Carga::Lista(Catalogo {
            generos: generos.iter().map(|g| g.to_string()).collect(),
            etiquetas: etiquetas.iter().map(etiqueta).collect(),
        }));
        while editor(&app).fila() != FilaFiltro::Generos {
            pulsar(&mut app, KeyCode::Down);
        }
        app
    }

    /// Los nombres de las opciones del menú abierto, en orden.
    fn opciones(app: &App) -> Vec<String> {
        let ed = editor(app);
        let s = ed.selector.as_ref().unwrap();
        let v = s.visibles(app.opciones_filtro(ed.fila()));
        v.into_iter().map(|o| o.nombre.into()).collect()
    }

    /// Con nombres de AniList que se llevan dentro unos a otros: Intro tiene que marcar el que se
    /// ha escrito.
    #[tokio::test]
    async fn sale_primero_lo_que_mas_se_parece() {
        let etiquetas = [
            "Boarding School",
            "Cold War",
            "Female Harem",
            "Male Harem",
            "School",
            "School Club",
            "Software Development",
            "War",
        ];
        let mut app = app_con_catalogo(&[], &etiquetas.map(|e| (e, false)));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(opciones(&app), etiquetas);
        for e in etiquetas {
            escribir(&mut app, &e.to_lowercase());
            assert_eq!(opciones(&app)[0], e);
            // Al marcarla, lo escrito queda seleccionado: la siguiente se escribe sin borrar.
            pulsar(&mut app, KeyCode::Enter);
        }
        assert_eq!(editor(&app).filtros.etiquetas, etiquetas);
        escribir(&mut app, "war");
        let parecidas = ["War", "Cold War", "Software Development"];
        assert_eq!(opciones(&app), parecidas);
        // Buscar en castellano no da con ellas: se dice por qué.
        escribir(&mut app, "guerra");
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("las etiquetas están en inglés"), "{p}");
    }

    #[tokio::test]
    async fn las_elegidas_salen_delante() {
        let mut app = app_con_catalogo(&["Action", "Comedy", "Drama", "Romance"], &[]);
        pulsar(&mut app, KeyCode::Enter);
        // Marcar no mueve las filas.
        pulsar(&mut app, KeyCode::End);
        for _ in 0..3 {
            pulsar(&mut app, KeyCode::PageDown);
        }
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(opciones(&app), ["Acción", "Comedia", "Drama", "Romance"]);
        assert_eq!(editor(&app).filtros.generos, ["Romance"]);
        // Al dejar de buscar o al volver a abrirlo, delante; también las excluidas.
        escribir(&mut app, "drama");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Backspace);
        let delante = ["Drama", "Romance", "Acción", "Comedia"];
        assert_eq!(opciones(&app), delante);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(editor(&app).filtros.generos_excluidos, ["Drama"]);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(opciones(&app), delante);
        // Se quita con Intro, sin tener que buscarla.
        pulsar(&mut app, KeyCode::Enter);
        assert!(editor(&app).filtros.generos_excluidos.is_empty());
    }

    #[tokio::test]
    async fn elegir_generos_y_etiquetas() {
        let mut app = app_con_catalogo(
            &["Action", "Comedy", "Romance"],
            &[("Isekai", false), ("Adulta", true)],
        );
        pulsar(&mut app, KeyCode::Home);
        for _ in 0..4 {
            pulsar(&mut app, KeyCode::Down);
        }
        // País: 3 = China.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('3'));
        // Fuente: 4 = novela ligera.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('4'));
        // Episodios y nota mínima: se escriben (la nota, también con coma).
        pulsar(&mut app, KeyCode::Down);
        escribir(&mut app, "-13");
        pulsar(&mut app, KeyCode::Down);
        escribir(&mut app, "7,5");
        let l = linea(&mut app, "› Nota mínima");
        assert!(l.contains("7,5▏  7.5 o más"), "{l}");
        pulsar(&mut app, KeyCode::Down);
        // Géneros: se busca escribiendo, también en castellano; Intro marca y no cierra.
        pulsar(&mut app, KeyCode::Enter);
        escribir(&mut app, "comedia");
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Comedia") && !p.contains("Romance"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Géneros · 1 con"), "{p}");
        // Intro dos veces: excluido.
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
        assert_eq!(opciones(&app), ["Isekai"]);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Esc);
        let f = &app.buscar.filtros;
        assert_eq!(f.generos, ["Comedy"]);
        assert_eq!(f.generos_excluidos, ["Romance"]);
        assert_eq!(f.etiquetas, ["Isekai"]);
        assert_eq!(f.pais.as_deref(), Some("CN"));
        assert_eq!(f.fuente.as_deref(), Some("LIGHT_NOVEL"));
        assert_eq!((f.episodios.desde, f.episodios.hasta), (None, Some(13)));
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
