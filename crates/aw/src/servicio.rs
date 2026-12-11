//! `aw servidor` en segundo plano al iniciar sesión: servicio de usuario de systemd (Linux) o
//! agente de launchd (macOS). En Windows no hay: se ejecuta `aw servidor` a mano.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::config;

/// Unidad de systemd de usuario que mantiene `aw servidor` en marcha.
const UNIDAD: &str = "aw-local.service";
/// Etiqueta del agente de launchd.
const AGENTE: &str = "aw.servidor";

/// Qué es el servicio en este sistema, para los mensajes.
pub fn nombre() -> std::borrow::Cow<'static, str> {
    if cfg!(target_os = "macos") {
        t!("agente de launchd")
    } else {
        t!("servicio de usuario de systemd")
    }
}

/// Cómo ver qué va haciendo el servicio.
pub fn como_ver_registro() -> String {
    if cfg!(target_os = "macos") {
        format!(
            "tail -f \"{}\"",
            ruta_registro_mac().unwrap_or_default().display()
        )
    } else {
        format!("journalctl --user -u {UNIDAD} -f")
    }
}

/// ¿Se puede instalar el servicio en este sistema?
pub fn disponible() -> bool {
    if cfg!(target_os = "macos") {
        true
    } else if cfg!(target_os = "linux") {
        Command::new("systemctl")
            .args(["--user", "--version"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    } else {
        false
    }
}

fn ruta() -> Result<PathBuf> {
    let base =
        directories::BaseDirs::new().context(t!("no se pudo determinar el directorio personal"))?;
    Ok(if cfg!(target_os = "macos") {
        base.home_dir()
            .join("Library/LaunchAgents")
            .join(format!("{AGENTE}.plist"))
    } else {
        base.config_dir().join("systemd/user").join(UNIDAD)
    })
}

fn ruta_registro_mac() -> Result<PathBuf> {
    Ok(config::dir_datos()?.join("servidor.log"))
}

pub fn instalado() -> bool {
    ruta().is_ok_and(|r| r.exists())
}

pub fn instalar() -> Result<()> {
    let exe = std::env::current_exe().context(t!("no se pudo saber la ruta de aw"))?;
    if exe.components().any(|c| c.as_os_str() == "target") {
        println!(
            "{}",
            t!(
                "⚠ Estás usando aw desde la carpeta de compilación (%{exe}). El servicio apuntará ahí;\n  \
             mejor instálalo con `cargo install --path crates/aw` y vuelve a ejecutar \
             `aw configurar`.",
                exe = exe.display()
            )
        );
    }
    let ruta = ruta()?;
    if cfg!(target_os = "macos") {
        let registro = ruta_registro_mac()?;
        if let Some(dir) = registro.parent() {
            std::fs::create_dir_all(dir)?;
        }
        config::escribir(&ruta, texto_plist(&exe, &registro).as_bytes(), false)?;
        // Si ya estaba cargado, descargarlo antes para que lea la configuración nueva.
        let _ = launchctl(&["unload", &ruta.to_string_lossy()]);
        launchctl(&["load", "-w", &ruta.to_string_lossy()])?;
    } else {
        config::escribir(&ruta, texto_unidad(&exe).as_bytes(), false)?;
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", UNIDAD])?;
        // restart y no start: si ya estaba en marcha, que lea la configuración nueva.
        systemctl(&["restart", UNIDAD])?;
    }
    println!(
        "{}",
        t!(
            "✔ %{valor} activado (arranca al iniciar sesión).\n  Ver qué hace: %{como_ver_registro}",
            valor = primera_mayuscula(&nombre()),
            como_ver_registro = como_ver_registro()
        )
    );
    Ok(())
}

pub fn quitar() -> Result<()> {
    let ruta = ruta()?;
    if cfg!(target_os = "macos") {
        launchctl(&["unload", "-w", &ruta.to_string_lossy()])?;
    } else {
        systemctl(&["disable", "--now", UNIDAD])?;
    }
    match std::fs::remove_file(&ruta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).with_context(|| {
                t!("no se pudo borrar %{ruta}", ruta = ruta.display()).to_string()
            });
        }
        _ => {}
    }
    if !cfg!(target_os = "macos") {
        systemctl(&["daemon-reload"])?;
    }
    println!(
        "{}",
        t!(
            "✔ %{nombre} quitado.",
            nombre = primera_mayuscula(&nombre())
        )
    );
    Ok(())
}

fn primera_mayuscula(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|p| p.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn texto_unidad(ejecutable: &std::path::Path) -> String {
    format!(
        "# Creado por `aw configurar`. Para quitarlo, vuelve a ejecutarlo y responde que no.\n\
         [Unit]\n\
         Description=aw: servidor local de la biblioteca de anime\n\
         After=network-online.target\n\
         \n\
         [Service]\n\
         ExecStart=\"{}\" servidor\n\
         Restart=on-failure\n\
         RestartSec=30\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        ejecutable.display()
    )
}

fn texto_plist(ejecutable: &std::path::Path, registro: &std::path::Path) -> String {
    let xml = |p: &std::path::Path| {
        p.display()
            .to_string()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <!-- Creado por `aw configurar`. Para quitarlo, vuelve a ejecutarlo y responde que no. -->\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\t<string>{AGENTE}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\t\t<string>{}</string>\n\t\t<string>servidor</string>\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>\n\
         \t<key>ThrottleInterval</key>\n\t<integer>30</integer>\n\
         \t<key>StandardErrorPath</key>\n\t<string>{}</string>\n\
         \t<key>StandardOutPath</key>\n\t<string>{}</string>\n\
         </dict>\n\
         </plist>\n",
        xml(ejecutable),
        xml(registro),
        xml(registro),
    )
}

fn systemctl(args: &[&str]) -> Result<()> {
    let estado = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .status()
        .context(t!("no se pudo ejecutar systemctl"))?;
    if !estado.success() {
        bail!(
            "{}",
            t!(
                "`systemctl --user %{valor}` falló (%{estado})",
                valor = args.join(" "),
                estado = estado
            )
        );
    }
    Ok(())
}

fn launchctl(args: &[&str]) -> Result<()> {
    let estado = Command::new("launchctl")
        .args(args)
        .stderr(Stdio::null())
        .status()
        .context(t!("no se pudo ejecutar launchctl"))?;
    if !estado.success() {
        bail!(
            "{}",
            t!(
                "`launchctl %{valor}` falló (%{estado})",
                valor = args.join(" "),
                estado = estado
            )
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unidad_con_ruta_entre_comillas() {
        let t = texto_unidad(std::path::Path::new("/home/a b/.cargo/bin/aw"));
        assert!(
            t.contains("ExecStart=\"/home/a b/.cargo/bin/aw\" servidor\n"),
            "{t}"
        );
    }

    #[test]
    fn plist_escapa_las_rutas() {
        let p = texto_plist(
            std::path::Path::new("/Users/a&b/aw"),
            std::path::Path::new("/tmp/<x>.log"),
        );
        assert!(p.contains("<string>/Users/a&amp;b/aw</string>"));
        assert!(p.contains("<string>/tmp/&lt;x&gt;.log</string>"));
        assert!(p.contains("<string>aw.servidor</string>"));
    }
}
