//! El qBittorrent de escritorio de este equipo (Linux, macOS o Windows): dónde está su
//! ejecutable y su configuración, y si está abierto.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Una instalación de qBittorrent.
#[derive(Debug, Clone)]
pub struct Programa {
    /// Archivo de configuración (puede no existir todavía si nunca se ha abierto).
    pub conf: PathBuf,
    /// Cómo ejecutarlo: programa y argumentos previos (los de `flatpak run`).
    ejecutable: PathBuf,
    previos: Vec<String>,
}

impl Programa {
    /// Orden para ejecutar qBittorrent, desligada de este proceso (no se cierra con él).
    pub fn orden(&self) -> Command {
        let mut c = Command::new(&self.ejecutable);
        c.args(&self.previos)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        desligar(&mut c);
        c
    }
}

/// Que el proceso hijo no reciba las señales de la terminal de aw ni se cierre con él.
pub fn desligar(c: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Busca un programa en el PATH (con `.exe` en Windows).
pub fn en_path(programa: &str) -> Option<PathBuf> {
    let nombre = if cfg!(windows) {
        format!("{programa}.exe")
    } else {
        programa.to_string()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(&nombre))
        .find(|p| p.is_file())
}

/// La instalación de qBittorrent de este usuario, si la hay.
pub fn buscar() -> Option<Programa> {
    let (conf, sitios) = rutas()?;
    let nativo = en_path("qbittorrent").or_else(|| sitios.into_iter().find(|p| p.is_file()));
    #[cfg(target_os = "linux")]
    {
        const FLATPAK: &str = "org.qbittorrent.qBittorrent";
        // Flatpak: su configuración vive dentro de ~/.var/app.
        let conf_flatpak = home()?.join(format!(
            ".var/app/{FLATPAK}/config/qBittorrent/qBittorrent.conf"
        ));
        if (nativo.is_none() || !conf.exists())
            && conf_flatpak.exists()
            && let Some(flatpak) = en_path("flatpak")
        {
            return Some(Programa {
                conf: conf_flatpak,
                ejecutable: flatpak,
                previos: vec!["run".into(), FLATPAK.into()],
            });
        }
    }
    Some(Programa {
        conf,
        ejecutable: nativo?,
        previos: Vec::new(),
    })
}

/// Configuración de qBittorrent y sitios donde suele estar el ejecutable si no está en el PATH.
fn rutas() -> Option<(PathBuf, Vec<PathBuf>)> {
    if cfg!(target_os = "macos") {
        let home = home()?;
        let app = |base: &Path| base.join("qbittorrent.app/Contents/MacOS/qbittorrent");
        Some((
            home.join("Library/Preferences/qBittorrent/qBittorrent.ini"),
            vec![
                app(Path::new("/Applications")),
                app(&home.join("Applications")),
            ],
        ))
    } else if cfg!(windows) {
        let appdata = PathBuf::from(std::env::var_os("APPDATA")?);
        let sitios = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|d| PathBuf::from(d).join("qBittorrent").join("qbittorrent.exe"))
            .collect();
        Some((appdata.join("qBittorrent").join("qBittorrent.ini"), sitios))
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(home()?.join(".config")))?;
        Some((config.join("qBittorrent/qBittorrent.conf"), Vec::new()))
    }
}

/// ¿Hay algún qBittorrent abierto? (Al cerrarse sobrescribe su configuración.)
pub fn en_marcha() -> bool {
    if cfg!(target_os = "linux") {
        let Ok(procesos) = std::fs::read_dir("/proc") else {
            return false;
        };
        procesos.flatten().any(|p| {
            std::fs::read_to_string(p.path().join("comm")).is_ok_and(|c| c.trim() == "qbittorrent")
        })
    } else if cfg!(windows) {
        Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq qbittorrent.exe", "/NH"])
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|s| {
                String::from_utf8_lossy(&s.stdout)
                    .to_lowercase()
                    .contains("qbittorrent.exe")
            })
    } else {
        Command::new("pgrep")
            .args(["-x", "qbittorrent"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}
