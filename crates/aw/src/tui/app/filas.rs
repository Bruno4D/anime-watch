//! La tabla de cada sección: sus pestañas, qué fila está elegida, moverse por ella y no
//! perderla de vista cuando cambia lo que se ve (al buscar, filtrar, ordenar o recargar).

use std::borrow::Cow;

use super::*;

/// Identidad de una fila. La posición no sirve: cambia con el orden, los filtros y los datos.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Fila {
    Anime(u64),
    Archivo(String),
    Torrent(u64),
    Episodio(u64, u32),
}

impl App {
    /// Las filas que se ven en la tabla de una sección, en orden.
    fn filas(&self, s: Seccion) -> Vec<Fila> {
        match s {
            Seccion::Lista => self
                .visibles()
                .into_iter()
                .map(|i| Fila::Anime(self.mi_lista.entradas[i].media.id))
                .collect(),
            Seccion::Biblioteca => self
                .archivos_visibles()
                .into_iter()
                .map(|i| Fila::Archivo(self.archivos[i].ruta.clone()))
                .collect(),
            Seccion::Torrents => self
                .torrents
                .resultados
                .iter()
                .map(|r| Fila::Torrent(r.id))
                .collect(),
            Seccion::Buscar => self
                .buscar
                .resultados
                .iter()
                .map(|r| Fila::Anime(r.id))
                .collect(),
            Seccion::Calendario => self
                .programados_visibles()
                .into_iter()
                .map(|p| Fila::Episodio(p.media_id, p.episodio))
                .collect(),
            Seccion::Opciones => Vec::new(),
        }
    }

    pub(super) fn tabla(&self, s: Seccion) -> Option<&TableState> {
        Some(match s {
            Seccion::Lista => &self.lista.tabla,
            Seccion::Biblioteca => &self.biblioteca.tabla,
            Seccion::Torrents => &self.torrents.tabla,
            Seccion::Buscar => &self.buscar.tabla,
            Seccion::Calendario => &self.calendario.tabla,
            Seccion::Opciones => return None,
        })
    }

    pub(super) fn tabla_mut(&mut self, s: Seccion) -> Option<&mut TableState> {
        Some(match s {
            Seccion::Lista => &mut self.lista.tabla,
            Seccion::Biblioteca => &mut self.biblioteca.tabla,
            Seccion::Torrents => &mut self.torrents.tabla,
            Seccion::Buscar => &mut self.buscar.tabla,
            Seccion::Calendario => &mut self.calendario.tabla,
            Seccion::Opciones => return None,
        })
    }

    pub(super) fn fila_elegida(&self, s: Seccion) -> Option<Fila> {
        let pos = self.tabla(s)?.selected()?;
        self.filas(s).into_iter().nth(pos)
    }

    /// ¿Hay una fila elegida en la sección que se ve? (Con la tabla vacía, no.)
    pub fn hay_fila(&self) -> bool {
        self.fila_elegida(self.seccion).is_some()
    }

    /// Deja elegida esa fila. Si ya no se ve (o es None), la que haya quedado en su sitio.
    /// ¿Se ve?
    pub(super) fn elegir_fila(&mut self, s: Seccion, fila: Option<&Fila>) -> bool {
        let filas = self.filas(s);
        let Some(tabla) = self.tabla_mut(s) else {
            return false;
        };
        match fila.and_then(|f| filas.iter().position(|x| x == f)) {
            Some(pos) => {
                tabla.select(Some(pos));
                true
            }
            None => {
                ajustar(tabla, filas.len());
                false
            }
        }
    }

    /// Deja elegida esa fila o, si ya no está, la primera.
    pub(super) fn elegir_fila_o_primera(&mut self, s: Seccion, fila: Option<&Fila>) {
        if !self.elegir_fila(s, fila) {
            self.primera_fila(s);
        }
    }

    /// Hace un cambio (de orden, de filtros, de datos…) sin perder de vista la fila elegida.
    pub(super) fn conservando_fila<T>(
        &mut self,
        s: Seccion,
        cambio: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let fila = self.fila_elegida(s);
        let r = cambio(self);
        self.elegir_fila(s, fila.as_ref());
        r
    }

    /// Al principio de la tabla (en el Calendario, a lo siguiente por emitir).
    pub(super) fn primera_fila(&mut self, s: Seccion) {
        let n = self.filas(s).len();
        let pos = match s {
            Seccion::Calendario => self.siguiente_emision(),
            _ => 0,
        };
        if let Some(tabla) = self.tabla_mut(s) {
            *tabla.offset_mut() = 0;
            tabla.select((n > 0).then_some(pos));
        }
    }

    /// Mueve la fila elegida de la sección que se ve.
    pub(super) fn mover_seleccion(&mut self, delta: isize) {
        let s = self.seccion;
        let n = self.filas(s).len();
        let Some(pos) = self.tabla_mut(s).and_then(|t| mover(t, n, delta)) else {
            return;
        };
        match s {
            Seccion::Torrents => self.comprobar_luego(pos),
            Seccion::Buscar => self.cargar_si_falta_poco(pos),
            _ => {}
        }
    }

    // ---------- pestañas ----------

    /// Las pestañas de la sección (nombre y cuántas filas tiene cada una) y cuál se ve.
    pub fn pestañas(&self) -> (Vec<(Cow<'static, str>, usize)>, usize) {
        match self.seccion {
            Seccion::Lista => {
                let v = Grupo::TODOS.iter().zip(self.cuentas());
                let actual = Grupo::TODOS.iter().position(|&g| g == self.lista.grupo);
                (
                    v.map(|(g, n)| (g.nombre(), n)).collect(),
                    actual.unwrap_or(0),
                )
            }
            Seccion::Biblioteca => {
                let v = PestañaBiblioteca::TODAS.iter();
                let actual = PestañaBiblioteca::TODAS
                    .iter()
                    .position(|&p| p == self.biblioteca.pestaña);
                (
                    v.map(|&p| (p.nombre(), self.cuenta_biblioteca(p)))
                        .collect(),
                    actual.unwrap_or(0),
                )
            }
            _ => (Vec::new(), 0),
        }
    }

    pub(super) fn ir_a_la_pestaña(&mut self, i: usize) {
        match self.seccion {
            Seccion::Lista if i < Grupo::TODOS.len() => {
                self.lista.grupo = Grupo::TODOS[i];
                self.lista.vuelta = None;
            }
            Seccion::Biblioteca if i < PestañaBiblioteca::TODAS.len() => {
                self.biblioteca.pestaña = PestañaBiblioteca::TODAS[i];
                self.biblioteca.vuelta = None;
            }
            _ => return,
        }
        self.primera_fila(self.seccion);
    }

    /// A la pestaña siguiente o a la anterior, dando la vuelta.
    pub(super) fn pasar_de_pestaña(&mut self, delta: isize) {
        let (pestañas, actual) = self.pestañas();
        let n = pestañas.len();
        if n > 0 {
            self.ir_a_la_pestaña((actual + n).saturating_add_signed(delta) % n);
        }
    }
}

/// Deja la selección de una tabla de `n` filas dentro de los límites (la primera si no había).
fn ajustar(tabla: &mut TableState, n: usize) {
    match (n, tabla.selected()) {
        (0, _) => tabla.select(None),
        (_, None) => tabla.select(Some(0)),
        (_, Some(s)) if s >= n => tabla.select(Some(n - 1)),
        _ => {}
    }
}

/// Mueve la selección de una tabla de `n` filas `delta` posiciones, sin salirse. Devuelve la
/// nueva posición.
fn mover(tabla: &mut TableState, n: usize, delta: isize) -> Option<usize> {
    let ultima = n.checked_sub(1)?;
    let actual = tabla.selected().unwrap_or(0).min(ultima);
    let nuevo = actual.saturating_add_signed(delta).min(ultima);
    tabla.select(Some(nuevo));
    Some(nuevo)
}

/// Lo mismo en la lista de un menú o un diálogo.
pub(super) fn mover_lista(lista: &mut ListState, n: usize, delta: isize) {
    let ultima = n.checked_sub(1);
    lista.select(ultima.map(|u| {
        let actual = lista.selected().unwrap_or(0).min(u);
        actual.saturating_add_signed(delta).min(u)
    }));
}
