//! Interfaz de terminal (Ratatui).

mod app;
mod campo;
mod teclado;
mod vista;

#[cfg(test)]
pub(crate) use app::pruebas;
pub(crate) use app::{Grupo, Orden, Seccion};

use std::time::Duration;

use anyhow::Result;
use crossterm::event::EventStream;
use futures::StreamExt;
use ratatui_image::picker::Picker;
use tokio::sync::mpsc;

use crate::config::{Config, Sesion};
use app::App;

pub async fn ejecutar(sesion: Sesion, config: Config) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();

    let mut terminal = ratatui::init();
    // Detectar el protocolo de imágenes del terminal (kitty, sixel…) antes de leer eventos.
    // Si no hay ninguno (p. ej. Alacritty) se dibuja con medios bloques de colores.
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());
    let mut app = App::new(sesion, config, tx, picker).con_datos_guardados();
    app.refrescar();
    app.refrescar_biblioteca();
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
            "{}",
            crate::textos::plural!(
                "%{n} cambio(s) sin enviar a AniList: se reintentará al abrir aw.",
                n = sin_guardar
            )
        );
    }
    resultado
}
