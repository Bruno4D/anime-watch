//! Código compartido entre `aw` (cliente) y `aw-servidor`.

pub mod anilist;
pub mod api;
pub mod nombre;
pub mod nyaa;
pub mod pistas;
pub mod qbittorrent;
pub mod subs;

/// Marca de tiempo Unix actual (segundos).
pub fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
