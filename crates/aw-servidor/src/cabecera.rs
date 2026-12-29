//! Subtítulos de un torrent **antes** de descargarlo, leyendo la cabecera del vídeo.
//!
//! Hay grupos que no dicen en la página de nyaa qué subtítulos llevan. Para saberlo se baja
//! solo el principio del `.mkv` con qBittorrent (en una categoría aparte, en pausa hasta elegir
//! el archivo y con descarga secuencial), se leen sus pistas con ffprobe y se quita el torrent
//! con lo bajado. El resultado se guarda por infohash.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use aw_comun::pistas::{self, Pista};
use aw_comun::subs::Comprobacion;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, warn};

use crate::{Estado, seguridad};

/// Categoría de qBittorrent de estos torrents de prueba.
pub const CATEGORIA: &str = "aw-comprobar";
/// Carpeta (oculta: el escáner no entra) donde se bajan, dentro de la de descargas.
const CARPETA: &str = ".aw-comprobar";
/// Cuánto del principio del vídeo se prueba a leer, por pasos: las pistas suelen estar en los
/// primeros KiB, pero algunos archivos llevan antes adjuntos grandes (fuentes).
const PASOS: [u64; 4] = [1 << 20, 4 << 20, 16 << 20, 64 << 20];
/// Tiempo máximo para todo (con pocas semillas puede no llegar nunca).
const LIMITE: Duration = Duration::from_secs(4 * 60);
/// Cuánto se recuerda que no se pudo, antes de volver a intentarlo.
const CADUCIDAD_FALLO: i64 = 6 * 3600;

/// ¿Es un infohash (v1, 40 hex, o v2, 64 hex)?
pub fn hash_valido(hash: &str) -> bool {
    matches!(hash.len(), 40 | 64) && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Comprueba los subtítulos del `.torrent` de `url` (con ese infohash) leyendo la
/// cabecera de su vídeo. Lo ya comprobado se reutiliza; con `forzar`, también se reintenta lo
/// que falló hace poco.
///
/// Va en una tarea aparte: si quien espera se va (p. ej. se cierra aw y se corta la petición),
/// la comprobación acaba igualmente y quita su torrent.
pub async fn comprobar(
    estado: &Arc<Estado>,
    url: &str,
    hash: &str,
    forzar: bool,
) -> Result<Comprobacion> {
    let hash = hash.to_ascii_lowercase();
    if !hash_valido(&hash) {
        bail!("infohash no válido");
    }
    if let Some(r) = guardada(estado, &hash, forzar)? {
        return r.map_err(anyhow::Error::msg);
    }
    let (estado, url) = (estado.clone(), url.to_string());
    tokio::spawn(async move { comprobar_nueva(&estado, &url, hash, forzar).await })
        .await
        .context("la comprobación se ha interrumpido")?
}

async fn comprobar_nueva(
    estado: &Estado,
    url: &str,
    hash: String,
    forzar: bool,
) -> Result<Comprobacion> {
    // De uno en uno: cada prueba ocupa qBittorrent y la conexión un rato.
    let _turno = estado.cabeceras.lock().await;
    if let Some(r) = guardada(estado, &hash, forzar)? {
        return r.map_err(anyhow::Error::msg);
    }
    quitar_restos(estado).await?;
    if estado.qbit.torrent(&hash).await?.is_some() {
        bail!("ese torrent ya está en qBittorrent");
    }
    let carpeta = carpeta_base(estado).join(CARPETA).join(&hash);
    info!("comprobando la cabecera del vídeo de {url}");
    // Un torrent sospechoso no llega ni a probarse.
    let datos = estado.buscador.torrent(url).await?;
    let revisado = seguridad::revisar(&datos, &estado.config.seguridad)?;
    if !revisado.hashes.contains(&hash) {
        bail!("el infohash no es el de ese torrent");
    }
    let resultado = match estado
        .qbit
        .añadir_en_pausa(&datos, &carpeta, CATEGORIA)
        .await
    {
        Ok(()) => tokio::time::timeout(LIMITE, probar(estado, &hash, &carpeta))
            .await
            .unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "no se bajó el principio del vídeo en {} min (¿pocas semillas?)",
                    LIMITE.as_secs() / 60
                ))
            }),
        Err(e) => Err(e),
    };
    // Quitarlo siempre, con lo bajado.
    if let Err(e) = estado.qbit.borrar_con_archivos(&hash).await {
        warn!("no se pudo quitar el torrent de prueba {hash}: {e:#}");
    }
    let carpeta_borrar = carpeta.clone();
    tokio::spawn(async move {
        // qBittorrent borra los archivos por su cuenta; lo que quede, después.
        tokio::time::sleep(Duration::from_secs(10)).await;
        let _ = tokio::fs::remove_dir_all(&carpeta_borrar).await;
    });

    let guardar = resultado.as_ref().map_err(|e| format!("{e:#}")).cloned();
    match &guardar {
        Ok(c) => info!("cabecera de {hash}: {:?}", c.subs),
        Err(e) => warn!("no se pudo leer la cabecera de {hash}: {e}"),
    }
    // Que falte ffprobe no es cosa del torrent: no recordarlo.
    if !resultado.as_ref().is_err_and(es_falta_ffprobe) {
        estado.bd.guardar_cabecera(&hash, &guardar)?;
    }
    resultado
}

/// Quita los torrents de prueba que dejó a medias un servidor que se paró. Al arrancar;
/// qBittorrent puede tardar más en estar listo.
pub async fn limpiar(estado: Arc<Estado>) {
    if !estado.qbit.interfaz_web() {
        return;
    }
    for _ in 0..20 {
        {
            let _turno = estado.cabeceras.lock().await;
            match quitar_restos(&estado).await {
                Ok(()) => return,
                Err(e) => warn!("no se pudieron buscar restos de comprobaciones: {e:#}"),
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

/// Con el turno de `cabeceras` cogido no hay ninguna prueba en marcha: las que queden en
/// qBittorrent son restos. Solo toca lo que está en la carpeta de pruebas.
async fn quitar_restos(estado: &Estado) -> Result<()> {
    for t in estado.qbit.torrents().await? {
        let de_prueba =
            t.category == CATEGORIA && t.content_path.split(['/', '\\']).any(|c| c == CARPETA);
        if de_prueba {
            info!(
                "quitando un torrent de prueba que quedó a medias: {}",
                t.name
            );
            estado.qbit.borrar_con_archivos(&t.hash).await?;
        }
    }
    Ok(())
}

/// Resultado ya guardado que vale todavía.
fn guardada(
    estado: &Estado,
    hash: &str,
    forzar: bool,
) -> Result<Option<Result<Comprobacion, String>>> {
    Ok(match estado.bd.cabecera(hash)? {
        Some((Ok(c), _)) => Some(Ok(c)),
        Some((Err(e), fecha)) if !forzar && aw_comun::ahora() - fecha < CADUCIDAD_FALLO => {
            Some(Err(e))
        }
        _ => None,
    })
}

fn carpeta_base(estado: &Estado) -> PathBuf {
    estado
        .config
        .qbittorrent
        .carpeta
        .clone()
        .unwrap_or_else(|| estado.config.biblioteca.clone())
}

async fn probar(estado: &Estado, hash: &str, carpeta: &Path) -> Result<Comprobacion> {
    let qbit = &estado.qbit;
    // qBittorrent tarda un poco en bajar el .torrent y tenerlo.
    let archivos = loop {
        if let Some(a) = qbit.archivos(hash).await? {
            break a;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let nombres: Vec<&str> = archivos.iter().map(|a| a.name.as_str()).collect();
    let Some(i) = elegir_video(&nombres) else {
        bail!("el torrent no tiene ningún .mkv");
    };
    let video = &archivos[i];
    let externos = externos(&nombres, i);
    // Solo ese archivo.
    let otros: Vec<usize> = (0..archivos.len()).filter(|&j| j != i).collect();
    qbit.prioridad(hash, &otros, 0).await?;
    qbit.reanudar(hash).await?;

    let ruta = carpeta.join(&video.name);
    let [primera, ultima] = video.piece_range;
    for paso in PASOS {
        let leer = paso.min(video.size);
        // Piezas que cubren los primeros `leer` bytes. El archivo puede no empezar al
        // principio de su primera pieza: se cuenta una de más (`primera + ⌈leer/tamaño⌉`).
        let tam_pieza = tam_pieza(video.size, primera, ultima);
        let hasta = (primera + leer.div_ceil(tam_pieza) as u32).min(ultima);
        esperar_piezas(estado, hash, primera, hasta).await?;
        let datos = leer_principio(&ruta, leer).await?;
        if let Some(mut ps) = pistas_de(&datos).await? {
            ps.extend(externos.iter().cloned());
            return Ok(Comprobacion {
                cabecera: true,
                ..pistas::clasificar(&ps)
            });
        }
        if leer >= video.size {
            break;
        }
    }
    bail!(
        "no se encuentran las pistas en los primeros {} MiB del vídeo",
        PASOS[PASOS.len() - 1] >> 20
    )
}

/// Tamaño aproximado de pieza a partir del archivo y sus piezas (por lo bajo: así se piden
/// de más, no de menos).
fn tam_pieza(tamaño: u64, primera: u32, ultima: u32) -> u64 {
    let n = u64::from(ultima.saturating_sub(primera)) + 1;
    (tamaño / n).max(1)
}

/// El vídeo a mirar: el primer `.mkv` por nombre (en un lote, el primer episodio).
fn elegir_video(nombres: &[&str]) -> Option<usize> {
    nombres
        .iter()
        .enumerate()
        .filter(|(_, n)| n.to_lowercase().ends_with(".mkv"))
        .min_by_key(|(_, n)| n.to_lowercase())
        .map(|(i, _)| i)
}

fn nombre_archivo(ruta: &str) -> &str {
    ruta.rsplit(['/', '\\']).next().unwrap_or(ruta)
}

/// Subtítulos sueltos del torrent junto a ese vídeo (`Ep 01.es.ass`…).
fn externos(nombres: &[&str], video: usize) -> Vec<Pista> {
    let v = nombre_archivo(nombres[video]);
    nombres
        .iter()
        .filter_map(|n| pistas::desde_nombre_externo(v, nombre_archivo(n)))
        .collect()
}

async fn esperar_piezas(estado: &Estado, hash: &str, desde: u32, hasta: u32) -> Result<()> {
    loop {
        let piezas = estado.qbit.piezas(hash).await?;
        let listas = (desde..=hasta).all(|p| piezas.get(p as usize) == Some(&2));
        if listas {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Los primeros `n` bytes del archivo a medio bajar (qBittorrent puede añadirle `.!qB`).
async fn leer_principio(ruta: &Path, n: u64) -> Result<Vec<u8>> {
    let mut con_extension = ruta.as_os_str().to_owned();
    con_extension.push(".!qB");
    let mut f = match tokio::fs::File::open(ruta).await {
        Ok(f) => f,
        Err(_) => tokio::fs::File::open(&con_extension)
            .await
            .with_context(|| {
                format!("no encuentro el vídeo a medio bajar en {}", ruta.display())
            })?,
    };
    let mut datos = Vec::with_capacity(n as usize);
    (&mut f).take(n).read_to_end(&mut datos).await?;
    Ok(datos)
}

/// Pistas de subtítulos según ffprobe, si ya se ven las pistas del vídeo (None si hace falta
/// más del principio).
async fn pistas_de(datos: &[u8]) -> Result<Option<Vec<Pista>>> {
    let mut hijo = tokio::process::Command::new("ffprobe")
        .args([
            // Solo de la tubería: el vídeo viene de un torrent.
            "-protocol_whitelist",
            "pipe",
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type:stream_tags=language,title",
            "-of",
            "json",
            "-i",
            "pipe:0",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut entrada = hijo.stdin.take().context("sin entrada para ffprobe")?;
    let datos = datos.to_vec();
    // ffprobe puede dejar de leer antes del final: que no se quede esperando.
    let escribir = tokio::spawn(async move {
        let _ = entrada.write_all(&datos).await;
    });
    let salida = tokio::time::timeout(Duration::from_secs(60), hijo.wait_with_output())
        .await
        .map_err(|_| anyhow::anyhow!("ffprobe tardó demasiado"))??;
    let _ = escribir.await;
    // Sin pista de vídeo, la cabecera aún está incompleta.
    Ok(
        pistas::desde_ffprobe(&String::from_utf8_lossy(&salida.stdout))
            .ok()
            .filter(|f| f.video)
            .map(|f| f.pistas),
    )
}

fn es_falta_ffprobe(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elige_el_primer_mkv() {
        let n = [
            "Lote/Extras/NCOP.mkv",
            "Lote/[G] Serie - 02.mkv",
            "Lote/[G] Serie - 01.mkv",
            "Lote/[G] Serie - 01.es.ass",
            "Lote/leeme.txt",
        ];
        // «Lote/[g] serie - 01.mkv» < «Lote/extras/…» ('[' < 'e').
        assert_eq!(elegir_video(&n), Some(2));
        assert_eq!(elegir_video(&["a.mp4", "b.txt"]), None);
        let ext = externos(&n, 2);
        assert_eq!(ext.len(), 1);
        assert_eq!(ext[0].idioma.as_deref(), Some("es"));
    }

    #[test]
    fn hashes() {
        assert!(hash_valido("0123456789abcdef0123456789ABCDEF01234567"));
        assert!(!hash_valido("0123"));
        assert!(!hash_valido("../0123456789abcdef0123456789abcdef01234"));
    }

    #[test]
    fn piezas_por_lo_bajo() {
        // 100 MiB en las piezas 3..=102: 1 MiB por pieza (algo menos: por lo bajo).
        let t = tam_pieza(100 << 20, 3, 102);
        assert!(t <= 1 << 20);
        assert_eq!(tam_pieza(10, 0, 0), 10);
    }

    #[tokio::test]
    async fn lee_pistas_de_un_principio_de_mkv() {
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            eprintln!("ffmpeg no está instalado: prueba omitida");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("s.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhola\n").unwrap();
        let mkv = dir.path().join("v.mkv");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=5:size=320x240:rate=25")
            .arg("-i")
            .arg(&srt)
            .args(["-map", "0", "-map", "1", "-c:v", "libx264", "-c:s", "ass"])
            .args([
                "-metadata:s:s:0",
                "language=spa",
                "-metadata:s:s:0",
                "title=Español (España)",
            ])
            .arg(&mkv)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let datos = leer_principio(&mkv, 64 << 10).await.unwrap();
        let ps = pistas_de(&datos).await.unwrap().unwrap();
        assert_eq!(
            pistas::clasificar(&ps).subs,
            aw_comun::subs::Subs::Castellano
        );
        // Con muy poco aún no se ven las pistas.
        let poco = leer_principio(&mkv, 100).await.unwrap();
        assert!(pistas_de(&poco).await.unwrap().is_none());
    }

    /// qBittorrent simulado: lo justo para seguir una comprobación de principio a fin.
    mod simulado {
        use std::collections::HashMap;
        use std::path::PathBuf;
        use std::sync::{Arc, Mutex};

        use axum::extract::{Form, Query, State};
        use axum::http::StatusCode;
        use axum::response::{IntoResponse, Response};
        use axum::routing::{get, post};
        use axum::{Json, Router};
        use serde_json::json;

        #[derive(Default)]
        pub struct Registro {
            pub añadido: Option<HashMap<String, String>>,
            pub prioridades: Vec<String>,
            pub reanudado: bool,
            pub borrado: Option<String>,
            pub pedidas_archivos: u32,
            pub pedidas_piezas: u32,
            pub añadidos: u32,
        }

        pub struct Simulado {
            pub registro: Mutex<Registro>,
            /// Vídeo que «se baja» al añadir el torrent.
            pub mkv: PathBuf,
        }

        type E = State<Arc<Simulado>>;
        type F = Form<HashMap<String, String>>;

        pub fn rutas(s: Arc<Simulado>) -> Router {
            Router::new()
                .route("/api/v2/torrents/info", get(info))
                .route("/api/v2/torrents/add", post(add))
                .route("/api/v2/torrents/files", get(files))
                .route("/api/v2/torrents/filePrio", post(prio))
                .route("/api/v2/torrents/resume", post(resume))
                .route("/api/v2/torrents/pieceStates", get(piezas))
                .route("/api/v2/torrents/delete", post(delete))
                .with_state(s)
        }

        async fn info(State(s): E) -> Json<serde_json::Value> {
            let r = s.registro.lock().unwrap();
            let hay = r.añadido.is_some() && r.borrado.is_none();
            let carpeta = r
                .añadido
                .as_ref()
                .map(|a| format!("{}/Serie", a["savepath"]));
            Json(json!(if hay {
                vec![
                    json!({"hash": "h", "name": "n", "progress": 0.0, "dlspeed": 0,
                    "eta": 0, "state": "pausedDL", "size": 1, "added_on": 0,
                    "category": super::CATEGORIA, "content_path": carpeta}),
                ]
            } else {
                vec![]
            }))
        }

        async fn add(State(s): E, cuerpo: axum::body::Bytes) -> &'static str {
            let f = crate::seguridad::pruebas::campos(&cuerpo);
            let destino = PathBuf::from(&f["savepath"]).join("Serie");
            std::fs::create_dir_all(&destino).unwrap();
            std::fs::copy(&s.mkv, destino.join("[G] Serie - 01.mkv")).unwrap();
            let mut r = s.registro.lock().unwrap();
            r.añadido = Some(f);
            r.añadidos += 1;
            "Ok."
        }

        async fn files(State(s): E) -> Response {
            let mut r = s.registro.lock().unwrap();
            r.pedidas_archivos += 1;
            // Al principio qBittorrent aún no tiene el .torrent.
            if r.pedidas_archivos == 1 {
                return StatusCode::NOT_FOUND.into_response();
            }
            let tam = std::fs::metadata(&s.mkv).unwrap().len();
            Json(json!([
                {"name": "Serie/NCOP.mkv", "size": 1000, "piece_range": [0, 0]},
                {"name": "Serie/[G] Serie - 01.mkv", "size": tam, "piece_range": [0, 3]},
                {"name": "Serie/[G] Serie - 01.es.ass", "size": 10, "piece_range": [3, 3]},
            ]))
            .into_response()
        }

        async fn prio(State(s): E, Form(f): F) -> &'static str {
            let mut r = s.registro.lock().unwrap();
            r.prioridades.push(format!("{}={}", f["id"], f["priority"]));
            ""
        }

        async fn resume(State(s): E) -> &'static str {
            s.registro.lock().unwrap().reanudado = true;
            ""
        }

        async fn piezas(State(s): E, Query(_): Query<HashMap<String, String>>) -> Json<Vec<u8>> {
            let mut r = s.registro.lock().unwrap();
            r.pedidas_piezas += 1;
            // La primera vez aún no hay nada.
            Json(if r.pedidas_piezas == 1 {
                vec![0, 0, 0, 0]
            } else {
                vec![2, 2, 2, 2]
            })
        }

        async fn delete(State(s): E, Form(f): F) -> &'static str {
            s.registro.lock().unwrap().borrado = Some(f["deleteFiles"].clone());
            ""
        }
    }

    #[tokio::test]
    async fn comprueba_con_qbittorrent_simulado() {
        const URL: &str = "https://nyaa.si/download/42.torrent";
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            eprintln!("ffmpeg no está instalado: prueba omitida");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("s.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhola\n").unwrap();
        let mkv = dir.path().join("v.mkv");
        // Solo una pista latina dentro; el .es.ass suelto del torrent la completa.
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=2:size=160x120:rate=10")
            .arg("-i")
            .arg(&srt)
            .args(["-map", "0", "-map", "1", "-c:v", "libx264", "-c:s", "ass"])
            .args([
                "-metadata:s:s:0",
                "language=spa",
                "-metadata:s:s:0",
                "title=Spanish(Latin_America)",
            ])
            .arg(&mkv)
            .status()
            .unwrap()
            .success();
        assert!(ok);

        let sim = std::sync::Arc::new(simulado::Simulado {
            registro: Default::default(),
            mkv,
        });
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        tokio::spawn(axum::serve(escucha, simulado::rutas(sim.clone())).into_future());

        let torrent = seguridad::pruebas::torrent(
            "Serie",
            &[("NCOP.mkv", 1000), ("[G] Serie - 01.mkv", 300 << 20)],
        );
        let hash = seguridad::revisar(&torrent, &Default::default())
            .unwrap()
            .hashes
            .remove(0)
            .to_uppercase();
        let hash = hash.as_str();
        let nyaa = seguridad::pruebas::nyaa(torrent.clone()).await;

        let biblioteca = dir.path().join("anime");
        std::fs::create_dir_all(&biblioteca).unwrap();
        let servicio = crate::Servicio::abrir(crate::Config {
            biblioteca: biblioteca.clone(),
            escuchar: String::new(),
            token: "t".into(),
            bd: dir.path().join("bd.sqlite"),
            qbittorrent: crate::ConfigQbit {
                url,
                ..Default::default()
            },
            nekobt: Default::default(),
            seguridad: Default::default(),
            api_anilist: None,
            nyaa: Some(nyaa),
        })
        .unwrap();
        let estado = servicio.estado.clone();
        // Con el hash de otro torrent no se llega a añadir nada.
        assert!(
            comprobar(&estado, URL, &"0".repeat(40), false)
                .await
                .is_err()
        );
        assert_eq!(sim.registro.lock().unwrap().añadidos, 0);
        // Si quien la pidió se va a medias, acaba igualmente y no deja el torrent.
        let cortada = comprobar(&estado, URL, hash, false);
        assert!(
            tokio::time::timeout(Duration::from_millis(400), cortada)
                .await
                .is_err()
        );
        assert_eq!(sim.registro.lock().unwrap().añadidos, 1);
        let c = comprobar(&estado, URL, hash, false).await.unwrap();
        assert_eq!(c.subs, aw_comun::subs::Subs::Castellano, "{c:?}");
        assert!(c.confirmado);

        {
            let r = sim.registro.lock().unwrap();
            let a = r.añadido.as_ref().unwrap();
            assert!(!a.contains_key("urls"));
            assert_eq!(a["torrents"].as_bytes(), torrent);
            assert_eq!(a["category"], CATEGORIA);
            assert_eq!(a["sequentialDownload"], "true");
            assert_eq!(a["paused"], "true");
            assert!(a["savepath"].ends_with(&format!(".aw-comprobar/{}", hash.to_lowercase())));
            // Solo el episodio 1: los demás archivos, a prioridad 0.
            assert_eq!(r.prioridades, ["0|2=0"]);
            assert!(r.reanudado);
            assert_eq!(r.borrado.as_deref(), Some("true"));
        }
        // La segunda vez sale de lo guardado, sin tocar qBittorrent.
        let c2 = comprobar(&estado, URL, hash, false).await.unwrap();
        assert_eq!(c2, c);
        assert_eq!(sim.registro.lock().unwrap().añadidos, 1);

        // Al arrancar se quita lo que dejó un servidor que se paró a medias, pero nada que
        // esté fuera de la carpeta de pruebas.
        let dejar = |carpeta: &str| {
            let mut r = sim.registro.lock().unwrap();
            r.añadido = Some([("savepath".to_string(), carpeta.to_string())].into());
            r.borrado = None;
        };
        dejar("/anime/Otra");
        limpiar(estado.clone()).await;
        assert_eq!(sim.registro.lock().unwrap().borrado, None);
        dejar("/anime/.aw-comprobar/abc");
        limpiar(estado.clone()).await;
        assert_eq!(
            sim.registro.lock().unwrap().borrado.as_deref(),
            Some("true")
        );
    }
}
