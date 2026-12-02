//! `aw configurar`: asistente para elegir dónde está la biblioteca (servidor aparte, este PC o
//! ninguna) y dejarlo escrito en la configuración, comprobando que todo responde.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::config::{self, Config, expandir};
use crate::preguntar;
use crate::qbit_local;
use crate::servidor::Servidor;

/// Unidad de systemd de usuario que mantiene `aw servidor` en marcha.
pub const UNIDAD: &str = "aw-local.service";
const QBIT_POR_DEFECTO: &str = "http://127.0.0.1:8080";

/// Lo que se escribe en la configuración.
#[derive(Debug, PartialEq)]
enum Modo {
    Servidor {
        url: String,
        token: String,
    },
    Local {
        biblioteca: String,
        /// `None` = la de por defecto.
        qbit_url: Option<String>,
        usuario: Option<String>,
        contraseña: Option<String>,
        /// `false`: qBittorrent sin interfaz web (aw solo le pasa los torrents).
        interfaz_web: bool,
    },
    Ninguno,
}

pub async fn ejecutar() -> Result<()> {
    let actual = Config::cargar()?;
    println!(
        "Configuración de aw ({})\n",
        config::ruta_config()?.display()
    );
    println!("¿Dónde está tu anime?");
    println!("  1) En otro equipo con aw-servidor");
    println!("  2) En este PC (modo local: no hace falta servidor)");
    println!("  3) En ningún sitio: solo quiero mi lista de AniList");
    let defecto = match (&actual.servidor, &actual.local) {
        (Some(_), _) => "1",
        (_, Some(_)) => "2",
        _ => "2",
    };
    let modo = loop {
        match preguntar_o(&format!("Elige [{defecto}]: "), defecto)?.as_str() {
            "1" => break configurar_servidor(&actual).await?,
            "2" => break configurar_local(&actual).await?,
            "3" => break Modo::Ninguno,
            _ => println!("Escribe 1, 2 o 3."),
        }
    };
    let local = matches!(modo, Modo::Local { .. });
    let con_interfaz_web = matches!(
        modo,
        Modo::Local {
            interfaz_web: true,
            ..
        }
    );
    config::editar(|texto| aplicar(texto, &modo))?;
    println!("\n✔ Guardado en {}", config::ruta_config()?.display());

    // Sin interfaz web no hay descargas automáticas: el servicio no aporta nada (y desde él
    // no se podría abrir qBittorrent en tu sesión gráfica).
    if con_interfaz_web {
        preguntar_servicio()?;
    } else if unidad_instalada() {
        if local {
            println!("Sin la interfaz web de qBittorrent, quito el servicio en segundo plano.");
        } else {
            println!("Ya no usas el modo local: quito el servicio en segundo plano.");
        }
        quitar_servicio()?;
    }
    Ok(())
}

async fn configurar_servidor(actual: &Config) -> Result<Modo> {
    println!("\nLa URL y el token están en /etc/aw-servidor/config.toml del servidor.");
    let (url_actual, token_actual) = actual
        .servidor
        .as_ref()
        .map(|s| (s.url.clone(), s.token.clone()))
        .unwrap_or_default();
    let url = loop {
        let pista = if url_actual.is_empty() {
            "p. ej. http://192.168.1.10:8081".to_string()
        } else {
            url_actual.clone()
        };
        let url = preguntar_o(&format!("URL del servidor [{pista}]: "), &url_actual)?;
        if !url.is_empty() {
            break normalizar_url(&url);
        }
    };
    let token = loop {
        let pista = if token_actual.is_empty() {
            ""
        } else {
            " [el guardado]"
        };
        let token = preguntar_o(&format!("Token{pista}: "), &token_actual)?;
        if !token.is_empty() {
            break token;
        }
    };
    avance("Comprobando la conexión… ");
    match Servidor::new(&url, &token)
        .estado(Duration::from_secs(5))
        .await
    {
        Ok(e) => println!(
            "✔ aw-servidor {}: {} archivos ({} sin identificar)",
            e.version, e.archivos, e.sin_identificar
        ),
        Err(e) => {
            println!("✘ {e:#}");
            if !si_no("¿Guardar de todas formas?", false)? {
                bail!("no se ha cambiado nada");
            }
        }
    }
    Ok(Modo::Servidor { url, token })
}

async fn configurar_local(actual: &Config) -> Result<Modo> {
    if cfg!(not(feature = "local")) {
        bail!("este aw se compiló sin el modo local (cargo install --path crates/aw)");
    }
    let previo = actual.local.as_ref();
    let bib_actual = previo.map_or("~/Anime".to_string(), |l| l.biblioteca.clone());
    let biblioteca = preguntar_o(
        &format!("\nCarpeta con tu anime [{bib_actual}]: "),
        &bib_actual,
    )?;
    let ruta = expandir(&biblioteca);
    if ruta.exists() && !ruta.is_dir() {
        bail!("{} no es una carpeta", ruta.display());
    }
    if !ruta.exists() {
        if !si_no(&format!("{} no existe. ¿La creo?", ruta.display()), true)? {
            bail!("no se ha cambiado nada");
        }
        std::fs::create_dir_all(&ruta)
            .with_context(|| format!("no se pudo crear {}", ruta.display()))?;
    }

    println!("\nPara descargar, aw usa tu qBittorrent a través de su interfaz web.");
    let qprevio = previo.map(|l| l.qbittorrent.clone()).unwrap_or_default();
    // Sin preguntar: la que ya hubiera, la de su configuración o la de por defecto. Otra
    // (qBittorrent en otro equipo) se pone a mano en [local.qbittorrent] url.
    let mut qbit_url = qprevio
        .url
        .or_else(|| qbit_local::buscar()?.url_interfaz_web())
        .map(|u| normalizar_url(&u))
        .unwrap_or_else(|| QBIT_POR_DEFECTO.into());
    let (mut usuario, mut contraseña) = (qprevio.usuario, qprevio.contraseña);
    let mut interfaz_web = true;
    // Solo se toca la configuración de qBittorrent si es el de este PC.
    let url_local = ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|p| qbit_url.starts_with(p));
    let se_puede_autoconfigurar = url_local && qbit_local::buscar().is_some();
    avance(&format!("Comprobando qBittorrent en {qbit_url}… "));
    match qbit_responde(&qbit_url, None).await {
        Ok(QbitAcceso::Libre) => {
            println!("✔ responde sin contraseña");
            (usuario, contraseña) = (None, None);
        }
        Ok(QbitAcceso::PideContraseña) => {
            let auto = se_puede_autoconfigurar
                && si_no("pide contraseña. ¿Hago que no la pida desde este PC?", true)?;
            match if auto {
                autoconfigurar_qbit().await?
            } else {
                None
            } {
                Some(url) => (qbit_url, usuario, contraseña) = (url, None, None),
                None => (usuario, contraseña) = pedir_credenciales_qbit(&qbit_url, usuario).await?,
            }
        }
        // La interfaz web está activada, pero qBittorrent está cerrado.
        Err(_)
            if let Some(qbit) = qbit_local::buscar().filter(|q| {
                url_local && q.url_interfaz_web().as_deref() == Some(qbit_url.as_str())
            }) =>
        {
            println!("✘ no responde: qBittorrent está cerrado");
            if si_no("¿Lo abro?", true)?
                && let Some(QbitAcceso::PideContraseña) = abrir_y_esperar(&qbit, &qbit_url).await?
            {
                (usuario, contraseña) = pedir_credenciales_qbit(&qbit_url, usuario).await?;
            }
        }
        Err(e) => {
            if url_local {
                println!("✘ no responde (está cerrado o sin la interfaz web activada)");
            } else {
                println!("✘ {e:#}");
            }
            let auto = se_puede_autoconfigurar
                && si_no(
                    "¿Activo la interfaz web de qBittorrent? (solo accesible desde este PC, sin \
                     contraseña)",
                    true,
                )?;
            if url_local && !se_puede_autoconfigurar {
                println!(
                    "  No encuentro qBittorrent en este PC; instálalo con tu gestor de paquetes."
                );
            }
            match if auto {
                autoconfigurar_qbit().await?
            } else {
                None
            } {
                Some(url) => (qbit_url, usuario, contraseña) = (url, None, None),
                // qBittorrent en este PC, pero sin interfaz web: se le pasan los torrents.
                None if url_local => {
                    interfaz_web = false;
                    (usuario, contraseña) = (None, None);
                    println!(
                        "  De acuerdo: al descargar, aw le pasará el torrent a qBittorrent \
                         (abriéndolo si hace falta).\n  Sin la interfaz web no hay descargas \
                         automáticas, lista de descargas ni organizar; para tenerlas, vuelve \
                         a ejecutar `aw configurar`."
                    );
                }
                None => println!(
                    "  Sin qBittorrent no podrás descargar, pero lo demás funciona. Puedes \
                     volver a ejecutar `aw configurar` cuando lo tengas."
                ),
            }
        }
    }

    for (programa, para) in [
        ("mpv", "reproducir"),
        ("ffprobe", "comprobar los subtítulos de lo descargado"),
    ] {
        if !existe_programa(programa) {
            println!("⚠ No encuentro `{programa}` (lo necesitas para {para}).");
        }
    }

    Ok(Modo::Local {
        biblioteca,
        qbit_url: (qbit_url != QBIT_POR_DEFECTO).then_some(qbit_url),
        usuario,
        contraseña,
        interfaz_web,
    })
}

/// Pide usuario y contraseña de la interfaz web de qBittorrent hasta que entren (si el usuario
/// se rinde, se guardan igualmente).
async fn pedir_credenciales_qbit(
    url: &str,
    usuario: Option<String>,
) -> Result<(Option<String>, Option<String>)> {
    println!("Entonces necesito el usuario y la contraseña.");
    let defecto = usuario.unwrap_or_else(|| "admin".into());
    loop {
        let u = preguntar_o(
            &format!("Usuario de la interfaz web [{defecto}]: "),
            &defecto,
        )?;
        let c = preguntar_oculto("Contraseña: ")?;
        match qbit_responde(url, Some((&u, &c))).await {
            Ok(QbitAcceso::Libre) => {
                println!("✔ sesión iniciada en qBittorrent");
                return Ok((Some(u), Some(c)));
            }
            Ok(QbitAcceso::PideContraseña) => {
                println!("✘ usuario o contraseña incorrectos");
                if !si_no("¿Probar otra vez?", true)? {
                    return Ok((Some(u), Some(c)));
                }
            }
            Err(e) => {
                println!("✘ {e:#}");
                return Ok((Some(u), Some(c)));
            }
        }
    }
}

/// Activa la interfaz web de qBittorrent en su configuración (cerrándolo antes, porque al
/// salir la sobrescribe), lo abre y espera a que responda. Devuelve su URL.
async fn autoconfigurar_qbit() -> Result<Option<String>> {
    let Some(qbit) = qbit_local::buscar() else {
        return Ok(None);
    };
    if qbit_local::en_marcha() {
        println!(
            "qBittorrent está abierto y, al cerrarse, sobrescribiría el cambio. Ciérralo del todo \
             (Archivo → Salir, no solo la ventana)."
        );
        while qbit_local::en_marcha() {
            let r = preguntar("Pulsa Intro cuando esté cerrado (o «c» para cancelar): ")?;
            if r.eq_ignore_ascii_case("c") {
                return Ok(None);
            }
        }
    }
    let url = qbit.activar_interfaz_web()?;
    println!("✔ Interfaz web activada en {}", qbit.conf.display());
    if let Some(QbitAcceso::PideContraseña) = abrir_y_esperar(&qbit, &url).await? {
        println!("  Revisa Herramientas → Opciones → Interfaz web de qBittorrent.");
    }
    Ok(Some(url))
}

/// Abre qBittorrent y espera (hasta 20 s) a que responda su interfaz web en `url`.
async fn abrir_y_esperar(qbit: &qbit_local::Instalacion, url: &str) -> Result<Option<QbitAcceso>> {
    qbit.abrir()?;
    avance("Abriendo qBittorrent… ");
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        match qbit_responde(url, None).await {
            Ok(QbitAcceso::Libre) => {
                println!("✔ responde en {url}");
                return Ok(Some(QbitAcceso::Libre));
            }
            Ok(QbitAcceso::PideContraseña) => {
                println!("✘ pide contraseña");
                return Ok(Some(QbitAcceso::PideContraseña));
            }
            Err(_) => {}
        }
    }
    println!("aún no responde (¿está pidiendo algo en su ventana?). Cuando arranque, aw lo usará.");
    Ok(None)
}

enum QbitAcceso {
    Libre,
    PideContraseña,
}

/// ¿Responde qBittorrent en `url`? Con credenciales, prueba a iniciar sesión.
async fn qbit_responde(url: &str, credenciales: Option<(&str, &str)>) -> Result<QbitAcceso> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        // qBittorrent rechaza (403) peticiones cuyo Referer/Origin no coincide con su host.
        .default_headers(
            [(reqwest::header::REFERER, url.parse()?)]
                .into_iter()
                .collect(),
        )
        .build()?;
    let base = url.trim_end_matches('/');
    let resp = match credenciales {
        None => http.get(format!("{base}/api/v2/app/version")).send().await,
        Some((u, c)) => {
            http.post(format!("{base}/api/v2/auth/login"))
                .form(&[("username", u), ("password", c)])
                .send()
                .await
        }
    }
    .with_context(|| format!("no se puede conectar con qBittorrent en {base}"))?;
    let estado = resp.status();
    let cuerpo = resp.text().await.unwrap_or_default();
    match (credenciales, estado.as_u16()) {
        (None, 200) => Ok(QbitAcceso::Libre),
        (None, 401 | 403) => Ok(QbitAcceso::PideContraseña),
        (Some(_), 200) if cuerpo.trim() == "Ok." => Ok(QbitAcceso::Libre),
        (Some(_), 200 | 401) => Ok(QbitAcceso::PideContraseña),
        (Some(_), 403) => bail!("qBittorrent ha bloqueado la IP por demasiados intentos fallidos"),
        _ => bail!("qBittorrent respondió {estado}"),
    }
}

fn existe_programa(programa: &str) -> bool {
    Command::new(programa)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Añade `http://` si falta y quita la barra final.
fn normalizar_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.contains("://") {
        url.to_string()
    } else {
        format!("http://{url}")
    }
}

/// Escribe `modo` en el texto de la configuración, sin tocar las demás secciones.
fn aplicar(texto: &str, modo: &Modo) -> Result<String> {
    let mut doc: DocumentMut = texto.parse()?;
    match modo {
        Modo::Servidor { url, token } => {
            doc.remove("local");
            let t = tabla(&mut doc, "servidor")?;
            t.insert("url", value(url));
            t.insert("token", value(token));
        }
        Modo::Local {
            biblioteca,
            qbit_url,
            usuario,
            contraseña,
            interfaz_web,
        } => {
            doc.remove("servidor");
            let t = tabla(&mut doc, "local")?;
            t.insert("biblioteca", value(biblioteca));
            let q = t
                .entry("qbittorrent")
                .or_insert_with(|| {
                    let mut t = Table::new();
                    t.set_implicit(true);
                    Item::Table(t)
                })
                .as_table_mut()
                .context("«local.qbittorrent» no es una tabla")?;
            for (clave, v) in [
                ("url", qbit_url),
                ("usuario", usuario),
                ("contraseña", contraseña),
            ] {
                match v {
                    Some(v) => {
                        q.insert(clave, value(v));
                    }
                    None => {
                        q.remove(clave);
                    }
                }
            }
            if *interfaz_web {
                q.remove("interfaz_web");
            } else {
                q.insert("interfaz_web", value(false));
            }
            if q.is_empty() {
                t.remove("qbittorrent");
            }
        }
        Modo::Ninguno => {
            doc.remove("servidor");
            doc.remove("local");
        }
    }
    Ok(doc.to_string())
}

fn tabla<'a>(doc: &'a mut DocumentMut, nombre: &str) -> Result<&'a mut Table> {
    doc.entry(nombre)
        .or_insert_with(toml_edit::table)
        .as_table_mut()
        .with_context(|| format!("«{nombre}» no es una tabla"))
}

/// Texto sin salto de línea, visible antes de una espera.
fn avance(texto: &str) {
    use std::io::Write;
    print!("{texto}");
    let _ = std::io::stdout().flush();
}

/// Como `preguntar`, sin mostrar lo que se escribe (si hay terminal).
fn preguntar_oculto(texto: &str) -> Result<String> {
    let eco = |activar: bool| {
        Command::new("stty")
            .arg(if activar { "echo" } else { "-echo" })
            .stdin(Stdio::inherit())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let oculto = eco(false);
    let r = preguntar(texto);
    if oculto {
        eco(true);
        println!();
    }
    r
}

fn preguntar_o(texto: &str, defecto: &str) -> Result<String> {
    let r = preguntar(texto)?;
    Ok(if r.is_empty() { defecto.to_string() } else { r })
}

fn si_no(texto: &str, defecto: bool) -> Result<bool> {
    let opciones = if defecto { "[S/n]" } else { "[s/N]" };
    loop {
        match preguntar(&format!("{texto} {opciones} "))?
            .to_lowercase()
            .as_str()
        {
            "" => return Ok(defecto),
            "s" | "si" | "sí" | "y" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => {}
        }
    }
}

// --- Servicio en segundo plano (systemd de usuario) ---

fn ruta_unidad() -> Result<PathBuf> {
    let base =
        directories::BaseDirs::new().context("no se pudo determinar el directorio personal")?;
    Ok(base.config_dir().join("systemd/user").join(UNIDAD))
}

fn unidad_instalada() -> bool {
    ruta_unidad().is_ok_and(|r| r.exists())
}

fn hay_systemd() -> bool {
    Command::new("systemctl")
        .args(["--user", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn preguntar_servicio() -> Result<()> {
    if !hay_systemd() {
        println!(
            "\nSin systemd, el servidor local funciona mientras aw está abierto. Para dejarlo \
             en marcha, ejecuta `aw servidor` en segundo plano."
        );
        return Ok(());
    }
    println!(
        "\nEl servidor local funciona mientras aw está abierto. Si lo dejas en segundo plano, \
         también\nvigila la carpeta y hace las descargas automáticas con aw cerrado."
    );
    if si_no(
        "¿Dejarlo siempre en marcha (servicio de usuario de systemd)?",
        unidad_instalada(),
    )? {
        instalar_servicio()
    } else if unidad_instalada() {
        quitar_servicio()
    } else {
        Ok(())
    }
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

fn instalar_servicio() -> Result<()> {
    let exe = std::env::current_exe().context("no se pudo saber la ruta de aw")?;
    if exe.components().any(|c| c.as_os_str() == "target") {
        println!(
            "⚠ Estás usando aw desde la carpeta de compilación ({}). El servicio apuntará ahí;\n  \
             mejor instálalo con `cargo install --path crates/aw` y vuelve a ejecutar \
             `aw configurar`.",
            exe.display()
        );
    }
    let ruta = ruta_unidad()?;
    config::escribir(&ruta, texto_unidad(&exe).as_bytes(), false)?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", UNIDAD])?;
    // restart y no start: si ya estaba en marcha, que lea la configuración nueva.
    systemctl(&["restart", UNIDAD])?;
    println!(
        "✔ Servicio {UNIDAD} activado (arranca al iniciar sesión).\n  \
         Ver qué hace: journalctl --user -u {UNIDAD} -f"
    );
    Ok(())
}

fn quitar_servicio() -> Result<()> {
    systemctl(&["disable", "--now", UNIDAD])?;
    let ruta = ruta_unidad()?;
    match std::fs::remove_file(&ruta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).with_context(|| format!("no se pudo borrar {}", ruta.display()));
        }
        _ => {}
    }
    systemctl(&["daemon-reload"])?;
    println!("✔ Servicio {UNIDAD} quitado.");
    Ok(())
}

fn systemctl(args: &[&str]) -> Result<()> {
    let estado = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .status()
        .context("no se pudo ejecutar systemctl")?;
    if !estado.success() {
        bail!("`systemctl --user {}` falló ({estado})", args.join(" "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = "# mi config\n[anilist]\nclient_id = \"1\"\n\n\
        [servidor] # casa\nurl = \"http://x:8081\"\ntoken = \"t\"\n\n\
        [descargas]\nresolucion = \"1080p\"\n";

    fn local(qbit_url: Option<&str>, usuario: Option<&str>) -> Modo {
        Modo::Local {
            biblioteca: "~/Anime".into(),
            qbit_url: qbit_url.map(Into::into),
            usuario: usuario.map(Into::into),
            contraseña: usuario.map(|_| "secreta".into()),
            interfaz_web: true,
        }
    }

    #[test]
    fn sin_interfaz_web() {
        let modo = |interfaz_web| Modo::Local {
            biblioteca: "~/Anime".into(),
            qbit_url: None,
            usuario: None,
            contraseña: None,
            interfaz_web,
        };
        let sin = aplicar(ORIGINAL, &modo(false)).unwrap();
        let c: Config = toml::from_str(&sin).unwrap();
        assert_eq!(c.local.unwrap().qbittorrent.interfaz_web, Some(false));
        let con = aplicar(&sin, &modo(true)).unwrap();
        assert!(
            !con.contains("interfaz_web") && !con.contains("[local.qbittorrent]"),
            "{con}"
        );
    }

    #[test]
    fn pasa_de_servidor_a_local_sin_tocar_lo_demas() {
        let nuevo = aplicar(ORIGINAL, &local(None, Some("admin"))).unwrap();
        assert!(nuevo.starts_with("# mi config\n[anilist]"), "{nuevo}");
        let c: Config = toml::from_str(&nuevo).unwrap();
        assert!(c.servidor.is_none());
        assert_eq!(c.anilist.client_id.as_deref(), Some("1"));
        assert_eq!(c.descargas.resolucion.as_deref(), Some("1080p"));
        let l = c.local.unwrap();
        assert_eq!(l.biblioteca, "~/Anime");
        assert_eq!(l.qbittorrent.url, None);
        assert_eq!(l.qbittorrent.usuario.as_deref(), Some("admin"));
        assert_eq!(l.qbittorrent.contraseña.as_deref(), Some("secreta"));
    }

    #[test]
    fn local_conserva_bd_y_carpeta_y_quita_credenciales() {
        let antes = "[local]\nbiblioteca = \"/a\"\nbd = \"/b.db\"\n\n[local.qbittorrent]\n\
                     usuario = \"u\"\n\"contraseña\" = \"c\"\ncarpeta = \"/d\"\n";
        let nuevo = aplicar(antes, &local(Some("http://q:1"), None)).unwrap();
        let l = toml::from_str::<Config>(&nuevo).unwrap().local.unwrap();
        assert_eq!(l.biblioteca, "~/Anime");
        assert_eq!(l.bd.as_deref(), Some("/b.db"));
        assert_eq!(l.qbittorrent.carpeta.as_deref(), Some("/d"));
        assert_eq!(l.qbittorrent.url.as_deref(), Some("http://q:1"));
        assert_eq!(l.qbittorrent.usuario, None);
        assert_eq!(l.qbittorrent.contraseña, None);
        // Sin nada que guardar en qbittorrent, no queda una sección vacía.
        let nuevo = aplicar("", &local(None, None)).unwrap();
        assert!(!nuevo.contains("qbittorrent"), "{nuevo}");
    }

    #[test]
    fn servidor_y_ninguno() {
        let nuevo = aplicar(
            "[local]\nbiblioteca = \"/a\"\n",
            &Modo::Servidor {
                url: "http://s:8081".into(),
                token: "tok".into(),
            },
        )
        .unwrap();
        let c: Config = toml::from_str(&nuevo).unwrap();
        assert!(c.local.is_none());
        assert_eq!(c.servidor.unwrap().token, "tok");
        let nuevo = aplicar(ORIGINAL, &Modo::Ninguno).unwrap();
        let c: Config = toml::from_str(&nuevo).unwrap();
        assert!(c.servidor.is_none() && c.local.is_none());
        assert_eq!(c.anilist.client_id.as_deref(), Some("1"));
    }

    #[test]
    fn urls() {
        assert_eq!(normalizar_url(" 10.8.0.1:8081/ "), "http://10.8.0.1:8081");
        assert_eq!(normalizar_url("https://x"), "https://x");
    }

    #[test]
    fn unidad_con_ruta_entre_comillas() {
        let t = texto_unidad(std::path::Path::new("/home/a b/.cargo/bin/aw"));
        assert!(
            t.contains("ExecStart=\"/home/a b/.cargo/bin/aw\" servidor\n"),
            "{t}"
        );
    }
}
