//! Prueba manual: `cargo run -p aw-comun --example medio -- <media_id>`
use aw_comun::anilist::Cliente;

#[tokio::main]
async fn main() {
    let id: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(21058);
    println!("{:?}", Cliente::new(None).info_medio(id).await);
}
