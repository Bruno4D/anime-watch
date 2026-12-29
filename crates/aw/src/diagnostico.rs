//! `aw diagnostico`: repasa todo lo que hace falta y, de lo que falle, dice cómo arreglarlo.

use std::time::Duration;

use anyhow::Result;
use aw_comun::anilist::Cliente;
use aw_comun::api::EstadoNekobt;

use crate::config::{self, Config, Sesion};
use crate::servidor::Servidor;
use crate::textos::plural;

#[derive(Default)]
struct Informe {
    fallos: usize,
}

impl Informe {
    fn bien(&self, texto: impl AsRef<str>) {
        println!("✔ {}", texto.as_ref());
    }

    fn mal(&mut self, texto: impl AsRef<str>, arreglo: impl AsRef<str>) {
        self.fallos += 1;
        println!("✘ {}\n    → {}", texto.as_ref(), arreglo.as_ref());
    }

    fn aviso(&self, texto: impl AsRef<str>) {
        println!("· {}", texto.as_ref());
    }
}

pub async fn ejecutar() -> Result<()> {
    let mut i = Informe::default();
    let ruta = config::ruta_config()?;
    if !ruta.exists() {
        i.mal(
            t!("no hay configuración (%{ruta})", ruta = ruta.display()),
            t!("ejecuta `aw configurar` (o `aw vincular` si ya tienes servidor)"),
        );
    }
    let config = Config::cargar()?;

    // AniList en este equipo.
    match Sesion::cargar()? {
        None => i.mal(
            t!("AniList: este equipo no tiene sesión"),
            t!("ejecuta `aw login`"),
        ),
        Some(s) => match Cliente::new(Some(s.token.clone())).yo().await {
            Ok(u) => i.bien(t!("AniList: sesión de %{usuario}", usuario = u.nombre)),
            Err(aw_comun::anilist::Error::NoAutorizado) => i.mal(
                t!(
                    "AniList: la sesión de %{usuario} ha caducado",
                    usuario = s.usuario
                ),
                t!("ejecuta `aw login`"),
            ),
            Err(e) => {
                let arreglo = match e {
                    aw_comun::anilist::Error::Red(_) => t!("comprueba la conexión a internet"),
                    _ => t!("prueba dentro de un rato"),
                };
                i.mal(e.to_string(), arreglo);
            }
        },
    }

    let programa = config.reproductor.programa.clone();
    let reproductor = crate::reproductor::desde_config(&config.reproductor);
    let sigue = reproductor.sigue_la_posicion();

    // El servidor (o el local).
    let local = config.local.is_some();
    let modo = if local {
        t!("modo local")
    } else {
        t!("servidor aparte")
    };
    match crate::conexion(config).await {
        Err(e) => i.mal(
            t!("no se pudo arrancar el servidor local: %{error}", error = format!("{e:#}")),
            t!("mira el error de arriba o ejecuta `aw configurar`"),
        ),
        Ok(Config {
            servidor: None, ..
        }) => i.aviso(t!(
            "Sin servidor ni modo local: solo la lista de AniList (para ver y descargar, `aw configurar`)"
        )),
        Ok(Config {
            servidor: Some(s), ..
        }) => comprobar_servidor(&mut i, &Servidor::new(&s.url, &s.token), &s.url, &modo, local)
            .await,
    }

    // Lo que hace falta en este equipo para ver.
    if !crate::configurar::existe_programa(&programa) {
        i.mal(
            t!("reproductor: no encuentro «%{mpv}»", mpv = programa),
            format!(
                "{} {}",
                instalar("mpv"),
                t!("(o pon otro en `[reproductor] programa`, como vlc)")
            ),
        );
    } else if sigue {
        i.bien(t!("reproductor: %{programa}", programa = programa));
    } else {
        i.aviso(t!(
            "reproductor: %{programa} (no dice por dónde vas: marca los episodios con +)",
            programa = programa
        ));
    }
    match crate::enlaces::registrado() {
        Ok(Some(true)) => i.bien(t!("enlaces aw://: los abre este aw")),
        Ok(Some(false)) => i.mal(
            t!("enlaces aw://: no los abre este aw (el ▶ de la web no funcionará aquí)"),
            t!("ejecuta `aw enlaces`"),
        ),
        Ok(None) => i.aviso(t!("enlaces aw://: aún no funcionan en este sistema")),
        Err(e) => i.aviso(t!(
            "enlaces aw://: no se pudo comprobar (%{error})",
            error = format!("{e:#}")
        )),
    }

    println!();
    match i.fallos {
        0 => println!("{}", t!("Todo listo.")),
        n => println!("{}", plural!("%{n} cosa(s) por arreglar.", n = n)),
    }
    Ok(())
}

async fn comprobar_servidor(
    i: &mut Informe,
    servidor: &Servidor,
    url: &str,
    modo: &str,
    local: bool,
) {
    let estado = match servidor.estado(Duration::from_secs(5)).await {
        Ok(e) => e,
        Err(e) => {
            let arreglo = if local {
                t!("mira el registro del servidor local o ejecuta `aw configurar`")
            } else {
                t!(
                    "comprueba que el servidor está encendido y que llegas a él (¿WireGuard?); si el token ya no vale, `aw vincular`"
                )
            };
            i.mal(
                t!(
                    "servidor (%{modo}, %{url}): %{error}",
                    modo = modo,
                    url = url,
                    error = format!("{e:#}")
                ),
                arreglo,
            );
            return;
        }
    };
    i.bien(plural!(
        "servidor (%{modo}, %{url}): versión %{version}, %{n} archivo(s)",
        modo = modo,
        url = url,
        version = estado.version,
        n = estado.archivos
    ));
    let nuestra = env!("CARGO_PKG_VERSION");
    if !local && estado.version != nuestra {
        i.aviso(t!(
            "el servidor tiene la versión %{servidor} y este aw la %{aw}: conviene actualizar el más antiguo",
            servidor = estado.version,
            aw = nuestra
        ));
    }
    if estado.sin_identificar > 0 {
        i.aviso(plural!(
            "%{n} archivo(s) sin identificar: míralos en la Biblioteca (`aw`)",
            n = estado.sin_identificar
        ));
    }
    match estado.nekobt {
        Some(EstadoNekobt::Bien) => i.bien(t!("nekoBT: busca primero allí")),
        Some(EstadoNekobt::SinUsar) => {
            i.aviso(t!("nekoBT: hay clave, pero aún no se ha usado (busca algo en Torrents)"))
        }
        Some(EstadoNekobt::ClaveRechazada) => i.mal(
            t!("nekoBT: rechaza la clave de API; se busca solo en nyaa"),
            t!("genera otra en los ajustes de tu cuenta, ponla en `[nekobt] clave` y reinicia el servidor"),
        ),
        Some(EstadoNekobt::Error(e)) => {
            i.aviso(t!("nekoBT: falló la última búsqueda (%{error})", error = e))
        }
        None => {}
    }
    match servidor.sesion_anilist().await {
        Ok(Some(s)) => {
            i.bien(t!("el servidor anota en AniList como %{usuario}", usuario = s.usuario));
            if let Some(e) = s.error {
                i.mal(
                    t!("el servidor no puede anotar en AniList: %{error}", error = e),
                    t!("si la sesión caducó, vuelve a dársela con `aw login` o desde la web"),
                );
            } else if s.pendientes > 0 {
                i.aviso(plural!(
                    "%{n} episodio(s) esperando a anotarse en AniList",
                    n = s.pendientes
                ));
            }
        }
        Ok(None) if !local => i.mal(
            t!("el servidor no tiene tu sesión de AniList (la web y los enlaces no podrán anotar lo visto)"),
            t!("ejecuta `aw login` y acepta dársela, o hazlo desde la web"),
        ),
        Ok(None) => {}
        Err(e) => i.aviso(t!("no se pudo consultar la sesión del servidor: %{error}", error = format!("{e:#}"))),
    }
    if local
        && let Ok(b) = servidor.biblioteca().await
        && b.ffprobe == Some(false)
    {
        i.mal(
            t!("ffprobe: no está (no se pueden comprobar los subtítulos de lo descargado)"),
            instalar("ffmpeg"),
        );
    }
}

/// Cómo instalar un programa en este sistema.
fn instalar(programa: &str) -> String {
    if cfg!(windows) {
        t!(
            "instálalo con `scoop install %{p}` (https://scoop.sh)",
            p = programa
        )
        .into()
    } else if cfg!(target_os = "macos") {
        t!("instálalo con `brew install %{p}`", p = programa).into()
    } else {
        t!(
            "instálalo con el gestor de paquetes (p. ej. `sudo pacman -S %{p}`)",
            p = programa
        )
        .into()
    }
}
