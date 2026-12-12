//! Tu lista de AniList y los cambios aún no enviados, sin nada de la interfaz.
//!
//! Los cambios se aplican al momento en local y se encolan; se envían tras una pequeña espera
//! (para agrupar pulsaciones seguidas de `+`) y, si fallan, se reintentan. Lo que quede sin
//! enviar al salir se guarda en disco y se envía la próxima vez. `MiLista` decide qué enviar y
//! cuándo; quien la usa hace las peticiones y le devuelve las respuestas.
//!
//! También recuerda cómo estaba cada anime antes de los últimos cambios de esta sesión, para
//! deshacerlos: deshacer es un cambio más, que se envía igual.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use aw_comun::anilist::{self, Cambios, Entrada, Estado};

use crate::{config, entradas};

/// Espera antes de enviar un cambio, para agrupar pulsaciones seguidas de `+`.
const ESPERA_ENVIO: Duration = Duration::from_millis(1200);
/// Espera antes de reintentar un envío fallido.
const ESPERA_REINTENTO: Duration = Duration::from_secs(20);
/// Cuántos cambios se pueden deshacer.
const MAX_DESHACER: usize = 20;

struct Pendiente {
    cambios: Cambios,
    enviar_en: Instant,
}

/// Qué pasó con un envío.
pub enum Guardado {
    /// AniList lo aceptó.
    Hecho,
    /// Falló por algo pasajero; se reintentará sola.
    Reintento(anilist::Error),
    /// AniList lo rechazó: hay que volver a cargar la lista para ver qué quedó.
    Rechazado(anilist::Error),
    /// Se guardó algo que mientras tanto se deshizo (añadirlo a la lista): hay que quitar
    /// de AniList esta entrada (id de entrada).
    Quitar(u64),
}

/// Cómo estaba un anime antes de un cambio.
struct Antes {
    media_id: u64,
    /// Progreso, estado y nota; None si no estaba en tu lista.
    valores: Option<(u32, Estado, f64)>,
}

/// Qué se deshizo.
pub enum Deshecho {
    /// Vuelve a como estaba (ya aplicado y encolado).
    Valores {
        titulo: String,
        progreso: u32,
        total: Option<u32>,
        estado: Estado,
    },
    /// No estaba en tu lista: se quita. Con `borrar`, hay que quitar ya esa entrada de
    /// AniList (id de entrada); sin él, se quitará cuando AniList confirme el envío.
    Quitado {
        media_id: u64,
        titulo: Option<String>,
        borrar: Option<u64>,
    },
}

/// Resultado de un cambio local, para avisar al usuario.
pub struct Cambio {
    pub titulo: String,
    /// Nuevo estado, si ha cambiado.
    pub estado: Option<Estado>,
}

#[derive(Default)]
pub struct MiLista {
    pub entradas: Vec<Entrada>,
    pendientes: HashMap<u64, Pendiente>,
    /// Envíos en curso.
    pub enviando: usize,
    /// Cargando la lista entera.
    pub cargando: bool,
    /// Cómo estaba todo antes de los últimos cambios (el último, al final).
    historial: Vec<Antes>,
    /// Añadidos a la lista que se han deshecho: si AniList confirma el envío, hay que
    /// quitarlos.
    por_quitar: HashSet<u64>,
}

impl MiLista {
    /// La lista guardada de la última vez (para arrancar al instante y sin conexión) y los
    /// cambios que quedaron sin enviar, que se envían enseguida.
    pub fn guardada() -> Self {
        let enviar_en = Instant::now();
        let mut l = Self {
            entradas: config::cargar_cache_lista().unwrap_or_default(),
            pendientes: config::cargar_pendientes()
                .into_iter()
                .map(|(id, cambios)| (id, Pendiente { cambios, enviar_en }))
                .collect(),
            ..Default::default()
        };
        l.aplicar_pendientes_locales();
        l
    }

    /// Guarda en disco la lista y lo que no se haya podido enviar. Devuelve cuántos cambios
    /// quedan.
    pub fn guardar(&self) -> usize {
        let pendientes: HashMap<u64, Cambios> = self
            .pendientes
            .iter()
            .map(|(id, p)| (*id, p.cambios.clone()))
            .collect();
        if let Err(e) = config::guardar_pendientes(&pendientes) {
            eprintln!(
                "{}",
                t!("No se pudieron guardar los cambios pendientes: %{e}", e = e : {:#})
            );
        }
        let _ = config::guardar_cache_lista(&self.entradas);
        pendientes.len()
    }

    pub fn entrada(&self, media_id: u64) -> Option<&Entrada> {
        self.entradas.iter().find(|e| e.media.id == media_id)
    }

    fn entrada_mut(&mut self, media_id: u64) -> Option<&mut Entrada> {
        self.entradas.iter_mut().find(|e| e.media.id == media_id)
    }

    pub fn sin_guardar(&self, media_id: u64) -> bool {
        self.pendientes.contains_key(&media_id)
    }

    pub fn num_pendientes(&self) -> usize {
        self.pendientes.len()
    }

    /// ¿No queda nada por enviar ni en camino?
    pub fn al_dia(&self) -> bool {
        self.pendientes.is_empty() && self.enviando == 0
    }

    // ---------- envíos ----------

    /// Cambios que toca enviar ya (todos, con `todos`). Se cuentan como en camino: hay que
    /// devolver la respuesta de cada uno con [`MiLista::guardado`].
    pub fn por_enviar(&mut self, ahora: Instant, todos: bool) -> Vec<(u64, Cambios)> {
        let listos: Vec<u64> = self
            .pendientes
            .iter()
            .filter(|(_, p)| todos || p.enviar_en <= ahora)
            .map(|(id, _)| *id)
            .collect();
        let envios: Vec<(u64, Cambios)> = listos
            .into_iter()
            .filter_map(|id| Some((id, self.pendientes.remove(&id)?.cambios)))
            .collect();
        self.enviando += envios.len();
        envios
    }

    /// Respuesta de AniList a un envío de [`MiLista::por_enviar`].
    pub fn guardado(
        &mut self,
        media_id: u64,
        cambios: Cambios,
        r: Result<Entrada, anilist::Error>,
    ) -> Guardado {
        self.enviando = self.enviando.saturating_sub(1);
        let e = match r {
            Ok(entrada) if self.por_quitar.contains(&media_id) => {
                return Guardado::Quitar(entrada.id);
            }
            Ok(entrada) => {
                // Si mientras tanto hubo más cambios locales, se conserva la versión local.
                if !self.pendientes.contains_key(&media_id) {
                    match self.entrada_mut(media_id) {
                        Some(e) => *e = entrada,
                        // Recién añadido a la lista.
                        None => self.entradas.push(entrada),
                    }
                }
                return Guardado::Hecho;
            }
            Err(e) => e,
        };
        if matches!(e, anilist::Error::NoAutorizado | anilist::Error::Api(_)) {
            return Guardado::Rechazado(e);
        }
        if self.por_quitar.contains(&media_id) {
            // Ya no hace falta: se deshizo.
            return Guardado::Hecho;
        }
        let espera = match e {
            anilist::Error::Limite(s) => Duration::from_secs(s),
            _ => ESPERA_REINTENTO,
        };
        // Lo que se cambió mientras tanto manda sobre lo que falló.
        let previos = self
            .pendientes
            .remove(&media_id)
            .map(|p| p.cambios)
            .unwrap_or_default();
        let cambios = entradas::combinar(cambios, previos);
        let enviar_en = Instant::now() + espera;
        self.pendientes
            .insert(media_id, Pendiente { cambios, enviar_en });
        Guardado::Reintento(e)
    }

    /// La lista recién descargada, con los cambios aún no enviados aplicados encima.
    pub fn recibida(&mut self, entradas: Vec<Entrada>) {
        self.cargando = false;
        self.entradas = entradas;
        self.aplicar_pendientes_locales();
        let _ = config::guardar_cache_lista(&self.entradas);
    }

    fn aplicar_pendientes_locales(&mut self) {
        for e in &mut self.entradas {
            if let Some(p) = self.pendientes.get(&e.media.id) {
                if let Some(v) = p.cambios.progreso {
                    e.progreso = v;
                }
                if let Some(v) = p.cambios.estado {
                    e.estado = v;
                }
                if let Some(v) = p.cambios.puntuacion {
                    e.puntuacion = f64::from(v);
                }
            }
        }
    }

    fn encolar(&mut self, media_id: u64, cambios: Cambios) {
        self.por_quitar.remove(&media_id);
        let previos = self
            .pendientes
            .remove(&media_id)
            .map(|p| p.cambios)
            .unwrap_or_default();
        let cambios = entradas::combinar(previos, cambios);
        let enviar_en = Instant::now() + ESPERA_ENVIO;
        self.pendientes
            .insert(media_id, Pendiente { cambios, enviar_en });
    }

    // ---------- deshacer ----------

    /// Cómo está ahora un anime, para poder volver ahí.
    fn foto(&self, media_id: u64) -> Antes {
        Antes {
            media_id,
            valores: self
                .entrada(media_id)
                .map(|e| (e.progreso, e.estado, e.puntuacion)),
        }
    }

    fn apuntar(&mut self, antes: Antes) {
        if self.historial.len() >= MAX_DESHACER {
            self.historial.remove(0);
        }
        self.historial.push(antes);
    }

    /// Deshace el último cambio. None si no queda nada que deshacer.
    pub fn deshacer(&mut self) -> Option<Deshecho> {
        loop {
            let antes = self.historial.pop()?;
            let id = antes.media_id;
            let Some((progreso, estado, puntuacion)) = antes.valores else {
                // No estaba: se quita.
                self.pendientes.remove(&id);
                self.por_quitar.insert(id);
                let (titulo, borrar) = match self.entradas.iter().position(|e| e.media.id == id) {
                    Some(i) => {
                        let e = self.entradas.remove(i);
                        (Some(e.media.titulo.visible().to_string()), Some(e.id))
                    }
                    None => (None, None),
                };
                return Some(Deshecho::Quitado {
                    media_id: id,
                    titulo,
                    borrar,
                });
            };
            // Si ya no está (p. ej. lo quitaste en la web y se recargó), se pasa al anterior.
            let Some(e) = self.entrada_mut(id) else {
                continue;
            };
            let cambios = Cambios {
                progreso: (e.progreso != progreso).then_some(progreso),
                estado: (e.estado != estado).then_some(estado),
                puntuacion: (e.puntuacion != puntuacion).then_some(puntuacion.round() as u32),
            };
            (e.progreso, e.estado, e.puntuacion) = (progreso, estado, puntuacion);
            let deshecho = Deshecho::Valores {
                titulo: e.media.titulo.visible().to_string(),
                progreso,
                total: e.media.episodios,
                estado,
            };
            if cambios != Cambios::default() {
                self.encolar(id, cambios);
            }
            return Some(deshecho);
        }
    }

    // ---------- cambios ----------

    /// Suma `delta` episodios (con los cambios de estado automáticos). None si no está en la
    /// lista o no cambia nada.
    pub fn sumar_progreso(&mut self, media_id: u64, delta: i64) -> Option<Cambio> {
        let antes = self.foto(media_id);
        let e = self.entrada_mut(media_id)?;
        let cambios = entradas::cambiar_progreso(e, i64::from(e.progreso) + delta)?;
        let cambio = Cambio {
            titulo: e.media.titulo.visible().to_string(),
            estado: (e.estado != antes.valores?.1).then_some(e.estado),
        };
        self.encolar(media_id, cambios);
        self.apuntar(antes);
        Some(cambio)
    }

    /// Cambia el estado. Si no está en la lista, la añade (`episodios`: total, si se sabe,
    /// para poner el progreso al completarla). None si ya tenía ese estado.
    pub fn cambiar_estado(
        &mut self,
        media_id: u64,
        estado: Estado,
        episodios: Option<u32>,
    ) -> Option<()> {
        let antes = self.foto(media_id);
        let mut cambios = Cambios {
            estado: Some(estado),
            ..Default::default()
        };
        let total = match self.entrada_mut(media_id) {
            Some(e) if e.estado == estado => return None,
            Some(e) => {
                e.estado = estado;
                e.media.episodios
            }
            // No está en la lista: aparece cuando AniList confirma (ver `guardado`).
            None => episodios,
        };
        // Igual que en la web de AniList: completar pone el progreso al total.
        if estado == Estado::Completed
            && let Some(total) = total
        {
            if let Some(e) = self.entrada_mut(media_id) {
                e.progreso = total;
            }
            cambios.progreso = Some(total);
        }
        self.encolar(media_id, cambios);
        self.apuntar(antes);
        Some(())
    }

    /// Pone la nota (0-100). None si no está en la lista.
    pub fn puntuar(&mut self, media_id: u64, valor: u32) -> Option<()> {
        let antes = self.foto(media_id);
        let e = self.entrada_mut(media_id)?;
        if e.puntuacion == f64::from(valor) {
            return Some(());
        }
        e.puntuacion = f64::from(valor);
        self.encolar(
            media_id,
            Cambios {
                puntuacion: Some(valor),
                ..Default::default()
            },
        );
        self.apuntar(antes);
        Some(())
    }

    /// Marca visto el episodio `episodio` si el progreso iba por debajo. Volver a ver el 1
    /// de algo completado lo pasa a «Reviendo». None si no cambia nada.
    pub fn marcar_visto(&mut self, media_id: u64, episodio: u32) -> Option<Cambio> {
        let antes = self.foto(media_id);
        let e = self.entrada_mut(media_id)?;
        let reviendo = e.estado == Estado::Completed && episodio == 1;
        if e.progreso >= episodio && !reviendo {
            return None;
        }
        let cambios = if reviendo {
            e.estado = Estado::Repeating;
            e.progreso = 1;
            Cambios {
                progreso: Some(1),
                estado: Some(Estado::Repeating),
                ..Default::default()
            }
        } else {
            entradas::cambiar_progreso(e, i64::from(episodio))?
        };
        let cambio = Cambio {
            titulo: e.media.titulo.visible().to_string(),
            estado: Some(e.estado),
        };
        self.encolar(media_id, cambios);
        self.apuntar(antes);
        Some(cambio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::pruebas::entrada;

    fn mi_lista() -> MiLista {
        let mut e = entrada(1, "Uno");
        e.media.episodios = Some(3);
        MiLista {
            entradas: vec![e],
            ..Default::default()
        }
    }

    fn mas_tarde() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn agrupa_cambios_y_espera_antes_de_enviar() {
        let mut l = mi_lista();
        l.sumar_progreso(1, 1).unwrap();
        l.sumar_progreso(1, 1).unwrap();
        assert!(l.sin_guardar(1));
        assert_eq!(l.entradas[0].progreso, 2);
        assert!(l.por_enviar(Instant::now(), false).is_empty(), "aún no");
        let envios = l.por_enviar(mas_tarde(), false);
        assert_eq!(envios.len(), 1);
        assert_eq!(envios[0].1.progreso, Some(2));
        assert_eq!(l.enviando, 1);
        assert!(!l.al_dia());
    }

    #[test]
    fn llegar_al_final_completa() {
        let mut l = mi_lista();
        let c = l.sumar_progreso(1, 3).unwrap();
        assert_eq!(c.estado, Some(Estado::Completed));
        assert!(l.sumar_progreso(1, 1).is_none(), "no pasa del total");
        assert!(l.sumar_progreso(9, 1).is_none(), "no está en la lista");
    }

    #[test]
    fn reintenta_lo_pasajero_y_conserva_lo_nuevo() {
        let mut l = mi_lista();
        l.sumar_progreso(1, 1).unwrap();
        let (id, cambios) = l.por_enviar(mas_tarde(), true).remove(0);
        // Mientras se envía, se puntúa.
        l.puntuar(1, 80).unwrap();
        let r = l.guardado(id, cambios, Err(anilist::Error::Limite(5)));
        assert!(matches!(r, Guardado::Reintento(_)));
        assert_eq!(l.enviando, 0);
        let (_, juntos) = l.por_enviar(mas_tarde(), false).remove(0);
        assert_eq!(juntos.progreso, Some(1));
        assert_eq!(juntos.puntuacion, Some(80));

        // Lo que AniList rechaza no se reintenta.
        let r = l.guardado(1, juntos, Err(anilist::Error::Api("no".into())));
        assert!(matches!(r, Guardado::Rechazado(_)));
        assert!(l.al_dia());
    }

    #[test]
    fn una_respuesta_vieja_no_pisa_cambios_locales() {
        let mut l = mi_lista();
        l.sumar_progreso(1, 1).unwrap();
        let (id, cambios) = l.por_enviar(mas_tarde(), true).remove(0);
        l.sumar_progreso(1, 1).unwrap();
        let mut vieja = entrada(1, "Uno");
        vieja.progreso = 1;
        l.guardado(id, cambios, Ok(vieja));
        assert_eq!(l.entradas[0].progreso, 2);
    }

    #[test]
    fn la_lista_recargada_conserva_lo_no_enviado() {
        let mut l = mi_lista();
        l.cambiar_estado(1, Estado::Paused, None).unwrap();
        let mut de_anilist = entrada(1, "Uno");
        de_anilist.estado = Estado::Current;
        l.recibida(vec![de_anilist]);
        assert_eq!(l.entradas[0].estado, Estado::Paused);
    }

    #[test]
    fn añadir_y_completar_algo_que_no_estaba() {
        let mut l = mi_lista();
        l.cambiar_estado(2, Estado::Completed, Some(12)).unwrap();
        assert!(l.entrada(2).is_none(), "hasta que AniList confirme");
        let (id, cambios) = l.por_enviar(mas_tarde(), true).remove(0);
        assert_eq!(
            (cambios.estado, cambios.progreso),
            (Some(Estado::Completed), Some(12))
        );
        l.guardado(id, cambios, Ok(entrada(2, "Dos")));
        assert!(l.entrada(2).is_some());
        // Mismo estado: nada que hacer.
        let mut l = mi_lista();
        assert!(l.cambiar_estado(1, Estado::Current, None).is_none());
    }

    #[test]
    fn deshace_en_orden_y_lo_envia() {
        let mut l = mi_lista();
        l.sumar_progreso(1, 1).unwrap();
        l.puntuar(1, 80).unwrap();
        l.sumar_progreso(1, 2).unwrap(); // 3/3: Completado
        let _ = l.por_enviar(mas_tarde(), true);
        let Some(Deshecho::Valores {
            progreso, estado, ..
        }) = l.deshacer()
        else {
            panic!()
        };
        assert_eq!((progreso, estado), (1, Estado::Current));
        // Se envía el valor antiguo como un cambio más.
        let (_, c) = l.por_enviar(mas_tarde(), true).remove(0);
        assert_eq!(c.progreso, Some(1));
        assert_eq!(c.estado, Some(Estado::Current));
        assert_eq!(c.puntuacion, None);
        l.deshacer().unwrap();
        assert_eq!(l.entradas[0].puntuacion, 0.0);
        l.deshacer().unwrap();
        assert_eq!(
            (l.entradas[0].progreso, l.entradas[0].estado),
            (0, Estado::Current)
        );
        assert!(l.deshacer().is_none());
    }

    #[test]
    fn la_pila_es_corta() {
        let mut l = mi_lista();
        l.entradas[0].media.episodios = None;
        for _ in 0..30 {
            l.sumar_progreso(1, 1).unwrap();
        }
        while l.deshacer().is_some() {}
        assert_eq!(l.entradas[0].progreso, 10);
    }

    #[test]
    fn deshacer_añadir_quita_de_la_lista() {
        // Sin enviar aún: basta con no enviarlo.
        let mut l = mi_lista();
        l.cambiar_estado(2, Estado::Planning, None).unwrap();
        let Some(Deshecho::Quitado { borrar, .. }) = l.deshacer() else {
            panic!()
        };
        assert_eq!(borrar, None);
        assert!(l.al_dia());

        // Ya confirmado: hay que borrar la entrada.
        let mut l = mi_lista();
        l.cambiar_estado(2, Estado::Planning, None).unwrap();
        let (id, c) = l.por_enviar(mas_tarde(), true).remove(0);
        let mut e = entrada(2, "Dos");
        e.id = 77;
        l.guardado(id, c, Ok(e));
        let Some(Deshecho::Quitado { borrar, .. }) = l.deshacer() else {
            panic!()
        };
        assert_eq!(borrar, Some(77));
        assert!(l.entrada(2).is_none());

        // Enviándose: se quita cuando AniList confirme.
        let mut l = mi_lista();
        l.cambiar_estado(2, Estado::Planning, None).unwrap();
        let (id, c) = l.por_enviar(mas_tarde(), true).remove(0);
        l.deshacer().unwrap();
        let mut e = entrada(2, "Dos");
        e.id = 78;
        assert!(matches!(l.guardado(id, c, Ok(e)), Guardado::Quitar(78)));
        assert!(l.entrada(2).is_none());
    }

    #[test]
    fn ver_otra_vez_algo_completado() {
        let mut l = mi_lista();
        l.entradas[0].estado = Estado::Completed;
        l.entradas[0].progreso = 3;
        assert!(l.marcar_visto(1, 2).is_none());
        let c = l.marcar_visto(1, 1).unwrap();
        assert_eq!(c.estado, Some(Estado::Repeating));
        assert_eq!(l.entradas[0].progreso, 1);
    }
}
