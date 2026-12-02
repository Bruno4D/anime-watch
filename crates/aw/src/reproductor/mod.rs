//! Reproducción de episodios. El reproductor (mpv) solo cuenta por dónde va; cuándo un
//! episodio cuenta como visto se decide aquí, igual para cualquier reproductor.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::ConfigReproductor;

mod mpv;

pub use mpv::Mpv;

/// Qué reproducir.
pub struct Peticion {
    pub url: String,
    /// Token del servidor, para la cabecera `Authorization`.
    pub token: String,
    pub titulo: String,
}

/// Eventos que se envían a la interfaz.
#[derive(Debug)]
pub enum Evento {
    /// Se ha superado el umbral: el episodio cuenta como visto.
    Visto,
    /// El reproductor se ha cerrado.
    Cerrado,
    Error(String),
}

pub type FuturoReproduccion<'a> = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;

/// Un programa que reproduce una URL y cuenta por dónde va.
pub trait Reproductor: Send + Sync {
    /// Nombre para los mensajes («mpv»).
    fn nombre(&self) -> &str;

    /// Reproduce y llama a `posicion` con el porcentaje reproducido (0-100) cada vez que
    /// cambia. Termina cuando se cierra.
    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        posicion: &'a (dyn Fn(f64) + Send + Sync),
    ) -> FuturoReproduccion<'a>;
}

/// El reproductor que dice la configuración.
pub fn desde_config(c: &ConfigReproductor) -> Arc<dyn Reproductor> {
    Arc::new(Mpv {
        programa: c.mpv.clone(),
        argumentos: c.argumentos.clone(),
    })
}

/// Reproduce y llama a `avisar` con cada evento: `Visto` una sola vez al pasar `umbral`
/// (fracción, 0.85 = 85 %) y `Cerrado` siempre al terminar.
pub async fn reproducir(
    reproductor: &dyn Reproductor,
    umbral: f64,
    peticion: Peticion,
    avisar: impl Fn(Evento) + Send + Sync,
) {
    let umbral = umbral.clamp(0.0, 1.0) * 100.0;
    let visto = AtomicBool::new(false);
    let posicion = |pct: f64| {
        if pct >= umbral && !visto.swap(true, Ordering::Relaxed) {
            avisar(Evento::Visto);
        }
    };
    if let Err(e) = reproductor.reproducir(peticion, &posicion).await {
        avisar(Evento::Error(format!("{}: {e:#}", reproductor.nombre())));
    }
    avisar(Evento::Cerrado);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Reproductor de prueba: recorre esas posiciones y termina (con error si se pide).
    struct Falso {
        posiciones: Vec<f64>,
        error: bool,
    }

    impl Reproductor for Falso {
        fn nombre(&self) -> &str {
            "falso"
        }

        fn reproducir<'a>(
            &'a self,
            _: Peticion,
            posicion: &'a (dyn Fn(f64) + Send + Sync),
        ) -> FuturoReproduccion<'a> {
            Box::pin(async move {
                for &p in &self.posiciones {
                    posicion(p);
                }
                if self.error {
                    anyhow::bail!("se rompió");
                }
                Ok(())
            })
        }
    }

    async fn eventos(falso: Falso) -> Vec<String> {
        let vistos = Mutex::new(Vec::new());
        let peticion = Peticion {
            url: String::new(),
            token: String::new(),
            titulo: String::new(),
        };
        reproducir(&falso, 0.85, peticion, |e| {
            vistos.lock().unwrap().push(format!("{e:?}"))
        })
        .await;
        vistos.into_inner().unwrap()
    }

    #[tokio::test]
    async fn visto_una_vez_al_pasar_el_umbral() {
        let e = eventos(Falso {
            posiciones: vec![10.0, 84.9, 85.0, 99.0, 30.0, 90.0],
            error: false,
        })
        .await;
        assert_eq!(e, ["Visto", "Cerrado"]);
    }

    #[tokio::test]
    async fn sin_llegar_y_con_error() {
        let e = eventos(Falso {
            posiciones: vec![50.0],
            error: true,
        })
        .await;
        assert_eq!(e, [r#"Error("falso: se rompió")"#, "Cerrado"]);
    }
}
