//! aw-servidor: biblioteca de anime, emparejamiento con AniList y streaming para `aw`.

mod api;
mod auto;
mod bd;
mod borrado;
mod buscador;
mod config;
mod disco;
mod emparejar;
mod escaner;
mod organizar;
mod pistas;
mod qbit;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tracing::{info, warn};

use bd::Bd;
use config::Config;

#[derive(Parser)]
#[command(version, about = "Servicio de biblioteca de anime para aw")]
struct Cli {
    /// Archivo de configuración.
    #[arg(short, long, default_value = "/etc/aw-servidor/config.toml")]
    config: PathBuf,
    #[command(subcommand)]
    orden: Option<Orden>,
}

#[derive(Subcommand)]
enum Orden {
    /// Genera un token aleatorio para la configuración.
    Token,
    /// Escanea la biblioteca una vez, muestra el resultado y sale.
    Escanear,
}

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
}

impl Estado {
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

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "aw_servidor=info,tower_http=warn".into()),
        )
        .init();

    let cli = Cli::parse();
    if let Some(Orden::Token) = cli.orden {
        println!("{}", config::generar_token()?);
        return Ok(());
    }

    let config = Config::cargar(&cli.config)?;
    let bd = Bd::abrir(&config.bd)?;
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
    });

    if let Some(Orden::Escanear) = cli.orden {
        let en_disco = escaner::recorrer(&estado.config.biblioteca);
        estado.bd.sincronizar(&en_disco)?;
        for a in estado.bd.biblioteca()? {
            let destino = match (&a.titulo_anime, a.ignorado) {
                (_, true) => "(ignorado)".to_string(),
                (Some(t), _) => format!("{t} ep {:?}", a.episodio),
                (None, _) => format!("SIN IDENTIFICAR («{}»)", a.analisis.busqueda()),
            };
            println!("{}  →  {destino}", a.ruta);
        }
        return Ok(());
    }

    tokio::spawn(emparejar::trabajar(estado.clone(), rx));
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
    let vigilante = estado.clone();
    tokio::spawn(async move {
        if let Err(e) = escaner::vigilar(vigilante).await {
            warn!("no se puede vigilar la biblioteca: {e:#}");
        }
    });

    let escucha = tokio::net::TcpListener::bind(&estado.config.escuchar)
        .await
        .with_context(|| format!("no se pudo escuchar en {}", estado.config.escuchar))?;
    info!("escuchando en http://{}", estado.config.escuchar);
    axum::serve(escucha, api::rutas(estado)).await?;
    Ok(())
}
