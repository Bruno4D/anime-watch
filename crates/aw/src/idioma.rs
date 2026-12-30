//! Idioma de la interfaz: el de `[interfaz] idioma` en config.toml o, con `auto`, el del
//! sistema (`LC_ALL`, `LC_MESSAGES`, `LANG`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Idioma {
    #[default]
    Auto,
    Es,
    En,
}

impl Idioma {
    /// Código de rust-i18n («es», «en»).
    pub fn codigo(self) -> &'static str {
        match self {
            Idioma::Es => "es",
            Idioma::En => "en",
            Idioma::Auto => del_sistema(|v| std::env::var(v).ok()),
        }
    }
}

/// Español si el sistema está en español o no dice nada (C, POSIX); inglés si está en otro.
fn del_sistema(var: impl Fn(&str) -> Option<String>) -> &'static str {
    let valor = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| var(v))
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let lengua = valor.split(['_', '.', '@', '-']).next().unwrap_or("");
    match lengua {
        "" | "C" | "POSIX" | "es" => "es",
        _ => "en",
    }
}

pub fn aplicar(idioma: Idioma) {
    rust_i18n::set_locale(idioma.codigo());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idioma_del_sistema() {
        let con = |pares: &[(&str, &str)]| {
            let pares: Vec<(String, String)> = pares
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect();
            del_sistema(move |v| pares.iter().find(|(k, _)| k == v).map(|(_, x)| x.clone()))
        };
        assert_eq!(con(&[("LANG", "es_ES.UTF-8")]), "es");
        assert_eq!(con(&[("LANG", "en_US.UTF-8")]), "en");
        assert_eq!(con(&[("LANG", "fr_FR.UTF-8")]), "en");
        assert_eq!(con(&[("LANG", "C.UTF-8")]), "es");
        assert_eq!(con(&[]), "es");
        // LC_ALL manda sobre LANG; uno vacío no cuenta.
        assert_eq!(con(&[("LC_ALL", "en_GB"), ("LANG", "es_ES")]), "en");
        assert_eq!(con(&[("LC_ALL", ""), ("LANG", "es_AR")]), "es");
    }
}

/// Las pruebas comprueban los textos en español: el idioma de rust-i18n es global y por
/// defecto «en», así que se fija antes de que empiece ninguna.
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn espanol_en_las_pruebas() {
    rust_i18n::set_locale("es");
}

#[cfg(test)]
mod traducciones {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;
    use std::sync::LazyLock;

    /// Textos de `t!("…")` y `plural!("…")` en el código de un crate (sin contar comentarios).
    fn claves(dir: &Path, v: &mut BTreeSet<String>) {
        let re = r#"(?s)(?:^|[^A-Za-z0-9_])(t|plural)!\(\s*"((?:[^"\\]|\\.)*)""#;
        let re = regex::Regex::new(re).unwrap();
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                claves(&p, v);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let codigo: String = std::fs::read_to_string(&p)
                    .unwrap()
                    .lines()
                    .map(|l| {
                        if l.trim_start().starts_with("//") {
                            ""
                        } else {
                            l
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                v.extend(re.captures_iter(&codigo).map(|c| {
                    let texto = desescapar(&c[2]);
                    let con_plurales = ["(s)", "(es)"].iter().any(|f| texto.contains(f));
                    assert!(
                        !con_plurales || &c[1] == "plural",
                        "tiene que ser plural!, no t!: {texto}"
                    );
                    texto
                }));
            }
        }
    }

    fn desescapar(s: &str) -> String {
        let mut r = String::new();
        let mut c = s.chars().peekable();
        while let Some(x) = c.next() {
            if x != '\\' {
                r.push(x);
                continue;
            }
            match c.next() {
                Some('n') => r.push('\n'),
                Some('t') => r.push('\t'),
                Some('\n') => while c.next_if(|x| x.is_whitespace()).is_some() {},
                Some(o) => r.push(o),
                None => {}
            }
        }
        r
    }

    fn huecos(s: &str) -> BTreeSet<&str> {
        // Una sola vez: compilarla para cada texto tardaba más que todas las demás pruebas.
        static RE: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(r"%\{(\w+)\}").unwrap());
        RE.captures_iter(s)
            .map(|c| c.get(1).unwrap().as_str())
            .collect()
    }

    /// Cada texto del código tiene traducción al inglés (con los mismos huecos) y no sobra
    /// ninguna: al cambiar un texto en español hay que cambiar su clave en `en.toml`.
    fn comprobar(crate_dir: &str, otros: Vec<String>) {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(crate_dir);
        let mut codigo = BTreeSet::from_iter(otros);
        claves(&base.join("src"), &mut codigo);
        let en: BTreeMap<String, toml::Value> =
            toml::from_str(&std::fs::read_to_string(base.join("locales/en.toml")).unwrap())
                .unwrap();
        let en: BTreeMap<&str, &str> = en
            .iter()
            .filter(|(k, _)| !k.starts_with('_'))
            .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
            .collect();
        let faltan: Vec<_> = codigo
            .iter()
            .filter(|k| !en.contains_key(k.as_str()))
            .collect();
        let sobran: Vec<_> = en.keys().filter(|k| !codigo.contains(**k)).collect();
        let huecos_mal: Vec<_> = en
            .iter()
            .filter(|(k, v)| huecos(k) != huecos(v))
            .map(|(k, _)| k)
            .collect();
        // En inglés, las comillas son “estas”.
        let comillas: Vec<_> = en.values().filter(|v| v.contains(['«', '»'])).collect();
        assert!(
            faltan.is_empty() && sobran.is_empty() && huecos_mal.is_empty() && comillas.is_empty(),
            "{crate_dir}/locales/en.toml:\n  sin traducir: {faltan:#?}\n  sobran: {sobran:#?}\n  \
             huecos distintos: {huecos_mal:#?}\n  comillas: {comillas:#?}"
        );
    }

    #[test]
    fn todo_traducido_al_ingles() {
        use clap::CommandFactory;
        let ayuda = crate::ayuda::textos_de_la_ayuda(&crate::Cli::command());
        comprobar(".", ayuda);
        comprobar("../aw-comun", Vec::new());
    }

    #[test]
    fn sale_en_ingles() {
        assert_eq!(
            rust_i18n::t!("Borrado cancelado", locale = "en"),
            "Deletion cancelled"
        );
        assert_eq!(
            rust_i18n::t!("«%{titulo}»: sin nota", locale = "en", titulo = "Lain"),
            "“Lain”: no score"
        );
    }
}
