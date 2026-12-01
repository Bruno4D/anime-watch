//! Prueba manual: `cargo run -p aw-comun --example buscar -- "texto"`
use aw_comun::anilist::Cliente;

#[tokio::main]
async fn main() {
    let q = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Kusuriya no Hitorigoto Season 2".into());
    match Cliente::new(None).buscar(&q, 5).await {
        Ok(rs) => {
            for r in rs {
                println!(
                    "{:>7} {:?} {} | {:?}",
                    r.id, r.format, r.titulo.preferido, r.titulo.english
                );
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
