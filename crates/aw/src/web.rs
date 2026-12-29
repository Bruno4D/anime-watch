//! `aw web`: abre la web del servidor en el navegador, ya dentro.
//!
//! Pide un código de vinculación y lo pasa en el fragmento de la URL (`#codigo=…`), que el
//! navegador no manda al servidor ni a nadie: la página lo canjea por su cookie y lo borra de
//! la barra de direcciones. Si el navegador ya había entrado, el código se queda sin usar y
//! caduca solo.

use anyhow::{Result, bail};

use crate::config::Config;
use crate::servidor::Servidor;

pub async fn abrir() -> Result<()> {
    let config = Config::cargar()?;
    // En modo local sin el servicio, el servidor va dentro de este aw: hay que seguir abierto.
    let dentro = config.local.is_some() && crate::local::en_marcha().await.is_none();
    let config = crate::conexion(config).await?;
    let Some(s) = &config.servidor else {
        bail!(
            "{}",
            t!("no hay ningún servidor configurado; ejecuta `aw configurar`")
        );
    };
    let codigo = Servidor::new(&s.url, &s.token)
        .codigo_vinculacion()
        .await?
        .codigo;
    let base = s.url.trim_end_matches('/');
    println!("{}", t!("Abriendo la web: %{url}", url = base));
    let enlace = format!("{base}/#codigo={codigo}");
    if crate::abrir_url(&enlace).is_err() {
        println!(
            "{}",
            t!(
                "No se encuentra el navegador. Abre tú este enlace (vale una vez):\n  %{enlace}",
                enlace = enlace
            )
        );
    }
    if dentro {
        println!(
            "{}",
            t!("Deja aw abierto mientras uses la web (Ctrl+C para cerrarlo).")
        );
        tokio::signal::ctrl_c().await?;
    }
    Ok(())
}
