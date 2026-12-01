//! Prueba manual: `cargo run -p aw-comun --example nyaa_rss -- archivo.xml`
fn main() {
    let ruta = std::env::args().nth(1).expect("falta el archivo RSS");
    let xml = std::fs::read_to_string(ruta).unwrap();
    for r in aw_comun::nyaa::parsear_rss(&xml) {
        println!(
            "{:<11} {} {:>4}s  {}",
            format!("{:?}", r.comprobacion.subs),
            r.categoria,
            r.seeders,
            r.titulo.chars().take(95).collect::<String>()
        );
    }
}
