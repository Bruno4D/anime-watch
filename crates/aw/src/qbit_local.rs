//! qBittorrent de escritorio en este PC: encontrar su configuración y activar la interfaz web
//! (solo para este PC, sin contraseña) para que el modo local pueda hablar con él.

use anyhow::{Context, Result};
use aw_comun::qbittorrent::{self, Programa};

/// Puerto de la interfaz web si hay que activarla.
pub const PUERTO: u16 = 8080;

/// Una instalación de qBittorrent: dónde guarda su configuración y cómo se abre.
pub struct Instalacion {
    pub conf: std::path::PathBuf,
    programa: Programa,
}

/// La instalación de qBittorrent de este usuario, si la hay. Sin configuración todavía (nunca
/// se ha abierto) vale igual: se crea.
pub fn buscar() -> Option<Instalacion> {
    let programa = qbittorrent::buscar()?;
    Some(Instalacion {
        conf: programa.conf.clone(),
        programa,
    })
}

pub use qbittorrent::en_marcha;

impl Instalacion {
    /// URL de la interfaz web si ya está activada en la configuración.
    pub fn url_interfaz_web(&self) -> Option<String> {
        let texto = std::fs::read_to_string(&self.conf).ok()?;
        puerto_interfaz_web(&texto).map(|p| format!("http://127.0.0.1:{p}"))
    }

    /// Activa la interfaz web y devuelve su URL. Guarda una copia de la configuración anterior
    /// en `qBittorrent.conf.antes-de-aw` (solo la primera vez).
    pub fn activar_interfaz_web(&self) -> Result<String> {
        let texto = match std::fs::read_to_string(&self.conf) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                return Err(e).with_context(|| {
                    t!("no se pudo leer %{conf}", conf = self.conf.display()).to_string()
                });
            }
        };
        if !texto.is_empty() {
            let copia = std::path::PathBuf::from(format!("{}.antes-de-aw", self.conf.display()));
            if !copia.exists() {
                std::fs::write(&copia, &texto).with_context(|| {
                    t!("no se pudo escribir %{copia}", copia = copia.display()).to_string()
                })?;
            }
        }
        let (nuevo, puerto) = con_interfaz_web(&texto);
        if let Some(dir) = self.conf.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| t!("no se pudo crear %{dir}", dir = dir.display()).to_string())?;
        }
        std::fs::write(&self.conf, nuevo).with_context(|| {
            t!("no se pudo escribir %{conf}", conf = self.conf.display()).to_string()
        })?;
        Ok(format!("http://127.0.0.1:{puerto}"))
    }

    /// Abre qBittorrent sin esperar a que se cierre (ni cerrarlo al salir de aw).
    pub fn abrir(&self) -> Result<()> {
        self.programa
            .orden()
            .spawn()
            .context(t!("no se pudo abrir qBittorrent"))?;
        Ok(())
    }
}

/// Valor de una clave de `[Preferences]`.
fn preferencia<'a>(texto: &'a str, clave: &str) -> Option<&'a str> {
    texto
        .lines()
        .skip_while(|l| l.trim() != "[Preferences]")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .find_map(|l| l.strip_prefix(clave)?.strip_prefix('='))
        .map(str::trim)
}

/// Puerto de la interfaz web, si está activada.
fn puerto_interfaz_web(texto: &str) -> Option<u16> {
    (preferencia(texto, r"WebUI\Enabled")? == "true").then(|| {
        preferencia(texto, r"WebUI\Port")
            .and_then(|p| p.parse().ok())
            .unwrap_or(PUERTO)
    })
}

/// La configuración de qBittorrent (formato QSettings) con la interfaz web activada para este
/// PC y sin contraseña desde él, y el puerto en el que escuchará. Si ya estaba activada se
/// respetan su dirección y su puerto (puede que la uses desde otro equipo).
fn con_interfaz_web(texto: &str) -> (String, u16) {
    const SECCION: &str = "[Preferences]";
    let mut lineas: Vec<String> = texto.lines().map(str::to_string).collect();
    let inicio = lineas.iter().position(|l| l.trim() == SECCION);
    let inicio = match inicio {
        Some(i) => i,
        None => {
            if lineas.last().is_some_and(|l| !l.trim().is_empty()) {
                lineas.push(String::new());
            }
            lineas.push(SECCION.into());
            lineas.len() - 1
        }
    };
    let fin = lineas[inicio + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lineas.len(), |p| inicio + 1 + p);
    let valor = |clave: &str| {
        lineas[inicio + 1..fin]
            .iter()
            .find_map(|l| l.strip_prefix(clave)?.strip_prefix('='))
            .map(str::trim)
    };
    let ya_activa = valor(r"WebUI\Enabled") == Some("true");
    let puerto = valor(r"WebUI\Port")
        .and_then(|p| p.parse().ok())
        .filter(|_| ya_activa)
        .unwrap_or(PUERTO);

    let mut poner = vec![
        (r"WebUI\Enabled", "true".to_string()),
        (r"WebUI\LocalHostAuth", "false".to_string()),
    ];
    if !ya_activa {
        poner.push((r"WebUI\Address", "127.0.0.1".into()));
        poner.push((r"WebUI\Port", PUERTO.to_string()));
    }
    let mut fin = fin;
    for (clave, v) in poner {
        let nueva = format!("{clave}={v}");
        let prefijo = format!("{clave}=");
        match lineas[inicio + 1..fin]
            .iter()
            .position(|l| l.starts_with(&prefijo))
        {
            Some(p) => lineas[inicio + 1 + p] = nueva,
            None => {
                // Al final de la sección, antes de las líneas en blanco que la separan.
                let mut pos = fin;
                while pos > inicio + 1 && lineas[pos - 1].trim().is_empty() {
                    pos -= 1;
                }
                lineas.insert(pos, nueva);
                fin += 1;
            }
        }
    }
    let mut nuevo = lineas.join("\n");
    nuevo.push('\n');
    (nuevo, puerto)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activa_sin_tocar_lo_demas() {
        let antes = "[BitTorrent]\nSession\\Port=1234\n\n[Preferences]\nGeneral\\Locale=es\n\n[Meta]\nx=1\n";
        let (nuevo, puerto) = con_interfaz_web(antes);
        assert_eq!(puerto, 8080);
        assert_eq!(
            nuevo,
            "[BitTorrent]\nSession\\Port=1234\n\n[Preferences]\nGeneral\\Locale=es\n\
             WebUI\\Enabled=true\nWebUI\\LocalHostAuth=false\nWebUI\\Address=127.0.0.1\n\
             WebUI\\Port=8080\n\n[Meta]\nx=1\n"
        );
    }

    #[test]
    fn respeta_la_interfaz_ya_activada() {
        let antes = "[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9090\nWebUI\\Address=*\nWebUI\\LocalHostAuth=true\n";
        let (nuevo, puerto) = con_interfaz_web(antes);
        assert_eq!(puerto, 9090);
        assert_eq!(
            nuevo,
            "[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9090\nWebUI\\Address=*\nWebUI\\LocalHostAuth=false\n"
        );
    }

    #[test]
    fn sin_seccion_o_sin_archivo() {
        let (nuevo, _) = con_interfaz_web("[Meta]\nx=1\n");
        assert!(nuevo.starts_with("[Meta]\nx=1\n\n[Preferences]\nWebUI\\Enabled=true\n"));
        let (nuevo, _) = con_interfaz_web("");
        assert!(nuevo.starts_with("[Preferences]\nWebUI\\Enabled=true\n"));
    }

    #[test]
    fn puerto_de_la_interfaz_activa() {
        let conf =
            "[Meta]\nWebUI\\Port=1\n[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9090\n[X]\n";
        assert_eq!(puerto_interfaz_web(conf), Some(9090));
        assert_eq!(
            puerto_interfaz_web("[Preferences]\nWebUI\\Enabled=true\n"),
            Some(8080)
        );
        assert_eq!(
            puerto_interfaz_web("[Preferences]\nWebUI\\Port=9090\n"),
            None
        );
        assert_eq!(puerto_interfaz_web(""), None);
    }

    #[test]
    fn puerto_desactivado_no_cuenta() {
        let (nuevo, puerto) = con_interfaz_web("[Preferences]\nWebUI\\Port=9090\n");
        assert_eq!(puerto, 8080);
        assert!(nuevo.contains("WebUI\\Port=8080") && !nuevo.contains("9090"));
    }
}
