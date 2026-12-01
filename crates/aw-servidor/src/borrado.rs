//! Borrado de episodios de la biblioteca a petición del cliente.
//!
//! Por seguridad solo se borran vídeos que el servidor tiene indexados y que, una vez
//! resueltos los enlaces, siguen estando dentro de la carpeta de la biblioteca. Con cada vídeo
//! se borran sus subtítulos externos (mismo nombre) y, si la carpeta queda vacía, también ella.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Component, Path};

use aw_comun::api::ResultadoBorrar;

/// Extensiones de subtítulos externos que acompañan al vídeo.
const SUBTITULOS: [&str; 6] = ["ass", "ssa", "srt", "vtt", "sub", "idx"];

pub fn borrar(raiz: &Path, indexados: &HashSet<String>, rutas: &[String]) -> ResultadoBorrar {
    let mut r = ResultadoBorrar::default();
    for ruta in rutas {
        match borrar_uno(raiz, indexados, ruta) {
            Ok(bytes) => {
                r.borrados.push(ruta.clone());
                r.bytes_liberados += bytes;
            }
            Err(motivo) => r.errores.push((ruta.clone(), motivo)),
        }
    }
    r
}

fn borrar_uno(raiz: &Path, indexados: &HashSet<String>, ruta: &str) -> Result<u64, String> {
    if !indexados.contains(ruta) {
        return Err("no es un vídeo de la biblioteca".into());
    }
    let relativa = Path::new(ruta);
    if !relativa
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("ruta no válida".into());
    }
    let archivo = raiz.join(relativa);
    // Comprobar que, resolviendo enlaces simbólicos, sigue dentro de la biblioteca.
    let raiz_real = raiz.canonicalize().map_err(|e| e.to_string())?;
    let real = archivo.canonicalize().map_err(|e| describir(&e))?;
    if !real.starts_with(&raiz_real) {
        return Err("está fuera de la carpeta de la biblioteca".into());
    }

    let bytes = std::fs::metadata(&archivo).map(|m| m.len()).unwrap_or(0);
    std::fs::remove_file(&archivo).map_err(|e| describir(&e))?;

    // Subtítulos externos con el mismo nombre (`Ep 01.ass`, `Ep 01.es.srt`…).
    if let (Some(dir), Some(base)) = (archivo.parent(), archivo.file_stem()) {
        let base = format!("{}.", base.to_string_lossy());
        if let Ok(entradas) = std::fs::read_dir(dir) {
            for e in entradas.flatten() {
                let nombre = e.file_name().to_string_lossy().to_string();
                let es_sub = nombre.starts_with(&base)
                    && nombre
                        .rsplit_once('.')
                        .is_some_and(|(_, ext)| SUBTITULOS.contains(&ext.to_lowercase().as_str()));
                if es_sub {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    // Borrar carpetas que hayan quedado vacías, sin salir nunca de la biblioteca.
    let mut dir = archivo.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if d == raiz || !d.starts_with(raiz) || std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    Ok(bytes)
}

fn describir(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied => {
            "permiso denegado: el usuario del servicio no puede borrar en esa carpeta".into()
        }
        ErrorKind::NotFound => "el archivo ya no existe".into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn borra_video_subtitulos_y_carpeta_vacia() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path();
        fs::create_dir_all(raiz.join("Serie/S1")).unwrap();
        fs::write(raiz.join("Serie/S1/Ep 01.mkv"), b"12345").unwrap();
        fs::write(raiz.join("Serie/S1/Ep 01.es.ass"), b"x").unwrap();
        fs::write(raiz.join("Serie/S1/Ep 02.mkv"), b"x").unwrap();
        // Otro episodio cuyo nombre empieza igual: sus subtítulos no se tocan.
        fs::write(raiz.join("Serie/S1/Ep 010.ass"), b"x").unwrap();
        fs::write(raiz.join("Serie/Otra.mkv"), b"x").unwrap();
        let indexados: HashSet<String> =
            ["Serie/S1/Ep 01.mkv", "Serie/S1/Ep 02.mkv", "Serie/Otra.mkv"]
                .map(String::from)
                .into();

        let r = borrar(raiz, &indexados, &["Serie/S1/Ep 01.mkv".into()]);
        assert_eq!(r.borrados, ["Serie/S1/Ep 01.mkv"]);
        assert_eq!(r.bytes_liberados, 5);
        assert!(!raiz.join("Serie/S1/Ep 01.es.ass").exists());
        assert!(raiz.join("Serie/S1/Ep 010.ass").exists());
        assert!(raiz.join("Serie/S1/Ep 02.mkv").exists());

        // Al borrar el último de S1, la carpeta S1 desaparece; «Serie» no (tiene más cosas).
        fs::remove_file(raiz.join("Serie/S1/Ep 010.ass")).unwrap();
        let r = borrar(raiz, &indexados, &["Serie/S1/Ep 02.mkv".into()]);
        assert!(r.errores.is_empty());
        assert!(!raiz.join("Serie/S1").exists());
        assert!(raiz.join("Serie").exists());
        assert!(raiz.exists());
    }

    #[test]
    fn rechaza_lo_que_no_es_de_la_biblioteca() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("anime");
        fs::create_dir_all(&raiz).unwrap();
        fs::write(dir.path().join("fuera.mkv"), b"x").unwrap();
        fs::write(raiz.join("notas.txt"), b"x").unwrap();
        // Un enlace dentro de la biblioteca que apunta fuera.
        std::os::unix::fs::symlink(dir.path().join("fuera.mkv"), raiz.join("enlace.mkv")).unwrap();
        let indexados: HashSet<String> = ["../fuera.mkv", "enlace.mkv"].map(String::from).into();

        let r = borrar(
            &raiz,
            &indexados,
            &[
                "../fuera.mkv".into(),
                "notas.txt".into(),
                "enlace.mkv".into(),
            ],
        );
        assert!(r.borrados.is_empty());
        assert_eq!(r.errores.len(), 3);
        assert!(dir.path().join("fuera.mkv").exists());
        assert!(raiz.join("notas.txt").exists());
    }
}
