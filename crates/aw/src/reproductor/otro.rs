//! Cualquier otro reproductor (MPC-HC, IINA, Celluloid…): se le pasa un enlace firmado y se
//! espera a que se cierre. No se sabe por dónde va, así que no sigue donde lo dejaste ni marca
//! el episodio como visto solo.

use anyhow::{Context, Result};
use tokio::process::Command;

use super::{FuturoReproduccion, Peticion, Posicion, Reproductor};

pub struct Otro {
    pub programa: String,
    pub argumentos: Vec<String>,
}

impl Reproductor for Otro {
    /// El nombre del ejecutable, sin la ruta ni «.exe» («mpc-hc64»).
    fn nombre(&self) -> &str {
        let archivo = self
            .programa
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.programa);
        archivo
            .strip_suffix(".exe")
            .or_else(|| archivo.strip_suffix(".EXE"))
            .unwrap_or(archivo)
    }

    fn sigue_la_posicion(&self) -> bool {
        false
    }

    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        _posicion: &'a (dyn Fn(Posicion) + Send + Sync),
    ) -> FuturoReproduccion<'a> {
        Box::pin(async move {
            Command::new(&self.programa)
                .args(&self.argumentos)
                .args(peticion.videos.iter().map(|v| &v.url))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await
                .with_context(|| {
                    t!(
                        "no se pudo ejecutar «%{programa}»; ¿está instalado?",
                        programa = self.programa
                    )
                    .to_string()
                })?;
            Result::<()>::Ok(())
        })
    }
}
