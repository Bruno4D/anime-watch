//! Analiza páginas de torrents de nyaa guardadas: `cargo run -p aw-comun --example nyaa_vista -- a.html b.html`
fn main() {
    for ruta in std::env::args().skip(1) {
        let html = std::fs::read_to_string(&ruta).expect("no se pudo leer el archivo");
        let (descripcion, archivos) = aw_comun::nyaa::parsear_vista(&html);
        println!(
            "{ruta}: {:?}",
            aw_comun::nyaa::subs_por_pagina(&descripcion, &archivos)
        );
    }
}
