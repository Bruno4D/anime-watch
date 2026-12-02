//! Tu lista de AniList y los cambios aún no enviados, sin nada de la interfaz.
//!
//! Los cambios se aplican al momento en local y se encolan; se envían tras una pequeña espera
//! (para agrupar pulsaciones seguidas de `+`) y, si fallan, se reintentan. Lo que quede sin
//! enviar al salir se guarda en disco y se envía la próxima vez. `MiLista` decide qué enviar y
//! cuándo; quien la usa hace las peticiones y le devuelve las respuestas.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aw_comun::anilist::{self, Cambios, Entrada, Estado};

use crate::{config, entradas};

/// Espera antes de enviar un cambio, para agrupar pulsaciones seguidas de `+`.
const ESPERA_ENVIO: Duration = Duration::from_millis(1200);
/// Espera antes de reintentar un envío fallido.
const ESPERA_REINTENTO: Duration = Duration::from_secs(20);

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
            eprintln!("No se pudieron guardar los cambios pendientes: {e:#}");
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

    // ---------- cambios ----------

    /// Suma `delta` episodios (con los cambios de estado automáticos). None si no está en la
    /// lista o no cambia nada.
    pub fn sumar_progreso(&mut self, media_id: u64, delta: i64) -> Option<Cambio> {
        let e = self.entrada_mut(media_id)?;
        let antes = e.estado;
        let cambios = entradas::cambiar_progreso(e, i64::from(e.progreso) + delta)?;
        let cambio = Cambio {
            titulo: e.media.titulo.preferido.clone(),
            estado: (e.estado != antes).then_some(e.estado),
        };
        self.encolar(media_id, cambios);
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
        Some(())
    }

    /// Pone la nota (0-100). None si no está en la lista.
    pub fn puntuar(&mut self, media_id: u64, valor: u32) -> Option<()> {
        let e = self.entrada_mut(media_id)?;
        e.puntuacion = f64::from(valor);
        self.encolar(
            media_id,
            Cambios {
                puntuacion: Some(valor),
                ..Default::default()
            },
        );
        Some(())
    }

    /// Marca visto el episodio `episodio` si el progreso iba por debajo. Volver a ver el 1
    /// de algo completado lo pasa a «Reviendo». None si no cambia nada.
    pub fn marcar_visto(&mut self, media_id: u64, episodio: u32) -> Option<Cambio> {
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
            titulo: e.media.titulo.preferido.clone(),
            estado: Some(e.estado),
        };
        self.encolar(media_id, cambios);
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
