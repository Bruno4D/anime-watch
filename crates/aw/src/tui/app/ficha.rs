//! Ficha de un anime. Cada sección tiene la suya: al cambiar de sección sigue abierta.

use super::*;

/// Ficha abierta.
pub struct VistaFicha {
    pub media_id: u64,
    pub scroll: u16,
    pub relacion: usize,
    /// Se acaba de elegir otro relacionado: al dibujarla hay que ir hasta él.
    pub ir_al_relacionado: bool,
    /// La ficha desde la que se abrió esta (un relacionado), para volver a ella tal como
    /// estaba.
    anterior: Option<Box<VistaFicha>>,
}

impl VistaFicha {
    /// ¿Se ha llegado a ella por un relacionado de otra?
    pub fn hay_anterior(&self) -> bool {
        self.anterior.is_some()
    }
}

impl App {
    /// Ficha abierta en la sección actual.
    pub fn ficha(&self) -> Option<&VistaFicha> {
        self.abiertas.get(&self.seccion)
    }

    pub fn ficha_mut(&mut self) -> Option<&mut VistaFicha> {
        self.abiertas.get_mut(&self.seccion)
    }

    pub(super) fn abrir_ficha(&mut self, media_id: u64) {
        let ficha = VistaFicha {
            media_id,
            scroll: 0,
            relacion: 0,
            ir_al_relacionado: false,
            anterior: self.cerrar_ficha().map(Box::new),
        };
        self.abiertas.insert(self.seccion, ficha);
        self.pedir_ficha(media_id);
    }

    /// Cierra la ficha del todo, aunque se haya llegado por relacionados.
    pub(super) fn cerrar_ficha(&mut self) -> Option<VistaFicha> {
        self.abiertas.remove(&self.seccion)
    }

    /// Vuelve a la ficha desde la que se abrió esta o, si no la hay, a la tabla.
    fn volver_de_la_ficha(&mut self) {
        if let Some(anterior) = self.cerrar_ficha().and_then(|f| f.anterior) {
            self.abiertas.insert(self.seccion, *anterior);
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
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Volver)
        } else {
            self.teclado.accion(Contexto::Ficha, &t)
        };
        let relaciones: Vec<u64> = self.relaciones_ficha().iter().map(|r| r.node.id).collect();
        let Some(f) = self.ficha_mut() else { return };
        let n = relaciones.len();
        match accion {
            Some(Accion::Volver) => self.volver_de_la_ficha(),
            Some(Accion::Cerrar) => {
                self.cerrar_ficha();
            }
            Some(a @ (Accion::Siguiente | Accion::Anterior)) if n > 0 => {
                let paso = if a == Accion::Siguiente { 1 } else { n - 1 };
                f.relacion = (f.relacion + paso) % n;
                f.ir_al_relacionado = true;
            }
            Some(Accion::Abrir) => {
                if let Some(&id) = relaciones.get(f.relacion) {
                    self.abrir_ficha(id);
                }
            }
            Some(_) => {}
            None if self.tecla_anime(t) => {}
            None => {
                let d = self.teclado.desplazamiento(&t);
                if let (Some(d), Some(f)) = (d, self.ficha_mut()) {
                    f.scroll = desplazar(f.scroll, d);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, pantalla, pulsar};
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

    #[tokio::test]
    async fn el_relacionado_elegido_se_ve_siempre() {
        let mut app = app_con(Default::default());
        let ficha: Ficha =
            serde_json::from_str(include_str!("../../../tests/ficha_frieren.json")).unwrap();
        let id = ficha.id;
        app.fichas.insert(id, Carga::Lista(ficha));
        app.abrir_ficha(id);
        // Están al final del texto: al abrirla no caben.
        let p = pantalla(&mut app, 100, 20);
        assert!(p.contains("Sinopsis") && !p.contains("Relacionados"), "{p}");
        let relacionados: Vec<String> = app
            .relaciones_ficha()
            .iter()
            .map(|r| r.node.title.visible().to_string())
            .collect();
        for i in [1, 2, 3, 4, 0, 1] {
            pulsar(&mut app, KeyCode::Right);
            let p = pantalla(&mut app, 100, 20);
            let elegido = p.lines().find(|l| l.contains("› "));
            assert!(
                elegido.is_some_and(|l| l.contains(&relacionados[i])),
                "falta «{}»:\n{p}",
                relacionados[i]
            );
        }
        // Con las flechas se sigue moviendo el texto.
        pulsar(&mut app, KeyCode::Home);
        let p = pantalla(&mut app, 100, 20);
        assert!(p.contains("Sinopsis") && !p.contains("Relacionados"), "{p}");
    }
}
