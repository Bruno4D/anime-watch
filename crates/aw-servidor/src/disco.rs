//! Operaciones en disco dentro de la biblioteca, comunes a borrar y organizar.

use std::path::{Component, Path, PathBuf};

/// Extensiones de subtítulos externos que acompañan al vídeo.
const SUBTITULOS: [&str; 6] = ["ass", "ssa", "srt", "vtt", "sub", "idx"];

/// ¿Es una ruta relativa sin `..`, `/` inicial ni nada raro?
pub fn ruta_relativa_valida(ruta: &str) -> bool {
    Path::new(ruta)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

/// Subtítulos externos de un vídeo: los de su carpeta con el mismo nombre
/// (`Ep 01.ass`, `Ep 01.es.srt`…).
pub fn subtitulos_de(video: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(base)) = (video.parent(), video.file_stem()) else {
        return Vec::new();
    };
    let prefijo = format!("{}.", base.to_string_lossy());
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entradas
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with(&prefijo)
                && n.rsplit_once('.')
                    .is_some_and(|(_, ext)| SUBTITULOS.contains(&ext.to_lowercase().as_str()))
        })
        .map(|e| e.path())
        .collect()
}

/// Borra las carpetas vacías desde `dir` hacia arriba, sin llegar nunca a `raiz`.
pub fn borrar_carpetas_vacias(raiz: &Path, dir: Option<&Path>) {
    let mut dir = dir.map(Path::to_path_buf);
    while let Some(d) = dir {
        if d == raiz || !d.starts_with(raiz) || std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
}
