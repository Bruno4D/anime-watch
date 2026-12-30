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
mod identificar;
mod nekobt;
mod organizar;
mod pistas;
mod qbit;
mod seguridad;
mod vistos;
mod web;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use anyhow::{Context, Result};
use tracing::{info, warn};

use aw_comun::api::{Alcance, Compilacion, Rechazo};
use bd::Bd;
pub use config::{Config, ConfigQbit, generar_token};
use identificar::Regla;
pub use nekobt::ConfigNekobt;
pub use seguridad::ConfigSeguridad;

/// De qué código es el servidor que lleva dentro este programa.
pub fn compilacion() -> Compilacion {
    Compilacion {
        huella: env!("AW_HUELLA").into(),
        fecha: env!("AW_COMPILADO").parse().unwrap_or_default(),
    }
}

pub struct Estado {
    pub config: Config,
    pub bd: Bd,
    /// Hay archivos o vínculos nuevos: puede que haya algo que consultar en AniList.
    pub aviso_emparejar: tokio::sync::Notify,
    /// Series que se están buscando en AniList.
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

    /// Revisa un torrent (ver `seguridad`; si no pasa, el error es un [`Rechazo`]) y lo añade
    /// a qBittorrent, en `biblioteca/<carpeta>`, y vincula esa carpeta al
    /// anime para que los episodios se reconozcan al llegar.
    pub async fn descargar(&self, p: &aw_comun::api::PeticionDescarga) -> Result<()> {
        let url = p.url_torrent.trim();
        if !qbit::url_torrent_valida(url) {
            anyhow::bail!("solo se pueden descargar torrents de nyaa.si y nekobt.to: {url}");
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
        let datos = self.buscador.torrent(url).await?;
        let revisado = seguridad::revisar(&datos, &self.config.seguridad)?;
        // Si no se puede saber lo que queda libre, lo dirá qBittorrent.
        if fs4::available_space(&base).is_ok_and(|libre| revisado.tamaño > libre) {
            return Err(Rechazo::SinEspacio.into());
        }
        let destino = match &sub {
            Some(s) => base.join(s),
            None => base,
        };
        if self.qbit.interfaz_web() {
            self.qbit
                .añadir(&datos, &revisado, &destino, &self.config.seguridad)
                .await?;
        } else {
            revisado.exigir_inofensivo()?;
            qbit::abrir_en_qbittorrent(url, &destino).await?;
        }
        info!("descargando {} en {}", p.url_torrent, destino.display());
        if let (Some(id), Some(_)) = (p.media_id, &sub)
            && let Ok(rel) = destino.strip_prefix(&self.config.biblioteca)
        {
            let carpeta = rel.to_string_lossy().replace('\\', "/");
            // Si ya era suya se deja como está: puede contar los episodios de otra forma.
            let anterior = self.bd.regla_de_carpeta(&carpeta)?;
            if anterior.is_none_or(|r| r.media_id != Some(id)) {
                self.bd.guardar_regla(&Regla {
                    alcance: Alcance::Carpeta,
                    valor: carpeta,
                    media_id: Some(id),
                    titulo: p.titulo_anime.clone(),
                    desfase: 0,
                })?;
            }
            self.aviso_emparejar.notify_one();
        }
        Ok(())
    }
}

/// Servicio preparado (base de datos abierta) pero aún sin escanear ni escuchar.
pub struct Servicio {
    estado: Arc<Estado>,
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
        let qbit = qbit::Qbit::new(&config.qbittorrent);
        let buscador = buscador::Buscador::new(config.nyaa.clone(), &config.nekobt);
        let estado = Arc::new(Estado {
            config,
            bd,
            aviso_emparejar: tokio::sync::Notify::new(),
            emparejando: AtomicUsize::new(0),
            qbit,
            buscador,
            aviso_pistas: tokio::sync::Notify::new(),
            ffprobe: std::sync::atomic::AtomicU8::new(pistas::FFPROBE_DESCONOCIDO),
            aviso_auto: tokio::sync::Notify::new(),
            cabeceras: tokio::sync::Mutex::new(()),
            codigos: dispositivos::Codigos::default(),
            aviso_vistos: tokio::sync::Notify::new(),
            error_anilist: std::sync::Mutex::new(None),
            firmador,
        });
        Ok(Servicio { estado })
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
        info!("biblioteca: {}", estado.config.biblioteca.display());
        if estado.bd.reanalizar_si_hace_falta()? {
            info!("analizador de nombres actualizado: biblioteca reanalizada");
        }
        escaner::escanear(&estado)
            .await
            .context("primer escaneo de la biblioteca")?;
        tokio::spawn(emparejar::trabajar(estado.clone()));
        tokio::spawn(pistas::trabajar(estado.clone()));
        tokio::spawn(cabecera::limpiar(estado.clone()));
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

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use aw_comun::api::PeticionDescarga;
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use serde_json::json;

    use super::*;
    use crate::seguridad::pruebas;

    const MB: u64 = 1 << 20;

    /// Configuración de un servidor con su base de datos y su biblioteca en `dir`, y sin nada con
    /// lo que hablar.
    pub fn config(dir: &std::path::Path) -> Config {
        Config {
            biblioteca: dir.into(),
            escuchar: String::new(),
            token: "t".into(),
            bd: dir.join("bd.sqlite"),
            qbittorrent: ConfigQbit {
                url: "http://127.0.0.1:9".into(),
                ..Default::default()
            },
            nekobt: Default::default(),
            seguridad: Default::default(),
            api_anilist: Some("http://127.0.0.1:9".into()),
            nyaa: Some("http://127.0.0.1:9".into()),
        }
    }

    /// Un qBittorrent de mentira, vacío, que da `archivos` como los de cualquier torrent.
    /// Devuelve su dirección y lo que se le va pidiendo.
    pub async fn qbit_simulado(archivos: serde_json::Value) -> (String, Arc<Mutex<Vec<String>>>) {
        qbit_con(json!([]), archivos).await
    }

    /// Lo mismo, con esos torrents.
    pub async fn qbit_con(
        torrents: serde_json::Value,
        archivos: serde_json::Value,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let pedido: Arc<Mutex<Vec<String>>> = Default::default();
        let anotar = |que: &'static str| {
            let pedido = pedido.clone();
            post(move |cuerpo: axum::body::Bytes| async move {
                let mut linea = que.to_string();
                if que == "add" {
                    let c = pruebas::campos(&cuerpo);
                    linea += if c.contains_key("paused") {
                        " en pausa"
                    } else {
                        ""
                    };
                } else {
                    let c = String::from_utf8_lossy(&cuerpo).into_owned();
                    linea += &match (que, c.split_once("&id=")) {
                        ("delete", _) => format!(" {c}"),
                        (_, Some((_, c))) => format!(" {c}"),
                        _ => String::new(),
                    };
                }
                pedido.lock().unwrap().push(linea);
                "Ok."
            })
        };
        let rutas = Router::new()
            .route(
                "/api/v2/torrents/info",
                get(move || async move { Json(torrents) }),
            )
            .route(
                "/api/v2/torrents/files",
                get(move || async move { Json(archivos) }),
            )
            .route("/api/v2/torrents/add", anotar("add"))
            .route("/api/v2/torrents/filePrio", anotar("prio"))
            .route("/api/v2/torrents/start", anotar("start"))
            .route("/api/v2/torrents/delete", anotar("delete"));
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        (url, pedido)
    }

    /// Descarga `torrent` con un nyaa y un qBittorrent simulados: el resultado y lo que se le
    /// pidió a qBittorrent.
    async fn descargar(torrent: Vec<u8>, en_qbit: serde_json::Value) -> (Result<()>, Vec<String>) {
        let (url, pedido) = qbit_simulado(en_qbit).await;
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(dir.path());
        c.qbittorrent.url = url;
        c.nyaa = Some(pruebas::nyaa(torrent).await);
        let servicio = Servicio::abrir(c).unwrap();
        let r = servicio
            .estado
            .descargar(&PeticionDescarga {
                url_torrent: "https://nyaa.si/download/1.torrent".into(),
                carpeta: Some("Serie".into()),
                media_id: None,
                titulo_anime: None,
            })
            .await;
        let pedido = pedido.lock().unwrap().clone();
        (r, pedido)
    }

    #[tokio::test]
    async fn descarga_solo_lo_seguro() {
        // Un episodio suelto se añade tal cual.
        let (r, pedido) = descargar(pruebas::suelto("01.mkv", 9 * MB), json!([])).await;
        r.unwrap();
        assert_eq!(pedido, ["add"]);

        // En un lote se quita lo que sobra antes de empezar a bajar.
        let t = pruebas::torrent("L", &[("a.txt", 9), ("01.mkv", 9 * MB), ("b.zip", 9)]);
        let archivos = json!([
            {"name": "L/a.txt", "size": 9, "piece_range": [0, 0]},
            {"name": "L/01.mkv", "size": 9 * MB, "piece_range": [0, 9]},
            {"name": "L/b.zip", "size": 9, "piece_range": [9, 9]},
        ]);
        let (r, pedido) = descargar(t, archivos).await;
        r.unwrap();
        assert_eq!(pedido, ["add en pausa", "prio 0%7C2&priority=0", "start"]);
    }

    /// Lo que se descarga para un anime es suyo, pero no cambia cómo se cuentan sus episodios.
    #[tokio::test]
    async fn la_carpeta_de_lo_descargado_es_del_anime() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(dir.path());
        c.qbittorrent.url = qbit_simulado(json!([])).await.0;
        c.nyaa = Some(pruebas::nyaa(pruebas::suelto("01.mkv", 9 * MB)).await);
        let estado = Servicio::abrir(c).unwrap().estado;
        let descargar = async |id| {
            let peticion = PeticionDescarga {
                url_torrent: "https://nyaa.si/download/1.torrent".into(),
                carpeta: Some("Serie".into()),
                media_id: Some(id),
                titulo_anime: Some("Serie".into()),
            };
            estado.descargar(&peticion).await.unwrap();
            let regla = estado.bd.regla_de_carpeta("Serie").unwrap().unwrap();
            (regla.media_id, regla.desfase)
        };
        assert_eq!(descargar(2).await, (Some(2), 0));
        let regla = estado.bd.regla_de_carpeta("Serie").unwrap().unwrap();
        let desde_la_13 = Regla {
            desfase: -12,
            ..regla
        };
        estado.bd.guardar_regla(&desde_la_13).unwrap();
        assert_eq!(descargar(2).await, (Some(2), -12));
        assert_eq!(descargar(3).await, (Some(3), 0));
    }

    #[tokio::test]
    async fn lo_malicioso_no_llega_a_qbittorrent() {
        let t = pruebas::torrent("L", &[("01.mkv", 9 * MB), ("01.mkv.exe", 9)]);
        let (r, pedido) = descargar(t, json!([])).await;
        assert_eq!(
            r.unwrap_err().downcast::<Rechazo>().unwrap(),
            Rechazo::Peligroso("01.mkv.exe".into())
        );
        assert!(pedido.is_empty());

        let (r, pedido) = descargar(pruebas::suelto("01.mkv", 1 << 60), json!([])).await;
        assert_eq!(
            r.unwrap_err().downcast::<Rechazo>().unwrap(),
            Rechazo::SinEspacio
        );
        assert!(pedido.is_empty());
    }
}
