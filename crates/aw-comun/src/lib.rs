//! Código compartido entre `aw` (cliente) y `aw-servidor`.

// Textos traducibles: `t!("texto en español")` (ver `locales/`). El idioma lo elige quien usa
// la biblioteca con `rust_i18n::set_locale`.
#[macro_use]
extern crate rust_i18n;
i18n!("locales", fallback = "es");
// `i18n!` no se lo dice a cargo: que se vuelva a compilar si solo cambia una traducción.
const _: &str = include_str!("../locales/en.toml");

pub mod anilist;
pub mod api;
pub mod nekobt;
pub mod nombre;
pub mod nyaa;
pub mod pistas;
pub mod qbittorrent;
pub mod red;
pub mod subs;

/// Marca de tiempo Unix actual (segundos).
pub fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Las pruebas comprueban los textos en español (el idioma por defecto de rust-i18n es «en»).
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn espanol_en_las_pruebas() {
    rust_i18n::set_locale("es");
}
