//! La línea de comandos en el idioma de aw: lo que pone clap (la ayuda y los errores) viene en
//! inglés, y lo de las órdenes, en español.

use clap::error::{ContextKind, ErrorKind};

/// La orden con su ayuda traducida. `ruta` es la orden con las que lleva delante («aw enlaces»).
pub fn traducida(orden: clap::Command, ruta: &str) -> clap::Command {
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

/// Termina como clap: enseña la ayuda o la versión si se han pedido o, si no, dice qué está mal
/// en lo que se ha escrito.
pub fn salir(e: &clap::Error) -> ! {
    match explicado(e) {
        Some(texto) => {
            eprintln!("{texto}");
            std::process::exit(e.exit_code());
        }
        None => e.exit(),
    }
}

/// Qué está mal y cómo se usa. None si no es un error de los corrientes.
fn explicado(e: &clap::Error) -> Option<String> {
    let dato = |k| e.get(k).map(ToString::to_string).filter(|v| !v.is_empty());
    let argumento = || dato(ContextKind::InvalidArg);
    let mut texto = match e.kind() {
        ErrorKind::InvalidSubcommand => t!(
            "no existe la orden «%{orden}»",
            orden = dato(ContextKind::InvalidSubcommand)?
        ),
        ErrorKind::MissingRequiredArgument => t!("falta %{argumento}", argumento = argumento()?),
        ErrorKind::UnknownArgument if argumento()?.starts_with('-') => {
            t!("no existe la opción «%{opcion}»", opcion = argumento()?)
        }
        ErrorKind::UnknownArgument => t!("sobra «%{argumento}»", argumento = argumento()?),
        ErrorKind::ArgumentConflict => t!("%{argumento} está repetido", argumento = argumento()?),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            match dato(ContextKind::InvalidValue) {
                Some(valor) => t!(
                    "«%{valor}» no vale para %{argumento}",
                    valor = valor,
                    argumento = argumento()?
                ),
                None => t!("falta el valor de %{argumento}", argumento = argumento()?),
            }
        }
        _ => return None,
    }
    .into_owned();
    let parecida = [ContextKind::SuggestedSubcommand, ContextKind::SuggestedArg];
    if let Some(p) = parecida.into_iter().find_map(dato) {
        texto.push_str(&t!("; ¿querías decir «%{parecida}»?", parecida = p));
    }
    let mut lineas = vec![format!("✘ {texto}")];
    // Con «Usage:» delante.
    if let Some((_usage, uso)) = dato(ContextKind::Usage)
        .as_deref()
        .and_then(|u| u.split_once(' '))
    {
        lineas.push(format!("{} {}", t!("Uso:"), uso.trim()));
    }
    lineas.push(t!("Con --help se explica cómo se usa.").into());
    Some(lineas.join("\n\n"))
}

/// Los textos de la ayuda que no están en un `t!("…")`, para comprobar que se traducen.
#[cfg(test)]
pub fn textos_de_la_ayuda(orden: &clap::Command) -> Vec<String> {
    let mut v = Vec::from_iter(orden.get_about().map(ToString::to_string));
    for a in orden.get_arguments() {
        v.extend(a.get_help().map(ToString::to_string));
        let valores = a.get_value_names().into_iter().flatten();
        v.extend(valores.map(ToString::to_string));
    }
    v.extend(orden.get_subcommands().flat_map(textos_de_la_ayuda));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn error(orden: &str) -> String {
        let clap = traducida(crate::Cli::command(), "aw");
        let e = clap.try_get_matches_from(orden.split(' ')).unwrap_err();
        explicado(&e).unwrap_or_else(|| panic!("sin explicar: {e}"))
    }

    #[test]
    fn los_errores_se_explican() {
        for (orden, que) in [
            (
                "aw lits",
                "no existe la orden «lits»; ¿querías decir «lista»?",
            ),
            ("aw enlaces nada", "no existe la orden «nada»"),
            ("aw progreso", "falta <ANIME>"),
            ("aw lista -x", "no existe la opción «-x»"),
            (
                "aw lista --estad viendo",
                "no existe la opción «--estad»; ¿querías decir «--estado»?",
            ),
            ("aw lista viendo", "sobra «viendo»"),
            ("aw lista -e", "falta el valor de --estado <ESTADO>"),
            ("aw lista -e a -e b", "--estado <ESTADO> está repetido"),
            ("aw dispositivos quitar x", "«x» no vale para <ID>"),
        ] {
            let texto = error(orden);
            assert_eq!(texto.lines().next(), Some(&*format!("✘ {que}")), "{orden}");
            // Nada de lo que pone clap en inglés.
            for ingles in ["Usage", "error", "tip", "For more"] {
                assert!(!texto.contains(ingles), "{texto}");
            }
        }
        let texto = error("aw progreso");
        assert!(texto.contains("\n\nUso: aw progreso <ANIME>"), "{texto}");
    }

    #[test]
    fn la_ayuda_pedida_no_es_un_error() {
        for orden in ["aw --help", "aw -V", "aw lista -h"] {
            let clap = traducida(crate::Cli::command(), "aw");
            let e = clap.try_get_matches_from(orden.split(' ')).unwrap_err();
            assert!(explicado(&e).is_none() && e.exit_code() == 0, "{orden}");
        }
    }
}
