//! Prueba manual: `cargo run -p aw-comun --example ficha -- <media_id>`
use aw_comun::anilist::Cliente;

#[tokio::main]
async fn main() {
    let id: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(154587);
    match Cliente::new(None).ficha(id).await {
        Ok(f) => println!("{}", serde_json::to_string_pretty(&f).unwrap()),
        Err(e) => println!("error: {e}"),
    }
}
