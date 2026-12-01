//! Prueba manual de la consulta de lista contra AniList: `cargo run -p aw-comun --example lista_publica -- <usuario_id>`
use aw_comun::anilist::Cliente;

#[tokio::main]
async fn main() {
    let id: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    match Cliente::new(None).lista(id).await {
        Ok(l) => {
            println!("{} entradas", l.len());
            for e in l.iter().take(5) {
                println!(
                    "{:?} {} {}/{:?} nota={} {:?}",
                    e.estado,
                    e.media.titulo.preferido,
                    e.progreso,
                    e.media.episodios,
                    e.puntuacion,
                    e.media.proximo
                );
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
