//! Sección «Calendario»: lo que se emite cada semana de lo que estás viendo (y de lo pendiente
//! que esté en emisión), por día y con la hora local.

use super::*;
use crate::calendario::{Reloj, Semana};
use crate::entradas::Buscado;
use aw_comun::anilist::Programado;

/// Cuánto vale una semana cargada antes de volver a pedirla.
const VALIDEZ: Duration = Duration::from_secs(10 * 60);
/// Al cambiar de semana se espera esto antes de pedirla: pasar varias semanas seguidas solo
/// pide la última.
const ESPERA: Duration = Duration::from_millis(400);
/// Semanas que se piden a cada lado de la que se ve, en la misma petición.
const ALREDEDOR: i32 = 1;

#[derive(Default)]
pub struct VistaCalendario {
    /// Semana que se ve: 0 = esta, 1 = la siguiente, -1 = la anterior…
    pub semana: i32,
    pub tabla: TableState,
    /// Búsqueda por título en la semana que se ve.
    pub consulta: Campo,
    /// None hasta pedirla por primera vez.
    pub datos: Option<Carga<Vec<Programado>>>,
    /// Semanas ya cargadas (por su lunes) y cuándo se pidieron.
    cache: HashMap<i64, (Instant, Vec<Programado>)>,
    /// Cuándo pedir la semana que se ve (tras cambiar de semana).
    pedir_en: Option<Instant>,
    /// Número y semanas de la última petición.
    peticion: u64,
    pedidas: Vec<Semana>,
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

    fn al_dia(&self, s: Semana) -> bool {
        self.cache
            .get(&s.desde)
            .is_some_and(|(cuando, _)| cuando.elapsed() < VALIDEZ)
    }

    /// Semanas a pedir de una vez: la que se ve y las de al lado, sin las de los extremos que
    /// ya estén cargadas.
    fn semanas_a_pedir(&self) -> Vec<Semana> {
        let ahora = aw_comun::ahora();
        let mut v: Vec<Semana> = (self.semana - ALREDEDOR..=self.semana + ALREDEDOR)
            .map(|n| self.reloj.semana(ahora, n))
            .collect();
        let vista = self.rango();
        while v.first().is_some_and(|&s| s != vista && self.al_dia(s)) {
            v.remove(0);
        }
        while v.last().is_some_and(|&s| s != vista && self.al_dia(s)) {
            v.pop();
        }
        v
    }

    /// Todo lo de la semana que se ve.
    fn programados(&self) -> &[Programado] {
        match &self.datos {
            Some(Carga::Lista(v)) => v,
            _ => &[],
        }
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
    /// Los episodios de la semana que se ve que coinciden con la búsqueda, si la hay.
    pub fn programados_visibles(&self) -> Vec<&Programado> {
        let buscado = Buscado::new(&self.calendario.consulta);
        self.calendario
            .programados()
            .iter()
            .filter(|p| {
                buscado.vacio()
                    || self
                        .entrada(p.media_id)
                        .is_some_and(|e| buscado.en_entrada(e))
            })
            .collect()
    }

    pub fn programado_seleccionado(&self) -> Option<&Programado> {
        let pos = self.calendario.tabla.selected()?;
        self.programados_visibles().get(pos).copied()
    }

    /// Posición de lo siguiente que se emite (lo último, si ya se ha emitido todo).
    pub(super) fn siguiente_emision(&self) -> usize {
        let (v, ahora) = (self.programados_visibles(), aw_comun::ahora());
        v.iter()
            .position(|p| p.emision >= ahora)
            .unwrap_or(v.len().saturating_sub(1))
    }

    /// Pone en la tabla los episodios de una semana. Si el elegido no está, lo siguiente por
    /// emitir.
    fn poner_semana(&mut self, v: Vec<Programado>) {
        let s = Seccion::Calendario;
        let fila = self.fila_elegida(s);
        self.calendario.datos = Some(Carga::Lista(v));
        self.elegir_fila_o_primera(s, fila.as_ref());
    }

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

    /// Muestra la semana que se ve si está cargada y al día. ¿Lo estaba?
    fn mostrar_de_cache(&mut self) -> bool {
        let c = &mut self.calendario;
        let desde = c.rango().desde;
        let Some(v) = c
            .cache
            .get(&desde)
            .filter(|(cuando, _)| cuando.elapsed() < VALIDEZ)
            .map(|(_, v)| v.clone())
        else {
            return false;
        };
        c.pedir_en = None;
        self.poner_semana(v);
        true
    }

    pub(super) fn entrar_en_calendario(&mut self) {
        if !self.mostrar_de_cache() {
            self.pedir_calendario();
        }
    }

    pub(super) fn tick_calendario(&mut self, ahora: Instant) {
        if self.calendario.pedir_en.is_some_and(|t| t <= ahora) {
            self.pedir_calendario();
        }
    }

    /// Ha llegado tu lista: se pide la semana si esperaba a tenerla o no se pudo cargar y, si se
    /// está viendo, se pone al día (con aw abierto se queda vieja, o empieza otra).
    pub(super) fn poner_al_dia_calendario(&mut self) {
        if let Some(Carga::Cargando | Carga::Error(_)) = self.calendario.datos {
            self.pedir_calendario();
        } else if self.seccion == Seccion::Calendario {
            self.entrar_en_calendario();
        }
    }

    pub(super) fn pedir_calendario(&mut self) {
        self.calendario.pedir_en = None;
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
            return;
        }
        let semanas = self.calendario.semanas_a_pedir();
        let (desde, hasta) = (semanas[0].desde, semanas[semanas.len() - 1].hasta);
        self.busquedas += 1;
        let n = self.busquedas;
        let c = &mut self.calendario;
        c.peticion = n;
        c.pedidas = semanas;
        if !matches!(c.datos, Some(Carga::Lista(_))) {
            c.datos = Some(Carga::Cargando);
        }
        let cliente = self.cliente.clone();
        self.lanzar(async move {
            let r = cliente.programacion(&ids, desde, hasta).await;
            Mensaje::Calendario(n, r.map_err(|e| e.to_string()))
        });
    }

    pub(super) fn calendario_recibido(&mut self, n: u64, r: Result<Vec<Programado>, String>) {
        let c = &mut self.calendario;
        if n != c.peticion {
            return;
        }
        match r {
            Ok(v) => {
                let cuando = Instant::now();
                for s in &c.pedidas {
                    let semana: Vec<Programado> = v
                        .iter()
                        .filter(|p| (s.desde..s.hasta).contains(&p.emision))
                        .cloned()
                        .collect();
                    c.cache.insert(s.desde, (cuando, semana));
                }
                // Si mientras tanto se cambió a una semana que no venía, solo se guarda.
                let vista = c.rango().desde;
                let semana = c
                    .cache
                    .get(&vista)
                    .filter(|_| c.pedidas.iter().any(|s| s.desde == vista))
                    .map(|(_, v)| v.clone());
                if let Some(v) = semana {
                    self.poner_semana(v);
                }
            }
            // Si lo que falla es recargarla, la semana que se veía sigue ahí.
            Err(e) if matches!(c.datos, Some(Carga::Lista(_))) => {
                self.avisar_error(t!("No se pudo cargar el calendario: %{e}", e = e).into())
            }
            Err(e) => c.datos = Some(Carga::Error(e)),
        }
    }

    /// Pasa tantas semanas adelante o atrás; con 0, vuelve a esta.
    pub(super) fn cambiar_semana(&mut self, delta: i32) {
        let c = &mut self.calendario;
        c.semana = if delta == 0 { 0 } else { c.semana + delta };
        if self.mostrar_de_cache() {
            return;
        }
        let c = &mut self.calendario;
        c.tabla.select(None);
        c.datos = Some(Carga::Cargando);
        c.pedir_en = Some(Instant::now() + ESPERA);
    }

    pub(super) fn accion_calendario(&mut self, a: Accion) {
        match a {
            Accion::Siguiente => self.cambiar_semana(1),
            Accion::Anterior => self.cambiar_semana(-1),
            Accion::Hoy => self.cambiar_semana(0),
            Accion::Recargar => self.pedir_calendario(),
            Accion::AbrirFicha => {
                if let Some(id) = self.media_objetivo() {
                    self.abrir_ficha(id);
                }
            }
            // El episodio de la fila, no el siguiente por ver.
            Accion::BuscarTorrents => {
                if let Some((id, ep)) = self.episodio_elegido() {
                    self.buscar_torrents_episodio(id, Some(ep));
                }
            }
            Accion::Reproducir => {
                if let Some((id, ep)) = self.episodio_elegido() {
                    let seguidos = self.sin_ver(id, ep);
                    self.reproducir_episodio(id, ep, seguidos);
                }
            }
            _ => {}
        }
    }

    fn episodio_elegido(&self) -> Option<(u64, u32)> {
        self.programado_seleccionado()
            .map(|p| (p.media_id, p.episodio))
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

    #[tokio::test]
    async fn cambiar_de_semana_espera_y_reaprovecha() {
        let mut app = app_con(Default::default());
        app.mi_lista.entradas = vec![entrada(1, "Uno")];
        let ahora = aw_comun::ahora();
        let reloj = Reloj::default();
        let sem = |n| reloj.semana(ahora, n);
        let (s0, s1) = (sem(0), sem(1));
        // Al entrar se piden juntas la anterior, esta y la siguiente.
        app.entrar_en_calendario();
        let n = app.calendario.peticion;
        assert_eq!(app.calendario.pedidas, vec![sem(-1), s0, s1]);
        let p = |ep, emision| Programado {
            media_id: 1,
            episodio: ep,
            emision,
        };
        app.calendario_recibido(n, Ok(vec![p(1, s0.desde + 60), p(2, s1.desde + 60)]));
        assert_eq!(app.calendario.programados().len(), 1);
        // La siguiente ya vino: no se pide nada.
        app.cambiar_semana(1);
        assert_eq!(app.calendario.programados()[0].episodio, 2);
        app.tick_calendario(Instant::now() + ESPERA);
        assert_eq!(app.calendario.peticion, n);
        // Varias semanas seguidas: nada hasta que pasa la espera, y solo la última.
        app.cambiar_semana(1);
        app.cambiar_semana(1);
        app.tick_calendario(Instant::now());
        assert_eq!(app.calendario.peticion, n);
        app.tick_calendario(Instant::now() + ESPERA);
        assert_eq!(app.calendario.peticion, n + 1);
        assert_eq!(app.calendario.pedidas, vec![sem(2), sem(3), sem(4)]);
        app.calendario_recibido(n + 1, Ok(vec![]));
        // A la 5: la 4 ya está, así que solo se piden la 5 y la 6.
        app.cambiar_semana(2);
        app.tick_calendario(Instant::now() + ESPERA);
        assert_eq!(app.calendario.pedidas, vec![sem(5), sem(6)]);
        // Volver a esta semana no pide nada.
        app.cambiar_semana(0);
        assert!(matches!(app.calendario.datos, Some(Carga::Lista(_))));
        app.tick_calendario(Instant::now() + ESPERA);
        assert_eq!(app.calendario.peticion, n + 2);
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
    use crate::tui::app::pruebas::{app_con, archivo_de, entrada, escribir, pantalla, pulsar};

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
        // Dentro de esta semana aunque acabe de empezar o esté terminando.
        let semana = Reloj::default().semana(ahora, 0);
        app.calendario_recibido(
            n,
            Ok(vec![
                p(1, 8, (ahora - 3600).max(semana.desde)),
                p(2, 3, (ahora - 60).max(semana.desde)),
                p(1, 9, (ahora + 60).min(semana.hasta - 1)),
            ]),
        );
        // Seleccionado: lo siguiente por emitir.
        assert_eq!(app.calendario.tabla.selected(), Some(2));
        let s = pantalla(&mut app, 110, 24);
        assert!(s.contains("Frieren"), "{s}");
        assert!(s.contains("Esta semana · "), "{s}");
        assert!(s.contains("descargado"), "{s}");
        assert!(s.contains("sin descargar"), "{s}");
        // Se busca como en las demás: por cualquiera de sus títulos, y Esc lo quita.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "dan");
        assert_eq!(app.programados_visibles().len(), 1);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.programados_visibles().len(), 3);
        app.calendario.tabla.select(Some(2));
        // Si no se puede recargar, la semana sigue ahí.
        pulsar(&mut app, KeyCode::Char('r'));
        app.calendario_recibido(app.calendario.peticion, Err("sin red".into()));
        assert_eq!(app.programados_visibles().len(), 3);
        assert!(pantalla(&mut app, 110, 24).contains("sin red"));
        // Intro abre la ficha de ese anime.
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.ficha().map(|f| f.media_id), Some(1));
        pantalla(&mut app, 40, 10);
    }

    #[tokio::test]
    async fn se_pone_al_dia_con_la_lista() {
        let mut app = app_con(Default::default());
        app.mi_lista.entradas = vec![entrada(1, "Frieren")];
        pulsar(&mut app, KeyCode::F(5));
        let n = app.calendario.peticion;
        app.calendario_recibido(n, Ok(vec![]));
        let llega_la_lista = |app: &mut App| {
            app.recibir(Mensaje::Lista(Ok(vec![entrada(1, "Frieren")])));
            app.calendario.peticion
        };
        assert_eq!(llega_la_lista(&mut app), n, "recién pedida");
        // Empieza otra semana (o ya es vieja).
        app.calendario.cache.clear();
        assert!(llega_la_lista(&mut app) > n);
        // En otra sección, no hace falta.
        app.calendario_recibido(app.calendario.peticion, Ok(vec![]));
        app.calendario.cache.clear();
        pulsar(&mut app, KeyCode::F(1));
        let n = app.calendario.peticion;
        assert_eq!(llega_la_lista(&mut app), n);
    }

    #[tokio::test]
    async fn semana_sin_nada() {
        let mut app = app_con(Default::default());
        app.mi_lista.entradas = vec![entrada(1, "Frieren")];
        pulsar(&mut app, KeyCode::F(5));
        app.calendario_recibido(app.calendario.peticion, Ok(vec![]));
        let s = pantalla(&mut app, 110, 24);
        assert!(s.contains("se emite esta semana"), "{s}");
        pulsar(&mut app, KeyCode::Right);
        let s = pantalla(&mut app, 110, 24);
        assert!(s.contains("se emite esa semana"), "{s}");
    }
}
