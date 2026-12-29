// Textos traducibles: `t!("texto en español")`. El español es la clave; las traducciones están
// en `locales/<idioma>.toml`. Si falta una, se ve el español.
#[macro_use]
extern crate rust_i18n;
i18n!("locales", fallback = "es");

mod abrir;
mod calendario;
mod config;
mod configurar;
mod consola;
mod diagnostico;
mod enlaces;
mod entradas;
mod idioma;
mod local;
mod posiciones;
mod qbit_local;
mod reproductor;
mod servicio;
mod servidor;
mod sincro;
mod textos;
mod tui;
mod web;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use aw_comun::anilist::{self, Cliente, Estado};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};

use config::{Config, Sesion};

/// aw: sincroniza tu anime con AniList.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    orden: Option<Orden>,
}

#[derive(Subcommand)]
enum Orden {
    /// Elige dónde está tu anime (servidor aparte o este PC) y lo comprueba.
    Configurar,
    /// Inicia sesión en AniList.
    Login,
    /// Cierra la sesión (borra el token guardado).
    Logout,
    /// Muestra tu lista por la terminal.
    Lista {
        /// viendo (por defecto), pendiente, completado, en pausa, abandonado o reviendo
        #[arg(short, long, default_value = "viendo", hide_default_value = true)]
        estado: String,
    },
    /// Cambia el progreso de un anime: `aw progreso frieren +1` o `aw progreso frieren 12`.
    Progreso {
        /// Parte del título o id de AniList.
        anime: String,
        /// Número de episodio, o +N / -N relativo.
        #[arg(allow_hyphen_values = true)]
        episodio: String,
    },
    /// Conecta este equipo con tu servidor con un código de vinculación y prepara los
    /// enlaces `aw://` de la web.
    Vincular,
    /// Abre la web del servidor en el navegador, ya dentro.
    Web,
    /// Comprueba que todo está listo (AniList, servidor, reproductor, enlaces) y dice cómo
    /// arreglar lo que falle.
    #[command(display_order = 100)]
    Diagnostico,
    /// Reproduce un episodio desde un enlace `aw://ver/<anime>/<episodio>` (lo usa el
    /// navegador, no hace falta escribirla).
    #[command(hide = true)]
    Abrir { enlace: String },
    /// Hace que los enlaces `aw://` de la web abran los episodios con este aw.
    Enlaces {
        #[command(subcommand)]
        orden: Option<OrdenEnlaces>,
    },
    /// Dispositivos vinculados al servidor: los lista, crea un código para vincular otro o
    /// quita uno.
    Dispositivos {
        #[command(subcommand)]
        orden: Option<OrdenDispositivos>,
    },
    /// Sirve la biblioteca sin interfaz: como servidor aparte con `--config`, o el del modo
    /// local (`[local]`) para dejarlo en segundo plano.
    #[command(display_order = 101)]
    Servidor {
        /// Configuración del servidor aparte (p. ej. `/etc/aw-servidor/config.toml`).
        #[arg(short, long)]
        config: Option<PathBuf>,
        #[command(subcommand)]
        orden: Option<OrdenServidor>,
    },
}

#[derive(Subcommand)]
enum OrdenEnlaces {
    /// Deja de abrir los enlaces `aw://` con este aw.
    Quitar,
}

#[derive(Subcommand)]
enum OrdenDispositivos {
    /// Crea un código para vincular otro dispositivo (vale 10 minutos y una sola vez).
    Codigo,
    /// Quita un dispositivo: su token deja de valer.
    Quitar {
        /// Su número en la lista (`aw dispositivos`).
        id: u64,
    },
}

#[derive(Subcommand)]
enum OrdenServidor {
    /// Genera un token aleatorio para la configuración del servidor.
    Token,
    /// Escanea la biblioteca una vez, muestra cómo ha identificado cada archivo y sale
    /// (necesita `--config`).
    Escanear,
}

/// La ayuda, en el idioma de aw: lo que pone clap viene en inglés («Usage», «Print help») y lo
/// de las órdenes, en español. `ruta` es la orden con las que lleva delante («aw enlaces»).
fn traducida(orden: clap::Command, ruta: &str) -> clap::Command {
    let tiene_ordenes = orden.has_subcommands();
    let mut orden = orden
        .help_template(format!(
            "{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}{{after-help}}",
            t!("Uso:")
        ))
        .subcommand_help_heading(t!("Órdenes").to_string())
        .disable_help_subcommand(true)
        .mut_args(argumento_traducido)
        .mut_subcommands(|o| {
            let ruta = format!("{ruta} {}", o.get_name());
            traducida(o, &ruta)
        });
    if let Some(texto) = orden.get_about().map(ToString::to_string) {
        orden = orden.about(t!(texto).into_owned());
    }
    if tiene_ordenes {
        orden = orden.subcommand_value_name(t!("ORDEN").to_string());
    }
    // Las opciones de ayuda y versión las pone clap al construir: se cambian a mano.
    orden = orden.disable_help_flag(true).arg(
        clap::Arg::new("ayuda")
            .short('h')
            .long("help")
            .action(clap::ArgAction::Help)
            .help(t!("Muestra esta ayuda").to_string())
            .help_heading(t!("Opciones").to_string()),
    );
    if orden.get_version().is_some() {
        orden = orden.disable_version_flag(true).arg(
            clap::Arg::new("version")
                .short('V')
                .long("version")
                .action(clap::ArgAction::Version)
                .help(t!("Muestra la versión").to_string())
                .help_heading(t!("Opciones").to_string()),
        );
    }
    // Clap no deja cambiar su «[OPTIONS]»: se cambia en la línea ya hecha.
    let uso = orden.clone().bin_name(ruta).render_usage();
    let uso = uso.ansi().to_string();
    let uso = uso.split_once(' ').map_or("", |(_usage, uso)| uso);
    let uso = uso.replace("[OPTIONS]", &t!("[OPCIONES]"));
    orden.override_usage(uso)
}

fn argumento_traducido(a: clap::Arg) -> clap::Arg {
    let apartado = if a.is_positional() {
        t!("Argumentos")
    } else {
        t!("Opciones")
    };
    let texto = a.get_help().map(ToString::to_string);
    let valor = a.get_value_names().map(|v| v[0].to_string());
    let mut a = a.help_heading(apartado.to_string());
    if let Some(texto) = texto {
        a = a.help(t!(texto).into_owned());
    }
    if let Some(valor) = valor {
        a = a.value_name(t!(valor).into_owned());
    }
    a
}

/// Los textos de la ayuda que no están en un `t!("…")`, para comprobar que se traducen.
#[cfg(test)]
fn textos_de_la_ayuda(orden: &clap::Command) -> Vec<String> {
    let mut v = Vec::from_iter(orden.get_about().map(ToString::to_string));
    for a in orden.get_arguments() {
        v.extend(a.get_help().map(ToString::to_string));
        let valores = a.get_value_names().into_iter().flatten();
        v.extend(valores.map(ToString::to_string));
    }
    v.extend(orden.get_subcommands().flat_map(textos_de_la_ayuda));
    v
}

#[tokio::main]
async fn main() -> Result<()> {
    // Primero el del sistema, para que hasta un error al leer la configuración salga en él.
    idioma::aplicar(idioma::Idioma::Auto);
    if let Ok(c) = Config::cargar() {
        idioma::aplicar(c.interfaz.idioma);
        aw_comun::anilist::fijar_estilo_titulo(c.interfaz.titulos);
    }
    let cli = Cli::from_arg_matches(&traducida(Cli::command(), "aw").get_matches())
        .unwrap_or_else(|e| e.exit());
    // Windows abre una consola nueva para aw si se lanza con doble clic o desde el navegador.
    let consola_propia = consola::propia();
    match cli.orden {
        Some(Orden::Abrir { enlace }) => {
            // Desde el navegador: sin ventana de consola; los errores, en un aviso.
            if consola_propia {
                consola::soltar();
            }
            let r = abrir::ejecutar(&enlace).await;
            if let Err(e) = &r {
                abrir::avisar_error(&format!("{e:#}"));
            }
            r
        }
        // Doble clic en aw.exe sin configurar: conectar este PC con el servidor.
        None if consola_propia && !config::ruta_config()?.exists() => {
            let r = configurar::vincular().await;
            if let Err(e) = &r {
                println!("\n✘ {e:#}");
            }
            consola::esperar_intro();
            r
        }
        // Doble clic en aw.exe ya configurado: la web, que es lo cómodo sin terminal.
        None if consola_propia => {
            let r = web::abrir().await;
            if let Err(e) = &r {
                println!("\n✘ {e:#}");
                consola::esperar_intro();
            }
            r
        }
        Some(Orden::Vincular) => configurar::vincular().await,
        Some(Orden::Web) => web::abrir().await,
        Some(Orden::Diagnostico) => diagnostico::ejecutar().await,
        Some(Orden::Enlaces { orden: None }) => {
            enlaces::registrar()?;
            println!(
                "{}",
                t!("✔ Los enlaces aw:// de la web abrirán los episodios con este aw.")
            );
            Ok(())
        }
        Some(Orden::Enlaces {
            orden: Some(OrdenEnlaces::Quitar),
        }) => {
            enlaces::quitar()?;
            println!("{}", t!("✔ Los enlaces aw:// ya no se abren con este aw."));
            Ok(())
        }
        None => {
            let sesion = match Sesion::cargar()? {
                Some(sesion) => sesion,
                None => {
                    println!(
                        "{}",
                        t!("¡Bienvenido a aw! Primero, inicia sesión en AniList.\n")
                    );
                    iniciar_sesion().await?
                }
            };
            // Primer arranque: sin archivo de configuración, preguntar dónde está el anime
            // antes de abrir la interfaz.
            if !config::ruta_config()?.exists() {
                println!();
                configurar::ejecutar().await?;
                println!();
            }
            let config = conexion(Config::cargar()?).await?;
            tui::ejecutar(sesion, config).await
        }
        Some(Orden::Configurar) => {
            configurar::ejecutar().await?;
            if Sesion::cargar()?.is_none() {
                println!(
                    "{}",
                    t!("\nFalta iniciar sesión en AniList: ejecuta `aw login`.")
                );
            } else {
                println!("{}", t!("\nListo. Ejecuta `aw` para abrir la interfaz."));
            }
            Ok(())
        }
        Some(Orden::Servidor { config, orden }) => servidor(config, orden).await,
        Some(Orden::Dispositivos { orden }) => dispositivos(orden).await,
        Some(Orden::Login) => login().await,
        Some(Orden::Logout) => {
            if Sesion::borrar()? {
                println!("{}", t!("Sesión cerrada."));
            } else {
                println!("{}", t!("No había ninguna sesión iniciada."));
            }
            Ok(())
        }
        Some(Orden::Lista { estado }) => {
            let estado = Estado::desde_texto(&estado).with_context(|| {
                t!("estado desconocido: «%{estado}»", estado = estado).to_string()
            })?;
            mostrar_lista(sesion_obligatoria()?, estado).await
        }
        Some(Orden::Progreso { anime, episodio }) => {
            progreso(sesion_obligatoria()?, &anime, &episodio).await
        }
    }
}

/// Con `[local]`, arranca el servidor dentro de `aw` y lo deja en `config.servidor`.
async fn conexion(mut config: Config) -> Result<Config> {
    let Some(local) = config.local.take() else {
        return Ok(config);
    };
    if config.servidor.is_some() {
        bail!(
            "{}",
            t!(
                "en %{ruta_config} hay [servidor] y [local] a la vez; deja solo uno",
                ruta_config = config::ruta_config()?.display()
            )
        );
    }
    config.servidor = Some(local::conectar(&local).await?);
    Ok(config)
}

/// `aw dispositivos`: los dispositivos vinculados al servidor configurado.
async fn dispositivos(orden: Option<OrdenDispositivos>) -> Result<()> {
    let config = conexion(Config::cargar()?).await?;
    let Some(s) = config.servidor else {
        bail!(
            "{}",
            t!("no hay ningún servidor configurado; ejecuta `aw configurar`")
        );
    };
    let servidor = servidor::Servidor::new(&s.url, &s.token);
    match orden {
        Some(OrdenDispositivos::Codigo) => {
            let c = servidor.codigo_vinculacion().await?;
            println!(
                "{}",
                t!(
                    "Código de vinculación: %{codigo}\nVale %{minutos} minutos y una sola vez. Escríbelo en el \
                     dispositivo nuevo (`aw configurar` o la web).",
                    codigo = c.codigo,
                    minutos = c.caduca_en / 60
                )
            );
        }
        Some(OrdenDispositivos::Quitar { id }) => {
            servidor.quitar_dispositivo(id).await?;
            println!(
                "{}",
                t!("Dispositivo %{id} quitado: su token ya no vale.", id = id)
            );
        }
        None => {
            let lista = servidor.dispositivos().await?;
            if lista.is_empty() {
                println!(
                    "{}",
                    t!(
                        "No hay dispositivos vinculados. Crea un código con `aw dispositivos codigo`."
                    )
                );
            }
            for d in lista {
                let usado = d.usado.map_or_else(|| "—".to_string(), textos::fecha_hora);
                let este = if d.actual { t!(" (este)") } else { "".into() };
                println!(
                    "{:>4}  {}{este}\n      {}",
                    d.id,
                    d.nombre,
                    t!(
                        "vinculado el %{creado} · último uso %{usado}",
                        creado = textos::fecha_hora(d.creado),
                        usado = usado
                    )
                );
            }
        }
    }
    Ok(())
}

/// `aw servidor`: sirve la biblioteca hasta que lo paren.
async fn servidor(ruta: Option<PathBuf>, orden: Option<OrdenServidor>) -> Result<()> {
    if let Some(OrdenServidor::Token) = orden {
        println!("{}", aw_servidor::generar_token()?);
        return Ok(());
    }
    if let Some(ruta) = ruta {
        // Lo poco que el servidor aparte traduce (textos de aw-comun) va en español.
        rust_i18n::set_locale("es");
        let config = aw_servidor::Config::cargar(&ruta)?;
        let escuchar = config.escuchar.clone();
        let servicio = aw_servidor::Servicio::abrir(config)?;
        if let Some(OrdenServidor::Escanear) = orden {
            for linea in servicio.informe_escaneo()? {
                println!("{linea}");
            }
            return Ok(());
        }
        local::iniciar_registro(true)?;
        let escucha = tokio::net::TcpListener::bind(&escuchar)
            .await
            .with_context(|| format!("no se pudo escuchar en {escuchar}"))?;
        return servicio.servir(escucha).await;
    }
    if let Some(OrdenServidor::Escanear) = orden {
        bail!(
            "{}",
            t!(
                "`aw servidor escanear` necesita la configuración del servidor: `aw servidor --config <ruta> escanear`"
            )
        );
    }
    let config = Config::cargar()?;
    let Some(local) = config.local else {
        bail!(
            "{}",
            t!(
                "`aw servidor` es para el modo local y no hay [local] en la configuración; ejecuta `aw configurar`"
            )
        );
    };
    local::servir(&local).await
}

/// Abre un enlace en el navegador (sin esperar ni mostrar su salida).
pub fn abrir_url(url: &str) {
    let mut orden = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        // Sin `cmd /c start`, que interpretaría los «&» de la URL.
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    let _ = orden
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn sesion_obligatoria() -> Result<Sesion> {
    Sesion::cargar()?.context(t!("no has iniciado sesión; ejecuta `aw login`"))
}

pub(crate) fn preguntar(texto: &str) -> Result<String> {
    print!("{texto}");
    io::stdout().flush()?;
    let mut linea = String::new();
    io::stdin().lock().read_line(&mut linea)?;
    Ok(linea.trim().to_string())
}

async fn login() -> Result<()> {
    let sesion = iniciar_sesion().await?;
    let config = Config::cargar()?;
    if let Some(s) = &config.servidor {
        configurar::ofrecer_sesion(&servidor::Servidor::new(&s.url, &s.token), &sesion.token)
            .await?;
    }
    if config.servidor.is_none() && config.local.is_none() {
        println!(
            "{}",
            t!(
                "Para ver y descargar episodios, ejecuta `aw configurar` (biblioteca en este PC o \
             en un servidor). Solo con la lista: `aw`."
            )
        );
    } else {
        println!("{}", t!("Ejecuta `aw` para abrir la interfaz."));
    }
    Ok(())
}

/// Pide el token de AniList, lo comprueba y guarda la sesión.
async fn iniciar_sesion() -> Result<Sesion> {
    let config = Config::cargar()?;
    let client_id = config
        .anilist
        .client_id
        .unwrap_or_else(|| anilist::CLIENTE_AW.to_string());

    let url = anilist::url_autorizacion(&client_id);
    println!(
        "{}",
        t!(
            "Abre este enlace, autoriza la aplicación y copia el token que aparece:\n  %{url}\n",
            url = url
        )
    );
    // Intentar abrir el navegador; si falla, el usuario tiene el enlace.
    abrir_url(&url);

    let token = preguntar("Token: ")?;
    if token.is_empty() {
        bail!("{}", t!("no se ha introducido ningún token"));
    }
    let usuario = Cliente::new(Some(token.clone()))
        .yo()
        .await
        .context(t!("no se pudo verificar el token"))?;
    let sesion = Sesion {
        token,
        usuario_id: usuario.id,
        usuario: usuario.nombre.clone(),
    };
    sesion.guardar()?;
    println!(
        "{}",
        t!(
            "¡Hola, %{nombre}! Sesión guardada.",
            nombre = usuario.nombre
        )
    );
    Ok(sesion)
}

async fn mostrar_lista(sesion: Sesion, estado: Estado) -> Result<()> {
    let cliente = Cliente::new(Some(sesion.token));
    let mut entradas = cliente.lista(sesion.usuario_id).await?;
    config::guardar_cache_lista(&entradas)?;
    entradas.retain(|e| e.estado == estado);
    entradas.sort_by_key(|e| e.media.titulo.visible().to_lowercase());
    if entradas.is_empty() {
        println!(
            "{}",
            t!("No hay nada en «%{nombre}».", nombre = estado.nombre())
        );
        return Ok(());
    }
    println!("{} ({})", estado.nombre(), entradas.len());
    for e in &entradas {
        let proximo = entradas::texto_proximo(e.media.proximo.as_ref());
        println!(
            "  {:>8}  {:>4}  {}{}",
            entradas::texto_progreso(e),
            entradas::texto_puntuacion(e),
            e.media.titulo.visible(),
            proximo.map_or_else(String::new, |p| format!("  ({p})"))
        );
    }
    Ok(())
}

async fn progreso(sesion: Sesion, anime: &str, episodio: &str) -> Result<()> {
    let cliente = Cliente::new(Some(sesion.token));
    let entradas = cliente.lista(sesion.usuario_id).await?;
    let encontrados = entradas::buscar(&entradas, anime);
    let mut entrada = match encontrados.as_slice() {
        [] => bail!(
            "{}",
            t!(
                "ningún anime de tu lista coincide con «%{anime}»",
                anime = anime
            )
        ),
        [e] => (*e).clone(),
        varios => {
            eprintln!(
                "{}",
                t!(
                    "«%{anime}» coincide con varios anime; sé más específico o usa el id:",
                    anime = anime
                )
            );
            for e in varios {
                eprintln!("  {:>7}  {}", e.media.id, e.media.titulo.visible());
            }
            bail!("{}", t!("búsqueda ambigua"));
        }
    };
    let actual = i64::from(entrada.progreso);
    let nuevo = if let Some(n) = episodio.strip_prefix('+') {
        actual + n.parse::<i64>().context(t!("número no válido"))?
    } else if let Some(n) = episodio.strip_prefix('-') {
        actual - n.parse::<i64>().context(t!("número no válido"))?
    } else {
        episodio.parse::<i64>().context(t!("número no válido"))?
    };
    let titulo = entrada.media.titulo.visible().to_string();
    let Some(cambios) = entrada.cambiar_progreso(nuevo) else {
        println!(
            "{}",
            t!(
                "%{titulo}: sin cambios (%{valor}).",
                titulo = titulo,
                valor = entradas::texto_progreso(&entrada)
            )
        );
        return Ok(());
    };
    let guardada = cliente.guardar(entrada.media.id, &cambios).await?;
    println!(
        "{titulo}: {} · {}",
        entradas::texto_progreso(&guardada),
        guardada.estado.nombre()
    );
    Ok(())
}
