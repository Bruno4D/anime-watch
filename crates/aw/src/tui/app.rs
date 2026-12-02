//! Estado de la interfaz y manejo de teclas.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use aw_comun::anilist::{self, Cambios, Cliente, Entrada, Estado, Ficha, ResultadoBusqueda};
use aw_comun::api::{
    Archivo, Biblioteca, Descarga, PlanOrganizar, ResultadoBorrar, ResultadoOrganizar, Seguimiento,
};
use aw_comun::nyaa;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use image::DynamicImage;
use ratatui::layout::Size;
use ratatui::widgets::{ListState, TableState};
use ratatui_image::picker::Picker;
use ratatui_image::protocol::Protocol;
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{self, Config, Sesion};
use crate::lista;
use crate::reproductor;
use crate::servidor::{self, Descargados, Servidor};
use crate::tui::campo::{Campo, Edicion};

mod biblioteca;
mod borrado;
mod buscar;
#[cfg(test)]
pub(crate) mod pruebas;
mod reproduccion;
mod torrents;

pub use biblioteca::{PasoVinculo, Vinculo, VistaBiblioteca};
pub use borrado::Confirmacion;
pub use buscar::{EditorFiltros, FilaFiltro, Selector, VistaBuscar};
pub use torrents::{
    ConfirmarDescarga, ConfirmarSeguir, EditorGrupos, OrdenTorrents, VistaTorrents, etiqueta_subs,
};

/// Tiempo de espera antes de enviar un cambio, para agrupar pulsaciones seguidas de `+`.
const ESPERA_ENVIO: Duration = Duration::from_millis(1200);
/// Tiempo antes de reintentar un envío fallido.
const ESPERA_REINTENTO: Duration = Duration::from_secs(20);
/// Tiempo máximo esperando a que terminen los envíos al salir.
const ESPERA_SALIDA: Duration = Duration::from_secs(8);

pub enum Mensaje {
    Lista(Result<Vec<Entrada>, anilist::Error>),
    Guardado(u64, Cambios, Box<Result<Entrada, anilist::Error>>),
    Ficha(u64, Box<Result<Ficha, anilist::Error>>),
    Portada(u64, Result<DynamicImage, String>),
    Biblioteca(Result<Biblioteca, String>),
    Vinculado(Result<(), String>),
    /// Resultados de búsqueda en AniList para el diálogo de vincular (con su número de petición).
    Resultados(u64, Result<Vec<ResultadoBusqueda>, String>),
    Reproductor {
        media_id: u64,
        episodio: u32,
        evento: reproductor::Evento,
    },
    Borrado(Result<ResultadoBorrar, String>),
    /// Resultados de la sección «Buscar» (número de petición y página).
    Busqueda(u64, u32, Result<anilist::PaginaBusqueda, String>),
    /// Géneros y etiquetas de AniList para los filtros de «Buscar».
    Catalogo(Result<anilist::Catalogo, String>),
    /// Resultados de nyaa (con su número de petición).
    Nyaa(u64, Result<Vec<nyaa::Resultado>, String>),
    /// Comprobación de subtítulos de un torrent de nyaa (por id).
    Comprobado(u64, Result<Option<aw_comun::subs::Comprobacion>, String>),
    Descargas(Result<Vec<Descarga>, String>),
    Descargado(Result<(), String>),
    /// Respuesta al activar o desactivar una descarga automática (texto del aviso).
    Seguido(Result<String, String>),
    /// Anime de AniList para la ficha de un torrent (texto buscado, id encontrado).
    InfoTorrent(String, Result<Option<u64>, String>),
    PlanOrganizar(Result<PlanOrganizar, String>),
    Organizado(Result<ResultadoOrganizar, String>),
}

/// Estado de la conexión con aw-servidor.
pub enum EstadoServidor {
    NoConfigurado,
    Conectando,
    Conectado,
    SinConexion(String),
}

/// Secciones de la barra de navegación superior.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Seccion {
    Lista,
    Biblioteca,
    Torrents,
    Buscar,
}

impl Seccion {
    pub const TODAS: [Seccion; 4] = [
        Seccion::Lista,
        Seccion::Biblioteca,
        Seccion::Torrents,
        Seccion::Buscar,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Seccion::Lista => "Lista",
            Seccion::Biblioteca => "Biblioteca",
            Seccion::Torrents => "Torrents",
            Seccion::Buscar => "Buscar",
        }
    }
}

/// Pestañas dentro de «Lista». «Viendo» incluye lo que se está reviendo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grupo {
    Viendo,
    Pendiente,
    EnPausa,
    Completado,
    Abandonado,
}

impl Grupo {
    pub const TODOS: [Grupo; 5] = [
        Grupo::Viendo,
        Grupo::Pendiente,
        Grupo::EnPausa,
        Grupo::Completado,
        Grupo::Abandonado,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Grupo::Viendo => "Viendo",
            Grupo::Pendiente => "Pendiente",
            Grupo::EnPausa => "En pausa",
            Grupo::Completado => "Completado",
            Grupo::Abandonado => "Abandonado",
        }
    }

    pub fn contiene(self, e: Estado) -> bool {
        matches!(
            (self, e),
            (Grupo::Viendo, Estado::Current | Estado::Repeating)
                | (Grupo::Pendiente, Estado::Planning)
                | (Grupo::EnPausa, Estado::Paused)
                | (Grupo::Completado, Estado::Completed)
                | (Grupo::Abandonado, Estado::Dropped)
        )
    }
}

pub enum Modo {
    Normal,
    Filtro,
    Estado(ListState),
    Orden(ListState),
    OrdenTorrents(ListState),
    Grupos(Box<EditorGrupos>),
    Organizar(Box<PlanOrganizar>),
    Puntuacion(String),
    Vincular(Box<Vinculo>),
    Confirmar(Box<Confirmacion>),
    Descargar(Box<ConfirmarDescarga>),
    Seguir(Box<ConfirmarSeguir>),
    Filtros(Box<EditorFiltros>),
    Ayuda,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Orden {
    Titulo,
    Emision,
    Proximo,
    Actualizado,
    Puntuacion,
}

impl Orden {
    pub const TODOS: [Orden; 5] = [
        Orden::Titulo,
        Orden::Emision,
        Orden::Proximo,
        Orden::Actualizado,
        Orden::Puntuacion,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Orden::Titulo => "título",
            Orden::Emision => "emisión",
            Orden::Proximo => "próximo episodio",
            Orden::Actualizado => "actualizado",
            Orden::Puntuacion => "nota",
        }
    }

    /// Explicación corta para el menú.
    pub fn descripcion(self) -> &'static str {
        match self {
            Orden::Titulo => "A → Z",
            Orden::Emision => "en emisión → por estrenar → finalizado",
            Orden::Proximo => "el que se emite antes, primero",
            Orden::Actualizado => "cambiado más recientemente",
            Orden::Puntuacion => "tu nota, de mayor a menor",
        }
    }
}

pub enum Carga<T> {
    Cargando,
    Lista(T),
    Error(String),
}

/// Portada decodificada y su versión ya codificada para el terminal en el último tamaño usado.
pub struct Portada {
    pub imagen: DynamicImage,
    pub protocolo: Option<(Size, Protocol)>,
}

/// Ficha abierta. `historial` permite volver atrás al navegar por relaciones.
pub struct VistaFicha {
    pub media_id: u64,
    pub scroll: u16,
    pub relacion: usize,
    historial: Vec<u64>,
}

struct Pendiente {
    cambios: Cambios,
    enviar_en: Instant,
}

pub struct Aviso {
    pub texto: String,
    pub error: bool,
    hasta: Instant,
}

pub struct App {
    pub sesion: Sesion,
    cliente: Cliente,
    tx: UnboundedSender<Mensaje>,

    pub seccion: Seccion,
    pub entradas: Vec<Entrada>,
    pub grupo: Grupo,
    pub tabla: TableState,
    pub filtro: Campo,
    pub filtro_biblioteca: Campo,
    /// Archivos marcados en la Biblioteca (para borrar varios a la vez).
    pub marcados: HashSet<String>,

    // Torrents
    pub torrents: VistaTorrents,
    pub buscar: VistaBuscar,
    config_descargas: config::ConfigDescargas,
    pub orden: Orden,
    pub modo: Modo,

    /// Ficha abierta en la Lista, en Torrents y en Buscar (cada sección tiene la suya).
    ficha_lista: Option<VistaFicha>,
    pub(super) ficha_torrents: Option<VistaFicha>,
    ficha_buscar: Option<VistaFicha>,
    pub fichas: HashMap<u64, Carga<Ficha>>,
    pub portadas: HashMap<u64, Carga<Portada>>,
    pub picker: Picker,

    // Servidor y biblioteca
    servidor: Option<Servidor>,
    pub estado_servidor: EstadoServidor,
    pub archivos: Vec<Archivo>,
    /// Episodios en el servidor por anime.
    pub descargados: Descargados,
    pub emparejando: usize,
    /// ¿Tiene ffprobe el servidor? (para comprobar los subtítulos de lo descargado)
    pub ffprobe: Option<bool>,
    /// Anime con descarga automática (según el servidor).
    pub seguimientos: Vec<Seguimiento>,
    /// ¿Ve el servidor los torrents de qBittorrent? Sin interfaz web no hay descargas
    /// automáticas, lista de descargas ni organizar.
    pub qbit_interfaz_web: bool,
    /// Archivos cuyos subtítulos ya se conocían (para avisar solo de lo nuevo).
    subs_vistos: Option<HashSet<String>>,
    pub vista_biblioteca: VistaBiblioteca,
    pub tabla_biblioteca: TableState,
    cargando_biblioteca: bool,
    proxima_biblioteca: Instant,
    busquedas: u64,

    // Reproducción
    reproductor: std::sync::Arc<dyn reproductor::Reproductor>,
    /// Fracción a partir de la cual un episodio cuenta como visto.
    umbral_visto: f64,
    pub reproduciendo: Option<(u64, u32)>,

    pendientes: HashMap<u64, Pendiente>,
    pub enviando: usize,
    pub cargando: bool,
    pub aviso: Option<Aviso>,

    saliendo: Option<Instant>,
    forzar_salida: bool,
}

impl App {
    pub fn new(
        sesion: Sesion,
        config: Config,
        tx: UnboundedSender<Mensaje>,
        picker: Picker,
    ) -> Self {
        let servidor = config
            .servidor
            .as_ref()
            .map(|s| Servidor::new(&s.url, &s.token));
        let cliente = Cliente::new(Some(sesion.token.clone()));
        Self {
            sesion,
            cliente,
            tx,
            seccion: Seccion::Lista,
            entradas: Vec::new(),
            grupo: Grupo::Viendo,
            tabla: TableState::default(),
            filtro: Campo::default(),
            filtro_biblioteca: Campo::default(),
            marcados: Default::default(),
            torrents: VistaTorrents::default(),
            buscar: VistaBuscar::default(),
            config_descargas: config.descargas,
            orden: Orden::Titulo,
            modo: Modo::Normal,
            ficha_lista: None,
            ficha_torrents: None,
            ficha_buscar: None,
            fichas: HashMap::new(),
            portadas: HashMap::new(),
            picker,
            estado_servidor: if servidor.is_some() {
                EstadoServidor::Conectando
            } else {
                EstadoServidor::NoConfigurado
            },
            servidor,
            archivos: Vec::new(),
            descargados: HashMap::new(),
            emparejando: 0,
            ffprobe: None,
            seguimientos: Vec::new(),
            qbit_interfaz_web: true,
            subs_vistos: None,
            vista_biblioteca: VistaBiblioteca::SinIdentificar,
            tabla_biblioteca: TableState::default(),
            cargando_biblioteca: false,
            proxima_biblioteca: Instant::now(),
            busquedas: 0,
            reproductor: reproductor::desde_config(&config.reproductor),
            umbral_visto: config.reproductor.umbral_visto,
            reproduciendo: None,
            pendientes: HashMap::new(),
            enviando: 0,
            cargando: false,
            aviso: None,
            saliendo: None,
            forzar_salida: false,
        }
    }

    /// Carga la lista guardada de la última vez (para arrancar al instante y sin conexión) y
    /// los cambios que quedaron sin enviar, que se envían enseguida.
    pub fn con_datos_guardados(mut self) -> Self {
        self.entradas = config::cargar_cache_lista().unwrap_or_default();
        let enviar_en = Instant::now();
        self.pendientes = config::cargar_pendientes()
            .into_iter()
            .map(|(id, cambios)| (id, Pendiente { cambios, enviar_en }))
            .collect();
        self.aplicar_pendientes_locales();
        self.ajustar_seleccion();
        self
    }

    // ---------- consultas para la vista ----------

    pub fn cuenta(&self, grupo: Grupo) -> usize {
        self.entradas
            .iter()
            .filter(|e| grupo.contiene(e.estado))
            .count()
    }

    /// Índices (en `entradas`) de lo que se ve en la pestaña actual, filtrado y ordenado.
    pub fn visibles(&self) -> Vec<usize> {
        let filtro = self.filtro.to_lowercase();
        let mut v: Vec<usize> = self
            .entradas
            .iter()
            .enumerate()
            .filter(|(_, e)| self.grupo.contiene(e.estado))
            .filter(|(_, e)| filtro.is_empty() || lista::coincide(e, &filtro))
            .map(|(i, _)| i)
            .collect();
        let e = &self.entradas;
        // Siempre se ordena primero por título, y el criterio elegido se aplica encima
        // con un orden estable: así los empates quedan alfabéticos.
        v.sort_by_cached_key(|&i| e[i].media.titulo.preferido.to_lowercase());
        match self.orden {
            Orden::Titulo => {}
            Orden::Emision => v.sort_by_key(|&i| lista::emision(&e[i])),
            Orden::Proximo => v.sort_by_key(|&i| {
                // Sin fecha de próximo episodio: al final.
                e[i].media.proximo.as_ref().map_or(i64::MAX, |p| p.emision)
            }),
            Orden::Actualizado => v.sort_by_key(|&i| std::cmp::Reverse(e[i].actualizado)),
            Orden::Puntuacion => v.sort_by(|&a, &b| e[b].puntuacion.total_cmp(&e[a].puntuacion)),
        }
        v
    }

    pub fn seleccionada(&self) -> Option<&Entrada> {
        let i = *self.visibles().get(self.tabla.selected()?)?;
        self.entradas.get(i)
    }

    pub fn entrada(&self, media_id: u64) -> Option<&Entrada> {
        self.entradas.iter().find(|e| e.media.id == media_id)
    }

    /// ¿Está ya en el servidor el siguiente episodio por ver?
    pub fn siguiente_descargado(&self, e: &Entrada) -> bool {
        self.descargados
            .get(&e.media.id)
            .is_some_and(|eps| eps.contains_key(&(e.progreso + 1)))
    }

    pub fn seguimiento(&self, media_id: u64) -> Option<&Seguimiento> {
        self.seguimientos.iter().find(|s| s.media_id == media_id)
    }

    /// Episodios en el servidor de un anime, como texto («1-5, 7»).
    pub fn texto_descargados(&self, media_id: u64) -> Option<String> {
        let eps = self.descargados.get(&media_id)?;
        (!eps.is_empty()).then(|| servidor::rangos(eps.keys().copied()))
    }

    pub fn sin_guardar(&self, media_id: u64) -> bool {
        self.pendientes.contains_key(&media_id)
    }

    pub fn num_pendientes(&self) -> usize {
        self.pendientes.len()
    }

    pub fn saliendo(&self) -> bool {
        self.saliendo.is_some()
    }

    pub fn terminado(&self) -> bool {
        match self.saliendo {
            None => false,
            Some(desde) => {
                self.forzar_salida
                    || (self.pendientes.is_empty() && self.enviando == 0)
                    || desde.elapsed() > ESPERA_SALIDA
            }
        }
    }

    /// Guarda en disco lo que no se haya podido enviar. Devuelve cuántos cambios quedan.
    pub fn cerrar(&self) -> usize {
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

    // ---------- red ----------

    pub fn refrescar(&mut self) {
        if self.cargando {
            return;
        }
        self.cargando = true;
        let cliente = self.cliente.clone();
        let usuario = self.sesion.usuario_id;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(Mensaje::Lista(cliente.lista(usuario).await));
        });
    }

    fn enviar(&mut self, media_id: u64, cambios: Cambios) {
        self.enviando += 1;
        let cliente = self.cliente.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = cliente.guardar(media_id, &cambios).await;
            let _ = tx.send(Mensaje::Guardado(media_id, cambios, Box::new(r)));
        });
    }

    /// Lanza una petición a aw-servidor y manda su resultado a la interfaz como `mensaje`.
    /// Devuelve false (sin hacer nada) si no hay servidor configurado.
    fn al_servidor<T, F>(
        &self,
        peticion: impl FnOnce(Servidor) -> F + Send + 'static,
        mensaje: impl FnOnce(Result<T, String>) -> Mensaje + Send + 'static,
    ) -> bool
    where
        F: Future<Output = anyhow::Result<T>> + Send,
        T: Send + 'static,
    {
        let Some(servidor) = self.servidor.clone() else {
            return false;
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = peticion(servidor).await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(mensaje(r));
        });
        true
    }

    fn pedir_ficha(&mut self, media_id: u64) {
        if matches!(
            self.fichas.get(&media_id),
            Some(Carga::Lista(_) | Carga::Cargando)
        ) {
            return;
        }
        self.fichas.insert(media_id, Carga::Cargando);
        let cliente = self.cliente.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = cliente.ficha(media_id).await;
            let _ = tx.send(Mensaje::Ficha(media_id, Box::new(r)));
        });
    }

    fn pedir_portada(&mut self, media_id: u64, url: String) {
        if self.portadas.contains_key(&media_id) {
            return;
        }
        self.portadas.insert(media_id, Carga::Cargando);
        let cliente = self.cliente.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = async {
                let bytes = match config::cargar_portada(media_id) {
                    Some(b) => b,
                    None => {
                        let b = cliente.descargar(&url).await.map_err(|e| e.to_string())?;
                        let _ = config::guardar_portada(media_id, &b);
                        b
                    }
                };
                tokio::task::spawn_blocking(move || {
                    image::load_from_memory(&bytes).map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())?
            }
            .await;
            let _ = tx.send(Mensaje::Portada(media_id, r));
        });
    }

    pub fn tick(&mut self) {
        let ahora = Instant::now();
        let listos: Vec<u64> = self
            .pendientes
            .iter()
            .filter(|(_, p)| self.saliendo.is_some() || p.enviar_en <= ahora)
            .map(|(id, _)| *id)
            .collect();
        for id in listos {
            if let Some(p) = self.pendientes.remove(&id) {
                self.enviar(id, p.cambios);
            }
        }
        if self.aviso.as_ref().is_some_and(|a| a.hasta <= ahora) {
            self.aviso = None;
        }
        if ahora >= self.proxima_biblioteca {
            self.refrescar_biblioteca();
        }
        self.tick_vincular(ahora);
        self.tick_torrents(ahora);
        self.tick_buscar(ahora);
    }

    pub fn recibir(&mut self, msg: Mensaje) {
        match msg {
            Mensaje::Lista(Ok(entradas)) => {
                self.cargando = false;
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.entradas = entradas;
                self.aplicar_pendientes_locales();
                let _ = config::guardar_cache_lista(&self.entradas);
                self.reseleccionar(id_sel);
            }
            Mensaje::Lista(Err(e)) => {
                self.cargando = false;
                self.avisar_error(format!("No se pudo cargar la lista: {e}"));
            }
            Mensaje::Guardado(id, cambios, r) => {
                self.enviando -= 1;
                match *r {
                    Ok(entrada) => self.guardado_ok(id, entrada),
                    Err(e) => self.guardado_error(id, cambios, e),
                }
            }
            Mensaje::Ficha(id, r) => match *r {
                Ok(ficha) => {
                    let url = ficha
                        .portada
                        .muy_grande
                        .clone()
                        .or(ficha.portada.grande.clone());
                    self.fichas.insert(id, Carga::Lista(ficha));
                    if let Some(url) = url {
                        self.pedir_portada(id, url);
                    }
                }
                Err(e) => {
                    self.fichas.insert(id, Carga::Error(e.to_string()));
                }
            },
            Mensaje::Portada(id, r) => {
                let carga = match r {
                    Ok(imagen) => Carga::Lista(Portada {
                        imagen,
                        protocolo: None,
                    }),
                    Err(e) => Carga::Error(e),
                };
                self.portadas.insert(id, carga);
            }
            Mensaje::Biblioteca(r) => self.biblioteca_recibida(r),
            Mensaje::Vinculado(r) => self.vinculado(r),
            Mensaje::Resultados(n, r) => self.resultados_recibidos(n, r),
            Mensaje::Reproductor {
                media_id,
                episodio,
                evento,
            } => self.evento_reproductor(media_id, episodio, evento),
            Mensaje::Borrado(r) => self.borrado_recibido(r),
            Mensaje::Busqueda(n, p, r) => self.busqueda_recibida(n, p, r),
            Mensaje::Catalogo(r) => self.catalogo_recibido(r),
            Mensaje::Nyaa(n, r) => self.nyaa_recibido(n, r),
            Mensaje::Comprobado(id, r) => self.comprobado_recibido(id, r),
            Mensaje::Descargas(r) => self.descargas_recibidas(r),
            Mensaje::Descargado(r) => self.descargado_recibido(r),
            Mensaje::Seguido(r) => self.seguido_recibido(r),
            Mensaje::InfoTorrent(texto, r) => self.info_torrent_recibida(texto, r),
            Mensaje::PlanOrganizar(r) => self.plan_organizar_recibido(r),
            Mensaje::Organizado(r) => self.organizado_recibido(r),
        }
    }

    fn guardado_ok(&mut self, id: u64, entrada: Entrada) {
        // Si mientras tanto hubo más cambios locales, conservar la versión local.
        if self.pendientes.contains_key(&id) {
            return;
        }
        let id_sel = self.seleccionada().map(|e| e.media.id);
        match self.entradas.iter_mut().find(|e| e.media.id == id) {
            Some(e) => *e = entrada,
            // Recién añadido desde Buscar (o desde la ficha de algo que no estaba en tu lista).
            None => self.entradas.push(entrada),
        }
        self.reseleccionar(id_sel);
    }

    fn guardado_error(&mut self, id: u64, cambios: Cambios, e: anilist::Error) {
        let reintentable = !matches!(e, anilist::Error::NoAutorizado | anilist::Error::Api(_));
        if !reintentable {
            self.avisar_error(format!("AniList rechazó el cambio: {e}"));
            self.refrescar();
            return;
        }
        let espera = match e {
            anilist::Error::Limite(s) => Duration::from_secs(s),
            _ => ESPERA_REINTENTO,
        };
        let previos = self
            .pendientes
            .remove(&id)
            .map(|p| p.cambios)
            .unwrap_or_default();
        let cambios = lista::combinar(cambios, previos);
        let enviar_en = Instant::now() + espera;
        self.pendientes.insert(id, Pendiente { cambios, enviar_en });
        if self.saliendo.is_some() {
            // No esperar al reintento: se guardará en disco.
            self.forzar_salida = self.enviando == 0;
        }
        self.avisar_error(format!("No se pudo guardar ({e}); se reintentará"));
    }

    // ---------- cambios ----------

    /// Vuelve a aplicar los cambios no enviados sobre la lista recién descargada.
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
        let cambios = lista::combinar(previos, cambios);
        let enviar_en = Instant::now() + ESPERA_ENVIO;
        self.pendientes
            .insert(media_id, Pendiente { cambios, enviar_en });
    }

    /// Anime sobre el que actúan las teclas: el de la ficha abierta, el resultado de búsqueda
    /// seleccionado o el seleccionado en la lista. Puede no estar en tu lista.
    fn media_objetivo(&self) -> Option<u64> {
        match self.ficha() {
            Some(f) => Some(f.media_id),
            None if self.seccion == Seccion::Buscar => self.buscar.seleccionado().map(|r| r.id),
            None => self.seleccionada().map(|e| e.media.id),
        }
    }

    /// Posición en `entradas` del anime sobre el que actúan las teclas, si está en tu lista.
    fn objetivo(&self) -> Option<usize> {
        let id = self.media_objetivo()?;
        self.entradas.iter().position(|e| e.media.id == id)
    }

    /// ¿Está en tu lista el anime sobre el que actúan las teclas?
    pub fn objetivo_en_lista(&self) -> bool {
        self.objetivo().is_some()
    }

    fn sumar_progreso(&mut self, delta: i64) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error("Este anime no está en tu lista".into());
        };
        let entrada = &mut self.entradas[i];
        let estado_antes = entrada.estado;
        let nuevo = i64::from(entrada.progreso) + delta;
        let Some(cambios) = lista::cambiar_progreso(entrada, nuevo) else {
            return;
        };
        let (id, estado) = (entrada.media.id, entrada.estado);
        let titulo = entrada.media.titulo.preferido.clone();
        self.encolar(id, cambios);
        if estado != estado_antes {
            self.avisar(format!("«{titulo}» pasa a {}", estado.nombre()));
            self.ajustar_seleccion();
        }
    }

    fn cambiar_estado(&mut self, estado: Estado) {
        let Some(i) = self.objetivo() else {
            return self.añadir_a_lista(estado);
        };
        let entrada = &mut self.entradas[i];
        if entrada.estado == estado {
            return;
        }
        entrada.estado = estado;
        let mut cambios = Cambios {
            estado: Some(estado),
            ..Default::default()
        };
        // Igual que en la web de AniList: completar pone el progreso al total.
        if estado == Estado::Completed
            && let Some(total) = entrada.media.episodios
        {
            entrada.progreso = total;
            cambios.progreso = Some(total);
        }
        let (id, titulo) = (entrada.media.id, entrada.media.titulo.preferido.clone());
        self.encolar(id, cambios);
        self.avisar(format!("«{titulo}» pasa a {}", estado.nombre()));
        self.ajustar_seleccion();
    }

    fn cambiar_puntuacion(&mut self, texto: &str) {
        let texto = texto.trim().replace(',', ".");
        let valor = match texto.parse::<f64>() {
            Ok(v) if (0.0..=10.0).contains(&v) => (v * 10.0).round() as u32,
            _ => return self.avisar_error("La nota debe ser un número entre 0 y 10".into()),
        };
        let Some(i) = self.objetivo() else { return };
        let entrada = &mut self.entradas[i];
        entrada.puntuacion = f64::from(valor);
        let id = entrada.media.id;
        let cambios = Cambios {
            puntuacion: Some(valor),
            ..Default::default()
        };
        self.encolar(id, cambios);
    }

    // ---------- ficha ----------

    /// Ficha abierta en la sección actual.
    pub fn ficha(&self) -> Option<&VistaFicha> {
        match self.seccion {
            Seccion::Torrents => self.ficha_torrents.as_ref(),
            Seccion::Buscar => self.ficha_buscar.as_ref(),
            _ => self.ficha_lista.as_ref(),
        }
    }

    pub fn ficha_mut(&mut self) -> &mut Option<VistaFicha> {
        match self.seccion {
            Seccion::Torrents => &mut self.ficha_torrents,
            Seccion::Buscar => &mut self.ficha_buscar,
            _ => &mut self.ficha_lista,
        }
    }

    fn abrir_ficha(&mut self, media_id: u64) {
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

    fn cerrar_ficha(&mut self) {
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

    // ---------- selección ----------

    fn ajustar_seleccion(&mut self) {
        let n = self.visibles().len();
        ajustar(&mut self.tabla, n);
    }

    fn reseleccionar(&mut self, media_id: Option<u64>) {
        if let Some(id) = media_id {
            let visibles = self.visibles();
            let pos = visibles
                .iter()
                .position(|&i| self.entradas[i].media.id == id);
            if pos.is_some() {
                self.tabla.select(pos);
                return;
            }
        }
        self.ajustar_seleccion();
    }

    fn mover(&mut self, delta: isize) {
        let n = self.visibles().len();
        mover(&mut self.tabla, n, delta);
    }

    fn cambiar_grupo(&mut self, i: usize) {
        self.grupo = Grupo::TODOS[i % Grupo::TODOS.len()];
        *self.tabla.offset_mut() = 0;
        self.tabla.select(None);
        self.ajustar_seleccion();
    }

    fn indice_grupo(&self) -> usize {
        Grupo::TODOS
            .iter()
            .position(|&g| g == self.grupo)
            .unwrap_or(0)
    }

    fn cambiar_seccion(&mut self, delta: isize) {
        let n = Seccion::TODAS.len() as isize;
        let actual = Seccion::TODAS
            .iter()
            .position(|&s| s == self.seccion)
            .unwrap_or(0) as isize;
        self.ir_a(Seccion::TODAS[(actual + delta).rem_euclid(n) as usize]);
    }

    fn ir_a(&mut self, seccion: Seccion) {
        self.seccion = seccion;
        if seccion == Seccion::Buscar {
            self.entrar_en_buscar();
        }
    }

    // ---------- avisos ----------

    fn avisar(&mut self, texto: String) {
        let hasta = Instant::now() + Duration::from_secs(4);
        self.aviso = Some(Aviso {
            texto,
            error: false,
            hasta,
        });
    }

    fn avisar_error(&mut self, texto: String) {
        let hasta = Instant::now() + Duration::from_secs(8);
        self.aviso = Some(Aviso {
            texto,
            error: true,
            hasta,
        });
    }

    // ---------- teclado ----------

    pub fn evento(&mut self, ev: Event) {
        let Event::Key(tecla) = ev else { return };
        if tecla.kind != KeyEventKind::Press {
            return;
        }
        if tecla.code == KeyCode::Char('c') && tecla.modifiers.contains(KeyModifiers::CONTROL) {
            if self
                .saliendo
                .is_some_and(|d| d.elapsed() > Duration::from_millis(300))
            {
                self.forzar_salida = true;
            }
            self.salir();
            return;
        }
        match std::mem::replace(&mut self.modo, Modo::Normal) {
            Modo::Normal => self.tecla_normal(tecla),
            Modo::Ayuda => {} // cualquier tecla cierra la ayuda
            Modo::Filtro => self.tecla_filtro(tecla),
            Modo::Estado(estado) => self.tecla_estado(tecla, estado),
            Modo::Orden(lista) => self.tecla_orden(tecla, lista),
            Modo::OrdenTorrents(lista) => self.tecla_orden_torrents(tecla, lista),
            Modo::Grupos(ed) => self.tecla_grupos(tecla, ed),
            Modo::Organizar(p) => self.tecla_organizar(tecla, *p),
            Modo::Puntuacion(texto) => self.tecla_puntuacion(tecla, texto),
            Modo::Vincular(v) => self.tecla_vincular(tecla, v),
            Modo::Confirmar(c) => self.tecla_confirmar(tecla, *c),
            Modo::Descargar(c) => self.tecla_descargar(tecla, *c),
            Modo::Seguir(c) => self.tecla_seguir(tecla, *c),
            Modo::Filtros(ed) => self.tecla_filtros(tecla, ed),
        }
    }

    fn salir(&mut self) {
        if self.saliendo.is_none() {
            self.saliendo = Some(Instant::now());
            if !self.pendientes.is_empty() || self.enviando > 0 {
                self.avisar("Guardando cambios en AniList…".into());
            }
        }
    }

    fn tecla_normal(&mut self, t: KeyEvent) {
        // Escribiendo una búsqueda, todas las teclas son texto.
        if self.seccion == Seccion::Torrents && self.torrents.editando {
            return self.tecla_torrents(t);
        }
        if self.seccion == Seccion::Buscar && self.buscar.editando && self.ficha().is_none() {
            return self.tecla_buscar(t);
        }
        // Teclas globales
        match t.code {
            KeyCode::Tab => return self.cambiar_seccion(1),
            KeyCode::BackTab => return self.cambiar_seccion(-1),
            KeyCode::F(n @ 1..=4) => return self.ir_a(Seccion::TODAS[n as usize - 1]),
            KeyCode::Char('?') => return self.modo = Modo::Ayuda,
            _ => {}
        }
        match self.seccion {
            Seccion::Lista | Seccion::Torrents | Seccion::Buscar if self.ficha().is_some() => {
                self.tecla_ficha(t)
            }
            Seccion::Lista => self.tecla_lista(t),
            Seccion::Biblioteca => self.tecla_biblioteca(t),
            Seccion::Torrents => self.tecla_torrents(t),
            Seccion::Buscar => self.tecla_buscar(t),
        }
    }

    /// Teclas que funcionan igual en la lista y en la ficha.
    fn tecla_entrada(&mut self, t: KeyEvent) -> bool {
        match t.code {
            KeyCode::Char('+') | KeyCode::Char('=') => self.sumar_progreso(1),
            KeyCode::Char('-') => self.sumar_progreso(-1),
            KeyCode::Char('e') => {
                // Si no está en tu lista, el menú sirve para añadirlo (por defecto, Pendiente).
                let estado = match self.objetivo() {
                    Some(i) => Some(self.entradas[i].estado),
                    None => self.media_objetivo().map(|_| Estado::Planning),
                };
                if let Some(estado) = estado {
                    let pos = Estado::TODOS.iter().position(|&s| s == estado);
                    self.modo = Modo::Estado(ListState::default().with_selected(pos));
                }
            }
            KeyCode::Char('s') => {
                if let Some(i) = self.objetivo() {
                    let actual = lista::texto_puntuacion(&self.entradas[i]);
                    let texto = if actual == "-" { String::new() } else { actual };
                    self.modo = Modo::Puntuacion(texto);
                }
            }
            KeyCode::Char('a') => {
                if let Some(id) = self.media_objetivo() {
                    crate::abrir_url(&format!("https://anilist.co/anime/{id}"));
                }
            }
            KeyCode::Char('r') => {
                self.refrescar();
                self.refrescar_biblioteca();
            }
            KeyCode::Char('p') => self.reproducir_siguiente(),
            KeyCode::Char('x') => self.borrar_vistos(),
            KeyCode::Char('X') => self.borrar_anime_seleccionado(),
            KeyCode::Char('b') => self.buscar_torrents_de(),
            _ => return false,
        }
        true
    }

    fn tecla_lista(&mut self, t: KeyEvent) {
        if self.tecla_entrada(t) {
            return;
        }
        match t.code {
            KeyCode::Char('q') => self.salir(),
            KeyCode::Esc if !self.filtro.is_empty() => {
                self.filtro.clear();
                self.ajustar_seleccion();
            }
            KeyCode::Esc => self.salir(),
            KeyCode::Right | KeyCode::Char('l') => self.cambiar_grupo(self.indice_grupo() + 1),
            KeyCode::Left | KeyCode::Char('h') => {
                self.cambiar_grupo(self.indice_grupo() + Grupo::TODOS.len() - 1)
            }
            KeyCode::Char(c @ '1'..='5') => self.cambiar_grupo(c as usize - '1' as usize),
            _ if let Some(d) = desplazamiento(&t) => self.mover(d),
            KeyCode::Enter | KeyCode::Char('i') => {
                if let Some(id) = self.seleccionada().map(|e| e.media.id) {
                    self.abrir_ficha(id);
                }
            }
            KeyCode::Char('/') => self.modo = Modo::Filtro,
            KeyCode::Char('o') => {
                let pos = Orden::TODOS.iter().position(|&o| o == self.orden);
                self.modo = Modo::Orden(ListState::default().with_selected(pos));
            }
            _ => {}
        }
    }

    fn tecla_ficha(&mut self, t: KeyEvent) {
        if self.tecla_entrada(t) {
            return;
        }
        let num_relaciones = self.relaciones_ficha().len();
        let Some(f) = self.ficha_mut().as_mut() else {
            return;
        };
        match t.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace => self.cerrar_ficha(),
            KeyCode::Down | KeyCode::Char('j') => f.scroll = f.scroll.saturating_add(1),
            KeyCode::Up | KeyCode::Char('k') => f.scroll = f.scroll.saturating_sub(1),
            KeyCode::PageDown => f.scroll = f.scroll.saturating_add(10),
            KeyCode::PageUp => f.scroll = f.scroll.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => f.scroll = 0,
            KeyCode::Right | KeyCode::Char('l') if num_relaciones > 0 => {
                f.relacion = (f.relacion + 1) % num_relaciones
            }
            KeyCode::Left | KeyCode::Char('h') if num_relaciones > 0 => {
                f.relacion = (f.relacion + num_relaciones - 1) % num_relaciones
            }
            KeyCode::Enter => {
                let sel = f.relacion;
                let id = self.relaciones_ficha().get(sel).map(|r| r.node.id);
                if let Some(id) = id {
                    self.abrir_ficha(id);
                }
            }
            _ => {}
        }
    }

    /// Texto del filtro de la sección actual (la lista y la biblioteca tienen el suyo).
    pub fn filtro_actual(&self) -> &Campo {
        match self.seccion {
            Seccion::Biblioteca => &self.filtro_biblioteca,
            _ => &self.filtro,
        }
    }

    fn filtro_actual_mut(&mut self) -> &mut Campo {
        match self.seccion {
            Seccion::Biblioteca => &mut self.filtro_biblioteca,
            _ => &mut self.filtro,
        }
    }

    fn tecla_filtro(&mut self, t: KeyEvent) {
        match t.code {
            KeyCode::Enter => {}
            KeyCode::Esc => self.filtro_actual_mut().clear(),
            _ => {
                self.modo = Modo::Filtro;
                if self.filtro_actual_mut().tecla(&t) != Edicion::Cambiado {
                    return;
                }
            }
        }
        match self.seccion {
            Seccion::Biblioteca => {
                self.tabla_biblioteca.select(None);
                *self.tabla_biblioteca.offset_mut() = 0;
                self.ajustar_seleccion_biblioteca();
            }
            _ => {
                self.tabla.select(None);
                self.ajustar_seleccion();
            }
        }
    }

    fn tecla_estado(&mut self, t: KeyEvent, mut lista: ListState) {
        match tecla_menu(t, &mut lista, Estado::TODOS.len()) {
            Menu::Abierto => self.modo = Modo::Estado(lista),
            Menu::Elegido(i) => self.cambiar_estado(Estado::TODOS[i]),
            Menu::Cancelado => {}
        }
    }

    fn tecla_orden(&mut self, t: KeyEvent, mut lista: ListState) {
        match tecla_menu(t, &mut lista, Orden::TODOS.len()) {
            Menu::Abierto => self.modo = Modo::Orden(lista),
            Menu::Elegido(i) => {
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.orden = Orden::TODOS[i];
                self.reseleccionar(id_sel);
            }
            Menu::Cancelado => {}
        }
    }

    fn tecla_puntuacion(&mut self, t: KeyEvent, mut texto: String) {
        match t.code {
            KeyCode::Esc => {}
            KeyCode::Enter => self.cambiar_puntuacion(&texto),
            KeyCode::Backspace => {
                texto.pop();
                self.modo = Modo::Puntuacion(texto);
            }
            KeyCode::Char(c) if (c.is_ascii_digit() || c == '.' || c == ',') && texto.len() < 4 => {
                texto.push(c);
                self.modo = Modo::Puntuacion(texto);
            }
            _ => self.modo = Modo::Puntuacion(texto),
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
    if n == 0 {
        return None;
    }
    let actual = tabla.selected().unwrap_or(0).min(n - 1);
    let nuevo = actual.saturating_add_signed(delta).min(n - 1);
    tabla.select(Some(nuevo));
    Some(nuevo)
}

/// Teclas de desplazamiento de las tablas: cuántas filas moverse.
fn desplazamiento(t: &KeyEvent) -> Option<isize> {
    Some(match t.code {
        KeyCode::Down | KeyCode::Char('j') => 1,
        KeyCode::Up | KeyCode::Char('k') => -1,
        KeyCode::PageDown => 10,
        KeyCode::PageUp => -10,
        KeyCode::Home | KeyCode::Char('g') => isize::MIN,
        KeyCode::End | KeyCode::Char('G') => isize::MAX,
        _ => return None,
    })
}

enum Menu {
    Abierto,
    Elegido(usize),
    Cancelado,
}

/// Navegación común de los menús emergentes (↑/↓, j/k, número, Intro, Esc).
fn tecla_menu(t: KeyEvent, lista: &mut ListState, n: usize) -> Menu {
    let actual = lista.selected().unwrap_or(0);
    match t.code {
        KeyCode::Esc | KeyCode::Char('q') => Menu::Cancelado,
        KeyCode::Enter => Menu::Elegido(actual),
        KeyCode::Char(c @ '1'..='9') if (c as usize - '1' as usize) < n => {
            Menu::Elegido(c as usize - '1' as usize)
        }
        KeyCode::Down | KeyCode::Char('j') => {
            lista.select(Some((actual + 1).min(n - 1)));
            Menu::Abierto
        }
        KeyCode::Up | KeyCode::Char('k') => {
            lista.select(Some(actual.saturating_sub(1)));
            Menu::Abierto
        }
        _ => Menu::Abierto,
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::{app_con, archivo, config_con_servidor, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::ProximoEpisodio;

    fn entrada(id: u64, titulo: &str, emision: &str, proximo: Option<i64>) -> Entrada {
        let mut e = pruebas::entrada(id, titulo);
        e.media.emision = Some(emision.into());
        e.media.proximo = proximo.map(|t| ProximoEpisodio {
            episodio: 1,
            emision: t,
        });
        e
    }

    fn app() -> App {
        let mut app = app_con(Config::default());
        app.entradas = vec![
            entrada(1, "Zeta", "FINISHED", None),
            entrada(2, "Beta", "RELEASING", Some(500)),
            entrada(3, "Alfa", "NOT_YET_RELEASED", Some(100)),
            entrada(4, "Gamma", "RELEASING", Some(50)),
        ];
        app
    }

    fn titulos(app: &App) -> Vec<&str> {
        app.visibles()
            .iter()
            .map(|&i| app.entradas[i].media.titulo.preferido.as_str())
            .collect()
    }

    #[test]
    fn ordenes() {
        let mut app = app();
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma", "Zeta"]);
        app.orden = Orden::Emision;
        // En emisión (empate → alfabético), por estrenar, finalizado.
        assert_eq!(titulos(&app), ["Beta", "Gamma", "Alfa", "Zeta"]);
        app.orden = Orden::Proximo;
        assert_eq!(titulos(&app), ["Gamma", "Alfa", "Beta", "Zeta"]);
    }

    #[test]
    fn menu_de_orden() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(matches!(app.modo, Modo::Orden(_)));
        // Bajar una opción (Emisión) y elegir.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.orden == Orden::Emision);
        // Elegir por número; Esc cancela sin cambiar.
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Char('3'));
        assert!(app.orden == Orden::Proximo);
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.orden == Orden::Proximo);
    }

    fn archivo_de(ruta: &str, media_id: u64, ep: u32) -> Archivo {
        Archivo {
            tamaño: 1_073_741_824,
            analisis: Default::default(),
            media_id: Some(media_id),
            episodio: Some(ep),
            ..archivo(ruta)
        }
    }

    /// App con servidor configurado (las peticiones no llegan a hacerse en estos tests).
    fn app_con_servidor() -> App {
        let mut app = app_con(config_con_servidor());
        let mut e = entrada(7, "Serie", "FINISHED", None);
        e.progreso = 2;
        app.entradas = vec![e];
        app.tabla.select(Some(0));
        app.archivos = vec![
            archivo_de("Serie/01.mkv", 7, 1),
            archivo_de("Serie/02.mkv", 7, 2),
            archivo_de("Serie/03.mkv", 7, 3),
            archivo_de("Otra/01.mkv", 8, 1),
        ];
        app
    }

    #[test]
    fn avisa_si_llega_un_episodio_sin_castellano() {
        use aw_comun::subs::{Comprobacion, Subs};
        let mut app = app_con_servidor();
        let biblioteca = |subs: Option<Subs>| Biblioteca {
            archivos: vec![Archivo {
                modificado: aw_comun::ahora(),
                subs: subs.map(|s| Comprobacion {
                    subs: s,
                    confirmado: true,
                    detalle: vec![],
                }),
                ..archivo_de("Serie/04.mkv", 7, 4)
            }],
            emparejando: 0,
            ffprobe: Some(true),
            seguimientos: vec![],
            qbit_interfaz_web: true,
        };
        // Primera carga: aún sin analizar.
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(None))));
        assert!(app.aviso.is_none());
        // El servidor termina de analizarlo: solo tiene latino → aviso.
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(Some(Subs::Latino)))));
        let aviso = app.aviso.as_ref().expect("debería avisar");
        assert!(
            aviso.error && aviso.texto.contains("solo latino"),
            "{}",
            aviso.texto
        );
        // No se repite en la siguiente recarga.
        app.aviso = None;
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(Some(Subs::Latino)))));
        assert!(app.aviso.is_none());
    }

    #[test]
    fn borrar_vistos_pide_confirmacion_y_se_puede_cancelar() {
        let mut app = app_con_servidor();
        pulsar(&mut app, KeyCode::Char('x'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        // Solo los episodios ya vistos (progreso 2) de ese anime.
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
        assert!(c.titulo.contains("2.0 GB"), "{}", c.titulo);
        // Cualquier tecla que no sea «s» cancela.
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Normal));
    }

    #[test]
    fn borrar_el_anime_entero() {
        let mut app = app_con_servidor();
        let ignorado = |ruta: &str| Archivo {
            media_id: None,
            episodio: None,
            ignorado: true,
            ..archivo_de(ruta, 0, 0)
        };
        app.archivos.extend([
            ignorado("Serie/NCOP.mkv"),
            // Carpeta compartida con otro anime: su extra no se toca.
            archivo_de("Mezcla/Serie 04.mkv", 7, 4),
            archivo_de("Mezcla/Otra 02.mkv", 8, 2),
            ignorado("Mezcla/NCED.mkv"),
            // En la raíz de la biblioteca: tampoco.
            ignorado("Trailer.mkv"),
            Archivo {
                titulo_anime: Some("Serie".into()),
                ..archivo_de("Serie 05.mkv", 7, 5)
            },
        ]);
        pulsar(&mut app, KeyCode::Char('X'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(
            c.rutas,
            [
                "Serie/01.mkv",
                "Serie/02.mkv",
                "Serie/03.mkv",
                "Mezcla/Serie 04.mkv",
                "Serie 05.mkv",
                "Serie/NCOP.mkv"
            ]
        );
        assert!(c.titulo.contains("TODO «Serie»"), "{}", c.titulo);
        assert!(c.lineas[0].contains("1 extra"), "{:?}", c.lineas);
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));

        // Desde la Biblioteca, con «D» sobre un archivo del anime.
        app.seccion = Seccion::Biblioteca;
        app.vista_biblioteca = VistaBiblioteca::Todos;
        let pos = app
            .archivos_visibles()
            .iter()
            .position(|&i| app.archivos[i].ruta == "Serie 05.mkv")
            .unwrap();
        app.tabla_biblioteca.select(Some(pos));
        pulsar(&mut app, KeyCode::Char('D'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(c.rutas.len(), 6);
    }

    #[test]
    fn dialogo_de_organizar() {
        use aw_comun::api::{Movimiento, PlanOrganizar};
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        let mov = |d: &str, h: &str| Movimiento {
            desde: d.into(),
            hasta: h.into(),
        };
        app.recibir(Mensaje::PlanOrganizar(Ok(PlanOrganizar {
            movimientos: vec![
                mov("a/01.mkv", "Sousou no Frieren/01.mkv"),
                mov("b/02.mkv", "Sousou no Frieren/02.mkv"),
                mov("03.mkv", "Dandadan/03.mkv"),
            ],
            omitidos: vec![("c/04.mkv".into(), "se está descargando".into())],
            torrents: 1,
        })));
        let pantalla = pantalla(&mut app, 110, 34);
        for texto in [
            "Se moverán 3 archivo(s) a 2 carpeta(s)",
            "Sousou no Frieren/  (2)",
            "Dandadan/  (1)",
            "qBittorrent",
            "04.mkv: se está descargando",
        ] {
            assert!(pantalla.contains(texto), "falta «{texto}»:\n{pantalla}");
        }
        // Cualquier tecla que no sea «s» cancela sin pedir nada al servidor.
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(
            app.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("No se ha movido"))
        );
    }

    #[test]
    fn marcar_y_borrar_en_la_biblioteca() {
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        app.vista_biblioteca = VistaBiblioteca::Todos;
        app.tabla_biblioteca.select(Some(0));
        // Sin marcas, «d» borra el seleccionado.
        pulsar(&mut app, KeyCode::Char('d'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv"]);
        pulsar(&mut app, KeyCode::Esc);

        // Espacio marca y baja; «d» borra los marcados.
        pulsar(&mut app, KeyCode::Char(' '));
        pulsar(&mut app, KeyCode::Char(' '));
        assert_eq!(app.marcados.len(), 2);
        pulsar(&mut app, KeyCode::Delete);
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
        pulsar(&mut app, KeyCode::Char('n'));

        // «*» con filtro marca todos los visibles; otra vez, los desmarca.
        app.marcados.clear();
        app.filtro_biblioteca = "otra".into();
        pulsar(&mut app, KeyCode::Char('*'));
        assert_eq!(app.marcados.len(), 1);
        pulsar(&mut app, KeyCode::Char('*'));
        assert!(app.marcados.is_empty());
    }

    #[test]
    fn filtro_de_la_biblioteca() {
        let mut app = app();
        let archivo = |ruta: &str, media_id: Option<u64>| Archivo {
            media_id,
            titulo_anime: media_id.map(|_| "Beta (anime)".into()),
            ..archivo(ruta)
        };
        app.archivos = vec![
            archivo(
                "Re/[A] ReːZero kara Hajimeru Isekai Seikatsu - 01.mkv",
                None,
            ),
            archivo("Otra/[A] Algo Distinto - 01.mkv", None),
            archivo("[B] Nombre Raro - 03.mkv", Some(2)),
        ];
        app.seccion = Seccion::Biblioteca;
        app.vista_biblioteca = VistaBiblioteca::Todos;
        assert_eq!(app.archivos_visibles().len(), 3);

        // «/» y escribir: filtra solo la biblioteca, no la lista.
        pulsar(&mut app, KeyCode::Char('/'));
        for c in "re zero".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.filtro_biblioteca, "re zero");
        assert!(app.filtro.is_empty());
        // Tolera la puntuación: «re zero» encuentra «ReːZero».
        assert_eq!(app.archivos_visibles(), [0]);
        pulsar(&mut app, KeyCode::Enter);

        // Por el título del anime vinculado (no aparece en el nombre del archivo).
        app.filtro_biblioteca = "beta".into();
        assert_eq!(app.archivos_visibles(), [2]);
        // Por la carpeta.
        app.filtro_biblioteca = "otra/".into();
        assert_eq!(app.archivos_visibles(), [1]);

        // Esc borra el filtro antes de salir.
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.filtro_biblioteca.is_empty());
        assert!(!app.saliendo());
    }
}
