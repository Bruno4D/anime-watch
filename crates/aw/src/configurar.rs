//! `aw configurar`: asistente para elegir dónde está la biblioteca (servidor aparte, este PC o
//! ninguna) y dejarlo escrito en la configuración, comprobando que todo responde.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use aw_comun::qbittorrent::Acceso;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::config::{self, Config, expandir};
use crate::preguntar;
use crate::qbit_local;
use crate::servicio;
use crate::servidor::Servidor;
use crate::textos::plural;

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
        "{}",
        t!(
            "Configuración de aw (%{ruta_config})\n",
            ruta_config = config::ruta_config()?.display()
        )
    );
    println!("{}", t!("¿Dónde está tu anime?"));
    println!("{}", t!("  1) En otro equipo, con `aw servidor`"));
    println!(
        "{}",
        t!("  2) En este PC (modo local: no hace falta servidor)")
    );
    println!(
        "{}",
        t!("  3) En ningún sitio: solo quiero mi lista de AniList")
    );
    let defecto = match (&actual.servidor, &actual.local) {
        (Some(_), _) => "1",
        (_, Some(_)) => "2",
        _ => "2",
    };
    let modo = loop {
        let pregunta = t!("Elige [%{defecto}]: ", defecto = defecto);
        match preguntar_o(&pregunta, defecto)?.as_str() {
            "1" => break configurar_servidor(&actual).await?,
            "2" => break configurar_local(&actual).await?,
            "3" => break Modo::Ninguno,
            _ => println!("{}", t!("Escribe 1, 2 o 3.")),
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
    println!(
        "{}",
        t!(
            "\n✔ Guardado en %{ruta_config}",
            ruta_config = config::ruta_config()?.display()
        )
    );

    if let Modo::Servidor { url, token } = &modo
        && let Some(sesion) = crate::config::Sesion::cargar()?
    {
        ofrecer_sesion(&Servidor::new(url, token), &sesion.token).await?;
    }
    if !matches!(modo, Modo::Ninguno)
        && cfg!(any(target_os = "linux", windows))
        && si_no(
            &t!("¿Abrir con este aw los episodios que pulses en la web (enlaces aw://)?"),
            true,
        )?
    {
        registrar_enlaces();
    }

    // Sin interfaz web no hay descargas automáticas: el servicio no aporta nada (y desde él
    // no se podría abrir qBittorrent en tu sesión gráfica).
    if con_interfaz_web {
        preguntar_servicio()?;
    } else if servicio::instalado() {
        if local {
            println!(
                "{}",
                t!("Sin la interfaz web de qBittorrent, quito el servicio en segundo plano.")
            );
        } else {
            println!(
                "{}",
                t!("Ya no usas el modo local: quito el servicio en segundo plano.")
            );
        }
        servicio::quitar()?;
    }
    Ok(())
}

/// `aw vincular` (y el doble clic en aw.exe sin configurar): conecta este equipo con el
/// servidor con un código, y deja listos los enlaces `aw://` de la web.
pub async fn vincular() -> Result<()> {
    println!("{}", t!("Conectar este equipo con tu servidor de aw"));
    let actual = Config::cargar()?;
    let modo = configurar_servidor(&actual).await?;
    config::editar(|texto| aplicar(texto, &modo))?;
    println!(
        "{}",
        t!(
            "\n✔ Guardado en %{ruta_config}",
            ruta_config = config::ruta_config()?.display()
        )
    );
    registrar_enlaces();
    if !existe_programa(&actual.reproductor.programa) {
        println!(
            "{}",
            t!(
                "✘ No encuentro el reproductor (%{mpv}): instala mpv (en Windows, `scoop install mpv`) o elige otro en `[reproductor] programa`.",
                mpv = actual.reproductor.programa
            )
        );
    }
    Ok(())
}

fn registrar_enlaces() {
    match crate::enlaces::registrar() {
        Ok(()) => println!(
            "{}",
            t!("✔ Los enlaces aw:// de la web abrirán los episodios con este aw.")
        ),
        Err(e) => println!("✘ {e:#}"),
    }
}

/// Si el servidor aún no tiene tu sesión de AniList, ofrece dársela: con ella anota lo que
/// veas desde la web o desde otros equipos.
pub async fn ofrecer_sesion(servidor: &Servidor, token_anilist: &str) -> Result<()> {
    match servidor.sesion_anilist().await {
        Ok(None) => {}
        // Ya tiene una, o no se sabe (servidor antiguo o sin conexión): no preguntar.
        Ok(Some(_)) | Err(_) => return Ok(()),
    }
    if !si_no(
        &t!(
            "¿Usar tu sesión de AniList también en el servidor, para anotar lo que veas desde la web u otros equipos?"
        ),
        true,
    )? {
        return Ok(());
    }
    match servidor.guardar_sesion_anilist(token_anilist).await {
        Ok(s) => println!(
            "{}",
            t!(
                "✔ El servidor usará la sesión de %{usuario}",
                usuario = s.usuario
            )
        ),
        Err(e) => println!("✘ {e:#}"),
    }
    Ok(())
}

async fn configurar_servidor(actual: &Config) -> Result<Modo> {
    println!(
        "{}",
        t!(
            "\nPara conectar este equipo, pide un código de vinculación en uno que ya esté conectado \
            (`aw dispositivos codigo`). También vale el token de /etc/aw-servidor/config.toml."
        )
    );
    let (url_actual, token_actual) = actual
        .servidor
        .as_ref()
        .map(|s| (s.url.clone(), s.token.clone()))
        .unwrap_or_default();
    let url = loop {
        let pista = if url_actual.is_empty() {
            t!("p. ej. %{url}", url = "http://192.168.1.10:8081").into_owned()
        } else {
            url_actual.clone()
        };
        let url = preguntar_o(
            t!("URL del servidor [%{pista}]: ", pista = pista).as_ref(),
            &url_actual,
        )?;
        if !url.is_empty() {
            break normalizar_url(&url);
        }
    };
    let token = loop {
        let pista = if token_actual.is_empty() {
            "".into()
        } else {
            t!(" [el guardado]")
        };
        let escrito = preguntar_o(
            &t!("Código de vinculación o token%{pista}: ", pista = pista),
            &token_actual,
        )?;
        if escrito.is_empty() {
            continue;
        }
        if !crate::servidor::es_codigo_vinculacion(&escrito) {
            break escrito;
        }
        avance(&t!("Vinculando… "));
        match Servidor::vincular_dispositivo(&url, &escrito, &crate::servidor::nombre_equipo())
            .await
        {
            Ok(v) => {
                println!("✔");
                break v.token;
            }
            Err(e) => println!("✘ {e:#}"),
        }
    };
    avance(&t!("Comprobando la conexión… "));
    match Servidor::new(&url, &token)
        .estado(Duration::from_secs(5))
        .await
    {
        Ok(e) => println!(
            "{}",
            plural!(
                "✔ Servidor %{version}: %{archivos} archivo(s) (%{sin_identificar} sin identificar)",
                version = e.version,
                archivos = e.archivos,
                sin_identificar = e.sin_identificar
            )
        ),
        Err(e) => {
            println!("✘ {e:#}");
            if !si_no(&t!("¿Guardar de todas formas?"), false)? {
                bail!("{}", t!("no se ha cambiado nada"));
            }
        }
    }
    Ok(Modo::Servidor { url, token })
}

async fn configurar_local(actual: &Config) -> Result<Modo> {
    let previo = actual.local.as_ref();
    let bib_actual = previo.map_or("~/Anime".to_string(), |l| l.biblioteca.clone());
    let biblioteca = preguntar_o(
        t!(
            "\nCarpeta con tu anime [%{bib_actual}]: ",
            bib_actual = bib_actual
        )
        .as_ref(),
        &bib_actual,
    )?;
    let ruta = expandir(&biblioteca);
    if ruta.exists() && !ruta.is_dir() {
        bail!("{}", t!("%{ruta} no es una carpeta", ruta = ruta.display()));
    }
    if !ruta.exists() {
        if !si_no(
            t!("%{ruta} no existe. ¿La creo?", ruta = ruta.display()).as_ref(),
            true,
        )? {
            bail!("{}", t!("no se ha cambiado nada"));
        }
        std::fs::create_dir_all(&ruta)
            .with_context(|| t!("no se pudo crear %{ruta}", ruta = ruta.display()).to_string())?;
    }

    println!(
        "{}",
        t!("\nPara descargar, aw usa tu qBittorrent a través de su interfaz web.")
    );
    let qprevio = previo.map(|l| l.qbittorrent.clone()).unwrap_or_default();
    // Sin preguntar: la que ya hubiera, la de su configuración o la de por defecto. Otra
    // (qBittorrent en otro equipo) se pone a mano en [local.qbittorrent] url.
    let mut qbit_url = qprevio
        .url
        .or_else(|| Some(qbit_local::buscar()?.interfaz_web()?.url))
        .map(|u| normalizar_url(&u))
        .unwrap_or_else(|| QBIT_POR_DEFECTO.into());
    let (mut usuario, mut contraseña) = (qprevio.usuario, qprevio.contraseña);
    let mut interfaz_web = true;
    // Solo se toca la configuración de qBittorrent si es el de este PC.
    let url_local = ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|p| qbit_url.starts_with(p));
    let se_puede_autoconfigurar = url_local && qbit_local::buscar().is_some();
    avance(
        t!(
            "Comprobando qBittorrent en %{qbit_url}… ",
            qbit_url = qbit_url
        )
        .as_ref(),
    );
    match qbit_responde(&qbit_url, None).await {
        Ok(QbitAcceso::Libre) => {
            println!("{}", t!("✔ responde sin contraseña"));
            (usuario, contraseña) = (None, None);
        }
        Ok(QbitAcceso::PideContraseña) => {
            let auto = se_puede_autoconfigurar
                && si_no(
                    &t!("pide contraseña. ¿Hago que no la pida desde este PC?"),
                    true,
                )?;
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
                url_local
                    && !qbit_local::en_marcha()
                    && q.interfaz_web()
                        .is_some_and(|i| i.con_contraseña && i.url == qbit_url)
            }) =>
        {
            println!("{}", t!("✘ no responde: qBittorrent está cerrado"));
            if si_no(&t!("¿Lo abro?"), true)?
                && let Some(QbitAcceso::PideContraseña) = abrir_y_esperar(&qbit, &qbit_url).await?
            {
                (usuario, contraseña) = pedir_credenciales_qbit(&qbit_url, usuario).await?;
            }
        }
        Err(e) => {
            if url_local {
                println!(
                    "{}",
                    t!("✘ no responde (está cerrado o sin la interfaz web activada)")
                );
            } else {
                println!("✘ {e:#}");
            }
            let auto = se_puede_autoconfigurar
                && si_no(
                    &t!(
                        "¿Activo la interfaz web de qBittorrent? (solo accesible desde este PC, sin \
                         contraseña)"
                    ),
                    true,
                )?;
            if url_local && !se_puede_autoconfigurar {
                println!(
                    "{}",
                    t!(
                        "  No encuentro qBittorrent en este PC; instálalo con tu gestor de paquetes."
                    )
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
                        "{}",
                        t!(
                            "  De acuerdo: al descargar, aw le pasará el torrent a qBittorrent \
                         (abriéndolo si hace falta).\n  Sin la interfaz web no hay descargas \
                         automáticas, lista de descargas ni organizar; para tenerlas, vuelve \
                         a ejecutar `aw configurar`."
                        )
                    );
                }
                None => println!(
                    "{}",
                    t!(
                        "  Sin qBittorrent no podrás descargar, pero lo demás funciona. Puedes \
                     volver a ejecutar `aw configurar` cuando lo tengas."
                    )
                ),
            }
        }
    }

    for (programa, para) in [
        (actual.reproductor.programa.as_str(), t!("reproducir")),
        ("ffprobe", t!("comprobar los subtítulos de lo descargado")),
    ] {
        if !existe_programa(programa) {
            println!(
                "{}",
                t!(
                    "⚠ No encuentro `%{programa}` (lo necesitas para %{para}).",
                    programa = programa,
                    para = para
                )
            );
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
    println!("{}", t!("Entonces necesito el usuario y la contraseña."));
    let defecto = usuario.unwrap_or_else(|| "admin".into());
    loop {
        let u = preguntar_o(
            t!(
                "Usuario de la interfaz web [%{defecto}]: ",
                defecto = defecto
            )
            .as_ref(),
            &defecto,
        )?;
        let c = preguntar_oculto(&t!("Contraseña: "))?;
        match qbit_responde(url, Some((&u, &c))).await {
            Ok(QbitAcceso::Libre) => {
                println!("{}", t!("✔ sesión iniciada en qBittorrent"));
                return Ok((Some(u), Some(c)));
            }
            Ok(QbitAcceso::PideContraseña) => {
                println!("{}", t!("✘ usuario o contraseña incorrectos"));
                if !si_no(&t!("¿Probar otra vez?"), true)? {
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
            "{}",
            t!(
                "qBittorrent está abierto y, al cerrarse, sobrescribiría el cambio. Ciérralo del todo \
             (Archivo → Salir, no solo la ventana)."
            )
        );
        while qbit_local::en_marcha() {
            let r = preguntar(&t!(
                "Pulsa Intro cuando esté cerrado (o «c» para cancelar): "
            ))?;
            if r.eq_ignore_ascii_case("c") {
                return Ok(None);
            }
        }
    }
    let url = qbit.activar_interfaz_web()?;
    println!(
        "{}",
        t!(
            "✔ Interfaz web activada en %{conf}",
            conf = qbit.conf.display()
        )
    );
    if let Some(QbitAcceso::PideContraseña) = abrir_y_esperar(&qbit, &url).await? {
        println!(
            "{}",
            t!("  Revisa Herramientas → Opciones → Interfaz web de qBittorrent.")
        );
    }
    Ok(Some(url))
}

/// Abre qBittorrent y espera (hasta 20 s) a que responda su interfaz web en `url`.
async fn abrir_y_esperar(qbit: &qbit_local::Instalacion, url: &str) -> Result<Option<QbitAcceso>> {
    qbit.abrir()?;
    avance(&t!("Abriendo qBittorrent… "));
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        match qbit_responde(url, None).await {
            Ok(QbitAcceso::Libre) => {
                println!("{}", t!("✔ responde en %{url}", url = url));
                return Ok(Some(QbitAcceso::Libre));
            }
            Ok(QbitAcceso::PideContraseña) => {
                println!("{}", t!("✘ pide contraseña"));
                return Ok(Some(QbitAcceso::PideContraseña));
            }
            Err(_) => {}
        }
    }
    println!(
        "{}",
        t!("aún no responde (¿está pidiendo algo en su ventana?). Cuando arranque, aw lo usará.")
    );
    Ok(None)
}

enum QbitAcceso {
    Libre,
    PideContraseña,
}

/// ¿Responde qBittorrent en `url`? Con credenciales, prueba a iniciar sesión.
async fn qbit_responde(url: &str, credenciales: Option<(&str, &str)>) -> Result<QbitAcceso> {
    let http = aw_comun::red::cliente()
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
    .with_context(|| {
        t!(
            "no se puede conectar con qBittorrent en %{base}",
            base = base
        )
        .to_string()
    })?;
    let estado = resp.status();
    let cuerpo = resp.text().await.unwrap_or_default();
    let acceso = match credenciales {
        Some(_) => Acceso::de(estado.as_u16(), &cuerpo),
        None => match estado.as_u16() {
            200 => Some(Acceso::Dentro),
            401 | 403 => Some(Acceso::Rechazado),
            _ => None,
        },
    };
    match acceso {
        Some(Acceso::Dentro) => Ok(QbitAcceso::Libre),
        Some(Acceso::Rechazado) => Ok(QbitAcceso::PideContraseña),
        Some(Acceso::Bloqueado) => bail!(
            "{}",
            t!("qBittorrent ha bloqueado la IP por demasiados intentos fallidos")
        ),
        None => bail!("{}", t!("qBittorrent respondió %{estado}", estado = estado)),
    }
}

/// ¿Está ese programa (una ruta, o un nombre que se busca en el PATH)? Sin ejecutarlo: algunos
/// reproductores abrirían su ventana con `--version`.
pub fn existe_programa(programa: &str) -> bool {
    let ruta = std::path::Path::new(programa);
    if ruta.components().count() > 1 {
        return ruta.is_file();
    }
    // En Windows, «mpv» puede ser mpv.exe, mpv.com, mpv.bat…
    let extensiones: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .map(str::to_string)
            .chain([String::new()])
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            extensiones
                .iter()
                .any(|ext| dir.join(format!("{programa}{ext}")).is_file())
        })
    })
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
                .context(t!("«local.qbittorrent» no es una tabla"))?;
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
        .with_context(|| t!("«%{nombre}» no es una tabla", nombre = nombre).to_string())
}

/// Texto sin salto de línea, visible antes de una espera.
fn avance(texto: &str) {
    use std::io::Write;
    print!("{texto}");
    let _ = std::io::stdout().flush();
}

/// Como `preguntar`, sin mostrar lo que se escribe (si hay terminal).
fn preguntar_oculto(texto: &str) -> Result<String> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    use crossterm::terminal;
    use std::io::{IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        return preguntar(texto);
    }
    print!("{texto}");
    std::io::stdout().flush()?;
    terminal::enable_raw_mode()?;
    let leer = || -> Result<Option<String>> {
        let mut linea = String::new();
        loop {
            let Event::Key(t) = event::read()? else {
                continue;
            };
            if t.kind == KeyEventKind::Release {
                continue;
            }
            match t.code {
                KeyCode::Enter => return Ok(Some(linea)),
                KeyCode::Char('c') if t.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(None);
                }
                KeyCode::Backspace => {
                    linea.pop();
                }
                KeyCode::Char(c) => linea.push(c),
                _ => {}
            }
        }
    };
    let r = leer();
    terminal::disable_raw_mode()?;
    println!();
    match r? {
        Some(linea) => Ok(linea),
        None => bail!("{}", t!("cancelado")),
    }
}

fn preguntar_o(texto: &str, defecto: &str) -> Result<String> {
    let r = preguntar(texto)?;
    Ok(if r.is_empty() { defecto.to_string() } else { r })
}

fn si_no(texto: &str, defecto: bool) -> Result<bool> {
    let opciones = if defecto { t!("[S/n]") } else { t!("[s/N]") };
    loop {
        match preguntar(&format!("{texto} {opciones} "))?
            .to_lowercase()
            .as_str()
        {
            "" => return Ok(defecto),
            "s" | "si" | "sí" | "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => {}
        }
    }
}

// --- Servicio en segundo plano (systemd de usuario) ---

fn preguntar_servicio() -> Result<()> {
    if !servicio::disponible() {
        println!(
            "{}",
            t!(
                "\nEl servidor local funciona mientras aw está abierto. Para dejarlo en marcha \
             (vigilar la carpeta y las descargas automáticas con aw cerrado), ejecuta \
             `aw servidor` en segundo plano."
            )
        );
        return Ok(());
    }
    println!(
        "{}",
        t!(
            "\nEl servidor local funciona mientras aw está abierto. Si lo dejas en segundo plano, \
         también\nvigila la carpeta y hace las descargas automáticas con aw cerrado."
        )
    );
    if si_no(
        t!(
            "¿Dejarlo siempre en marcha (%{nombre})?",
            nombre = servicio::nombre()
        )
        .as_ref(),
        servicio::instalado(),
    )? {
        servicio::instalar()
    } else if servicio::instalado() {
        servicio::quitar()
    } else {
        Ok(())
    }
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
    fn busca_programas_sin_ejecutarlos() {
        assert!(existe_programa(if cfg!(windows) { "cmd" } else { "sh" }));
        assert!(!existe_programa("aw-programa-que-no-existe"));
        assert!(!existe_programa("/no/existe/mpv"));
        let yo = std::env::current_exe().unwrap();
        assert!(existe_programa(yo.to_str().unwrap()));
    }

    #[test]
    fn urls() {
        assert_eq!(normalizar_url(" 10.8.0.1:8081/ "), "http://10.8.0.1:8081");
        assert_eq!(normalizar_url("https://x"), "https://x");
    }
}
