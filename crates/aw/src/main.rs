// Textos traducibles: `t!("texto en español")`. El español es la clave; las traducciones están
// en `locales/<idioma>.toml`. Si falta una, se ve el español.
#[macro_use]
extern crate rust_i18n;
i18n!("locales", fallback = "es");
// `i18n!` no se lo dice a cargo: que se vuelva a compilar si solo cambia una traducción.
const _: &str = include_str!("../locales/en.toml");

mod abrir;
mod ayuda;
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
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use aw_comun::anilist::{self, Cliente, Entrada, Estado};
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
        /// Número de episodio, o +N / -N relativo. Sin él, dice por cuál vas.
        #[arg(allow_hyphen_values = true)]
        episodio: Option<String>,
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

#[tokio::main]
async fn main() -> ExitCode {
    // Primero el del sistema, para que hasta un error al leer la configuración salga en él.
    idioma::aplicar(idioma::Idioma::Auto);
    if let Ok(c) = Config::cargar() {
        idioma::aplicar(c.interfaz.idioma);
        aw_comun::anilist::fijar_estilo_titulo(c.interfaz.titulos);
    }
    let cli = ayuda::traducida(Cli::command(), "aw")
        .try_get_matches()
        .and_then(|m| Cli::from_arg_matches(&m))
        .unwrap_or_else(|e| ayuda::salir(&e));
    // Windows abre una consola nueva para aw si se lanza con doble clic o desde el navegador.
    let consola_propia = consola::propia();
    let r = match cli.orden {
        None if consola_propia => doble_clic().await,
        orden => {
            let r = ejecutar(orden, consola_propia).await;
            r.inspect_err(|e| eprintln!("✘ {e:#}"))
        }
    };
    ExitCode::from(u8::from(r.is_err()))
}

/// Doble clic en aw.exe (Windows): sin configurar, conecta este PC con el servidor; y si ya lo
/// está, abre la web, que es lo cómodo sin terminal.
async fn doble_clic() -> Result<()> {
    let configurado = config::ruta_config()?.exists();
    let r = if configurado {
        web::abrir().await
    } else {
        configurar::vincular().await
    };
    if let Err(e) = &r {
        println!("\n✘ {e:#}");
    }
    if !configurado || r.is_err() {
        consola::esperar_intro();
    }
    r
}

async fn ejecutar(orden: Option<Orden>, consola_propia: bool) -> Result<()> {
    match orden {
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
                let valen = Estado::TODOS.map(|e| e.nombre().to_lowercase());
                t!(
                    "estado desconocido: «%{estado}»; valen: %{valen}",
                    estado = estado,
                    valen = valen.join(", ")
                )
                .to_string()
            })?;
            mostrar_lista(sesion_obligatoria()?, estado).await
        }
        Some(Orden::Progreso { anime, episodio }) => {
            progreso(sesion_obligatoria()?, &anime, episodio.as_deref()).await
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

/// Abre un enlace en el navegador (sin mostrar su salida).
pub fn abrir_url(url: &str) -> io::Result<()> {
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
    let mut abierto = orden
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    // Aparte: al acabar, que no quede como zombi mientras aw siga abierto.
    std::thread::spawn(move || abierto.wait());
    Ok(())
}

fn sesion_obligatoria() -> Result<Sesion> {
    Sesion::cargar()?.context(t!("no has iniciado sesión; ejecuta `aw login`"))
}

pub(crate) fn preguntar(texto: &str) -> Result<String> {
    print!("{texto}");
    io::stdout().flush()?;
    let mut linea = String::new();
    // Sin nada que leer (Ctrl+D, o sin terminal) se preguntaría lo mismo para siempre.
    if io::stdin().lock().read_line(&mut linea)? == 0 {
        println!();
        bail!("{}", t!("cancelado"));
    }
    Ok(linea.trim().to_string())
}

/// Escribe en la salida. Que quien la lee ya se haya ido (`aw lista | head`) no es un error.
fn mostrar(texto: &str) -> io::Result<()> {
    match io::stdout().lock().write_all(texto.as_bytes()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    }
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
    let _ = abrir_url(&url);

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
    let mut texto = format!("{} ({})\n", estado.nombre(), entradas.len());
    for e in &entradas {
        let proximo = entradas::texto_proximo(e.media.proximo.as_ref());
        texto += &format!(
            "  {:>8}  {:>4}  {}{}\n",
            entradas::texto_progreso(e),
            entradas::texto_puntuacion(e),
            e.media.titulo.visible(),
            proximo.map_or_else(String::new, |p| format!("  ({p})"))
        );
    }
    Ok(mostrar(&texto)?)
}

async fn progreso(sesion: Sesion, anime: &str, episodio: Option<&str>) -> Result<()> {
    let cliente = Cliente::new(Some(sesion.token));
    let lista = cliente.lista(sesion.usuario_id).await?;
    let resumen = |e: &Entrada| {
        let (titulo, estado) = (e.media.titulo.visible(), e.estado.nombre());
        format!("{titulo}: {} · {estado}", entradas::texto_progreso(e))
    };
    let mut entrada = match entradas::elegir(&lista, anime) {
        Ok(e) => e.clone(),
        Err(varios) if varios.is_empty() => bail!(
            "{}",
            t!(
                "ningún anime de tu lista coincide con «%{anime}»",
                anime = anime
            )
        ),
        Err(varios) => {
            eprintln!(
                "{}",
                t!(
                    "«%{anime}» coincide con varios anime; sé más específico o usa el id:",
                    anime = anime
                )
            );
            for e in varios {
                eprintln!("  {:>7}  {}", e.media.id, resumen(e));
            }
            bail!("{}", t!("búsqueda ambigua"));
        }
    };
    let Some(episodio) = episodio else {
        println!("{}", resumen(&entrada));
        return Ok(());
    };
    let nuevo = episodio_pedido(episodio, entrada.progreso).with_context(|| {
        t!(
            "«%{texto}» no es un episodio: pon un número, como 12, o cuánto sumar o restar, como +1 o -1",
            texto = episodio
        )
        .to_string()
    })?;
    let titulo = entrada.media.titulo.visible().to_string();
    let antes = entradas::texto_progreso(&entrada);
    let Some(cambios) = entrada.cambiar_progreso(nuevo) else {
        println!(
            "{}",
            t!(
                "%{titulo}: sin cambios (%{valor}).",
                titulo = titulo,
                valor = antes
            )
        );
        return Ok(());
    };
    let guardada = cliente.guardar(entrada.media.id, &cambios).await?;
    println!(
        "{titulo}: {antes} → {} · {}",
        entradas::texto_progreso(&guardada),
        guardada.estado.nombre()
    );
    Ok(())
}

/// El episodio que se pide con «12», «+1» o «-1» cuando se va por `actual`.
fn episodio_pedido(texto: &str, actual: u32) -> Option<i64> {
    let texto = texto.trim();
    let (base, signo, cifras) = match texto.strip_prefix('+') {
        Some(n) => (actual, 1, n),
        None => match texto.strip_prefix('-') {
            Some(n) => (actual, -1, n),
            None => (0, 1, texto),
        },
    };
    // `u32` aceptaría otro «+».
    let n = Some(cifras).filter(|c| c.bytes().all(|b| b.is_ascii_digit()))?;
    Some(i64::from(base) + signo * i64::from(n.parse::<u32>().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodio_absoluto_o_relativo() {
        for (texto, episodio) in [
            ("12", Some(12)),
            (" 0 ", Some(0)),
            ("+1", Some(6)),
            ("-2", Some(3)),
            ("-9", Some(-4)),
            ("", None),
            ("+", None),
            ("++1", None),
            ("1.5", None),
            ("doce", None),
            ("99999999999", None),
        ] {
            assert_eq!(episodio_pedido(texto, 5), episodio, "{texto}");
        }
    }
}
