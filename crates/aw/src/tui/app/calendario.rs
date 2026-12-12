//! Sección «Calendario»: lo que se emite cada semana de lo que estás viendo (y de lo pendiente
//! que esté en emisión), por día y con la hora local.

use super::*;
use crate::calendario::{Reloj, Semana};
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
    pub ficha: Option<VistaFicha>,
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

/// Pone en la tabla los episodios de una semana, conservando la selección si sigue ahí; si
/// no, lo siguiente por emitir.
fn poner_lista(c: &mut VistaCalendario, v: Vec<Programado>) {
    let antes = c.seleccionado().map(|p| (p.media_id, p.episodio));
    let ahora = aw_comun::ahora();
    let pos = antes
        .and_then(|a| v.iter().position(|p| (p.media_id, p.episodio) == a))
        .or_else(|| v.iter().position(|p| p.emision >= ahora))
        .or(v.len().checked_sub(1));
    c.tabla.select(pos);
    c.datos = Some(Carga::Lista(v));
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
        poner_lista(c, v);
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
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = cliente
                .programacion(&ids, desde, hasta)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Calendario(n, r));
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
                if let Some((_, v)) = c
                    .cache
                    .get(&vista)
                    .filter(|_| c.pedidas.iter().any(|s| s.desde == vista))
                {
                    poner_lista(c, v.clone());
                }
            }
            Err(e) => c.datos = Some(Carga::Error(e)),
        }
    }

    fn cambiar_semana(&mut self, delta: i32) {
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

    pub(super) fn tecla_calendario(&mut self, t: KeyEvent) {
        let Some(accion) = self.teclado.accion(Contexto::Calendario, &t) else {
            if let Some(d) = self.teclado.desplazamiento(&t) {
                let n = self.calendario.programados().len();
                mover(&mut self.calendario.tabla, n, d);
            }
            return;
        };
        match accion {
            Accion::Siguiente => self.cambiar_semana(1),
            Accion::Anterior => self.cambiar_semana(-1),
            Accion::Hoy => self.cambiar_semana(0),
            Accion::Recargar => self.pedir_calendario(),
            Accion::Salir => self.salir(),
            Accion::AbrirFicha => {
                if let Some(id) = self.calendario.seleccionado().map(|p| p.media_id) {
                    self.abrir_ficha(id);
                }
            }
            Accion::BuscarTorrents => {
                if let Some(p) = self.calendario.seleccionado() {
                    let (id, ep) = (p.media_id, p.episodio);
                    self.buscar_torrents_episodio(id, Some(ep));
                }
            }
            Accion::Reproducir => self.reproducir_del_calendario(),
            Accion::AbrirAnilist => {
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
            || t!("anime %{id}", id = id).into(),
            |e| e.media.titulo.visible().to_string(),
        );
        let Some(archivo) = self.descargados.get(&id).and_then(|m| m.get(&ep)).cloned() else {
            return self.avisar_error(
                t!(
                    "El episodio %{ep} de «%{titulo}» no está en el servidor",
                    ep = ep,
                    titulo = titulo
                )
                .into(),
            );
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
                p(1, 9, ahora + 60),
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
