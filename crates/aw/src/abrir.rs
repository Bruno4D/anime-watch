//! `aw abrir aw://ver/<anime>/<episodio>`: lo que ejecuta el navegador al pulsar un enlace
//! `aw://` (ver `enlaces`). Reproduce el episodio en mpv como el TUI: sigue por donde ibas y,
//! al pasar del umbral, lo anota como visto en AniList.
//!
//! El enlace lo puede poner cualquier web, así que solo se acepta exactamente
//! `aw://ver/<número>/<número>`: nada de URLs, rutas ni opciones para mpv. El servidor y el
//! token salen de la configuración de este equipo.

use anyhow::{Context, Result, bail};
use aw_comun::anilist::Cliente;

use crate::config::{Config, Sesion};
use crate::posiciones::Posiciones;
use crate::reproductor::{self, Evento, Video};
use crate::servidor::{self, Servidor};

/// Esquema de los enlaces.
pub const ESQUEMA: &str = "aw";

/// Anime y episodio de un enlace `aw://ver/<anime>/<episodio>`.
pub fn leer_enlace(enlace: &str) -> Result<(u64, u32)> {
    let no_valido = || anyhow::anyhow!("{}", t!("enlace no válido: %{enlace}", enlace = enlace));
    if enlace.len() > 64 {
        return Err(no_valido());
    }
    let resto = enlace
        .strip_prefix(ESQUEMA)
        .and_then(|r| r.strip_prefix("://ver/"))
        .ok_or_else(no_valido)?;
    // Algunos sistemas añaden una barra al final.
    let resto = resto.strip_suffix('/').unwrap_or(resto);
    let (anime, episodio) = resto.split_once('/').ok_or_else(no_valido)?;
    // Solo cifras: `parse` aceptaría también un «+» delante.
    let solo_cifras =
        |s: &str| !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit());
    if !solo_cifras(anime) || !solo_cifras(episodio) {
        return Err(no_valido());
    }
    let anime: u64 = anime.parse().map_err(|_| no_valido())?;
    let episodio: u32 = episodio.parse().map_err(|_| no_valido())?;
    if anime == 0 || episodio == 0 {
        return Err(no_valido());
    }
    Ok((anime, episodio))
}

/// Dónde se anota lo visto.
enum Anotar {
    /// El servidor tiene tu sesión de AniList (y reintenta si hace falta).
    Servidor,
    /// La sesión de este equipo, directamente.
    Local(Sesion),
    Nadie,
}

pub async fn ejecutar(enlace: &str) -> Result<()> {
    let (media_id, episodio) = leer_enlace(enlace)?;
    let config = crate::conexion(Config::cargar()?).await?;
    let Some(s) = &config.servidor else {
        bail!(
            "{}",
            t!("no hay ningún servidor configurado; ejecuta `aw configurar`")
        );
    };
    let servidor = Servidor::new(&s.url, &s.token);
    let biblioteca = servidor.biblioteca().await?;
    let descargados = servidor::agrupar(&biblioteca.archivos, config.descargas.subs);
    let hay = descargados.get(&media_id);
    let Some((hay, archivo)) = hay.and_then(|h| Some((h, h.get(&episodio)?))) else {
        bail!(
            "{}",
            t!(
                "el episodio %{ep} no está en el servidor (o aún se está descargando)",
                ep = episodio
            )
        );
    };
    let titulo = archivo
        .titulo_anime
        .clone()
        .unwrap_or_else(|| archivo.nombre().to_string());
    let anotar = match servidor.sesion_anilist().await {
        Ok(Some(_)) => Anotar::Servidor,
        _ => Sesion::cargar()?.map_or(Anotar::Nadie, Anotar::Local),
    };

    let r = &config.reproductor;
    let mut posiciones = Posiciones::cargar(r.retroceso, r.olvidar_dias);
    let reproductor = reproductor::desde_config(r);
    // Como en el TUI, detrás van los siguientes.
    let mut eps = vec![(episodio, archivo)];
    if reproductor.sigue_la_posicion() {
        eps.extend(servidor::siguientes(hay, episodio));
    }
    let (eps, videos): (Vec<u32>, Vec<Video>) = eps
        .into_iter()
        .map(|(ep, a)| {
            let video = Video {
                url: a.ruta.clone(),
                titulo: format!("{titulo} — {ep}"),
                inicio: posiciones.inicio(media_id, ep),
            };
            (ep, video)
        })
        .unzip();
    let peticion = reproductor::peticion(&*reproductor, &servidor, videos).await?;
    let umbral = r.umbral_visto;
    let (tx, mut eventos) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        reproductor::reproducir(&*reproductor, umbral, peticion, move |i, e| {
            let _ = tx.send((eps[i], e));
        })
        .await;
    });
    let mut errores = Vec::new();
    while let Some((episodio, evento)) = eventos.recv().await {
        match evento {
            Evento::Empieza => {}
            Evento::Posicion(segundos) => posiciones.apuntar(media_id, episodio, segundos),
            Evento::Visto => {
                posiciones.olvidar(media_id, episodio);
                if let Err(e) = anotar_visto(&anotar, &servidor, media_id, episodio).await {
                    errores.push(format!(
                        "{}: {e:#}",
                        t!("no se pudo anotar el episodio como visto")
                    ));
                }
            }
            Evento::Error(e) => errores.push(e),
            Evento::Cerrado => break,
        }
    }
    if !errores.is_empty() {
        bail!("{}", errores.join("\n"));
    }
    Ok(())
}

async fn anotar_visto(
    anotar: &Anotar,
    servidor: &Servidor,
    media_id: u64,
    episodio: u32,
) -> Result<()> {
    match anotar {
        Anotar::Servidor => servidor.visto(media_id, episodio).await,
        Anotar::Local(s) => {
            Cliente::new(Some(s.token.clone()))
                .ver_episodio(s.usuario_id, media_id, episodio)
                .await
                .context(t!("AniList no respondió"))?;
            Ok(())
        }
        Anotar::Nadie => bail!(
            "{}",
            t!("ni este equipo ni el servidor tienen sesión de AniList (`aw login`)")
        ),
    }
}

/// Enseña un error cuando no hay terminal donde verlo (al abrir desde el navegador).
pub fn avisar_error(texto: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let ancho = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (texto, titulo) = (ancho(texto), ancho("aw"));
        // SAFETY: las dos cadenas acaban en 0 y viven hasta que vuelve la llamada.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                texto.as_ptr(),
                titulo.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        // Si no hay notificaciones, al menos queda en la salida de error.
        let _ = std::process::Command::new("notify-send")
            .args(["--app-name=aw", "--urgency=critical", "aw", texto])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_acepta_numeros() {
        assert_eq!(leer_enlace("aw://ver/154587/3").unwrap(), (154587, 3));
        assert_eq!(leer_enlace("aw://ver/154587/3/").unwrap(), (154587, 3));
        for malo in [
            "aw://ver/154587",
            "aw://ver/154587/3/4",
            "aw://ver/0/3",
            "aw://ver/7/0",
            "aw://ver/-7/3",
            "aw://ver/7/+3",
            "aw://ver/7/3?x=1",
            "aw://ver/7/3 --script=x.lua",
            "aw://ver/7/%33",
            "aw://otra/7/3",
            "http://ver/7/3",
            "aw://ver/99999999999/3",
            "aw://ver/7/99999999999",
            "",
        ] {
            assert!(leer_enlace(malo).is_err(), "{malo}");
        }
    }
}
