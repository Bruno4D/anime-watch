//! Estado de la interfaz y manejo de teclas.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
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
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{self, Config, Sesion};
use crate::entradas;
use crate::posiciones::Posiciones;
use crate::reproductor;
use crate::servidor::{self, Descargados, Servidor};
use crate::sincro::{Deshecho, Guardado, MiLista};
use crate::tui::campo::{Campo, Edicion};
use crate::tui::teclado::{Accion, Combo, Contexto, Teclado};

mod biblioteca;
mod borrado;
mod buscar;
mod busqueda;
mod calendario;
mod ficha;
mod filas;
mod filtros;
#[cfg(test)]
mod galeria;
mod lista;
mod opciones;
mod orden;
#[cfg(test)]
pub(crate) mod pruebas;
mod reproduccion;
mod torrents;

pub use biblioteca::{PasoVinculo, PestañaBiblioteca, Vinculo, VistaBiblioteca};
pub use borrado::Confirmacion;
pub use buscar::VistaBuscar;
pub use busqueda::{Antes, Capa};
pub use calendario::{SituacionEpisodio, VistaCalendario};
pub use ficha::VistaFicha;
use filas::mover_lista;
pub use filtros::{
    EditorFiltros, FilaFiltro, Selector, elegida, excluida, nombre_temporada, texto_nota_minima,
    texto_tramo_episodios,
};
pub use lista::{Grupo, VistaLista};
pub use opciones::{Conexion, Opcion, VistaOpciones};
pub use orden::Orden;
pub use reproduccion::ElegirEpisodio;
pub use torrents::{
    ConfirmarDescarga, ConfirmarSeguir, EditorGrupos, GestorAutomaticas, VistaTorrents,
    etiqueta_subs,
};

/// Tiempo máximo esperando a que terminen los envíos al salir.
const ESPERA_SALIDA: Duration = Duration::from_secs(8);

pub enum Mensaje {
    Lista(Result<Vec<Entrada>, anilist::Error>),
    Guardado(u64, Cambios, Box<Result<Entrada, anilist::Error>>),
    /// Respuesta a quitar una entrada de tu lista en AniList (al deshacer «añadir»).
    Quitado(Result<(), anilist::Error>),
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
    /// Lo mismo, pero mirando también la cabecera del vídeo (por id).
    Cabecera(u64, Result<Option<aw_comun::subs::Comprobacion>, String>),
    Descargas(Result<Vec<Descarga>, String>),
    Descargado(Result<(), String>),
    /// Respuesta al activar o desactivar una descarga automática (texto del aviso).
    Seguido(Result<String, String>),
    /// Anime de AniList para la ficha de un torrent (texto buscado, id encontrado).
    InfoTorrent(String, Result<Option<u64>, String>),
    PlanOrganizar(Result<PlanOrganizar, String>),
    Organizado(Result<ResultadoOrganizar, String>),
    /// Emisiones de la semana para el calendario (con su número de petición).
    Calendario(u64, Result<Vec<anilist::Programado>, String>),
}

/// Estado de la conexión con aw-servidor.
pub enum EstadoServidor {
    NoConfigurado,
    Conectando,
    Conectado,
    SinConexion(String),
}

/// Secciones de la barra de navegación superior.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seccion {
    Lista,
    Biblioteca,
    Torrents,
    Buscar,
    Calendario,
    Opciones,
}

impl Seccion {
    pub const TODAS: [Seccion; 6] = [
        Seccion::Lista,
        Seccion::Biblioteca,
        Seccion::Torrents,
        Seccion::Buscar,
        Seccion::Calendario,
        Seccion::Opciones,
    ];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Seccion::Lista => t!("Lista"),
            Seccion::Biblioteca => t!("Biblioteca"),
            Seccion::Torrents => t!("Torrents"),
            Seccion::Buscar => t!("Buscar"),
            Seccion::Calendario => t!("Calendario"),
            Seccion::Opciones => t!("Opciones"),
        }
    }

    /// Sus teclas.
    pub fn contexto(self) -> Contexto {
        match self {
            Seccion::Lista => Contexto::Lista,
            Seccion::Biblioteca => Contexto::Biblioteca,
            Seccion::Torrents => Contexto::Torrents,
            Seccion::Buscar => Contexto::Buscar,
            Seccion::Calendario => Contexto::Calendario,
            Seccion::Opciones => Contexto::Opciones,
        }
    }

    /// ¿Es cada fila de un anime? Ahí valen también las teclas de un anime. (En Torrents, no:
    /// son de lo que se puede hacer con un torrent.)
    pub fn de_animes(self) -> bool {
        !matches!(self, Seccion::Torrents | Seccion::Opciones)
    }
}

/// Lo que se sabe de un anime, esté en tu lista o no.
struct DatosAnime {
    /// El título de tu cuenta: el de las carpetas, las búsquedas y lo que se manda al servidor.
    titulo: String,
    /// El que se muestra (según Opciones).
    visible: String,
    romaji: Option<String>,
    episodios: Option<u32>,
}

impl DatosAnime {
    fn de(t: &anilist::Titulo, episodios: Option<u32>) -> Self {
        Self {
            titulo: t.preferido.clone(),
            visible: t.visible().to_string(),
            romaji: t.romaji.clone(),
            episodios,
        }
    }
}

/// La ventana de la nota.
pub struct Puntuando {
    pub media_id: u64,
    pub nota: Campo,
    /// Se abre sola porque acabas de terminar el anime.
    pub terminado: bool,
}

pub enum Modo {
    Normal,
    /// Escribiendo en la línea de búsqueda de la sección.
    Buscando(Box<Antes>),
    Estado(ListState),
    /// Elegir el orden de la tabla de la sección.
    Orden(ListState),
    Grupos(Box<EditorGrupos>),
    Organizar(Box<PlanOrganizar>),
    Puntuacion(Puntuando),
    Vincular(Box<Vinculo>),
    Confirmar(Box<Confirmacion>),
    Descargar(Box<ConfirmarDescarga>),
    Seguir(Box<ConfirmarSeguir>),
    /// Gestionar las descargas automáticas.
    Automaticas(Box<GestorAutomaticas>),
    Filtros(Box<EditorFiltros>),
    /// Elegir qué episodio descargado ver.
    Episodios(Box<ElegirEpisodio>),
    /// La ayuda, desde qué línea.
    Ayuda(u16),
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
    /// Tu lista de AniList y los cambios por enviar.
    pub mi_lista: MiLista,
    pub lista: VistaLista,
    pub biblioteca: VistaBiblioteca,
    pub torrents: VistaTorrents,
    pub buscar: VistaBuscar,
    pub calendario: VistaCalendario,
    /// La ficha abierta en cada sección.
    abiertas: HashMap<Seccion, VistaFicha>,

    // Configuración
    config_descargas: config::ConfigDescargas,
    pub config_interfaz: config::ConfigInterfaz,
    pub config_reproductor: config::ConfigReproductor,
    /// Dónde está la biblioteca, para mostrarlo en Opciones.
    pub conexion: Conexion,
    pub opciones: VistaOpciones,
    pub modo: Modo,

    pub fichas: HashMap<u64, Carga<Ficha>>,
    pub portadas: HashMap<u64, Carga<Portada>>,
    pub picker: Picker,
    /// Qué hace cada tecla.
    pub teclado: Arc<Teclado>,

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
    /// Las que se han quitado solas hace poco.
    pub terminados: Vec<aw_comun::api::Terminado>,
    /// ¿Ve el servidor los torrents de qBittorrent? Sin interfaz web no hay descargas
    /// automáticas, lista de descargas ni organizar.
    pub qbit_interfaz_web: bool,
    /// Espacio del disco de la biblioteca, según el servidor.
    pub espacio: Option<aw_comun::api::Espacio>,
    /// Ya se avisó de que queda poco (no repetir hasta que vuelva a haber).
    espacio_avisado: bool,
    /// Archivos cuyos subtítulos ya se conocían (para avisar solo de lo nuevo).
    subs_vistos: Option<HashSet<String>>,
    cargando_biblioteca: bool,
    proxima_biblioteca: Instant,
    busquedas: u64,

    // Reproducción
    reproductor: Arc<dyn reproductor::Reproductor>,
    /// Anime y episodio que se está viendo en mpv.
    pub reproduciendo: Option<(u64, u32)>,
    /// Por dónde ibas en los episodios a medias.
    posiciones: Posiciones,
    /// Guardar en config.toml lo que se cambia en Opciones (no en las pruebas).
    pub(super) guardar_config: bool,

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
        let (teclado, avisos_teclas) = Teclado::con_cambios(&config.teclas);
        let mut app = Self {
            sesion,
            cliente,
            tx,
            seccion: Seccion::Lista,
            mi_lista: MiLista::default(),
            lista: VistaLista {
                grupo: config.interfaz.lista,
                orden: config.interfaz.orden,
                ..Default::default()
            },
            biblioteca: VistaBiblioteca::default(),
            torrents: VistaTorrents::default(),
            buscar: VistaBuscar::default(),
            calendario: VistaCalendario::default(),
            abiertas: HashMap::new(),
            config_descargas: config.descargas,
            modo: Modo::Normal,
            fichas: HashMap::new(),
            portadas: HashMap::new(),
            picker,
            teclado: Arc::new(teclado),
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
            terminados: Vec::new(),
            qbit_interfaz_web: true,
            espacio: None,
            espacio_avisado: false,
            subs_vistos: None,
            cargando_biblioteca: false,
            proxima_biblioteca: Instant::now(),
            busquedas: 0,
            reproductor: reproductor::desde_config(&config.reproductor),
            conexion: match (&config.local, &config.servidor) {
                (Some(l), _) => Conexion::Local(l.biblioteca.clone()),
                (None, Some(s)) => Conexion::Servidor(s.url.clone()),
                (None, None) => Conexion::Ninguna,
            },
            opciones: VistaOpciones::default(),
            config_interfaz: config.interfaz.clone(),
            config_reproductor: config.reproductor.clone(),
            reproduciendo: None,
            posiciones: Posiciones::default(),
            guardar_config: false,
            aviso: None,
            saliendo: None,
            forzar_salida: false,
        };
        if !avisos_teclas.is_empty() {
            app.avisar_error(
                t!(
                    "Teclas de config.toml que no se entienden o no se pueden usar: %{lista}",
                    lista = avisos_teclas.join(", ")
                )
                .into(),
            );
        }
        app
    }

    /// Carga la lista guardada de la última vez (para arrancar al instante y sin conexión) y
    /// los cambios que quedaron sin enviar, que se envían enseguida.
    pub fn con_datos_guardados(mut self) -> Self {
        self.mi_lista = MiLista::guardada();
        self.guardar_config = true;
        self.posiciones = Posiciones::cargar(
            self.config_reproductor.retroceso,
            self.config_reproductor.olvidar_dias,
        );
        self.primera_fila(Seccion::Lista);
        self.ir_a(self.config_interfaz.seccion);
        self
    }

    pub fn tiene_servidor(&self) -> bool {
        self.servidor.is_some()
    }

    /// Lo mismo, pero si no lo hay dice qué hacer.
    fn hay_servidor(&mut self) -> bool {
        if self.servidor.is_none() {
            self.avisar_error(
                t!("No hay servidor: configúralo con `aw configurar` o `aw vincular`").into(),
            );
        }
        self.servidor.is_some()
    }

    /// ¿Se ve una sección que no sirve de nada sin servidor, y no lo hay?
    pub fn falta_servidor(&self) -> bool {
        matches!(self.seccion, Seccion::Biblioteca | Seccion::Torrents) && !self.tiene_servidor()
    }

    // ---------- consultas para la vista ----------

    pub fn entrada(&self, media_id: u64) -> Option<&Entrada> {
        self.mi_lista.entrada(media_id)
    }

    /// ¿Está ya en el servidor el siguiente episodio por ver?
    pub fn siguiente_descargado(&self, e: &Entrada) -> bool {
        self.descargados
            .get(&e.media.id)
            .is_some_and(|eps| eps.contains_key(&(e.progreso + 1)))
    }

    pub fn config_descargas(&self) -> &config::ConfigDescargas {
        &self.config_descargas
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
        self.mi_lista.sin_guardar(media_id)
    }

    pub fn num_pendientes(&self) -> usize {
        self.mi_lista.num_pendientes()
    }

    pub fn saliendo(&self) -> bool {
        self.saliendo.is_some()
    }

    pub fn terminado(&self) -> bool {
        match self.saliendo {
            None => false,
            Some(desde) => {
                self.forzar_salida || self.mi_lista.al_dia() || desde.elapsed() > ESPERA_SALIDA
            }
        }
    }

    /// Guarda en disco lo que no se haya podido enviar. Devuelve cuántos cambios quedan.
    pub fn cerrar(&self) -> usize {
        self.mi_lista.guardar()
    }

    // ---------- red ----------

    pub fn refrescar(&mut self) {
        if self.mi_lista.cargando {
            return;
        }
        self.mi_lista.cargando = true;
        let (cliente, usuario) = (self.cliente.clone(), self.sesion.usuario_id);
        self.lanzar(async move { Mensaje::Lista(cliente.lista(usuario).await) });
    }

    fn enviar(&mut self, media_id: u64, cambios: Cambios) {
        let cliente = self.cliente.clone();
        self.lanzar(async move {
            let r = cliente.guardar(media_id, &cambios).await;
            Mensaje::Guardado(media_id, cambios, Box::new(r))
        });
    }

    /// Quita una entrada de tu lista en AniList.
    fn quitar_entrada(&mut self, entrada_id: u64) {
        let cliente = self.cliente.clone();
        self.lanzar(async move { Mensaje::Quitado(cliente.borrar_entrada(entrada_id).await) });
    }

    /// Ejecuta `tarea` en segundo plano y manda a la interfaz el mensaje que devuelva.
    fn lanzar(&self, tarea: impl Future<Output = Mensaje> + Send + 'static) {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(tarea.await);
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
        self.lanzar(async move { mensaje(peticion(servidor).await.map_err(|e| format!("{e:#}"))) });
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
        self.lanzar(
            async move { Mensaje::Ficha(media_id, Box::new(cliente.ficha(media_id).await)) },
        );
    }

    fn pedir_portada(&mut self, media_id: u64, url: String) {
        if self.portadas.contains_key(&media_id) {
            return;
        }
        self.portadas.insert(media_id, Carga::Cargando);
        let cliente = self.cliente.clone();
        self.lanzar(async move {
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
            Mensaje::Portada(media_id, r)
        });
    }

    pub fn tick(&mut self) {
        let ahora = Instant::now();
        // Al salir, todo lo pendiente sin esperar.
        for (id, cambios) in self.mi_lista.por_enviar(ahora, self.saliendo.is_some()) {
            self.enviar(id, cambios);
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
        self.tick_calendario(ahora);
    }

    pub fn recibir(&mut self, msg: Mensaje) {
        match msg {
            Mensaje::Lista(Ok(entradas)) => {
                self.conservando_fila(Seccion::Lista, |app| app.mi_lista.recibida(entradas));
                if matches!(self.calendario.datos, Some(Carga::Cargando)) {
                    self.pedir_calendario();
                }
            }
            Mensaje::Lista(Err(e)) => {
                self.mi_lista.cargando = false;
                self.avisar_error(t!("No se pudo cargar la lista: %{e}", e = e).into());
            }
            Mensaje::Guardado(id, cambios, r) => self.guardado(id, cambios, *r),
            Mensaje::Quitado(Ok(())) => {}
            Mensaje::Quitado(Err(e)) => {
                self.avisar_error(
                    t!("No se pudo quitar de tu lista en AniList: %{e}", e = e).into(),
                );
                self.refrescar();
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
            Mensaje::Cabecera(id, r) => self.cabecera_recibida(id, r),
            Mensaje::Descargas(r) => self.descargas_recibidas(r),
            Mensaje::Descargado(r) => self.descargado_recibido(r),
            Mensaje::Seguido(r) => self.seguido_recibido(r),
            Mensaje::InfoTorrent(texto, r) => self.info_torrent_recibida(texto, r),
            Mensaje::PlanOrganizar(r) => self.plan_organizar_recibido(r),
            Mensaje::Organizado(r) => self.organizado_recibido(r),
            Mensaje::Calendario(n, r) => self.calendario_recibido(n, r),
        }
    }

    fn guardado(&mut self, id: u64, cambios: Cambios, r: Result<Entrada, anilist::Error>) {
        let hecho =
            self.conservando_fila(Seccion::Lista, |app| app.mi_lista.guardado(id, cambios, r));
        match hecho {
            Guardado::Hecho => {}
            Guardado::Quitar(entrada) => self.quitar_entrada(entrada),
            Guardado::Rechazado(e) => {
                self.avisar_error(t!("AniList rechazó el cambio: %{e}", e = e).into());
                self.refrescar();
            }
            Guardado::Reintento(e) => {
                if self.saliendo.is_some() {
                    // No esperar al reintento: se guardará en disco.
                    self.forzar_salida = self.mi_lista.enviando == 0;
                }
                self.avisar_error(t!("No se pudo guardar (%{e}); se reintentará", e = e).into());
            }
        }
    }

    // ---------- cambios ----------

    /// Anime sobre el que actúan las teclas: el de la ficha abierta o el de la fila elegida.
    /// Puede no estar en tu lista.
    pub fn media_objetivo(&self) -> Option<u64> {
        if let Some(f) = self.ficha() {
            return Some(f.media_id);
        }
        match self.seccion {
            Seccion::Lista => self.seleccionada().map(|e| e.media.id),
            Seccion::Biblioteca => self.archivo_seleccionado()?.media_id,
            Seccion::Buscar => self.buscar.seleccionado().map(|r| r.id),
            Seccion::Calendario => self.programado_seleccionado().map(|p| p.media_id),
            Seccion::Torrents | Seccion::Opciones => None,
        }
    }

    /// Posición en `entradas` del anime sobre el que actúan las teclas, si está en tu lista.
    fn objetivo(&self) -> Option<usize> {
        let id = self.media_objetivo()?;
        self.mi_lista.entradas.iter().position(|e| e.media.id == id)
    }

    /// Lo que tienes en tu lista del anime sobre el que actúan las teclas.
    pub fn entrada_objetivo(&self) -> Option<&Entrada> {
        self.entrada(self.media_objetivo()?)
    }

    /// Título del anime sobre el que actúan las teclas.
    pub fn titulo_objetivo(&self) -> String {
        self.media_objetivo()
            .map_or_else(String::new, |id| self.titulo_visible(id))
    }

    /// Lo mismo que `media_objetivo`, pero si no hay ninguno dice por qué.
    fn media_o_aviso(&mut self) -> Option<u64> {
        let id = self.media_objetivo();
        if id.is_none()
            && self.seccion == Seccion::Biblioteca
            && self.archivo_seleccionado().is_some()
        {
            self.avisar_error(t!("Este archivo no está vinculado a ningún anime").into());
        }
        id
    }

    /// Lo mismo que `objetivo`, pero si no está en tu lista lo dice.
    fn objetivo_o_aviso(&mut self) -> Option<usize> {
        self.media_o_aviso()?;
        let i = self.objetivo();
        if i.is_none() {
            self.avisar_error(t!("Este anime no está en tu lista").into());
        }
        i
    }

    /// Lo que se sabe de un anime: por tu lista, su ficha, los resultados de Buscar o, si no,
    /// lo que diga la biblioteca.
    fn datos_anime(&self, media_id: u64) -> Option<DatosAnime> {
        if let Some(e) = self.entrada(media_id) {
            return Some(DatosAnime::de(&e.media.titulo, e.media.episodios));
        }
        if let Some(Carga::Lista(f)) = self.fichas.get(&media_id) {
            return Some(DatosAnime::de(&f.titulo, f.episodes));
        }
        if let Some(r) = self.buscar.resultados.iter().find(|r| r.id == media_id) {
            return Some(DatosAnime::de(&r.titulo, r.episodes));
        }
        let titulo = self
            .archivos
            .iter()
            .filter(|a| a.media_id == Some(media_id))
            .find_map(|a| a.titulo_anime.clone())?;
        Some(DatosAnime {
            visible: titulo.clone(),
            titulo,
            romaji: None,
            episodios: None,
        })
    }

    /// Título de un anime tal como se muestra, esté o no en tu lista.
    pub fn titulo_visible(&self, media_id: u64) -> String {
        self.titulo_visible_o(media_id, &t!("anime %{id}", id = media_id))
    }

    /// Lo mismo; si no se sabe nada de él, `si_no`.
    pub fn titulo_visible_o(&self, media_id: u64, si_no: &str) -> String {
        self.datos_anime(media_id)
            .map_or_else(|| si_no.to_string(), |d| d.visible)
    }

    fn sumar_progreso(&mut self, delta: i64) {
        let Some(i) = self.objetivo_o_aviso() else {
            return;
        };
        let e = &self.mi_lista.entradas[i];
        let (id, antes) = (e.media.id, Some(e.estado));
        // El cambio de estado puede sacarla de la pestaña.
        let cambio =
            self.conservando_fila(Seccion::Lista, |app| app.mi_lista.sumar_progreso(id, delta));
        if let Some(c) = cambio
            && let Some(estado) = c.estado
        {
            self.avisar(
                t!(
                    "«%{titulo}» pasa a %{estado}",
                    titulo = c.titulo,
                    estado = estado.nombre()
                )
                .into(),
            );
            self.ofrecer_nota(id, antes);
        }
    }

    /// Cambia el estado del anime objetivo, o lo añade a tu lista si no está.
    fn cambiar_estado(&mut self, estado: Estado) {
        let Some(id) = self.media_objetivo() else {
            return;
        };
        let antes = self.entrada(id).map(|e| e.estado);
        let en_lista = antes.is_some();
        let episodios = self.datos_anime(id).and_then(|d| d.episodios);
        let cambio = self.conservando_fila(Seccion::Lista, |app| {
            app.mi_lista.cambiar_estado(id, estado, episodios)
        });
        if cambio.is_none() {
            return;
        }
        let titulo = self.titulo_visible(id);
        if en_lista {
            self.avisar(
                t!(
                    "«%{titulo}» pasa a %{estado}",
                    titulo = titulo,
                    estado = estado.nombre()
                )
                .into(),
            );
            self.ofrecer_nota(id, antes);
        } else {
            self.avisar(
                t!(
                    "«%{titulo}» se añade a tu lista: %{estado}",
                    titulo = titulo,
                    estado = estado.nombre()
                )
                .into(),
            );
        }
    }

    fn cambiar_puntuacion(&mut self, media_id: u64, texto: &str) {
        let texto = texto.trim().replace(',', ".");
        let valor = match texto.parse::<f64>() {
            Ok(v) if (0.0..=10.0).contains(&v) => (v * 10.0).round() as u32,
            _ => return self.avisar_error(t!("La nota debe ser un número entre 0 y 10").into()),
        };
        self.mi_lista.puntuar(media_id, valor);
    }

    /// Si `media_id` acaba de pasar a Completado (antes estaba en `antes`) y no tiene nota,
    /// abre la ventana para ponérsela. Se quita en Opciones.
    pub(super) fn ofrecer_nota(&mut self, media_id: u64, antes: Option<Estado>) {
        if !self.config_interfaz.nota_al_terminar
            || antes == Some(Estado::Completed)
            || !matches!(self.modo, Modo::Normal)
        {
            return;
        }
        if self
            .entrada(media_id)
            .is_some_and(|e| e.estado == Estado::Completed && e.puntuacion <= 0.0)
        {
            self.modo = Modo::Puntuacion(Puntuando {
                media_id,
                nota: Campo::default(),
                terminado: true,
            });
        }
    }

    /// Deshace el último cambio de episodio, estado o nota.
    fn deshacer(&mut self) {
        let hecho = self.conservando_fila(Seccion::Lista, |app| app.mi_lista.deshacer());
        let texto = match hecho {
            None => return self.avisar_error(t!("No hay nada que deshacer").into()),
            Some(Deshecho::Valores {
                titulo,
                progreso,
                total,
                estado,
            }) => {
                let total = total.map_or("?".into(), |t| t.to_string());
                t!(
                    "Deshecho: «%{titulo}» vuelve a %{progreso}/%{total} · %{estado}",
                    titulo = titulo,
                    progreso = progreso,
                    total = total,
                    estado = estado.nombre()
                )
                .into()
            }
            Some(Deshecho::Quitado {
                media_id,
                titulo,
                borrar,
            }) => {
                if let Some(entrada) = borrar {
                    self.quitar_entrada(entrada);
                }
                let titulo = titulo.unwrap_or_else(|| self.titulo_visible(media_id));
                t!(
                    "Deshecho: «%{titulo}» se quita de tu lista",
                    titulo = titulo
                )
                .into()
            }
        };
        self.avisar(texto);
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
        match seccion {
            Seccion::Biblioteca => self.entrar_en_biblioteca(),
            Seccion::Buscar => self.entrar_en_buscar(),
            Seccion::Calendario => self.entrar_en_calendario(),
            _ => {}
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
            // Las de moverse, la mueven; cualquier otra la cierra.
            Modo::Ayuda(scroll) => {
                if let Some(d) = self.teclado.desplazamiento(&tecla) {
                    self.modo = Modo::Ayuda(desplazar(scroll, d));
                }
            }
            Modo::Buscando(antes) => self.tecla_buscando(tecla, antes),
            Modo::Estado(estado) => self.tecla_estado(tecla, estado),
            Modo::Orden(lista) => self.tecla_orden(tecla, lista),
            Modo::Grupos(ed) => self.tecla_grupos(tecla, ed),
            Modo::Organizar(p) => self.tecla_organizar(tecla, *p),
            Modo::Puntuacion(p) => self.tecla_puntuacion(tecla, p),
            Modo::Vincular(v) => self.tecla_vincular(tecla, v),
            Modo::Confirmar(c) => self.tecla_confirmar(tecla, *c),
            Modo::Descargar(c) => self.tecla_descargar(tecla, *c),
            Modo::Seguir(c) => self.tecla_seguir(tecla, *c),
            Modo::Automaticas(g) => self.tecla_automaticas(tecla, g),
            Modo::Filtros(ed) => self.tecla_filtros(tecla, ed),
            Modo::Episodios(m) => self.tecla_episodios(tecla, m),
        }
    }

    fn salir(&mut self) {
        if self.saliendo.is_none() {
            self.saliendo = Some(Instant::now());
            if !self.mi_lista.al_dia() {
                self.avisar(t!("Guardando cambios en AniList…").into());
            }
        }
    }

    fn tecla_normal(&mut self, t: KeyEvent) {
        // En Opciones hay un campo de texto y un editor de teclas: ahí todas son suyas.
        if self.seccion == Seccion::Opciones
            && (self.opciones.editando.is_some() || self.opciones.teclas.is_some())
        {
            return self.tecla_opciones(t);
        }
        if let Some(a) = self.teclado.accion(Contexto::Global, &t) {
            self.accion_global(a);
        } else if self.ficha().is_some() {
            self.tecla_ficha(t);
        } else if self.seccion == Seccion::Opciones {
            self.tecla_opciones(t);
        } else {
            self.tecla_seccion(t);
        }
    }

    fn accion_global(&mut self, a: Accion) {
        match a {
            Accion::SeccionSiguiente => self.cambiar_seccion(1),
            Accion::SeccionAnterior => self.cambiar_seccion(-1),
            Accion::IrLista => self.ir_a(Seccion::Lista),
            Accion::IrBiblioteca => self.ir_a(Seccion::Biblioteca),
            Accion::IrTorrents => self.ir_a(Seccion::Torrents),
            Accion::IrBuscar => self.ir_a(Seccion::Buscar),
            Accion::IrCalendario => self.ir_a(Seccion::Calendario),
            Accion::IrOpciones => self.ir_a(Seccion::Opciones),
            Accion::Ayuda => self.modo = Modo::Ayuda(0),
            Accion::Deshacer => self.deshacer(),
            _ => {}
        }
    }

    /// Las secciones con una tabla: lo común a todas y, lo demás, cada una lo suyo. Sus teclas
    /// van antes que las de un anime: «p» en la Biblioteca es ese archivo, y no el siguiente.
    fn tecla_seccion(&mut self, t: KeyEvent) {
        match t.code {
            // Quita la búsqueda, los filtros…, de una cosa en una.
            KeyCode::Esc => return self.quitar_capa(),
            KeyCode::Char(c @ '1'..='9') if t.modifiers.is_empty() => {
                return self.ir_a_la_pestaña(c as usize - '1' as usize);
            }
            _ => {}
        }
        match self.teclado.accion(self.seccion.contexto(), &t) {
            Some(Accion::Salir) => self.salir(),
            Some(Accion::Buscar) => self.empezar_busqueda(),
            Some(Accion::Orden) => self.abrir_ordenes(),
            Some(a) => match self.seccion {
                Seccion::Lista => self.accion_lista(a),
                Seccion::Biblioteca => self.accion_biblioteca(a),
                Seccion::Torrents => self.accion_torrents(a),
                Seccion::Buscar => self.accion_buscar(a),
                Seccion::Calendario => self.accion_calendario(a),
                Seccion::Opciones => {}
            },
            None if self.seccion.de_animes() && self.tecla_anime(t) => {}
            None => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    self.mover_seleccion(d);
                }
            }
        }
    }

    /// Teclas de un anime: las mismas con la ficha abierta que en cualquier tabla de anime.
    /// ¿Era una de ellas?
    fn tecla_anime(&mut self, t: KeyEvent) -> bool {
        let Some(accion) = self.teclado.accion(Contexto::Anime, &t) else {
            return false;
        };
        match accion {
            Accion::EpisodioSiguiente => self.sumar_progreso(1),
            Accion::EpisodioAnterior => self.sumar_progreso(-1),
            Accion::CambiarEstado => {
                // Si no está en tu lista, el menú sirve para añadirlo (por defecto, Pendiente).
                if self.media_o_aviso().is_some() {
                    let estado = self
                        .objetivo()
                        .map_or(Estado::Planning, |i| self.mi_lista.entradas[i].estado);
                    let pos = Estado::TODOS.iter().position(|&s| s == estado);
                    self.modo = Modo::Estado(ListState::default().with_selected(pos));
                }
            }
            Accion::Puntuar => {
                if let Some(i) = self.objetivo_o_aviso() {
                    let e = &self.mi_lista.entradas[i];
                    let nota = match e.puntuacion {
                        n if n > 0.0 => entradas::texto_puntuacion(e),
                        _ => String::new(),
                    };
                    self.modo = Modo::Puntuacion(Puntuando {
                        media_id: e.media.id,
                        nota: Campo::con_valor(nota),
                        terminado: false,
                    });
                }
            }
            Accion::AbrirAnilist => {
                if let Some(id) = self.media_o_aviso() {
                    crate::abrir_url(&format!("https://anilist.co/anime/{id}"));
                }
            }
            Accion::Recargar => {
                self.refrescar();
                self.refrescar_biblioteca();
            }
            Accion::Reproducir => self.reproducir_siguiente(),
            Accion::GestionarEpisodios => self.elegir_episodio(),
            Accion::BorrarVistos => self.borrar_vistos(),
            Accion::BorrarAnime => self.borrar_anime_elegido(),
            Accion::BuscarTorrents => self.buscar_torrents_de(),
            _ => return false,
        }
        true
    }

    fn tecla_estado(&mut self, t: KeyEvent, mut lista: ListState) {
        match tecla_menu(&self.teclado, t, &mut lista, Estado::TODOS.len()) {
            Menu::Abierto => self.modo = Modo::Estado(lista),
            Menu::Elegido(i) => self.cambiar_estado(Estado::TODOS[i]),
            Menu::Cancelado => {}
        }
    }

    fn tecla_puntuacion(&mut self, t: KeyEvent, mut p: Puntuando) {
        if t.code == KeyCode::Esc {
            return;
        }
        if self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) {
            // Intro sin escribir nada al terminar un anime: sin nota, como Esc.
            if !(p.terminado && p.nota.trim().is_empty()) {
                self.cambiar_puntuacion(p.media_id, &p.nota);
            }
            return;
        }
        p.nota.tecla_de(&t, &self.teclado, 4, |c| {
            c.is_ascii_digit() || c == '.' || c == ','
        });
        self.modo = Modo::Puntuacion(p);
    }
}

/// Mueve un texto `delta` líneas. Por abajo, el límite se le pone al dibujarlo: depende de lo
/// que ocupe.
fn desplazar(scroll: u16, delta: isize) -> u16 {
    let scroll = usize::from(scroll).saturating_add_signed(delta);
    scroll.min(u16::MAX.into()) as u16
}

enum Menu {
    Abierto,
    Elegido(usize),
    Cancelado,
}

/// Navegación común de los menús emergentes (moverse, número, elegir, Esc o cancelar).
fn tecla_menu(teclado: &Teclado, t: KeyEvent, lista: &mut ListState, n: usize) -> Menu {
    let actual = lista.selected().unwrap_or(0);
    if t.code == KeyCode::Esc {
        return Menu::Cancelado;
    }
    match teclado.accion(Contexto::Menu, &t) {
        Some(Accion::Cancelar) => return Menu::Cancelado,
        Some(Accion::Elegir) => return Menu::Elegido(actual),
        _ => {}
    }
    if let KeyCode::Char(c @ '1'..='9') = t.code
        && (c as usize - '1' as usize) < n
    {
        return Menu::Elegido(c as usize - '1' as usize);
    }
    if let Some(d) = teclado.desplazamiento(&t) {
        mover_lista(lista, n, d);
    }
    Menu::Abierto
}
