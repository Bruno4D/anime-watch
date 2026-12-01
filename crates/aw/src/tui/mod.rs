//! Interfaz de terminal (Ratatui).

mod app;
mod vista;

use std::time::Duration;

use anyhow::Result;
use crossterm::event::EventStream;
use futures::StreamExt;
use tokio::sync::mpsc;

use crate::config::Sesion;
use app::App;

pub async fn ejecutar(sesion: Sesion) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = App::new(sesion, tx);
    app.refrescar();

    let mut terminal = ratatui::init();
    let mut eventos = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));

    let resultado: Result<()> = async {
        loop {
            terminal.draw(|f| vista::dibujar(f, &mut app))?;
            if app.terminado() {
                return Ok(());
            }
            tokio::select! {
                Some(ev) = eventos.next() => app.evento(ev?),
                Some(msg) = rx.recv() => app.recibir(msg),
                _ = tick.tick() => app.tick(),
            }
        }
    }
    .await;

    ratatui::restore();
    let sin_guardar = app.cerrar();
    if sin_guardar > 0 {
        eprintln!(
            "{sin_guardar} cambio(s) no se pudieron enviar a AniList; se reintentará al abrir aw."
        );
    }
    resultado
}
