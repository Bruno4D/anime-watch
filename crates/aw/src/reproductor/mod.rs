//! Reproducción de episodios. El reproductor (mpv) solo cuenta por dónde va; cuándo un
//! episodio cuenta como visto se decide aquí, igual para cualquier reproductor.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use crate::config::ConfigReproductor;

mod mpv;

pub use mpv::Mpv;

/// Qué reproducir.
pub struct Peticion {
    pub url: String,
    /// Token del servidor, para la cabecera `Authorization`.
    pub token: String,
    pub titulo: String,
    /// Segundo por el que empezar (para seguir por donde se dejó).
    pub inicio: Option<f64>,
}

/// Por dónde va la reproducción.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Posicion {
    /// Porcentaje reproducido (0-100).
    pub porcentaje: f64,
    pub segundos: f64,
}

/// Cada cuántos segundos de diferencia se avisa de la posición (para guardarla).
const CADA: f64 = 10.0;

/// Eventos que se envían a la interfaz.
#[derive(Debug)]
pub enum Evento {
    /// Se ha superado el umbral: el episodio cuenta como visto.
    Visto,
    /// Por dónde va, en segundos, para seguir ahí otra vez. Se avisa cada poco y al cerrar,
    /// y deja de avisarse al pasar el umbral.
    Posicion(f64),
    /// El reproductor se ha cerrado.
    Cerrado,
    Error(String),
}

pub type FuturoReproduccion<'a> = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;

/// Un programa que reproduce una URL y cuenta por dónde va.
pub trait Reproductor: Send + Sync {
    /// Nombre para los mensajes («mpv»).
    fn nombre(&self) -> &str;

    /// Reproduce y llama a `posicion` cada vez que cambia por dónde va. Termina cuando se
    /// cierra.
    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        posicion: &'a (dyn Fn(Posicion) + Send + Sync),
    ) -> FuturoReproduccion<'a>;
}

/// El reproductor que dice la configuración.
pub fn desde_config(c: &ConfigReproductor) -> Arc<dyn Reproductor> {
    Arc::new(Mpv {
        programa: c.mpv.clone(),
        argumentos: c.argumentos.clone(),
    })
}

/// Estado de una reproducción para decidir qué avisar.
#[derive(Default)]
struct Seguimiento {
    visto: bool,
    /// Última posición conocida y última avisada (segundos).
    ultima: Option<f64>,
    avisada: Option<f64>,
}

/// Reproduce y llama a `avisar` con cada evento: `Posicion` cada poco mientras no esté visto
/// (y al cerrar), `Visto` una sola vez al pasar `umbral` (fracción, 0.85 = 85 %) y `Cerrado`
/// siempre al terminar.
pub async fn reproducir(
    reproductor: &dyn Reproductor,
    umbral: f64,
    peticion: Peticion,
    avisar: impl Fn(Evento) + Send + Sync,
) {
    let umbral = umbral.clamp(0.0, 1.0) * 100.0;
    let estado = Mutex::new(Seguimiento::default());
    let posicion = |p: Posicion| {
        let mut e = estado.lock().unwrap();
        if e.visto {
            return;
        }
        if p.porcentaje >= umbral {
            e.visto = true;
            drop(e);
            return avisar(Evento::Visto);
        }
        e.ultima = Some(p.segundos);
        if e.avisada.is_none_or(|a| (p.segundos - a).abs() >= CADA) {
            e.avisada = Some(p.segundos);
            drop(e);
            avisar(Evento::Posicion(p.segundos));
        }
    };
    let resultado = reproductor.reproducir(peticion, &posicion).await;
    let e = estado.into_inner().unwrap();
    if !e.visto
        && let Some(s) = e.ultima
        && e.avisada != Some(s)
    {
        avisar(Evento::Posicion(s));
    }
    if let Err(e) = resultado {
        avisar(Evento::Error(format!("{}: {e:#}", reproductor.nombre())));
    }
    avisar(Evento::Cerrado);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Reproductor de prueba: recorre esas posiciones y termina (con error si se pide).
    /// Los porcentajes son de un episodio de 1000 s.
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
            posicion: &'a (dyn Fn(Posicion) + Send + Sync),
        ) -> FuturoReproduccion<'a> {
            Box::pin(async move {
                for &p in &self.posiciones {
                    posicion(Posicion {
                        porcentaje: p,
                        segundos: p * 10.0,
                    });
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
            inicio: None,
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
        assert_eq!(
            e,
            ["Posicion(100.0)", "Posicion(849.0)", "Visto", "Cerrado"]
        );
    }

    #[tokio::test]
    async fn posicion_cada_poco_y_al_cerrar() {
        let e = eventos(Falso {
            posiciones: vec![1.0, 1.5, 2.0, 2.05, 2.1],
            error: false,
        })
        .await;
        assert_eq!(
            e,
            [
                "Posicion(10.0)",
                "Posicion(20.0)",
                "Posicion(21.0)",
                "Cerrado"
            ]
        );
    }

    #[tokio::test]
    async fn sin_llegar_y_con_error() {
        let e = eventos(Falso {
            posiciones: vec![50.0],
            error: true,
        })
        .await;
        assert_eq!(
            e,
            ["Posicion(500.0)", r#"Error("falso: se rompió")"#, "Cerrado"]
        );
    }
}
