//! Sección «Calendario»: lo que se emite cada semana de lo que estás viendo (y de lo pendiente
//! que esté en emisión), por día y con la hora local.

use super::*;
use crate::calendario::{Reloj, Semana};
use aw_comun::anilist::Programado;

/// Cuánto vale la semana cargada antes de volver a pedirla al entrar.
const VALIDEZ: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct VistaCalendario {
    /// Semana que se ve: 0 = esta, 1 = la siguiente, -1 = la anterior…
    pub semana: i32,
    pub tabla: TableState,
    pub ficha: Option<VistaFicha>,
    /// None hasta pedirla por primera vez.
    pub datos: Option<Carga<Vec<Programado>>>,
    /// Semana cargada y cuándo.
    cargada: Option<(i32, Instant)>,
    peticion: u64,
    pub reloj: Reloj,
}

/// Cómo va un episodio del calendario.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SituacionEpisodio {
    Visto,
    EnServidor,
    /// Emitido, sin descargar.
    SinDescargar,
    PorEmitir,
}

impl VistaCalendario {
    pub fn rango(&self) -> Semana {
        self.reloj.semana(aw_comun::ahora(), self.semana)
    }

    pub fn programados(&self) -> &[Programado] {
        match &self.datos {
            Some(Carga::Lista(v)) => v,
            _ => &[],
        }
    }

    pub fn seleccionado(&self) -> Option<&Programado> {
        self.programados().get(self.tabla.selected()?)
    }
}

/// ¿Entra en el calendario? Lo que estás viendo y lo pendiente que se esté emitiendo o esté
/// por estrenar.
fn en_calendario(e: &Entrada) -> bool {
    match e.estado {
        Estado::Current | Estado::Repeating => true,
        Estado::Planning => matches!(
            e.media.emision.as_deref(),
            Some("RELEASING" | "NOT_YET_RELEASED" | "HIATUS")
        ),
        _ => false,
    }
}

impl App {
    pub fn situacion_episodio(&self, p: &Programado) -> SituacionEpisodio {
        let progreso = self.entrada(p.media_id).map_or(0, |e| e.progreso);
        let reviendo = self
            .entrada(p.media_id)
            .is_some_and(|e| e.estado == Estado::Repeating);
        if self
            .descargados
            .get(&p.media_id)
            .is_some_and(|m| m.contains_key(&p.episodio))
        {
            SituacionEpisodio::EnServidor
        } else if p.episodio <= progreso && !reviendo {
            SituacionEpisodio::Visto
        } else if p.emision <= aw_comun::ahora() {
            SituacionEpisodio::SinDescargar
        } else {
            SituacionEpisodio::PorEmitir
        }
    }

    pub(super) fn entrar_en_calendario(&mut self) {
        let c = &self.calendario;
        let al_dia = c
            .cargada
            .is_some_and(|(s, cuando)| s == c.semana && cuando.elapsed() < VALIDEZ);
        if !al_dia {
            self.pedir_calendario();
        }
    }

    pub(super) fn pedir_calendario(&mut self) {
        let ids: Vec<u64> = self
            .mi_lista
            .entradas
            .iter()
            .filter(|e| en_calendario(e))
            .map(|e| e.media.id)
            .collect();
        if ids.is_empty() && self.mi_lista.cargando {
            // Se pide cuando llegue la lista.
            self.calendario.datos = Some(Carga::Cargando);
            self.calendario.cargada = None;
            return;
        }
        let rango = self.calendario.rango();
        self.busquedas += 1;
        let n = self.busquedas;
        let c = &mut self.calendario;
        c.peticion = n;
        c.cargada = Some((c.semana, Instant::now()));
        if !matches!(c.datos, Some(Carga::Lista(_))) {
            c.datos = Some(Carga::Cargando);
        }
        let cliente = self.cliente.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = cliente
                .programacion(&ids, rango.desde, rango.hasta)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Calendario(n, r));
        });
    }

    pub(super) fn calendario_recibido(&mut self, n: u64, r: Result<Vec<Programado>, String>) {
        if n != self.calendario.peticion {
            return;
        }
        let c = &mut self.calendario;
        let antes = c.seleccionado().map(|p| (p.media_id, p.episodio));
        match r {
            Ok(v) => {
                // Igual que antes si sigue ahí; si no, lo siguiente por emitir.
                let ahora = aw_comun::ahora();
                let pos = antes
                    .and_then(|a| v.iter().position(|p| (p.media_id, p.episodio) == a))
                    .or_else(|| v.iter().position(|p| p.emision >= ahora))
                    .or(v.len().checked_sub(1));
                c.tabla.select(pos);
                c.datos = Some(Carga::Lista(v));
            }
            Err(e) => {
                c.cargada = None;
                c.datos = Some(Carga::Error(e));
            }
        }
    }

    fn cambiar_semana(&mut self, delta: i32) {
        let c = &mut self.calendario;
        c.semana = if delta == 0 { 0 } else { c.semana + delta };
        c.tabla.select(None);
        c.datos = Some(Carga::Cargando);
        self.pedir_calendario();
    }

    pub(super) fn tecla_calendario(&mut self, t: KeyEvent) {
        if let Some(d) = desplazamiento(&t) {
            let n = self.calendario.programados().len();
            mover(&mut self.calendario.tabla, n, d);
            return;
        }
        match t.code {
            KeyCode::Right | KeyCode::Char('l') => self.cambiar_semana(1),
            KeyCode::Left | KeyCode::Char('h') => self.cambiar_semana(-1),
            KeyCode::Char('t') => self.cambiar_semana(0),
            KeyCode::Char('r') => self.pedir_calendario(),
            KeyCode::Char('q') => self.salir(),
            KeyCode::Enter | KeyCode::Char('i') => {
                if let Some(id) = self.calendario.seleccionado().map(|p| p.media_id) {
                    self.abrir_ficha(id);
                }
            }
            KeyCode::Char('b') => {
                if let Some(p) = self.calendario.seleccionado() {
                    let (id, ep) = (p.media_id, p.episodio);
                    self.buscar_torrents_episodio(id, Some(ep));
                }
            }
            KeyCode::Char('p') => self.reproducir_del_calendario(),
            KeyCode::Char('a') => {
                if let Some(p) = self.calendario.seleccionado() {
                    crate::abrir_url(&format!("https://anilist.co/anime/{}", p.media_id));
                }
            }
            _ => {}
        }
    }

    fn reproducir_del_calendario(&mut self) {
        let Some(p) = self.calendario.seleccionado() else {
            return;
        };
        let (id, ep) = (p.media_id, p.episodio);
        let titulo = self.entrada(id).map_or_else(
            || format!("anime {id}"),
            |e| e.media.titulo.preferido.clone(),
        );
        let Some(archivo) = self.descargados.get(&id).and_then(|m| m.get(&ep)).cloned() else {
            return self.avisar_error(format!(
                "El episodio {ep} de «{titulo}» no está en el servidor"
            ));
        };
        self.reproducir(&archivo, id, ep, &titulo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::pruebas::{app_con, entrada};

    #[test]
    fn situacion_de_cada_episodio() {
        let mut app = app_con(Default::default());
        let mut e = entrada(1, "Uno");
        e.progreso = 3;
        app.mi_lista.entradas = vec![e];
        let ahora = aw_comun::ahora();
        let p = |ep, emision| Programado {
            media_id: 1,
            episodio: ep,
            emision,
        };
        assert_eq!(
            app.situacion_episodio(&p(3, ahora - 100)),
            SituacionEpisodio::Visto
        );
        assert_eq!(
            app.situacion_episodio(&p(4, ahora - 100)),
            SituacionEpisodio::SinDescargar
        );
        assert_eq!(
            app.situacion_episodio(&p(5, ahora + 100)),
            SituacionEpisodio::PorEmitir
        );
    }

    #[test]
    fn quien_entra_en_el_calendario() {
        let mut e = entrada(1, "Uno");
        assert!(en_calendario(&e));
        e.estado = Estado::Planning;
        assert!(!en_calendario(&e));
        e.media.emision = Some("RELEASING".into());
        assert!(en_calendario(&e));
        e.estado = Estado::Completed;
        assert!(!en_calendario(&e));
    }
}

#[cfg(test)]
mod tests_dibujo {
    use super::*;
    use crate::tui::app::pruebas::{app_con, archivo_de, entrada, pantalla, pulsar};

    #[tokio::test]
    async fn dibuja_la_semana() {
        let mut app = app_con(Default::default());
        let mut e = entrada(1, "Frieren");
        e.progreso = 7;
        app.mi_lista.entradas = vec![e, entrada(2, "Dandadan")];
        app.descargados
            .entry(1)
            .or_default()
            .insert(8, archivo_de("Frieren 08.mkv", 1, 8));
        pulsar(&mut app, KeyCode::F(5));
        assert!(app.seccion == Seccion::Calendario);
        let ahora = aw_comun::ahora();
        let n = app.calendario.peticion;
        let p = |id, ep, emision| Programado {
            media_id: id,
            episodio: ep,
            emision,
        };
        app.calendario_recibido(
            n,
            Ok(vec![
                p(1, 8, ahora - 3600),
                p(2, 3, ahora - 60),
                p(1, 9, ahora + 7 * 86400),
            ]),
        );
        // Seleccionado: lo siguiente por emitir.
        assert_eq!(app.calendario.tabla.selected(), Some(2));
        let s = pantalla(&mut app, 110, 14);
        println!("{s}");
        assert!(s.contains("Frieren"));
        assert!(s.contains("en el servidor"));
        assert!(s.contains("sin descargar"));
        // Intro abre la ficha de ese anime.
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.ficha().map(|f| f.media_id), Some(1));
        pantalla(&mut app, 40, 10);
    }
}
