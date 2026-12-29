//! Análisis de los subtítulos reales de cada vídeo con ffprobe, tras descargarse.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Result, bail};
use aw_comun::ahora;
use aw_comun::pistas::{self, Pista};
use tokio::process::Command;
use tracing::{info, warn};

use crate::Estado;

/// No analizar archivos modificados hace menos de esto (pueden estar copiándose aún).
const RECIENTE: i64 = 120;
/// Repasar lo pendiente cada cierto tiempo aunque no haya avisos.
const INTERVALO: Duration = Duration::from_secs(300);

pub const FFPROBE_DESCONOCIDO: u8 = 0;
pub const FFPROBE_SI: u8 = 1;
pub const FFPROBE_NO: u8 = 2;

pub async fn trabajar(estado: Arc<Estado>) {
    loop {
        if let Err(e) = pasada(&estado).await {
            warn!("error analizando subtítulos: {e:#}");
        }
        tokio::select! {
            _ = estado.aviso_pistas.notified() => {}
            _ = tokio::time::sleep(INTERVALO) => {}
        }
    }
}

async fn pasada(estado: &Estado) -> Result<()> {
    if estado.ffprobe.load(Ordering::Relaxed) == FFPROBE_NO {
        return Ok(());
    }
    let pendientes = estado.bd.pendientes_de_pistas()?;
    if pendientes.is_empty() {
        return Ok(());
    }
    // Lo que qBittorrent aún descarga se deja para más tarde.
    let incompletos: Vec<String> = estado
        .qbit
        .torrents()
        .await
        .map(|ts| {
            ts.into_iter()
                .filter(|t| !t.completo() && !t.content_path.is_empty())
                .map(|t| t.content_path)
                .collect()
        })
        .unwrap_or_default();

    let mut analizados = 0;
    for a in pendientes {
        let ruta = estado.config.biblioteca.join(&a.ruta);
        if ahora() - a.modificado < RECIENTE || incompletos.iter().any(|c| ruta.starts_with(c)) {
            continue;
        }
        match analizar(&ruta).await {
            Ok(c) => {
                estado.bd.guardar_pistas(&a, &c)?;
                analizados += 1;
            }
            Err(e) if es_falta_ffprobe(&e) => {
                warn!(
                    "ffprobe no está instalado: no se comprobarán los subtítulos (apt install ffmpeg)"
                );
                estado.ffprobe.store(FFPROBE_NO, Ordering::Relaxed);
                return Ok(());
            }
            Err(e) => {
                // Archivo dañado o ilegible: se reintentará en la próxima pasada.
                warn!("no se pudieron leer los subtítulos de {}: {e:#}", a.ruta);
                continue;
            }
        }
        estado.ffprobe.store(FFPROBE_SI, Ordering::Relaxed);
    }
    if analizados > 0 {
        info!("subtítulos analizados en {analizados} archivo(s)");
    }
    Ok(())
}

fn es_falta_ffprobe(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

async fn analizar(ruta: &Path) -> Result<aw_comun::subs::Comprobacion> {
    let salida = tokio::time::timeout(
        Duration::from_secs(60),
        Command::new("ffprobe")
            .args([
                // Los vídeos vienen de torrents: que ffprobe solo pueda leer archivos locales,
                // aunque uno sea en realidad una lista de reproducción con enlaces.
                "-protocol_whitelist",
                "file",
                "-v",
                "error",
                "-select_streams",
                "s",
                "-show_entries",
                "stream_tags=language,title",
                "-of",
                "json",
            ])
            .arg(ruta)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| anyhow::anyhow!("ffprobe tardó demasiado"))??;
    if !salida.status.success() {
        bail!("{}", String::from_utf8_lossy(&salida.stderr).trim());
    }
    let mut ps = pistas::desde_ffprobe(&String::from_utf8_lossy(&salida.stdout))?.pistas;
    ps.extend(externos(ruta));
    Ok(pistas::clasificar(&ps))
}

/// Archivos de subtítulos sueltos junto al vídeo con su mismo nombre.
fn externos(ruta: &Path) -> Vec<Pista> {
    let (Some(dir), Some(nombre)) = (ruta.parent(), ruta.file_name()) else {
        return Vec::new();
    };
    let nombre = nombre.to_string_lossy();
    std::fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .filter_map(|e| {
                    pistas::desde_nombre_externo(&nombre, &e.file_name().to_string_lossy())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Para las pruebas: analizar un archivo concreto.
#[cfg(test)]
pub async fn analizar_para_pruebas(ruta: &Path) -> Result<aw_comun::subs::Comprobacion> {
    analizar(ruta).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn analiza_un_mkv_real() {
        // Necesita ffmpeg en el equipo de pruebas; si no está, se omite.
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
        let mkv = dir.path().join("Ep 01.mkv");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=1:size=64x64:rate=5")
            .arg("-i")
            .arg(&srt)
            .arg("-i")
            .arg(&srt)
            .args([
                "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-c:s", "ass",
            ])
            .args([
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:0",
                "title=English",
            ])
            .args([
                "-metadata:s:s:1",
                "language=spa",
                "-metadata:s:s:1",
                "title=Spanish(Latin_America)",
            ])
            .arg(&mkv)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        // Solo latino dentro del mkv…
        let c = analizar_para_pruebas(&mkv).await.unwrap();
        assert_eq!(c.subs, aw_comun::subs::Subs::Latino);
        // …pero con un .es.ass suelto genérico al lado, pasa a contar como castellano.
        std::fs::write(dir.path().join("Ep 01.es.ass"), "x").unwrap();
        let c = analizar_para_pruebas(&mkv).await.unwrap();
        assert_eq!(c.subs, aw_comun::subs::Subs::Castellano);
    }
}
