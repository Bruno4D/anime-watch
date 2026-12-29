//! Traducciones de los valores que devuelve AniList y limpieza de texto.

use std::borrow::Cow;

pub fn genero(g: &str) -> Cow<'_, str> {
    match g {
        "Action" => t!("Acción"),
        "Adventure" => t!("Aventura"),
        "Comedy" => t!("Comedia"),
        "Drama" => t!("Drama"),
        "Ecchi" => t!("Ecchi"),
        "Fantasy" => t!("Fantasía"),
        "Hentai" => t!("Hentai"),
        "Horror" => t!("Terror"),
        "Mahou Shoujo" => t!("Mahou shoujo"),
        "Mecha" => t!("Mecha"),
        "Music" => t!("Música"),
        "Mystery" => t!("Misterio"),
        "Psychological" => t!("Psicológico"),
        "Romance" => t!("Romance"),
        "Sci-Fi" => t!("Ciencia ficción"),
        "Slice of Life" => t!("Recuentos de la vida"),
        "Sports" => t!("Deportes"),
        "Supernatural" => t!("Sobrenatural"),
        "Thriller" => t!("Suspense"),
        otro => otro.into(),
    }
}

pub fn temporada(s: &str) -> Cow<'_, str> {
    match s {
        "WINTER" => t!("Invierno"),
        "SPRING" => t!("Primavera"),
        "SUMMER" => t!("Verano"),
        "FALL" => t!("Otoño"),
        otro => otro.into(),
    }
}

pub fn fuente(s: &str) -> Cow<'_, str> {
    match s {
        "ORIGINAL" => t!("Original"),
        "MANGA" => t!("Manga"),
        "LIGHT_NOVEL" => t!("Novela ligera"),
        "VISUAL_NOVEL" => t!("Novela visual"),
        "VIDEO_GAME" => t!("Videojuego"),
        "NOVEL" => t!("Novela"),
        "DOUJINSHI" => t!("Doujinshi"),
        "ANIME" => t!("Anime"),
        "WEB_NOVEL" => t!("Novela web"),
        "LIVE_ACTION" => t!("Acción real"),
        "GAME" => t!("Juego"),
        "COMIC" => t!("Cómic"),
        "MULTIMEDIA_PROJECT" => t!("Proyecto multimedia"),
        "PICTURE_BOOK" => t!("Libro ilustrado"),
        _ => t!("Otra"),
    }
}

pub fn relacion(s: &str) -> Cow<'_, str> {
    match s {
        "PREQUEL" => t!("Precuela"),
        "SEQUEL" => t!("Secuela"),
        "PARENT" => t!("Historia principal"),
        "SIDE_STORY" => t!("Historia paralela"),
        "SPIN_OFF" => t!("Spin-off"),
        "ALTERNATIVE" => t!("Versión alternativa"),
        "ADAPTATION" => t!("Adaptación"),
        "SOURCE" => t!("Fuente"),
        "SUMMARY" => t!("Resumen"),
        "CHARACTER" => t!("Personajes"),
        "COMPILATION" => t!("Recopilación"),
        "CONTAINS" => t!("Contiene"),
        _ => t!("Otra"),
    }
}

pub fn formato(s: &str) -> Cow<'_, str> {
    match s {
        "TV" => t!("TV"),
        "TV_SHORT" => t!("TV corto"),
        "MOVIE" => t!("Película"),
        "SPECIAL" => t!("Especial"),
        "OVA" => t!("OVA"),
        "ONA" => t!("ONA"),
        "MUSIC" => t!("Música"),
        "MANGA" => t!("Manga"),
        "NOVEL" => t!("Novela"),
        "ONE_SHOT" => t!("One-shot"),
        _ => "-".into(),
    }
}

pub fn pais(s: &str) -> Cow<'_, str> {
    match s {
        "JP" => t!("Japón"),
        "CN" => t!("China"),
        "KR" => t!("Corea del Sur"),
        "TW" => t!("Taiwán"),
        _ => s.into(),
    }
}

/// Idioma de un enlace de AniList (viene en inglés).
pub fn idioma(s: &str) -> Cow<'_, str> {
    match s {
        "Japanese" => t!("japonés"),
        "English" => t!("inglés"),
        "Spanish" => t!("español"),
        "Portuguese" => t!("portugués"),
        "French" => t!("francés"),
        "German" => t!("alemán"),
        "Italian" => t!("italiano"),
        "Chinese" => t!("chino"),
        "Korean" => t!("coreano"),
        "Russian" => t!("ruso"),
        "Arabic" => t!("árabe"),
        _ => s.into(),
    }
}

pub fn emision(s: &str) -> Cow<'_, str> {
    match s {
        "FINISHED" => t!("Finalizado"),
        "RELEASING" => t!("En emisión"),
        "NOT_YET_RELEASED" => t!("Sin estrenar"),
        "CANCELLED" => t!("Cancelado"),
        "HIATUS" => t!("En pausa"),
        _ => "-".into(),
    }
}

/// Mes abreviado (1 = enero).
fn mes(m: u32) -> Cow<'static, str> {
    match m {
        1 => t!("ene"),
        2 => t!("feb"),
        3 => t!("mar"),
        4 => t!("abr"),
        5 => t!("may"),
        6 => t!("jun"),
        7 => t!("jul"),
        8 => t!("ago"),
        9 => t!("sep"),
        10 => t!("oct"),
        11 => t!("nov"),
        _ => t!("dic"),
    }
}

pub fn fecha(f: &aw_comun::anilist::Fecha) -> Option<String> {
    let año = f.year?;
    Some(match (f.month, f.day) {
        (Some(m @ 1..=12), Some(d)) => {
            t!("%{d} %{mes} %{año}", d = d, mes = mes(m), año = año).into()
        }
        (Some(m @ 1..=12), None) => t!("%{mes} %{año}", mes = mes(m), año = año).into(),
        _ => año.to_string(),
    })
}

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

/// Quita el HTML de las sinopsis de AniList y oculta los spoilers (`~!…!~`).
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
        texto.replace_range(a..b + 2, &t!("[spoiler oculto]"));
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

/// Nota media de AniList, que va sobre 100, como se enseña: sobre 10, igual que las tuyas.
pub fn nota_media(n: u32) -> String {
    format!("{:.1}", f64::from(n) / 10.0)
}

/// Subtítulos exigidos, dentro de una frase («sin castellano», «no publica español»).
pub fn subs_exigidos(e: aw_comun::subs::Exigencia) -> Cow<'static, str> {
    use aw_comun::subs::Exigencia;
    match e {
        Exigencia::Castellano => t!("castellano"),
        Exigencia::Espanol => t!("español"),
        Exigencia::Ingles => t!("inglés"),
        Exigencia::Ninguna => t!("subtítulos"),
    }
}

/// Subtítulos exigidos, como valor de la opción.
pub fn exigencia(e: aw_comun::subs::Exigencia) -> Cow<'static, str> {
    use aw_comun::subs::Exigencia;
    match e {
        Exigencia::Castellano => t!("castellano"),
        Exigencia::Espanol => t!("español (también latino)"),
        Exigencia::Ingles => t!("inglés"),
        Exigencia::Ninguna => t!("sin exigir"),
    }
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
