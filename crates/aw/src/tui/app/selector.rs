//! El menú para elegir el valor de un filtro, igual en los de anime y en los de Torrents: con las
//! flechas e Intro y, donde solo se elige una opción, también con su número. Si hay más opciones
//! que números, se busca escribiendo.

use std::borrow::Cow;

use super::*;
use crate::entradas::Buscado;

/// Una opción: su valor (vacío: sin filtrar), cómo se llama y qué es.
pub struct OpcionFiltro {
    pub valor: Cow<'static, str>,
    pub nombre: Cow<'static, str>,
    pub detalle: Cow<'static, str>,
}

pub struct Selector {
    /// Lo que se busca, en las listas largas.
    pub consulta: Option<Campo>,
    /// Se pueden elegir varias: Intro marca la opción y el menú sigue abierto.
    pub varias: bool,
    pub lista: ListState,
    /// Las que salen delante mientras no se busca nada: las ya elegidas. Se quedan donde están al
    /// marcar y desmarcar, para no mover las filas.
    primeras: Vec<String>,
}

/// Qué ha hecho una tecla en el menú.
pub(super) enum Eleccion {
    /// Nada, o moverse.
    Abierto,
    /// Cambiar lo que se busca.
    Buscando,
    /// Elegir esa opción, de las que se ven.
    Elegida(usize),
    Volver,
}

impl Selector {
    /// Para elegir una, empezando por la puesta.
    pub(super) fn de_una(opciones: &[OpcionFiltro], puesta: &str) -> Self {
        let puesta = opciones.iter().position(|o| o.valor == puesta);
        Self {
            consulta: (opciones.len() > 9).then(Campo::default),
            varias: false,
            lista: ListState::default().with_selected(Some(puesta.unwrap_or(0))),
            primeras: Vec::new(),
        }
    }

    /// Para elegir varias, con las ya elegidas delante.
    pub(super) fn de_varias(elegidas: Vec<String>) -> Self {
        Self {
            consulta: Some(Campo::default()),
            varias: true,
            lista: ListState::default().with_selected(Some(0)),
            primeras: elegidas,
        }
    }

    /// Las opciones que se ven: las que coinciden con lo escrito, de más a menos parecidas.
    pub fn visibles(&self, opciones: Vec<OpcionFiltro>) -> Vec<OpcionFiltro> {
        let buscado = Buscado::new(self.consulta.as_deref().unwrap_or_default());
        let orden = |o: &OpcionFiltro| {
            if buscado.vacio() {
                return Some(u8::from(!self.primeras.iter().any(|p| *p == o.valor)));
            }
            // También por el valor: los géneros, en inglés, y los idiomas, por su código.
            let textos = [&o.nombre, &o.valor].into_iter();
            textos.filter_map(|t| buscado.distancia(t)).min()
        };
        let mut v: Vec<_> = opciones
            .into_iter()
            .filter_map(|o| Some((orden(&o)?, o)))
            .collect();
        v.sort_by_key(|(orden, _)| *orden);
        v.into_iter().map(|(_, o)| o).collect()
    }

    /// Lo escrito ya ha servido: lo siguiente que se escriba es otra búsqueda.
    pub(super) fn buscar_otra(&mut self) {
        if let Some(c) = &mut self.consulta {
            c.seleccionar();
        }
    }

    pub(super) fn elegidas_delante(&mut self, elegidas: Vec<String>) {
        self.primeras = elegidas;
    }

    /// Una tecla, con `n` opciones a la vista.
    pub(super) fn tecla(&mut self, t: &KeyEvent, teclado: &Teclado, n: usize) -> Eleccion {
        let accion = teclado.accion(Contexto::Selector, t);
        let elegida = match t.code {
            KeyCode::Esc => return Eleccion::Volver,
            _ if accion == Some(Accion::Elegir) => self.lista.selected(),
            // Ninguna opción de las que se eligen de una en una lleva números en el nombre.
            KeyCode::Char(c @ '1'..='9') if !self.varias => Some(c as usize - '1' as usize),
            _ => return self.moverse_o_buscar(t, teclado, n),
        };
        match elegida.filter(|&i| i < n) {
            Some(i) => Eleccion::Elegida(i),
            None => Eleccion::Abierto,
        }
    }

    fn moverse_o_buscar(&mut self, t: &KeyEvent, teclado: &Teclado, n: usize) -> Eleccion {
        // Donde se busca, las letras y ←/→ son del texto.
        let desplazamiento = match self.consulta {
            Some(_) => teclado.desplazamiento_escribiendo(t),
            None => teclado.desplazamiento(t),
        };
        if let Some(d) = desplazamiento {
            mover_lista(&mut self.lista, n, d);
        } else if let Some(c) = &mut self.consulta {
            if c.tecla(t, teclado) == Edicion::Cambiado {
                self.lista = ListState::default().with_selected(Some(0));
                return Eleccion::Buscando;
            }
        } else if teclado.accion(Contexto::Selector, t) == Some(Accion::Volver) {
            return Eleccion::Volver;
        }
        Eleccion::Abierto
    }
}
