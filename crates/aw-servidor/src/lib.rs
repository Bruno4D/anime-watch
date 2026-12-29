//! aw-servidor: biblioteca de anime, emparejamiento con AniList y streaming para `aw`.
//!
//! Va dentro de `aw`: como servidor aparte (`aw servidor --config …`) o en el modo local.

mod api;
mod auto;
mod bd;
mod borrado;
mod buscador;
mod cabecera;
mod config;
mod disco;
mod dispositivos;
mod emparejar;
mod escaner;
mod firmas;
mod organizar;
mod pistas;
mod qbit;
mod vistos;
mod web;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tracing::{info, warn};

use bd::Bd;
pub use config::{Config, ConfigQbit, generar_token};

pub struct Estado {
    pub config: Config,
    pub bd: Bd,
    emparejar_tx: UnboundedSender<emparejar::Tarea>,
    /// Consultas a AniList encoladas o en curso.
    pub emparejando: AtomicUsize,
    pub qbit: qbit::Qbit,
    pub buscador: buscador::Buscador,
    /// Avisa al analizador de subtítulos de que hay archivos nuevos.
    pub aviso_pistas: tokio::sync::Notify,
    /// ¿Está ffprobe instalado? (pistas::FFPROBE_*)
    pub ffprobe: std::sync::atomic::AtomicU8,
    /// Pide una revisión de las descargas automáticas ya.
    pub aviso_auto: tokio::sync::Notify,
    /// Turno para comprobar cabeceras de vídeo (de una en una).
    pub cabeceras: tokio::sync::Mutex<()>,
    /// Códigos para vincular dispositivos nuevos.
    pub codigos: dispositivos::Codigos,
    /// Hay episodios vistos nuevos que anotar en AniList.
    pub aviso_vistos: tokio::sync::Notify,
    /// Por qué falló el último intento de anotarlos (None si está al día).
    error_anilist: std::sync::Mutex<Option<String>>,
    /// Firma los enlaces a vídeos para reproductores sin cabeceras.
    pub firmador: firmas::Firmador,
}

impl Estado {
    pub fn anotar_error_anilist(&self, error: Option<String>) {
        *self.error_anilist.lock().unwrap_or_else(|e| e.into_inner()) = error;
    }

    pub fn error_anilist(&self) -> Option<String> {
        self.error_anilist
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Cliente de AniList con `token` (contra la API de pruebas si la hay).
    pub fn cliente_anilist(&self, token: Option<String>) -> aw_comun::anilist::Cliente {
        let c = aw_comun::anilist::Cliente::new(token);
        match &self.config.api_anilist {
            Some(api) => c.con_api(api),
            None => c,
        }
    }

    pub fn encolar(&self, tarea: emparejar::Tarea) {
        self.emparejando.fetch_add(1, Ordering::Relaxed);
        if self.emparejar_tx.send(tarea).is_err() {
            self.emparejando.fetch_sub(1, Ordering::Relaxed);
        }
    }

    pub fn emparejar(&self, clave: String, texto: String) {
        self.encolar(emparejar::Tarea::Buscar(clave, texto));
    }

    /// Añade un torrent a qBittorrent, en `biblioteca/<carpeta>`, y vincula esa carpeta al
    /// anime para que los episodios se reconozcan al llegar.
    pub async fn descargar(&self, p: &aw_comun::api::PeticionDescarga) -> Result<()> {
        let url = p.url_torrent.trim();
        if !qbit::url_torrent_valida(url) {
            anyhow::bail!("solo se pueden descargar torrents de nyaa.si o enlaces magnet: {url}");
        }
        let base = self
            .config
            .qbittorrent
            .carpeta
            .clone()
            .unwrap_or_else(|| self.config.biblioteca.clone());
        let sub = p
            .carpeta
            .as_deref()
            .map(qbit::nombre_carpeta)
            .filter(|s| !s.is_empty());
        let destino = match &sub {
            Some(s) => base.join(s),
            None => base,
        };
        self.qbit.añadir(url, &destino).await?;
        info!("descargando {} en {}", p.url_torrent, destino.display());
        if let (Some(id), Some(_)) = (p.media_id, &sub)
            && let Ok(rel) = destino.strip_prefix(&self.config.biblioteca)
        {
            self.bd.guardar_regla(&bd::Regla {
                alcance: aw_comun::api::Alcance::Carpeta,
                valor: rel.to_string_lossy().replace('\\', "/"),
                media_id: Some(id),
                titulo: p.titulo_anime.clone(),
                desfase: 0,
            })?;
            self.completar_medios();
        }
        Ok(())
    }

    /// Encola los anime vinculados de los que falta saber episodios y secuela.
    pub fn completar_medios(&self) {
        match self.bd.medios_que_faltan() {
            Ok(ids) => ids
                .into_iter()
                .for_each(|id| self.encolar(emparejar::Tarea::Medio(id))),
            Err(e) => warn!("error buscando anime sin datos: {e:#}"),
        }
    }
}

/// Servicio preparado (base de datos abierta) pero aún sin escanear ni escuchar.
pub struct Servicio {
    estado: Arc<Estado>,
    emparejar_rx: UnboundedReceiver<emparejar::Tarea>,
}

impl Servicio {
    /// Abre la base de datos. Los errores de configuración salen aquí, antes de arrancar nada.
    pub fn abrir(config: Config) -> Result<Servicio> {
        if let Some(dir) = config.bd.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        }
        let bd = Bd::abrir(&config.bd)?;
        let firmador = firmas::Firmador::new(bd.clave_firmas(firmas::Firmador::clave_nueva)?);
        let (tx, rx) = unbounded_channel();
        let qbit = qbit::Qbit::new(&config.qbittorrent);
        let estado = Arc::new(Estado {
            config,
            bd,
            emparejar_tx: tx,
            emparejando: AtomicUsize::new(0),
            qbit,
            buscador: buscador::Buscador::new(),
            aviso_pistas: tokio::sync::Notify::new(),
            ffprobe: std::sync::atomic::AtomicU8::new(pistas::FFPROBE_DESCONOCIDO),
            aviso_auto: tokio::sync::Notify::new(),
            cabeceras: tokio::sync::Mutex::new(()),
            codigos: dispositivos::Codigos::default(),
            aviso_vistos: tokio::sync::Notify::new(),
            error_anilist: std::sync::Mutex::new(None),
            firmador,
        });
        Ok(Servicio {
            estado,
            emparejar_rx: rx,
        })
    }

    /// Escanea la biblioteca una vez y devuelve cómo ha identificado cada archivo.
    pub fn informe_escaneo(&self) -> Result<Vec<String>> {
        let estado = &self.estado;
        let en_disco = escaner::recorrer(&estado.config.biblioteca);
        estado.bd.sincronizar(&en_disco)?;
        Ok(estado
            .bd
            .biblioteca()?
            .into_iter()
            .map(|a| {
                let destino = match (&a.titulo_anime, a.ignorado) {
                    (_, true) => "(ignorado)".to_string(),
                    (Some(t), _) => format!("{t} ep {:?}", a.episodio),
                    (None, _) => format!("SIN IDENTIFICAR («{}»)", a.analisis.busqueda()),
                };
                format!("{}  →  {destino}", a.ruta)
            })
            .collect())
    }

    /// Escanea, arranca los trabajos de fondo y atiende la API en `escucha` hasta que falle.
    pub async fn servir(self, escucha: tokio::net::TcpListener) -> Result<()> {
        let estado = self.estado;
        tokio::spawn(emparejar::trabajar(estado.clone(), self.emparejar_rx));
        info!("biblioteca: {}", estado.config.biblioteca.display());
        if estado.bd.reanalizar_si_hace_falta()? {
            info!("analizador de nombres actualizado: biblioteca reanalizada");
        }
        escaner::escanear(&estado)
            .await
            .context("primer escaneo de la biblioteca")?;
        // Volver a encolar lo que quedó sin identificar (p. ej. si no había conexión).
        for (clave, texto) in estado.bd.por_emparejar()? {
            estado.emparejar(clave, texto);
        }
        estado.completar_medios();
        tokio::spawn(pistas::trabajar(estado.clone()));
        tokio::spawn(auto::trabajar(estado.clone()));
        tokio::spawn(vistos::trabajar(estado.clone()));
        let vigilante = estado.clone();
        tokio::spawn(async move {
            if let Err(e) = escaner::vigilar(vigilante).await {
                warn!("no se puede vigilar la biblioteca: {e:#}");
            }
        });
        if let Ok(dir) = escucha.local_addr() {
            info!("escuchando en http://{dir}");
        }
        axum::serve(escucha, api::rutas(estado)).await?;
        Ok(())
    }
}
