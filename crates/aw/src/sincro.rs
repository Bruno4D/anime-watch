//! Tu lista de AniList y los cambios aún no enviados, sin nada de la interfaz.
//!
//! Los cambios se aplican al momento en local y se encolan; se envían tras una pequeña espera
//! (para agrupar pulsaciones seguidas de `+`) y, si fallan, se reintentan. `MiLista` decide qué
//! enviar y cuándo; quien la usa hace las peticiones y le devuelve las respuestas.
//!
//! Lo que sale hacia AniList está en disco hasta que lo confirma y, al salir, también lo que no
//! haya dado tiempo a enviar: se envía la próxima vez que se abre aw. Una vez confirmado no puede
//! quedarse ahí, porque volvería a enviarse encima de lo que se haya cambiado después.
//!
//! Si AniList no responde, se vuelve a intentar cada vez más de tarde en tarde: cargar la lista,
//! si es lo que falló, y enviar lo pendiente.
//!
//! La lista se vuelve a leer cada poco: con aw abierto puede cambiar en otro sitio (la web, otro
//! equipo, la página de AniList), y sumar un episodio a un progreso viejo lo haría retroceder. Lo
//! que se cambie mientras llega es más nuevo que lo que llega, y manda.
//!
//! También recuerda cómo estaba cada anime antes de los últimos cambios de esta sesión, para
//! deshacerlos: deshacer es un cambio más, que se envía igual.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use aw_comun::anilist::{self, Cambios, Entrada, Estado};

use crate::{config, entradas};

/// Espera antes de enviar un cambio, para agrupar pulsaciones seguidas de `+`.
const ESPERA_ENVIO: Duration = Duration::from_millis(1200);
/// Espera antes de reintentar lo que falla. Cada vez es el doble…
const ESPERA_REINTENTO: Duration = Duration::from_secs(15);
/// …hasta esta.
const ESPERA_MAXIMA: Duration = Duration::from_secs(300);
/// Cada cuánto se vuelve a leer la lista, en segundos.
const VALIDEZ: i64 = 10 * 60;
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
    /// No se ha podido; se reintentará solo. Con `nuevo`, hasta ahora AniList respondía.
    Reintento { error: anilist::Error, nuevo: bool },
    /// AniList lo rechazó: hay que volver a cargar la lista para ver qué quedó.
    Rechazado(anilist::Error),
    /// Se guardó algo que mientras tanto se deshizo (añadirlo a la lista): hay que quitar
    /// de AniList esta entrada (id de entrada).
    Quitar(u64),
}

/// Qué va mal con AniList.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fallo {
    NoResponde,
    /// Demasiadas peticiones: dice cuánto hay que esperar.
    PideEsperar,
    /// Hay que volver a iniciar sesión.
    SesionCaducada,
    Otro,
}

/// Lo que va mal con AniList, hasta que algo vuelve a salir bien.
pub struct Caida {
    pub fallo: Fallo,
    /// Por qué, para contarlo.
    pub motivo: String,
    espera: Duration,
    /// Cuándo volver a intentarlo.
    hasta: Instant,
}

/// Cómo estaba un anime antes de un cambio.
struct Antes {
    media_id: u64,
    /// Progreso, estado y nota; None si no estaba en tu lista.
    valores: Option<(u32, Estado, f64)>,
}

/// Qué se deshizo.
pub enum Deshecho {
    /// El anime vuelve a como estaba (ya aplicado y encolado).
    Valores(u64),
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
    /// Nuevo estado, si ha cambiado.
    pub estado: Option<Estado>,
}

#[derive(Default)]
pub struct MiLista {
    pub entradas: Vec<Entrada>,
    pendientes: HashMap<u64, Pendiente>,
    /// Envíos en curso, en el orden en que salieron.
    en_camino: Vec<(u64, Cambios)>,
    /// Lo que hay en disco de lo que AniList no ha confirmado. None: no se guarda nada (así las
    /// pruebas no tocan el disco).
    en_disco: Option<HashMap<u64, Cambios>>,
    /// Cargando la lista entera.
    pub cargando: bool,
    /// Lo que AniList ha confirmado mientras se carga: más nuevo que lo que va a llegar. None: ya
    /// no está en la lista.
    durante_la_carga: HashMap<u64, Option<Entrada>>,
    /// Cuándo se leyó de AniList (marca Unix, que cuenta también lo que el equipo duerma).
    leida: Option<i64>,
    /// No se pudo cargar la última vez: hay que volver a intentarlo.
    sin_cargar: bool,
    caida: Option<Caida>,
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
        let guardados = config::cargar_pendientes();
        let mut l = Self {
            entradas: config::cargar_cache_lista().unwrap_or_default(),
            pendientes: guardados
                .iter()
                .map(|(id, c)| (*id, c.clone()))
                .map(|(id, cambios)| (id, Pendiente { cambios, enviar_en }))
                .collect(),
            en_disco: Some(guardados),
            ..Default::default()
        };
        l.aplicar_sin_confirmar();
        l
    }

    /// Guarda en disco la lista y lo que no se haya podido enviar. Devuelve cuántos cambios
    /// quedan.
    pub fn guardar(&mut self) -> anyhow::Result<usize> {
        if self.en_disco.is_some() {
            let _ = config::guardar_cache_lista(&self.entradas);
        }
        self.dejar_en_disco()?;
        Ok(self.sin_confirmar().len())
    }

    /// Deja en disco lo que AniList aún no ha confirmado, si no es lo que ya hay.
    fn dejar_en_disco(&mut self) -> anyhow::Result<()> {
        let sin_confirmar = self.sin_confirmar();
        if self.en_disco.as_ref().is_some_and(|d| *d != sin_confirmar) {
            config::guardar_pendientes(&sin_confirmar)?;
            self.en_disco = Some(sin_confirmar);
        }
        Ok(())
    }

    /// Los cambios que AniList aún no ha confirmado: los que esperan y los que van en camino.
    fn sin_confirmar(&self) -> HashMap<u64, Cambios> {
        let en_camino = self.en_camino.iter().map(|(id, c)| (*id, c));
        let pendientes = self.pendientes.iter().map(|(id, p)| (*id, &p.cambios));
        let mut todos: HashMap<u64, Cambios> = HashMap::new();
        for (id, cambios) in en_camino.chain(pendientes) {
            // Añadirlo a la lista se deshizo.
            if !self.por_quitar.contains(&id) {
                let previos = todos.remove(&id).unwrap_or_default();
                todos.insert(id, entradas::combinar(previos, cambios.clone()));
            }
        }
        todos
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

    /// Lo que va mal con AniList, si algo va mal.
    pub fn caida(&self) -> Option<&Caida> {
        self.caida.as_ref()
    }

    /// ¿Hay algún envío en curso?
    pub fn enviando(&self) -> bool {
        !self.en_camino.is_empty()
    }

    /// ¿No queda nada por enviar ni en camino?
    pub fn al_dia(&self) -> bool {
        self.pendientes.is_empty() && !self.enviando()
    }

    // ---------- si AniList no responde ----------

    /// Algo ha fallado. Devuelve cuándo volver a intentarlo y si es nuevo (hasta ahora
    /// respondía).
    fn ha_fallado(&mut self, e: &anilist::Error) -> (Instant, bool) {
        let ahora = Instant::now();
        let fallo = match e {
            anilist::Error::Red(_) | anilist::Error::Caido(_) => Fallo::NoResponde,
            anilist::Error::Limite(_) => Fallo::PideEsperar,
            anilist::Error::NoAutorizado => Fallo::SesionCaducada,
            _ => Fallo::Otro,
        };
        let nuevo = self.caida.as_ref().is_none_or(|c| c.fallo != fallo);
        let (espera, hasta) = match (e, &self.caida) {
            (anilist::Error::Limite(s), _) => {
                let espera = Duration::from_secs(*s);
                (espera, ahora + espera)
            }
            // Varias cosas a la vez, o un cambio nuevo entre medias: no se espera más por eso.
            (_, Some(c)) if ahora < c.hasta => (c.espera, c.hasta),
            (_, c) => {
                let doble = |c: &Caida| (c.espera * 2).min(ESPERA_MAXIMA);
                let espera = c.as_ref().map_or(ESPERA_REINTENTO, doble);
                (espera, ahora + espera)
            }
        };
        self.caida = Some(Caida {
            fallo,
            motivo: e.to_string(),
            espera,
            hasta,
        });
        (hasta, nuevo)
    }

    /// AniList responde: lo que esperaba a que lo hiciera, ya.
    fn responde(&mut self) {
        if self.caida.take().is_some() {
            let pronto = Instant::now() + ESPERA_ENVIO;
            for p in self.pendientes.values_mut() {
                p.enviar_en = p.enviar_en.min(pronto);
            }
        }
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
        if !envios.is_empty() {
            self.en_camino.extend(envios.iter().cloned());
            // Por si se cierra aw antes de saber si han llegado. Si no se puede, se dirá al salir.
            let _ = self.dejar_en_disco();
        }
        envios
    }

    /// Respuesta de AniList a un envío de [`MiLista::por_enviar`].
    pub fn guardado(
        &mut self,
        media_id: u64,
        cambios: Cambios,
        r: Result<Entrada, anilist::Error>,
    ) -> Guardado {
        let g = self.respuesta(media_id, cambios, r);
        let _ = self.dejar_en_disco();
        g
    }

    fn respuesta(
        &mut self,
        media_id: u64,
        cambios: Cambios,
        r: Result<Entrada, anilist::Error>,
    ) -> Guardado {
        let este = |(id, c): &(u64, Cambios)| *id == media_id && *c == cambios;
        if let Some(i) = self.en_camino.iter().position(este) {
            self.en_camino.remove(i);
        }
        // Con un rechazo también ha respondido.
        let rechazo =
            |e: &anilist::Error| matches!(e, anilist::Error::Api(_) | anilist::Error::NoEncontrado);
        if r.as_ref().err().is_none_or(rechazo) {
            self.responde();
        }
        let e = match r {
            Ok(entrada) if self.por_quitar.contains(&media_id) => {
                return Guardado::Quitar(entrada.id);
            }
            Ok(entrada) => {
                if self.cargando {
                    self.durante_la_carga
                        .insert(media_id, Some(entrada.clone()));
                }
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
        if rechazo(&e) {
            return Guardado::Rechazado(e);
        }
        // Lo demás no se pierde, ni con la sesión caducada: se envía cuando haya otra.
        let (enviar_en, nuevo) = self.ha_fallado(&e);
        if self.por_quitar.contains(&media_id) {
            // Ya no hace falta: se deshizo.
            return Guardado::Hecho;
        }
        // Lo que se cambió mientras tanto manda sobre lo que falló.
        let previos = self
            .pendientes
            .remove(&media_id)
            .map(|p| p.cambios)
            .unwrap_or_default();
        let cambios = entradas::combinar(cambios, previos);
        self.pendientes
            .insert(media_id, Pendiente { cambios, enviar_en });
        Guardado::Reintento { error: e, nuevo }
    }

    // ---------- la lista entera ----------

    /// ¿Toca volver a cargar la lista, porque la última vez no se pudo o ya es vieja?
    pub fn por_cargar(&self, ahora: Instant) -> bool {
        let esperando = self.caida.as_ref().is_some_and(|c| ahora < c.hasta);
        (self.sin_cargar || self.mas_vieja_que(VALIDEZ)) && !self.cargando && !esperando
    }

    /// ¿Se leyó de AniList hace tantos segundos o más? (No, si aún no se ha leído.)
    pub fn mas_vieja_que(&self, segundos: i64) -> bool {
        self.leida
            .is_some_and(|l| aw_comun::ahora() - l >= segundos)
    }

    /// Como si se hubiera leído hace tantos segundos.
    #[cfg(test)]
    pub fn envejecer(&mut self, segundos: i64) {
        self.leida = Some(aw_comun::ahora() - segundos);
    }

    /// No se ha podido cargar: se sigue viendo la que había. ¿Es nuevo (hasta ahora AniList
    /// respondía)?
    pub fn no_recibida(&mut self, e: &anilist::Error) -> bool {
        self.cargando = false;
        self.sin_cargar = true;
        self.durante_la_carga.clear();
        self.ha_fallado(e).1
    }

    /// La lista recién descargada, con los cambios de aquí que aún no tenga aplicados encima.
    pub fn recibida(&mut self, entradas: Vec<Entrada>) {
        self.cargando = false;
        self.sin_cargar = false;
        self.leida = Some(aw_comun::ahora());
        self.responde();
        self.entradas = entradas;
        for (id, entrada) in std::mem::take(&mut self.durante_la_carga) {
            self.entradas.retain(|e| e.media.id != id);
            self.entradas.extend(entrada);
        }
        self.aplicar_sin_confirmar();
        let _ = config::guardar_cache_lista(&self.entradas);
    }

    /// Pone encima de la lista los cambios que AniList aún no ha confirmado.
    fn aplicar_sin_confirmar(&mut self) {
        let cambios = self.sin_confirmar();
        for e in &mut self.entradas {
            if let Some(c) = cambios.get(&e.media.id) {
                if let Some(v) = c.progreso {
                    e.progreso = v;
                }
                if let Some(v) = c.estado {
                    e.estado = v;
                }
                if let Some(v) = c.puntuacion {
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
                if self.cargando {
                    self.durante_la_carga.insert(id, None);
                }
                let (titulo, borrar) = match self.entradas.iter().position(|e| e.media.id == id) {
                    Some(i) => {
                        let e = self.entradas.remove(i);
                        (Some(e.media.titulo.visible().to_string()), Some(e.id))
                    }
                    None => (None, None),
                };
                let _ = self.dejar_en_disco();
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
            if cambios != Cambios::default() {
                self.encolar(id, cambios);
            }
            return Some(Deshecho::Valores(id));
        }
    }

    // ---------- cambios ----------

    /// Suma `delta` episodios (con los cambios de estado automáticos). None si no está en la
    /// lista o no cambia nada.
    pub fn sumar_progreso(&mut self, media_id: u64, delta: i64) -> Option<Cambio> {
        let antes = self.foto(media_id);
        let e = self.entrada_mut(media_id)?;
        let cambios = e.cambiar_progreso(i64::from(e.progreso) + delta)?;
        let cambio = Cambio {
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

    /// Pone la nota (0-100). None si no está en la lista o ya la tenía.
    pub fn puntuar(&mut self, media_id: u64, valor: u32) -> Option<()> {
        let antes = self.foto(media_id);
        let e = self.entrada_mut(media_id)?;
        if e.puntuacion == f64::from(valor) {
            return None;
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
        let cambios = e.ver_episodio(episodio)?;
        let cambio = Cambio {
            estado: (e.estado != antes.valores?.1).then_some(e.estado),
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
        assert!(l.enviando());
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
        assert!(matches!(r, Guardado::Reintento { .. }));
        assert!(!l.enviando());
        let (_, juntos) = l.por_enviar(mas_tarde(), false).remove(0);
        assert_eq!(juntos.progreso, Some(1));
        assert_eq!(juntos.puntuacion, Some(80));

        // Lo que AniList rechaza no se reintenta.
        let r = l.guardado(1, juntos, Err(anilist::Error::Api("no".into())));
        assert!(matches!(r, Guardado::Rechazado(_)));
        assert!(l.al_dia());
    }

    #[test]
    fn se_vuelve_a_leer_cada_poco() {
        let mut l = mi_lista();
        let toca = |l: &MiLista| l.por_cargar(Instant::now());
        assert!(!toca(&l), "la primera vez la pide quien la usa");
        l.recibida(mi_lista().entradas);
        assert!(!toca(&l));
        l.envejecer(VALIDEZ);
        assert!(toca(&l));
        l.cargando = true;
        assert!(!toca(&l), "ya se está cargando");
        l.recibida(mi_lista().entradas);
        assert!(!toca(&l));
    }

    #[test]
    fn lo_cambiado_mientras_se_carga_es_mas_nuevo() {
        let de = |id, progreso| Entrada {
            progreso,
            ..entrada(id, "X")
        };
        let mut l = MiLista {
            entradas: vec![de(1, 5), de(2, 5), de(3, 5)],
            cargando: true,
            ..Default::default()
        };
        // Confirmado antes de que llegue la lista, y uno nuevo.
        l.sumar_progreso(1, 1).unwrap();
        l.cambiar_estado(9, Estado::Current, None).unwrap();
        for (id, c) in l.por_enviar(mas_tarde(), true) {
            let progreso = c.progreso.unwrap_or(0);
            l.guardado(id, c, Ok(de(id, progreso)));
        }
        // En camino, y sin enviar.
        l.sumar_progreso(2, 1).unwrap();
        let (_, en_camino) = l.por_enviar(mas_tarde(), true).remove(0);
        l.sumar_progreso(3, 1).unwrap();
        // La lista se leyó antes que todo eso, pero trae algo cambiado en otro sitio.
        l.recibida(vec![de(1, 5), de(2, 5), de(3, 5), de(4, 7)]);
        let progreso = |l: &MiLista, id| l.entrada(id).map(|e| e.progreso);
        for (id, p) in [(1, 6), (2, 6), (3, 6), (4, 7), (9, 0)] {
            assert_eq!(progreso(&l, id), Some(p), "el {id}");
        }
        l.guardado(2, en_camino, Ok(de(2, 6)));
        // La siguiente ya lo trae todo: no se guarda nada de antes.
        l.recibida(vec![de(1, 8), de(2, 6), de(3, 5)]);
        assert_eq!(progreso(&l, 1), Some(8));
        assert_eq!(progreso(&l, 3), Some(6), "sigue sin enviarse");
        assert_eq!(progreso(&l, 9), None);
    }

    #[test]
    fn lo_que_se_quita_mientras_se_carga_no_vuelve() {
        let mut l = mi_lista();
        l.cambiar_estado(9, Estado::Current, None).unwrap();
        let (id, c) = l.por_enviar(mas_tarde(), true).remove(0);
        l.guardado(id, c, Ok(entrada(9, "Nuevo")));
        l.cargando = true;
        assert!(matches!(l.deshacer(), Some(Deshecho::Quitado { .. })));
        l.recibida(vec![entrada(1, "Uno"), entrada(9, "Nuevo")]);
        assert!(l.entrada(1).is_some() && l.entrada(9).is_none());
    }

    #[test]
    fn en_disco_solo_lo_que_anilist_no_ha_confirmado() {
        // (En las pruebas, el disco es una carpeta aparte.)
        let progreso = |p| Cambios {
            progreso: Some(p),
            ..Default::default()
        };
        let nota = Cambios {
            puntuacion: Some(80),
            ..Default::default()
        };
        let mut l = mi_lista();
        l.en_disco = Some(HashMap::new());
        l.sumar_progreso(1, 1).unwrap();
        let (id, primero) = l.por_enviar(mas_tarde(), true).remove(0);
        // En camino: si aw se cierra ahora, no se sabe si ha llegado.
        assert_eq!(config::cargar_pendientes(), [(1, progreso(1))].into());
        l.puntuar(1, 80).unwrap();
        let (_, segundo) = l.por_enviar(mas_tarde(), true).remove(0);
        let juntos = entradas::combinar(progreso(1), nota.clone());
        assert_eq!(config::cargar_pendientes(), [(1, juntos)].into());
        // Llega el primero y el segundo no.
        l.guardado(id, primero, Ok(entrada(1, "Uno")));
        assert_eq!(config::cargar_pendientes(), [(1, nota.clone())].into());
        l.guardado(id, segundo, Err(anilist::Error::Limite(5)));
        assert_eq!(config::cargar_pendientes(), [(1, nota.clone())].into());
        assert_eq!(l.guardar().unwrap(), 1);
        // Una vez confirmado no queda nada que pueda volver a enviarse otro día.
        let (_, otra_vez) = l.por_enviar(mas_tarde(), true).remove(0);
        assert_eq!(otra_vez, nota);
        l.guardado(id, otra_vez, Ok(entrada(1, "Uno")));
        assert!(config::cargar_pendientes().is_empty());
        assert_eq!(l.guardar().unwrap(), 0);
    }

    #[test]
    fn con_la_sesion_caducada_no_se_pierde_nada() {
        let mut l = mi_lista();
        l.sumar_progreso(1, 1).unwrap();
        let (id, cambios) = l.por_enviar(mas_tarde(), true).remove(0);
        let r = l.guardado(id, cambios, Err(anilist::Error::NoAutorizado));
        assert!(matches!(r, Guardado::Reintento { nuevo: true, .. }));
        assert_eq!(l.caida().unwrap().fallo, Fallo::SesionCaducada);
        assert!(l.sin_guardar(1));
        // Al recargar la lista, lo cambiado sigue ahí.
        l.recibida(vec![entrada(1, "Uno")]);
        assert_eq!(l.entradas[0].progreso, 1);
        assert!(l.caida().is_none());
    }

    /// Como si ya hubiera pasado la espera.
    fn pasa_la_espera(l: &mut MiLista) {
        l.caida.as_mut().unwrap().hasta = Instant::now();
    }

    #[test]
    fn si_no_responde_se_repite_cada_vez_mas_tarde() {
        let falla = || anilist::Error::Caido(503);
        let mut l = mi_lista();
        l.cargando = true;
        assert!(l.no_recibida(&falla()), "es nuevo");
        assert!(!l.por_cargar(Instant::now()), "todavía no");
        let mut esperas = Vec::new();
        for _ in 0..6 {
            esperas.push(l.caida().unwrap().espera.as_secs());
            pasa_la_espera(&mut l);
            assert!(l.por_cargar(Instant::now()));
            // Lo pendiente falla a la vez: eso no alarga la espera ni es nuevo.
            assert!(!l.no_recibida(&falla()));
            l.sumar_progreso(1, 1);
            l.sumar_progreso(1, -1);
            let (id, c) = l.por_enviar(mas_tarde(), true).remove(0);
            let r = l.guardado(id, c, Err(falla()));
            assert!(matches!(r, Guardado::Reintento { nuevo: false, .. }));
        }
        assert_eq!(esperas, [15, 30, 60, 120, 240, 300]);

        // En cuanto algo sale bien se carga la lista y se envía lo demás.
        let mut otra = entrada(2, "Dos");
        otra.id = 2;
        l.entradas.push(otra);
        l.sumar_progreso(2, 1).unwrap();
        let (id, c) = l
            .por_enviar(mas_tarde(), false)
            .into_iter()
            .find(|(id, _)| *id == 2)
            .unwrap();
        l.guardado(id, c, Ok(entrada(2, "Dos")));
        assert!(l.caida().is_none() && l.por_cargar(Instant::now()));
        l.recibida(vec![entrada(1, "Uno")]);
        assert!(!l.por_cargar(mas_tarde()));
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
        assert!(matches!(l.deshacer(), Some(Deshecho::Valores(1))));
        let e = &l.entradas[0];
        assert_eq!((e.progreso, e.estado), (1, Estado::Current));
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
