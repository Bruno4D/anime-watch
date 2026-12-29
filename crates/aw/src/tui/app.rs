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
use crate::tui::teclado::{Accion, Contexto, Teclado};

mod biblioteca;
mod borrado;
mod buscar;
mod calendario;
mod ficha;
mod lista;
mod opciones;
#[cfg(test)]
pub(crate) mod pruebas;
mod reproduccion;
mod torrents;

pub use biblioteca::{PasoVinculo, PestañaBiblioteca, Vinculo, VistaBiblioteca};
pub use borrado::Confirmacion;
pub use buscar::{
    EditorFiltros, FilaFiltro, Selector, VistaBuscar, descripcion_orden, elegida, excluida,
    nombre_orden, nombre_temporada, texto_nota_minima, texto_tramo_episodios,
};
pub use calendario::{SituacionEpisodio, VistaCalendario};
pub use ficha::VistaFicha;
pub use lista::{Grupo, Orden, VistaLista};
pub use opciones::{Conexion, EditorTeclas, Opcion, VistaOpciones};
pub use reproduccion::ElegirEpisodio;
pub use torrents::{
    ConfirmarDescarga, ConfirmarSeguir, EditorGrupos, GestorAutomaticas, OrdenTorrents,
    VistaTorrents, etiqueta_subs,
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
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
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
}

/// La ventana de la nota.
pub struct Puntuando {
    pub media_id: u64,
    pub texto: String,
    /// Se abre sola porque acabas de terminar el anime.
    pub terminado: bool,
}

pub enum Modo {
    Normal,
    Filtro,
    Estado(ListState),
    Orden(ListState),
    OrdenTorrents(ListState),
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
    Ayuda,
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
        self.ajustar_seleccion();
        self.ir_a(self.config_interfaz.seccion);
        self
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
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.mi_lista.recibida(entradas);
                self.reseleccionar(id_sel);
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
        let id_sel = self.seleccionada().map(|e| e.media.id);
        match self.mi_lista.guardado(id, cambios, r) {
            Guardado::Hecho => self.reseleccionar(id_sel),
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

    /// Anime sobre el que actúan las teclas: el de la ficha abierta, el resultado de búsqueda
    /// seleccionado o el seleccionado en la lista. Puede no estar en tu lista.
    fn media_objetivo(&self) -> Option<u64> {
        match self.ficha() {
            Some(f) => Some(f.media_id),
            None if self.seccion == Seccion::Buscar => self.buscar.seleccionado().map(|r| r.id),
            None if self.seccion == Seccion::Calendario => {
                self.calendario.seleccionado().map(|p| p.media_id)
            }
            None => self.seleccionada().map(|e| e.media.id),
        }
    }

    /// Posición en `entradas` del anime sobre el que actúan las teclas, si está en tu lista.
    fn objetivo(&self) -> Option<usize> {
        let id = self.media_objetivo()?;
        self.mi_lista.entradas.iter().position(|e| e.media.id == id)
    }

    /// ¿Está en tu lista el anime sobre el que actúan las teclas?
    pub fn objetivo_en_lista(&self) -> bool {
        self.objetivo().is_some()
    }

    fn sumar_progreso(&mut self, delta: i64) {
        let Some(id) = self.objetivo().map(|i| self.mi_lista.entradas[i].media.id) else {
            return self.avisar_error(t!("Este anime no está en tu lista").into());
        };
        let antes = self.entrada(id).map(|e| e.estado);
        if let Some(c) = self.mi_lista.sumar_progreso(id, delta)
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
            self.ajustar_seleccion();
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
        let datos = self.datos_anime(id);
        let episodios = datos.as_ref().and_then(|d| d.episodios);
        if self
            .mi_lista
            .cambiar_estado(id, estado, episodios)
            .is_none()
        {
            return;
        }
        let titulo = datos.map_or_else(|| t!("anime %{id}", id = id).into(), |d| d.titulo);
        if en_lista {
            self.avisar(
                t!(
                    "«%{titulo}» pasa a %{estado}",
                    titulo = titulo,
                    estado = estado.nombre()
                )
                .into(),
            );
            self.ajustar_seleccion();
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
                texto: String::new(),
                terminado: true,
            });
        }
    }

    /// Deshace el último cambio de episodio, estado o nota.
    fn deshacer(&mut self) {
        let id_sel = self.seleccionada().map(|e| e.media.id);
        let texto = match self.mi_lista.deshacer() {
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
                let titulo = titulo
                    .or_else(|| self.datos_anime(media_id).map(|d| d.titulo))
                    .unwrap_or_else(|| t!("anime %{id}", id = media_id).into());
                t!(
                    "Deshecho: «%{titulo}» se quita de tu lista",
                    titulo = titulo
                )
                .into()
            }
        };
        self.avisar(texto);
        self.reseleccionar(id_sel);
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
        // Escribiendo una búsqueda, todas las teclas son texto.
        if self.seccion == Seccion::Torrents && self.torrents.editando {
            return self.tecla_torrents(t);
        }
        if self.seccion == Seccion::Buscar && self.buscar.editando && self.ficha().is_none() {
            return self.tecla_buscar(t);
        }
        if self.seccion == Seccion::Opciones
            && (self.opciones.editando.is_some() || self.opciones.teclas.is_some())
        {
            return self.tecla_opciones(t);
        }
        // Teclas globales
        match self.teclado.accion(Contexto::Global, &t) {
            Some(Accion::SeccionSiguiente) => return self.cambiar_seccion(1),
            Some(Accion::SeccionAnterior) => return self.cambiar_seccion(-1),
            Some(Accion::IrLista) => return self.ir_a(Seccion::Lista),
            Some(Accion::IrBiblioteca) => return self.ir_a(Seccion::Biblioteca),
            Some(Accion::IrTorrents) => return self.ir_a(Seccion::Torrents),
            Some(Accion::IrBuscar) => return self.ir_a(Seccion::Buscar),
            Some(Accion::IrCalendario) => return self.ir_a(Seccion::Calendario),
            Some(Accion::IrOpciones) => return self.ir_a(Seccion::Opciones),
            Some(Accion::Ayuda) => return self.modo = Modo::Ayuda,
            Some(Accion::Deshacer) => return self.deshacer(),
            _ => {}
        }
        match self.seccion {
            Seccion::Lista | Seccion::Torrents | Seccion::Buscar | Seccion::Calendario
                if self.ficha().is_some() =>
            {
                self.tecla_ficha(t)
            }
            Seccion::Lista => self.tecla_lista(t),
            Seccion::Biblioteca => self.tecla_biblioteca(t),
            Seccion::Torrents => self.tecla_torrents(t),
            Seccion::Buscar => self.tecla_buscar(t),
            Seccion::Calendario => self.tecla_calendario(t),
            Seccion::Opciones => self.tecla_opciones(t),
        }
    }

    /// Teclas que funcionan igual en la lista y en la ficha.
    fn tecla_entrada(&mut self, t: KeyEvent) -> bool {
        let Some(accion) = self.teclado.accion(Contexto::Anime, &t) else {
            return false;
        };
        match accion {
            Accion::EpisodioSiguiente => self.sumar_progreso(1),
            Accion::EpisodioAnterior => self.sumar_progreso(-1),
            Accion::CambiarEstado => {
                // Si no está en tu lista, el menú sirve para añadirlo (por defecto, Pendiente).
                let estado = match self.objetivo() {
                    Some(i) => Some(self.mi_lista.entradas[i].estado),
                    None => self.media_objetivo().map(|_| Estado::Planning),
                };
                if let Some(estado) = estado {
                    let pos = Estado::TODOS.iter().position(|&s| s == estado);
                    self.modo = Modo::Estado(ListState::default().with_selected(pos));
                }
            }
            Accion::Puntuar => {
                if let Some(i) = self.objetivo() {
                    let e = &self.mi_lista.entradas[i];
                    let actual = entradas::texto_puntuacion(e);
                    self.modo = Modo::Puntuacion(Puntuando {
                        media_id: e.media.id,
                        texto: if actual == "-" { String::new() } else { actual },
                        terminado: false,
                    });
                }
            }
            Accion::AbrirAnilist => {
                if let Some(id) = self.media_objetivo() {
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
            Accion::BorrarAnime => self.borrar_anime_seleccionado(),
            Accion::BuscarTorrents => self.buscar_torrents_de(),
            _ => return false,
        }
        true
    }

    /// Texto del filtro de la sección actual (la lista y la biblioteca tienen el suyo).
    pub fn filtro_actual(&self) -> &Campo {
        match self.seccion {
            Seccion::Biblioteca => &self.biblioteca.filtro,
            _ => &self.lista.filtro,
        }
    }

    fn filtro_actual_mut(&mut self) -> &mut Campo {
        match self.seccion {
            Seccion::Biblioteca => &mut self.biblioteca.filtro,
            _ => &mut self.lista.filtro,
        }
    }

    fn tecla_filtro(&mut self, t: KeyEvent) {
        // Moverse por la lista sin dejar de escribir el filtro.
        if let Some(d) = self.teclado.desplazamiento_escribiendo(&t) {
            self.modo = Modo::Filtro;
            match self.seccion {
                Seccion::Biblioteca => {
                    let n = self.archivos_visibles().len();
                    mover(&mut self.biblioteca.tabla, n, d);
                }
                _ => self.mover(d),
            }
            return;
        }
        let teclado = self.teclado.clone();
        if t.code == KeyCode::Esc {
            self.filtro_actual_mut().clear();
        } else if teclado.accion(Contexto::Escribiendo, &t) != Some(Accion::Confirmar) {
            self.modo = Modo::Filtro;
            if self.filtro_actual_mut().tecla(&t, &teclado) != Edicion::Cambiado {
                return;
            }
        }
        match self.seccion {
            Seccion::Biblioteca => {
                self.biblioteca.tabla.select(None);
                *self.biblioteca.tabla.offset_mut() = 0;
                self.ajustar_seleccion_biblioteca();
            }
            _ => {
                self.lista.tabla.select(None);
                self.ajustar_seleccion();
            }
        }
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
        match self.teclado.accion(Contexto::Escribiendo, &t) {
            // Intro sin escribir nada al terminar un anime: sin nota, como Esc.
            Some(Accion::Confirmar) if p.terminado && p.texto.trim().is_empty() => return,
            Some(Accion::Confirmar) => return self.cambiar_puntuacion(p.media_id, &p.texto),
            _ if self.teclado.accion(Contexto::Campo, &t) == Some(Accion::BorrarAtras) => {
                p.texto.pop();
            }
            _ => {
                if let KeyCode::Char(c) = t.code
                    && (c.is_ascii_digit() || c == '.' || c == ',')
                    && p.texto.len() < 4
                {
                    p.texto.push(c);
                }
            }
        }
        self.modo = Modo::Puntuacion(p);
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

enum Menu {
    Abierto,
    Elegido(usize),
    Cancelado,
}

/// Navegación común de los menús emergentes (arriba/abajo, número, elegir, Esc o cancelar).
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
    if let Some(d) = teclado.arriba_abajo(&t) {
        lista.select(Some(actual.saturating_add_signed(d).min(n - 1)));
    }
    Menu::Abierto
}
