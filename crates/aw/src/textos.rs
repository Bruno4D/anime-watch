//! Traducciones al español de los valores que devuelve AniList y limpieza de texto.

pub fn genero(g: &str) -> &str {
    match g {
        "Action" => "Acción",
        "Adventure" => "Aventura",
        "Comedy" => "Comedia",
        "Drama" => "Drama",
        "Ecchi" => "Ecchi",
        "Fantasy" => "Fantasía",
        "Hentai" => "Hentai",
        "Horror" => "Terror",
        "Mahou Shoujo" => "Mahou shoujo",
        "Mecha" => "Mecha",
        "Music" => "Música",
        "Mystery" => "Misterio",
        "Psychological" => "Psicológico",
        "Romance" => "Romance",
        "Sci-Fi" => "Ciencia ficción",
        "Slice of Life" => "Recuentos de la vida",
        "Sports" => "Deportes",
        "Supernatural" => "Sobrenatural",
        "Thriller" => "Suspense",
        otro => otro,
    }
}

pub fn temporada(s: &str) -> &str {
    match s {
        "WINTER" => "Invierno",
        "SPRING" => "Primavera",
        "SUMMER" => "Verano",
        "FALL" => "Otoño",
        otro => otro,
    }
}

pub fn fuente(s: &str) -> &str {
    match s {
        "ORIGINAL" => "Original",
        "MANGA" => "Manga",
        "LIGHT_NOVEL" => "Novela ligera",
        "VISUAL_NOVEL" => "Novela visual",
        "VIDEO_GAME" => "Videojuego",
        "NOVEL" => "Novela",
        "DOUJINSHI" => "Doujinshi",
        "ANIME" => "Anime",
        "WEB_NOVEL" => "Novela web",
        "LIVE_ACTION" => "Acción real",
        "GAME" => "Juego",
        "COMIC" => "Cómic",
        "MULTIMEDIA_PROJECT" => "Proyecto multimedia",
        "PICTURE_BOOK" => "Libro ilustrado",
        _ => "Otra",
    }
}

pub fn relacion(s: &str) -> &str {
    match s {
        "PREQUEL" => "Precuela",
        "SEQUEL" => "Secuela",
        "PARENT" => "Historia principal",
        "SIDE_STORY" => "Historia paralela",
        "SPIN_OFF" => "Spin-off",
        "ALTERNATIVE" => "Versión alternativa",
        "ADAPTATION" => "Adaptación",
        "SOURCE" => "Fuente",
        "SUMMARY" => "Resumen",
        "CHARACTER" => "Personajes",
        "COMPILATION" => "Recopilación",
        "CONTAINS" => "Contiene",
        _ => "Otra",
    }
}

pub fn formato(s: &str) -> &str {
    match s {
        "TV" => "TV",
        "TV_SHORT" => "TV corto",
        "MOVIE" => "Película",
        "SPECIAL" => "Especial",
        "OVA" => "OVA",
        "ONA" => "ONA",
        "MUSIC" => "Música",
        "MANGA" => "Manga",
        "NOVEL" => "Novela",
        "ONE_SHOT" => "One-shot",
        _ => "-",
    }
}

pub fn pais(s: &str) -> &str {
    match s {
        "JP" => "Japón",
        "CN" => "China",
        "KR" => "Corea del Sur",
        "TW" => "Taiwán",
        _ => s,
    }
}

/// Idioma de un enlace de AniList (viene en inglés).
pub fn idioma(s: &str) -> &str {
    match s {
        "Japanese" => "japonés",
        "English" => "inglés",
        "Spanish" => "español",
        "Portuguese" => "portugués",
        "French" => "francés",
        "German" => "alemán",
        "Italian" => "italiano",
        "Chinese" => "chino",
        "Korean" => "coreano",
        "Russian" => "ruso",
        "Arabic" => "árabe",
        _ => s,
    }
}

pub fn emision(s: &str) -> &str {
    match s {
        "FINISHED" => "Finalizado",
        "RELEASING" => "En emisión",
        "NOT_YET_RELEASED" => "Sin estrenar",
        "CANCELLED" => "Cancelado",
        "HIATUS" => "En pausa",
        _ => "-",
    }
}

const MESES: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

pub fn fecha(f: &aw_comun::anilist::Fecha) -> Option<String> {
    let año = f.year?;
    Some(match (f.month, f.day) {
        (Some(m @ 1..=12), Some(d)) => format!("{d} {} {año}", MESES[m as usize - 1]),
        (Some(m @ 1..=12), None) => format!("{} {año}", MESES[m as usize - 1]),
        _ => año.to_string(),
    })
}

/// Quita el HTML de las sinopsis de AniList y oculta los spoilers (`~!…!~`).
/// Fecha y hora local de una marca Unix, corta («08/12/26 14:30»).
pub fn fecha_hora(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%d/%m/%y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn limpiar_descripcion(html: &str) -> String {
    let mut texto = String::with_capacity(html.len());
    let mut resto = html;
    // Saltos de línea del propio texto: AniList ya pone <br>, así que se ignoran.
    while let Some(i) = resto.find('<') {
        texto.push_str(&resto[..i].replace('\n', ""));
        let Some(fin) = resto[i..].find('>') else {
            resto = &resto[i..];
            break;
        };
        let etiqueta = resto[i + 1..i + fin].trim().to_lowercase();
        if etiqueta.starts_with("br") || etiqueta == "/p" {
            texto.push('\n');
        }
        resto = &resto[i + fin + 1..];
    }
    texto.push_str(&resto.replace('\n', ""));

    // Spoilers
    while let (Some(a), Some(b)) = (texto.find("~!"), texto.find("!~")) {
        if b < a {
            break;
        }
        texto.replace_range(a..b + 2, "[spoiler oculto]");
    }

    let texto = texto
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&nbsp;", " ");

    // Máximo una línea en blanco seguida y sin espacios sobrantes.
    let mut salida = String::new();
    let mut vacias = 0;
    for linea in texto.lines().map(str::trim) {
        if linea.is_empty() {
            vacias += 1;
            if vacias > 1 || salida.is_empty() {
                continue;
            }
        } else {
            vacias = 0;
        }
        salida.push_str(linea);
        salida.push('\n');
    }
    salida.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpia_html_de_anilist() {
        let d = "Primera parte.\n<br><br>\n<i>(Fuente: Crunchyroll)</i> &amp; más ~!secreto!~";
        assert_eq!(
            limpiar_descripcion(d),
            "Primera parte.\n\n(Fuente: Crunchyroll) & más [spoiler oculto]"
        );
    }

    #[test]
    fn fechas() {
        use aw_comun::anilist::Fecha;
        let f = Fecha {
            year: Some(2023),
            month: Some(9),
            day: Some(29),
        };
        assert_eq!(fecha(&f).as_deref(), Some("29 sep 2023"));
        assert_eq!(fecha(&Fecha::default()), None);
    }
}
