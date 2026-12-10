//! Ficha de un anime. La Lista, Torrents, Buscar y Calendario tienen cada una la suya.

use super::*;

/// Ficha abierta. `historial` permite volver atrás al navegar por relaciones.
pub struct VistaFicha {
    pub media_id: u64,
    pub scroll: u16,
    pub relacion: usize,
    historial: Vec<u64>,
}

impl App {
    /// Ficha abierta en la sección actual.
    pub fn ficha(&self) -> Option<&VistaFicha> {
        match self.seccion {
            Seccion::Torrents => self.torrents.ficha.as_ref(),
            Seccion::Buscar => self.buscar.ficha.as_ref(),
            Seccion::Calendario => self.calendario.ficha.as_ref(),
            _ => self.lista.ficha.as_ref(),
        }
    }

    pub fn ficha_mut(&mut self) -> &mut Option<VistaFicha> {
        match self.seccion {
            Seccion::Torrents => &mut self.torrents.ficha,
            Seccion::Buscar => &mut self.buscar.ficha,
            Seccion::Calendario => &mut self.calendario.ficha,
            _ => &mut self.lista.ficha,
        }
    }

    pub(super) fn abrir_ficha(&mut self, media_id: u64) {
        let historial = match self.ficha_mut().take() {
            Some(mut f) => {
                f.historial.push(f.media_id);
                f.historial
            }
            None => Vec::new(),
        };
        *self.ficha_mut() = Some(VistaFicha {
            media_id,
            scroll: 0,
            relacion: 0,
            historial,
        });
        self.pedir_ficha(media_id);
    }

    pub(super) fn cerrar_ficha(&mut self) {
        let Some(mut f) = self.ficha_mut().take() else {
            return;
        };
        if let Some(anterior) = f.historial.pop() {
            *self.ficha_mut() = Some(VistaFicha {
                media_id: anterior,
                scroll: 0,
                relacion: 0,
                historial: f.historial,
            });
        }
    }

    /// Relaciones de anime (no manga) de la ficha abierta.
    pub fn relaciones_ficha(&self) -> Vec<&anilist::Relacion> {
        let Some(f) = self.ficha() else { return vec![] };
        match self.fichas.get(&f.media_id) {
            Some(Carga::Lista(ficha)) => ficha
                .relations
                .edges
                .iter()
                .filter(|r| r.node.tipo == "ANIME")
                .collect(),
            _ => vec![],
        }
    }

    pub(super) fn tecla_ficha(&mut self, t: KeyEvent) {
        if self.tecla_entrada(t) {
            return;
        }
        let num_relaciones = self.relaciones_ficha().len();
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Volver)
        } else {
            self.teclado.accion(Contexto::Ficha, &t)
        };
        let desplazamiento = self.teclado.desplazamiento(&t);
        let Some(f) = self.ficha_mut().as_mut() else {
            return;
        };
        match accion {
            Some(Accion::Volver) => self.cerrar_ficha(),
            // Cerrar sale de la ficha del todo, aunque se haya llegado por relacionados.
            Some(Accion::Cerrar) => *self.ficha_mut() = None,
            Some(Accion::Siguiente) if num_relaciones > 0 => {
                f.relacion = (f.relacion + 1) % num_relaciones
            }
            Some(Accion::Anterior) if num_relaciones > 0 => {
                f.relacion = (f.relacion + num_relaciones - 1) % num_relaciones
            }
            Some(Accion::Abrir) => {
                let sel = f.relacion;
                let id = self.relaciones_ficha().get(sel).map(|r| r.node.id);
                if let Some(id) = id {
                    self.abrir_ficha(id);
                }
            }
            Some(_) => {}
            None => match desplazamiento {
                Some(isize::MIN) => f.scroll = 0,
                // Hasta el final no: no se sabe aquí cuánto ocupa.
                Some(isize::MAX) | None => {}
                Some(d) => f.scroll = f.scroll.saturating_add_signed(d as i16),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, pulsar};
    use super::*;

    #[tokio::test]
    async fn esc_vuelve_al_relacionado_y_q_sale_del_todo() {
        let mut app = app_con(Default::default());
        app.seccion = Seccion::Buscar;
        app.abrir_ficha(1);
        app.abrir_ficha(2);
        app.abrir_ficha(3);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.ficha().map(|f| f.media_id), Some(2));
        pulsar(&mut app, KeyCode::Char('q'));
        assert!(app.ficha().is_none());
    }
}
