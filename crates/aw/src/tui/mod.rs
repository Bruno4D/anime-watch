//! Interfaz de terminal (Ratatui).

mod app;
mod campo;
mod teclado;
mod vista;

#[cfg(test)]
pub(crate) use app::pruebas;
pub(crate) use app::{Grupo, Orden, Seccion};

use std::io::Write;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::Event;
use ratatui_image::picker::Picker;
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use rust_i18n::t;
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;

use crate::config::{Config, Sesion};
use crate::textos::plural;
use app::App;

pub async fn ejecutar(sesion: Sesion, config: Config) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();

    let mut terminal = ratatui::init();
    let mut app = App::new(sesion, config, tx, imagenes()).con_datos_guardados();
    app.refrescar();
    app.refrescar_biblioteca();
    let mut eventos = eventos();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    // Los que se pierdan mientras el equipo duerme no se recuperan todos de golpe al despertar.
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let cierre = cierre();
    tokio::pin!(cierre);

    let resultado: Result<()> = async {
        loop {
            terminal.draw(|f| vista::dibujar(f, &mut app))?;
            if app.terminado() {
                return Ok(());
            }
            tokio::select! {
                Some(ev) = eventos.recv() => app.evento(ev?),
                Some(msg) = rx.recv() => app.recibir(msg),
                _ = tick.tick() => app.tick(),
                () = &mut cierre => return Ok(()),
            }
        }
    }
    .await;

    // Cerrar la ventana es como salir: lo que falte por enviar a AniList se envía igual, ya sin
    // dibujar nada.
    app.salir();
    while !app.terminado() {
        tokio::select! {
            Some(msg) = rx.recv() => app.recibir(msg),
            _ = tick.tick() => app.tick(),
        }
    }
    let sin_enviar = app.cerrar();

    if ratatui::try_restore().is_err() {
        // Ya no hay ventana, ni dónde contar nada. Al soltarlo, `terminal` querría enseñar el
        // cursor y se quejaría de no poder.
        std::mem::forget(terminal);
        return Ok(());
    }
    match sin_enviar {
        Ok(0) => {}
        Ok(n) => eprintln!(
            "{}",
            plural!(
                "%{n} cambio(s) sin enviar a AniList: se reintentará al abrir aw.",
                n = n
            )
        ),
        Err(e) => eprintln!(
            "{}",
            t!(
                "No se pudieron guardar los cambios pendientes: %{e}",
                e = e : {:#}
            )
        ),
    }
    resultado
}

/// Pregunta al terminal cómo enseñar imágenes (kitty, sixel…). Hay que hacerlo antes de leer
/// eventos. Si no hay ninguna forma (p. ej. Alacritty) se dibujan con medios bloques de colores.
fn imagenes() -> Picker {
    let opciones = QueryStdioOptions::default();
    let (inicio, espera) = (Instant::now(), opciones.timeout);
    let picker = Picker::from_query_stdio_with_options(opciones);
    // Si nadie contesta (un tmux sin ventana delante), ratatui-image se queda leyendo y se comería
    // la primera tecla. A esto sí contesta el propio tmux, y con ello deja de leer.
    if cfg!(unix) && inicio.elapsed() >= espera {
        let mut salida = std::io::stdout();
        if salida.write_all(b"\x1b[5n").is_ok() && salida.flush().is_ok() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    picker.unwrap_or_else(|_| Picker::halfblocks())
}

/// Las teclas y demás eventos del terminal. Se leen en un hilo aparte porque, si la ventana
/// desaparece, crossterm sigue intentándolo sin fin y no devuelve nunca el control.
fn eventos() -> mpsc::UnboundedReceiver<std::io::Result<Event>> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        loop {
            let evento = crossterm::event::read();
            let ultimo = evento.is_err();
            if tx.send(evento).is_err() || ultimo {
                return;
            }
        }
    });
    rx
}

/// Termina cuando el sistema pide a aw que se cierre: se ha cerrado la ventana del terminal o la
/// sesión, o alguien lo ha matado. Sin atenderlo, aw moriría en el acto con cambios sin enviar.
#[cfg(unix)]
async fn cierre() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut ventana), Ok(mut fin)) = (
        signal(SignalKind::hangup()),
        signal(SignalKind::terminate()),
    ) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = ventana.recv() => {}
        _ = fin.recv() => {}
    }
}

/// Como en Unix. Windows deja unos segundos desde que avisa.
#[cfg(windows)]
async fn cierre() {
    use tokio::signal::windows::{ctrl_close, ctrl_logoff, ctrl_shutdown};
    let (Ok(mut ventana), Ok(mut sesion), Ok(mut equipo)) =
        (ctrl_close(), ctrl_logoff(), ctrl_shutdown())
    else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = ventana.recv() => {}
        _ = sesion.recv() => {}
        _ = equipo.recv() => {}
    }
}
