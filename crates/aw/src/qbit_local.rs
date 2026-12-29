//! qBittorrent de escritorio en este PC: encontrar su configuración y activar la interfaz web
//! (solo para este PC, sin contraseña) para que el modo local pueda hablar con él.

use std::net::TcpListener;

use anyhow::{Context, Result, anyhow};
use aw_comun::qbittorrent::{self, Programa};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;

/// Puerto de la interfaz web si hay que activarla (o el primero libre a partir de él).
const PUERTO: u16 = 8080;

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

/// La interfaz web según la configuración, si está activada.
pub struct InterfazWeb {
    pub url: String,
    /// Tiene contraseña: sin ella, qBittorrent no la abre (desde la 4.6.1), aunque no la vaya a
    /// pedir desde este PC.
    pub con_contraseña: bool,
}

impl Instalacion {
    pub fn interfaz_web(&self) -> Option<InterfazWeb> {
        let texto = std::fs::read_to_string(&self.conf).ok()?;
        let ajustes = Ajustes::de(&texto);
        Some(InterfazWeb {
            url: url(ajustes.puerto_activo()?),
            con_contraseña: ajustes.con_contraseña(),
        })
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
        let puerto_libre = (PUERTO..PUERTO + 20)
            .find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok())
            .unwrap_or(PUERTO);
        let (nuevo, puerto) = con_interfaz_web(&texto, puerto_libre, &contraseña_al_azar()?);
        if let Some(dir) = self.conf.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| t!("no se pudo crear %{dir}", dir = dir.display()).to_string())?;
        }
        std::fs::write(&self.conf, nuevo).with_context(|| {
            t!("no se pudo escribir %{conf}", conf = self.conf.display()).to_string()
        })?;
        Ok(url(puerto))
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

fn url(puerto: u16) -> String {
    format!("http://127.0.0.1:{puerto}")
}

/// Una contraseña que no sabe nadie, como la guarda qBittorrent: `sal:resumen`, en base64. Para
/// entrar desde otro equipo se pone una en sus opciones.
fn contraseña_al_azar() -> Result<String> {
    let mut azar = [0; 16 + 64];
    getrandom::fill(&mut azar)
        .map_err(|e| anyhow!("{}", t!("sin números aleatorios: %{e}", e = e)))?;
    let (sal, resumen) = azar.split_at(16);
    let base64 = |b| BASE64_STANDARD.encode(b);
    Ok(format!(
        r#""@ByteArray({}:{})""#,
        base64(sal),
        base64(resumen)
    ))
}

/// Los ajustes de la interfaz web en la configuración de qBittorrent (formato QSettings).
struct Ajustes<'a> {
    texto: &'a str,
    /// Sección en la que están.
    seccion: &'static str,
    /// Lo que llevan delante sus claves.
    prefijo: &'static str,
}

impl<'a> Ajustes<'a> {
    fn de(texto: &'a str) -> Self {
        // Desde la versión 11 del formato (qBittorrent 5.3) tienen su sección. Una configuración
        // anterior, o vacía, la pasa él al abrirse.
        let version = valor(texto, "[Meta]", "MigrationVersion").and_then(|v| v.parse().ok());
        let (seccion, prefijo) = match version {
            Some(11u32..) => ("[WebUI]", ""),
            _ => ("[Preferences]", r"WebUI\"),
        };
        Self {
            texto,
            seccion,
            prefijo,
        }
    }

    fn valor(&self, clave: &str) -> Option<&'a str> {
        valor(
            self.texto,
            self.seccion,
            &format!("{}{clave}", self.prefijo),
        )
    }

    /// El puerto, si está activada.
    fn puerto_activo(&self) -> Option<u16> {
        (self.valor("Enabled")? == "true").then(|| {
            self.valor("Port")
                .and_then(|p| p.parse().ok())
                .unwrap_or(PUERTO)
        })
    }

    fn con_contraseña(&self) -> bool {
        self.valor("Password_PBKDF2")
            .is_some_and(|c| !matches!(c.trim_matches('"'), "" | "@ByteArray()"))
    }
}

/// Valor de una clave en esa sección.
fn valor<'a>(texto: &'a str, seccion: &str, clave: &str) -> Option<&'a str> {
    texto
        .lines()
        .skip_while(|l| l.trim() != seccion)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .find_map(|l| l.strip_prefix(clave)?.strip_prefix('='))
        .map(str::trim)
}

/// La configuración de qBittorrent con la interfaz web activada para este PC y sin contraseña
/// desde él, y el puerto en el que escuchará. Si ya estaba activada se respetan su dirección y su
/// puerto (puede que la uses desde otro equipo). `contraseña`, por si no tiene ninguna.
fn con_interfaz_web(texto: &str, puerto_libre: u16, contraseña: &str) -> (String, u16) {
    let ajustes = Ajustes::de(texto);
    let activo = ajustes.puerto_activo();
    let puerto = activo.unwrap_or(puerto_libre);
    let mut poner = vec![
        ("Enabled", "true".to_string()),
        ("LocalHostAuth", "false".to_string()),
    ];
    if activo.is_none() {
        poner.push(("Address", "127.0.0.1".into()));
        poner.push(("Port", puerto.to_string()));
    }
    if !ajustes.con_contraseña() {
        poner.push(("Password_PBKDF2", contraseña.into()));
    }

    let mut lineas: Vec<String> = texto.lines().map(str::to_string).collect();
    let inicio = match lineas.iter().position(|l| l.trim() == ajustes.seccion) {
        Some(i) => i,
        None => {
            if lineas.last().is_some_and(|l| !l.trim().is_empty()) {
                lineas.push(String::new());
            }
            lineas.push(ajustes.seccion.into());
            lineas.len() - 1
        }
    };
    let mut fin = lineas[inicio + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lineas.len(), |p| inicio + 1 + p);
    for (clave, v) in poner {
        let prefijo = format!("{}{clave}=", ajustes.prefijo);
        let nueva = format!("{prefijo}{v}");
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

    fn con_interfaz_web(texto: &str) -> (String, u16) {
        super::con_interfaz_web(texto, 8080, "\"nueva\"")
    }

    fn puerto_activo(texto: &str) -> Option<u16> {
        Ajustes::de(texto).puerto_activo()
    }

    #[test]
    fn activa_sin_tocar_lo_demas() {
        let antes = "[BitTorrent]\nSession\\Port=1234\n\n[Preferences]\nGeneral\\Locale=es\n\n[Meta]\nx=1\n";
        let (nuevo, puerto) = con_interfaz_web(antes);
        assert_eq!(puerto, 8080);
        assert_eq!(
            nuevo,
            "[BitTorrent]\nSession\\Port=1234\n\n[Preferences]\nGeneral\\Locale=es\n\
             WebUI\\Enabled=true\nWebUI\\LocalHostAuth=false\nWebUI\\Address=127.0.0.1\n\
             WebUI\\Port=8080\nWebUI\\Password_PBKDF2=\"nueva\"\n\n[Meta]\nx=1\n"
        );
    }

    #[test]
    fn en_su_seccion_desde_qbittorrent_5_3() {
        // Recién actualizado, sin haberla activado nunca: la sección no está.
        let antes =
            "[Meta]\nMigrationVersion=12\n\n[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9\n";
        assert_eq!(puerto_activo(antes), None);
        let (nuevo, puerto) = con_interfaz_web(antes);
        assert_eq!(puerto, 8080);
        let seccion = "\n[WebUI]\nEnabled=true\nLocalHostAuth=false\nAddress=127.0.0.1\nPort=8080\n\
                       Password_PBKDF2=\"nueva\"\n";
        assert_eq!(nuevo, format!("{antes}{seccion}"));
        assert_eq!(puerto_activo(&nuevo), Some(8080));
        // Otra vez, igual.
        assert_eq!(con_interfaz_web(&nuevo).0, nuevo);
        // La versión 10 aún la guarda donde siempre.
        let (vieja, _) = con_interfaz_web("[Meta]\nMigrationVersion=10\n");
        assert!(vieja.contains("[Preferences]\nWebUI\\Enabled=true\n"));
        assert!(!vieja.contains("[WebUI]"));
    }

    #[test]
    fn respeta_la_interfaz_ya_activada() {
        let vieja = "[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9090\nWebUI\\Address=*\n\
                     WebUI\\LocalHostAuth=true\nWebUI\\Password_PBKDF2=\"@ByteArray(a:b)\"\n";
        let nueva = "[Meta]\nMigrationVersion=11\n\n[WebUI]\nEnabled=true\nPort=9090\nAddress=*\n\
                     LocalHostAuth=true\nPassword_PBKDF2=\"@ByteArray(a:b)\"\n";
        for antes in [vieja, nueva] {
            let (despues, puerto) = con_interfaz_web(antes);
            assert_eq!(puerto, 9090);
            let solo = antes.replace("LocalHostAuth=true", "LocalHostAuth=false");
            assert_eq!(despues, solo);
        }
    }

    #[test]
    fn sin_contraseña_no_se_abre() {
        for vacia in ["", "WebUI\\Password_PBKDF2=@ByteArray()\n"] {
            let antes = format!("[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=9090\n{vacia}");
            assert!(!Ajustes::de(&antes).con_contraseña());
            let (nuevo, puerto) = con_interfaz_web(&antes);
            assert_eq!(puerto, 9090);
            assert!(nuevo.contains("Password_PBKDF2=\"nueva\"\n"), "{nuevo}");
            assert!(!nuevo.contains("@ByteArray()") && !nuevo.contains("Address"));
            assert!(Ajustes::de(&nuevo).con_contraseña());
        }
        let (una, otra) = (contraseña_al_azar().unwrap(), contraseña_al_azar().unwrap());
        assert_ne!(una, otra);
        let dentro = una.strip_prefix("\"@ByteArray(").unwrap();
        let (sal, resumen) = dentro.strip_suffix(")\"").unwrap().split_once(':').unwrap();
        let bytes = |b| BASE64_STANDARD.decode(b).unwrap().len();
        assert_eq!((bytes(sal), bytes(resumen)), (16, 64));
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
        assert_eq!(puerto_activo(conf), Some(9090));
        let sin_puerto = "[Preferences]\nWebUI\\Enabled=true\n";
        assert_eq!(puerto_activo(sin_puerto), Some(8080));
        assert_eq!(puerto_activo("[Preferences]\nWebUI\\Port=9090\n"), None);
        assert_eq!(puerto_activo(""), None);
    }

    #[test]
    fn puerto_desactivado_no_cuenta() {
        let antes = "[Preferences]\nWebUI\\Port=9090\n";
        let (nuevo, puerto) = super::con_interfaz_web(antes, 8083, "");
        assert_eq!(puerto, 8083);
        assert!(nuevo.contains("WebUI\\Port=8083") && !nuevo.contains("9090"));
    }
}
