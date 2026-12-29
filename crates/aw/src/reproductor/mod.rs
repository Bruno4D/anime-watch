//! Reproducción de episodios. El reproductor solo cuenta por dónde va; cuándo un episodio
//! cuenta como visto se decide aquí, igual para cualquiera.
//!
//! - mpv: el token va en una cabecera y la posición llega por su IPC.
//! - VLC: con un enlace firmado (no puede mandar cabeceras) y la posición por su interfaz
//!   HTTP, solo en 127.0.0.1 y con contraseña aleatoria.
//! - Cualquier otro: enlace firmado y nada más; no se sabe por dónde va.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use crate::config::ConfigReproductor;

mod mpv;
mod otro;
mod vlc;

pub use mpv::Mpv;
pub use otro::Otro;
pub use vlc::Vlc;

use crate::servidor::Servidor;

/// Qué clase de reproductor es (para `tipo` en la configuración; si no, por el nombre).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    Mpv,
    Vlc,
    Otro,
}

impl Tipo {
    /// Por el nombre del ejecutable: «mpv», «mpv.net», «/usr/bin/vlc», «C:\…\vlc.exe»…
    pub fn de_programa(programa: &str) -> Tipo {
        let nombre = programa
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(programa)
            .to_lowercase();
        if nombre.contains("mpv") {
            Tipo::Mpv
        } else if nombre.contains("vlc") {
            Tipo::Vlc
        } else {
            Tipo::Otro
        }
    }
}

/// Qué reproducir.
pub struct Peticion {
    pub url: String,
    /// Token del servidor, para la cabecera `Authorization` (vacío con un enlace firmado).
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

    /// ¿Puede mandar la cabecera con el token? Si no, se le da un enlace firmado.
    fn manda_cabeceras(&self) -> bool {
        false
    }

    /// ¿Sabe por dónde va? Si no, aw no puede marcar el episodio como visto solo.
    fn sigue_la_posicion(&self) -> bool {
        true
    }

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
    let (programa, argumentos) = (c.programa.clone(), c.argumentos.clone());
    match c.tipo.unwrap_or_else(|| Tipo::de_programa(&c.programa)) {
        Tipo::Mpv => Arc::new(Mpv {
            programa,
            argumentos,
        }),
        Tipo::Vlc => Arc::new(Vlc {
            programa,
            argumentos,
        }),
        Tipo::Otro => Arc::new(Otro {
            programa,
            argumentos,
        }),
    }
}

/// La petición para reproducir `ruta` del servidor: con el token en la cabecera si el
/// reproductor puede mandarla, y si no con un enlace firmado que pide al servidor.
pub async fn peticion(
    reproductor: &dyn Reproductor,
    servidor: &Servidor,
    ruta: &str,
    titulo: String,
    inicio: Option<f64>,
) -> anyhow::Result<Peticion> {
    let (url, token) = if reproductor.manda_cabeceras() {
        (servidor.url_ver(ruta), servidor.token().to_string())
    } else {
        (servidor.enlace_firmado(ruta).await?, String::new())
    };
    Ok(Peticion {
        url,
        token,
        titulo,
        inicio,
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

    #[test]
    fn tipo_por_el_programa() {
        assert_eq!(Tipo::de_programa("mpv"), Tipo::Mpv);
        assert_eq!(Tipo::de_programa("mpvnet.exe"), Tipo::Mpv);
        assert_eq!(Tipo::de_programa("/usr/bin/vlc"), Tipo::Vlc);
        assert_eq!(
            Tipo::de_programa(r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
            Tipo::Vlc
        );
        assert_eq!(Tipo::de_programa("celluloid"), Tipo::Otro);
        // Por la carpeta no: solo cuenta el ejecutable.
        assert_eq!(Tipo::de_programa("/opt/mpv-cosas/mi-script"), Tipo::Otro);
    }

    #[test]
    fn config_antigua_y_tipo() {
        let c: ConfigReproductor = toml::from_str("mpv = \"/usr/bin/vlc\"").unwrap();
        assert_eq!(c.programa, "/usr/bin/vlc");
        assert_eq!(desde_config(&c).nombre(), "VLC");
        let c: ConfigReproductor =
            toml::from_str("programa = \"mi-script\"\ntipo = \"mpv\"").unwrap();
        assert!(desde_config(&c).manda_cabeceras());
        let c: ConfigReproductor = toml::from_str("programa = \"celluloid\"").unwrap();
        assert!(!desde_config(&c).sigue_la_posicion());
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
