//! Registra `aw` como el programa de los enlaces `aw://` (ver `abrir`), solo para tu usuario.
//!
//! - Linux: un `.desktop` en `~/.local/share/applications` y la entrada de
//!   `x-scheme-handler/aw` en `~/.config/mimeapps.list` (lo que leen `xdg-open` y los
//!   navegadores, haya escritorio o no).
//! - Windows: `HKEY_CURRENT_USER\Software\Classes\aw` (sin permisos de administrador).
//! - macOS: hace falta una aplicación `.app` que declare el esquema; aún no.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::abrir::ESQUEMA;

#[cfg(target_os = "linux")]
const DESKTOP: &str = "aw-enlaces.desktop";
#[cfg(target_os = "linux")]
const TIPO: &str = "x-scheme-handler/aw";

/// El ejecutable de aw, con su ruta completa (la que se registra).
fn ejecutable() -> Result<PathBuf> {
    let exe = std::env::current_exe().context(t!("no se sabe dónde está el ejecutable de aw"))?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

pub fn registrar() -> Result<()> {
    registrar_en(&ejecutable()?)
}

#[cfg(target_os = "linux")]
fn registrar_en(exe: &Path) -> Result<()> {
    let (aplicaciones, mimeapps) = rutas_linux()?;
    let desktop = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=aw\n\
         Comment={}\n\
         Exec={} abrir %u\n\
         Terminal=false\n\
         NoDisplay=true\n\
         MimeType={TIPO};\n",
        t!("Abre en tu reproductor los episodios de la web de aw"),
        exec_desktop(&exe.to_string_lossy()),
    );
    crate::config::escribir(&aplicaciones.join(DESKTOP), desktop.as_bytes(), false)?;
    let texto = leer_si_existe(&mimeapps)?;
    crate::config::escribir(
        &mimeapps,
        con_predeterminada(&texto, Some(DESKTOP)).as_bytes(),
        false,
    )
}

#[cfg(target_os = "linux")]
pub fn quitar() -> Result<()> {
    let (aplicaciones, mimeapps) = rutas_linux()?;
    match std::fs::remove_file(aplicaciones.join(DESKTOP)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    if mimeapps.exists() {
        let texto = leer_si_existe(&mimeapps)?;
        crate::config::escribir(
            &mimeapps,
            con_predeterminada(&texto, None).as_bytes(),
            false,
        )?;
    }
    Ok(())
}

/// ¿Abren los enlaces `aw://` este mismo aw? None si en este sistema no se sabe.
#[cfg(target_os = "linux")]
pub fn registrado() -> Result<Option<bool>> {
    let (aplicaciones, mimeapps) = rutas_linux()?;
    let desktop = leer_si_existe(&aplicaciones.join(DESKTOP))?;
    let exec = format!(
        "Exec={} abrir %u",
        exec_desktop(&ejecutable()?.to_string_lossy())
    );
    let predeterminada = format!("x-scheme-handler/{ESQUEMA}={DESKTOP}");
    Ok(Some(
        desktop.lines().any(|l| l == exec)
            && leer_si_existe(&mimeapps)?
                .lines()
                .any(|l| l.trim() == predeterminada),
    ))
}

#[cfg(target_os = "linux")]
fn rutas_linux() -> Result<(PathBuf, PathBuf)> {
    let d =
        directories::BaseDirs::new().context(t!("no se pudo determinar el directorio personal"))?;
    Ok((
        d.data_dir().join("applications"),
        d.config_dir().join("mimeapps.list"),
    ))
}

#[cfg(target_os = "linux")]
fn leer_si_existe(ruta: &Path) -> Result<String> {
    match std::fs::read_to_string(ruta) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => {
            Err(e).with_context(|| t!("no se pudo leer %{ruta}", ruta = ruta.display()).to_string())
        }
    }
}

/// Un argumento para `Exec=` de un `.desktop`: entre comillas, con `"`, `` ` ``, `$` y `\`
/// escapados, y luego los `\` y `%` otra vez, porque el valor entero también se desescapa.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn exec_desktop(arg: &str) -> String {
    let mut dentro = String::new();
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            dentro.push('\\');
        }
        dentro.push(c);
    }
    format!("\"{}\"", dentro.replace('\\', "\\\\").replace('%', "%%"))
}

/// `mimeapps.list` con `x-scheme-handler/aw` apuntando a `desktop` en `[Default Applications]`
/// (o sin ella, con None). Lo demás queda igual.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn con_predeterminada(texto: &str, desktop: Option<&str>) -> String {
    const SECCION: &str = "[Default Applications]";
    let clave = format!("x-scheme-handler/{ESQUEMA}=");
    let mut lineas: Vec<String> = texto
        .lines()
        .filter(|l| !l.trim_start().starts_with(&clave))
        .map(str::to_string)
        .collect();
    if let Some(d) = desktop {
        let nueva = format!("{clave}{d}");
        match lineas.iter().position(|l| l.trim() == SECCION) {
            Some(i) => lineas.insert(i + 1, nueva),
            None => {
                if lineas.last().is_some_and(|l| !l.trim().is_empty()) {
                    lineas.push(String::new());
                }
                lineas.push(SECCION.into());
                lineas.push(nueva);
            }
        }
    }
    let mut s = lineas.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

#[cfg(windows)]
mod windows {
    use anyhow::{Result, bail};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteTreeW, RegSetKeyValueW,
    };

    const CLAVE: &str = r"Software\Classes\aw";

    fn ancho(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Pone el valor `nombre` ("" = el predeterminado) de `subclave`, creándola si falta.
    fn poner(subclave: &str, nombre: &str, valor: &str) -> Result<()> {
        let (subclave, nombre, valor) = (ancho(subclave), ancho(nombre), ancho(valor));
        let bytes = u32::try_from(valor.len() * 2)?;
        // SAFETY: las cadenas acaban en 0 y viven hasta que vuelve la llamada; `bytes` es el
        // tamaño de `valor` con su 0 final.
        let r = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                subclave.as_ptr(),
                nombre.as_ptr(),
                REG_SZ,
                valor.as_ptr().cast(),
                bytes,
            )
        };
        if r != 0 {
            bail!("RegSetKeyValueW: error {r}");
        }
        Ok(())
    }

    pub fn registrar(exe: &str) -> Result<()> {
        poner(CLAVE, "", "URL:aw")?;
        poner(CLAVE, "URL Protocol", "")?;
        // Con comillas: Windows pasa el enlace tal cual, y sin ellas un espacio en él se
        // convertiría en otro argumento.
        poner(
            &format!(r"{CLAVE}\shell\open\command"),
            "",
            &format!("\"{exe}\" abrir \"%1\""),
        )
    }

    /// La orden registrada para abrir los enlaces, si la hay.
    pub fn orden() -> Option<String> {
        use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
        let subclave = ancho(&format!(r"{CLAVE}\shell\open\command"));
        let mut buf = vec![0u16; 2048];
        let mut bytes = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: la subclave acaba en 0; el búfer mide `bytes` bytes y vive hasta que vuelve.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subclave.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if r != 0 {
            return None;
        }
        let largo = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..largo]))
    }

    pub fn quitar() -> Result<()> {
        let clave = ancho(CLAVE);
        // SAFETY: la cadena acaba en 0 y vive hasta que vuelve la llamada.
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, clave.as_ptr()) };
        // 2 = ERROR_FILE_NOT_FOUND: no estaba.
        if r != 0 && r != 2 {
            bail!("RegDeleteTreeW: error {r}");
        }
        Ok(())
    }
}

#[cfg(windows)]
fn registrar_en(exe: &Path) -> Result<()> {
    // `canonicalize` da la forma `\\?\C:\…`, que no hace falta en el registro.
    let exe = exe.to_string_lossy();
    windows::registrar(exe.strip_prefix(r"\\?\").unwrap_or(&exe))
}

#[cfg(windows)]
pub fn quitar() -> Result<()> {
    windows::quitar()
}

#[cfg(windows)]
pub fn registrado() -> Result<Option<bool>> {
    let exe = ejecutable()?;
    let exe = exe.to_string_lossy();
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe);
    Ok(Some(
        windows::orden().is_some_and(|o| o == format!("\"{exe}\" abrir \"%1\"")),
    ))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn registrar_en(_: &Path) -> Result<()> {
    anyhow::bail!(
        "{}",
        t!("los enlaces aw:// aún no funcionan en este sistema")
    )
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn quitar() -> Result<()> {
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn registrado() -> Result<Option<bool>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_con_comillas_y_escapes() {
        assert_eq!(exec_desktop("/usr/bin/aw"), "\"/usr/bin/aw\"");
        assert_eq!(
            exec_desktop("/home/a b/$x/100%/aw"),
            "\"/home/a b/\\\\$x/100%%/aw\""
        );
    }

    #[test]
    fn mimeapps_sin_tocar_lo_demas() {
        let original = "[Added Associations]\ntext/plain=gvim.desktop;\n\n[Default Applications]\nx-scheme-handler/http=firefox.desktop\nx-scheme-handler/aw=viejo.desktop\n";
        let con = con_predeterminada(original, Some("aw-enlaces.desktop"));
        assert_eq!(
            con,
            "[Added Associations]\ntext/plain=gvim.desktop;\n\n[Default Applications]\nx-scheme-handler/aw=aw-enlaces.desktop\nx-scheme-handler/http=firefox.desktop\n"
        );
        let sin = con_predeterminada(&con, None);
        assert!(!sin.contains("x-scheme-handler/aw"));
        assert!(sin.contains("x-scheme-handler/http=firefox.desktop"));
        // Sin archivo o sin la sección: se crea.
        assert_eq!(
            con_predeterminada("", Some("a.desktop")),
            "[Default Applications]\nx-scheme-handler/aw=a.desktop\n"
        );
        assert_eq!(
            con_predeterminada("[Added Associations]\n", Some("a.desktop")),
            "[Added Associations]\n\n[Default Applications]\nx-scheme-handler/aw=a.desktop\n"
        );
    }
}
