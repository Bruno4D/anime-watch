//! Escaneo de la carpeta de anime y vigilancia de cambios con inotify.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::Result;
use aw_comun::nombre;
use notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use tokio::sync::mpsc;
use tracing::{info, warn};
use walkdir::WalkDir;

use crate::Estado;
use crate::bd::EnDisco;

/// Recorre la biblioteca y devuelve los vídeos que contiene.
pub fn recorrer(raiz: &Path) -> Vec<EnDisco> {
    WalkDir::new(raiz)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| e.file_name().to_str().is_some_and(nombre::es_video))
        .filter(|e| {
            // Ignorar carpetas ocultas (.Trash, .stfolder…).
            !e.path()
                .strip_prefix(raiz)
                .map(|r| {
                    r.components()
                        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                })
                .unwrap_or(true)
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let ruta = e
                .path()
                .strip_prefix(raiz)
                .ok()?
                .to_str()?
                .replace('\\', "/");
            let modificado = meta
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs() as i64;
            if crate::seguridad::video_falso(e.path()) {
                avisar_falso(&ruta);
                return None;
            }
            Some(EnDisco {
                ruta,
                tamaño: meta.len(),
                modificado,
            })
        })
        .collect()
}

/// Avisa en el registro una sola vez por archivo (se escanea a menudo).
fn avisar_falso(ruta: &str) {
    static AVISADOS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let mut avisados = AVISADOS.lock().unwrap_or_else(|e| e.into_inner());
    if avisados.insert(ruta.to_string()) {
        warn!("{ruta:?} se llama como un vídeo pero no lo es: no se añade a la biblioteca");
    }
}

/// Escanea y encola para emparejar las series nuevas.
pub async fn escanear(estado: &Arc<Estado>) -> Result<()> {
    let raiz = estado.config.biblioteca.clone();
    let en_disco = tokio::task::spawn_blocking(move || recorrer(&raiz)).await?;
    let est = estado.clone();
    let nuevas = tokio::task::spawn_blocking(move || est.bd.sincronizar(&en_disco)).await??;
    if !nuevas.is_empty() {
        info!("{} archivo(s) nuevos o cambiados", nuevas.len());
    }
    for (clave, texto) in nuevas {
        estado.emparejar(clave, texto);
    }
    // Que se analicen los subtítulos de lo nuevo.
    estado.aviso_pistas.notify_one();
    Ok(())
}

/// Vigila la biblioteca y vuelve a escanear (agrupando ráfagas de cambios) cuando algo cambia.
pub async fn vigilar(estado: Arc<Estado>) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<()>();
    let mut debouncer = new_debouncer(
        Duration::from_secs(3),
        None,
        move |r: DebounceEventResult| match r {
            Ok(eventos) if !eventos.is_empty() => {
                let _ = tx.send(());
            }
            Ok(_) => {}
            Err(errores) => {
                for e in errores {
                    warn!("error vigilando la biblioteca: {e}");
                }
            }
        },
    )?;
    let raiz: PathBuf = estado.config.biblioteca.clone();
    debouncer.watch(&raiz, RecursiveMode::Recursive)?;
    info!("vigilando {}", raiz.display());

    while rx.recv().await.is_some() {
        // Vaciar avisos acumulados: un solo escaneo basta.
        while rx.try_recv().is_ok() {}
        if let Err(e) = escanear(&estado).await {
            warn!("error escaneando la biblioteca: {e:#}");
        }
    }
    drop(debouncer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorre_solo_videos_visibles() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir_all(p.join("Frieren")).unwrap();
        std::fs::create_dir_all(p.join(".Trash")).unwrap();
        std::fs::write(p.join("Frieren/ep 01.mkv"), b"x").unwrap();
        std::fs::write(p.join("Frieren/ep 02.mkv.!qB"), b"x").unwrap();
        std::fs::write(p.join("Frieren/ep 03.mkv"), b"MZ\x90\0falso").unwrap();
        std::fs::write(p.join("Frieren/subs.ass"), b"x").unwrap();
        std::fs::write(p.join(".Trash/borrado.mkv"), b"x").unwrap();
        let mut rutas: Vec<String> = recorrer(p).into_iter().map(|e| e.ruta).collect();
        rutas.sort();
        assert_eq!(rutas, ["Frieren/ep 01.mkv"]);
    }
}
