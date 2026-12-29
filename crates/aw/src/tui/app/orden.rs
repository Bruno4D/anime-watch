//! El orden de las tablas: los que hay en cada sección y el menú para elegirlo, igual en todas.

use std::borrow::Cow;

use aw_comun::anilist::{Filtros, OrdenBusqueda};

use super::*;

/// Orden de la Lista.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orden {
    #[default]
    Titulo,
    Emision,
    Proximo,
    Actualizado,
    Puntuacion,
    Descargados,
}

impl Orden {
    pub const TODOS: [Orden; 6] = [
        Orden::Titulo,
        Orden::Emision,
        Orden::Proximo,
        Orden::Actualizado,
        Orden::Puntuacion,
        Orden::Descargados,
    ];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Orden::Titulo => t!("título"),
            Orden::Emision => t!("emisión"),
            Orden::Proximo => t!("próximo episodio"),
            Orden::Actualizado => t!("actualizado"),
            Orden::Puntuacion => t!("nota"),
            Orden::Descargados => t!("descargados"),
        }
    }

    fn descripcion(self) -> Cow<'static, str> {
        match self {
            Orden::Titulo => t!("A → Z"),
            Orden::Emision => t!("en emisión → sin estrenar → finalizado"),
            Orden::Proximo => t!("el que se emite antes, primero"),
            Orden::Actualizado => t!("lo último que has cambiado, primero"),
            Orden::Puntuacion => t!("tu nota, de mayor a menor"),
            Orden::Descargados => t!("el siguiente por ver ya descargado, primero"),
        }
    }
}

/// Orden de los archivos de la Biblioteca.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OrdenBiblioteca {
    #[default]
    Nombre,
    Fecha,
}

impl OrdenBiblioteca {
    const TODOS: [OrdenBiblioteca; 2] = [OrdenBiblioteca::Nombre, OrdenBiblioteca::Fecha];

    fn nombre(self) -> Cow<'static, str> {
        match self {
            OrdenBiblioteca::Nombre => t!("nombre"),
            OrdenBiblioteca::Fecha => t!("fecha"),
        }
    }

    fn descripcion(self) -> Cow<'static, str> {
        match self {
            OrdenBiblioteca::Nombre => t!("por carpeta y nombre, A → Z"),
            OrdenBiblioteca::Fecha => t!("lo último descargado, primero"),
        }
    }
}

/// Orden de los resultados de Torrents.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OrdenTorrents {
    #[default]
    Fecha,
    Recomendado,
    Semillas,
    Tamaño,
}

impl OrdenTorrents {
    const TODOS: [OrdenTorrents; 4] = [
        OrdenTorrents::Fecha,
        OrdenTorrents::Recomendado,
        OrdenTorrents::Semillas,
        OrdenTorrents::Tamaño,
    ];

    fn nombre(self) -> Cow<'static, str> {
        match self {
            OrdenTorrents::Fecha => t!("fecha"),
            OrdenTorrents::Recomendado => t!("recomendado"),
            OrdenTorrents::Semillas => t!("semillas"),
            OrdenTorrents::Tamaño => t!("tamaño"),
        }
    }

    fn descripcion(self) -> Cow<'static, str> {
        match self {
            OrdenTorrents::Fecha => t!("lo último publicado, primero"),
            OrdenTorrents::Recomendado => t!("tu episodio, subtítulos, tus grupos y resolución"),
            OrdenTorrents::Semillas => t!("de más a menos semillas"),
            OrdenTorrents::Tamaño => t!("de menor a mayor"),
        }
    }
}

fn nombre_busqueda(o: OrdenBusqueda) -> Cow<'static, str> {
    match o {
        OrdenBusqueda::Relevancia => t!("relevancia"),
        OrdenBusqueda::Tendencia => t!("tendencia"),
        OrdenBusqueda::Popularidad => t!("popularidad"),
        OrdenBusqueda::Nota => t!("nota media"),
        OrdenBusqueda::Recientes => t!("más recientes"),
    }
}

fn descripcion_busqueda(o: OrdenBusqueda) -> Cow<'static, str> {
    match o {
        OrdenBusqueda::Relevancia => t!("lo más parecido; sin texto, tendencia"),
        OrdenBusqueda::Tendencia => t!("lo que más se está viendo ahora"),
        OrdenBusqueda::Popularidad => t!("los que tiene más gente en su lista"),
        OrdenBusqueda::Nota => t!("de mayor a menor"),
        OrdenBusqueda::Recientes => t!("lo último estrenado, primero"),
    }
}

/// Los órdenes entre los que se puede elegir en una sección.
#[derive(Default)]
pub struct Ordenes {
    /// Nombre y explicación de cada uno.
    pub opciones: Vec<(Cow<'static, str>, Cow<'static, str>)>,
    /// El que está puesto.
    pub actual: usize,
}

impl Ordenes {
    fn de<T: Copy + PartialEq>(
        todos: &[T],
        actual: T,
        texto: impl Fn(T) -> (Cow<'static, str>, Cow<'static, str>),
    ) -> Self {
        Self {
            opciones: todos.iter().map(|&o| texto(o)).collect(),
            actual: todos.iter().position(|&o| o == actual).unwrap_or(0),
        }
    }

    /// Nombre del que está puesto (None si en la sección no se elige).
    pub fn nombre(&self) -> Option<&str> {
        self.opciones.get(self.actual).map(|(n, _)| n.as_ref())
    }
}

impl App {
    /// Los órdenes de la tabla de la sección que se ve.
    pub fn ordenes(&self) -> Ordenes {
        match self.seccion {
            Seccion::Lista => Ordenes::de(&Orden::TODOS, self.lista.orden, |o| {
                (o.nombre(), o.descripcion())
            }),
            Seccion::Biblioteca => {
                Ordenes::de(&OrdenBiblioteca::TODOS, self.biblioteca.orden, |o| {
                    (o.nombre(), o.descripcion())
                })
            }
            Seccion::Torrents => Ordenes::de(&OrdenTorrents::TODOS, self.torrents.orden, |o| {
                (o.nombre(), o.descripcion())
            }),
            Seccion::Buscar => Ordenes::de(&OrdenBusqueda::TODOS, self.buscar.filtros.orden, |o| {
                (nombre_busqueda(o), descripcion_busqueda(o))
            }),
            Seccion::Calendario | Seccion::Opciones => Ordenes::default(),
        }
    }

    pub(super) fn abrir_ordenes(&mut self) {
        let actual = self.ordenes().actual;
        self.modo = Modo::Orden(ListState::default().with_selected(Some(actual)));
    }

    pub(super) fn tecla_orden(&mut self, t: KeyEvent, mut lista: ListState) {
        let n = self.ordenes().opciones.len();
        match tecla_menu(&self.teclado, t, &mut lista, n) {
            Menu::Abierto => self.modo = Modo::Orden(lista),
            Menu::Elegido(i) => self.poner_orden(i),
            Menu::Cancelado => {}
        }
    }

    fn poner_orden(&mut self, i: usize) {
        let s = self.seccion;
        if s == Seccion::Buscar {
            // Lo ordena AniList: hay que volver a buscar.
            let filtros = Filtros {
                orden: OrdenBusqueda::TODOS[i],
                ..self.buscar.filtros.clone()
            };
            return self.poner_filtros(filtros);
        }
        self.conservando_fila(s, |app| match s {
            Seccion::Lista => app.lista.orden = Orden::TODOS[i],
            Seccion::Biblioteca => app.biblioteca.orden = OrdenBiblioteca::TODOS[i],
            Seccion::Torrents => {
                app.torrents.orden = OrdenTorrents::TODOS[i];
                app.ordenar_torrents();
            }
            _ => {}
        });
    }
}
