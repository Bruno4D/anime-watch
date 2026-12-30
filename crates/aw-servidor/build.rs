//! Le saca una huella al código del servidor (el de aquí y el que usa de `aw-comun`) y apunta
//! cuándo se compiló. Así `aw` sabe si el servidor que le contesta es de antes que él: el número
//! de versión casi nunca cambia.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const CARPETAS: [&str; 4] = ["src", "web", "../aw-comun/src", "../aw-comun/locales"];

fn main() {
    let mut archivos = Vec::new();
    for carpeta in CARPETAS {
        println!("cargo:rerun-if-changed={carpeta}");
        buscar(Path::new(carpeta), &mut archivos);
    }
    archivos.sort();
    println!("cargo:rustc-env=AW_HUELLA={:016x}", huella(&archivos));
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    println!("cargo:rustc-env=AW_COMPILADO={ahora}");
}

/// Los archivos de una carpeta y de las que tiene dentro, con el mismo nombre en todos los sistemas.
fn buscar(carpeta: &Path, archivos: &mut Vec<(String, PathBuf)>) {
    let entradas =
        std::fs::read_dir(carpeta).unwrap_or_else(|e| panic!("{}: {e}", carpeta.display()));
    for entrada in entradas {
        let ruta = entrada.expect("no se pudo leer la carpeta").path();
        let nombre = ruta.to_string_lossy().replace('\\', "/");
        let suelto = nombre.rsplit('/').next().unwrap_or_default();
        // Los temporales de los editores no son código.
        if suelto.starts_with('.') || suelto.ends_with('~') {
            continue;
        }
        if ruta.is_dir() {
            buscar(&ruta, archivos);
        } else {
            archivos.push((nombre, ruta));
        }
    }
}

/// FNV-1a de 64 bits. No se usa el de la biblioteca estándar porque puede cambiar de una versión de
/// Rust a otra, y el servidor no tiene por qué compilarse con la misma.
fn huella(archivos: &[(String, PathBuf)]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for (nombre, ruta) in archivos {
        let contenido = std::fs::read(ruta).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        // En Windows, git puede bajar el código con otros finales de línea.
        let contenido = contenido.into_iter().filter(|b| *b != b'\r');
        for b in nombre.bytes().chain([0]).chain(contenido).chain([0]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}
