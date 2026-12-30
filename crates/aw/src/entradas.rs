//! Lógica sobre las entradas de tu lista que no depende de la interfaz (progreso, emisión, búsqueda…).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use aw_comun::ahora;
use aw_comun::anilist::{Cambios, Entrada, Estado, ProximoEpisodio};

/// Une dos conjuntos de cambios pendientes; `nuevos` tiene prioridad.
pub fn combinar(previos: Cambios, nuevos: Cambios) -> Cambios {
    Cambios {
        progreso: nuevos.progreso.or(previos.progreso),
        estado: nuevos.estado.or(previos.estado),
        puntuacion: nuevos.puntuacion.or(previos.puntuacion),
    }
}

/// Lo que se busca, igual en todas las secciones: tienen que estar todas las palabras, en
/// cualquier orden y sin importar mayúsculas, tildes ni signos. «re zero» y «rezero»
/// encuentran «Re:ZERO», y «frieren s2», «Sousou no Frieren 2nd Season».
pub struct Buscado {
    /// Las palabras tal cual y, si cambian, como quedan en un título normalizado: vale
    /// cualquiera de las dos.
    formas: Vec<Vec<String>>,
    /// Si no tiene letras ni números («!!»), se busca tal cual.
    literal: String,
}

impl Buscado {
    pub fn new(texto: &str) -> Self {
        let palabras = |t: &str| llano(t).split_whitespace().map(str::to_string).collect();
        let mut formas: Vec<Vec<String>> = vec![
            palabras(texto),
            palabras(&aw_comun::nombre::normalizar(texto)),
        ];
        formas.dedup();
        formas.retain(|f| !f.is_empty());
        Self {
            formas,
            literal: texto.trim().to_lowercase(),
        }
    }

    /// Sin nada escrito, todo coincide.
    pub fn vacio(&self) -> bool {
        self.literal.is_empty()
    }

    pub fn esta_en(&self, texto: &str) -> bool {
        if self.formas.is_empty() {
            return texto.to_lowercase().contains(&self.literal);
        }
        let t = plegado(texto);
        self.formas
            .iter()
            .any(|palabras| palabras.iter().all(|p| t.contiene(p)))
    }

    /// Lo lejos que queda de lo buscado, para poner antes lo que más se parece: 0, es justo eso;
    /// 1, empieza por ello; 2, empieza por ello una de sus palabras, y 3, solo lo lleva dentro.
    /// None si no está.
    pub fn distancia(&self, texto: &str) -> Option<u8> {
        if !self.esta_en(texto) {
            return None;
        }
        // Con un espacio delante de cada palabra se ve dónde empiezan.
        let palabras = |v: &[String]| v.iter().map(|p| format!(" {p}")).collect::<String>();
        let buscado = palabras(self.formas.first().map_or(&[], Vec::as_slice));
        let texto: Vec<String> = llano(texto)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let texto = palabras(&texto);
        Some(match texto.find(&buscado) {
            Some(_) if texto == buscado => 0,
            Some(0) => 1,
            Some(_) => 2,
            None => 3,
        })
    }

    /// ¿Está en alguno de los títulos del anime?
    pub fn en_entrada(&self, e: &Entrada) -> bool {
        let t = &e.media.titulo;
        self.vacio()
            || std::iter::once(&t.preferido)
                .chain(t.romaji.iter())
                .chain(t.english.iter())
                .chain(t.native.iter())
                .chain(e.media.synonyms.iter())
                .any(|s| self.esta_en(s))
    }
}

/// El texto en minúsculas, sin tildes ni apóstrofos y con los demás signos como espacios.
fn llano(texto: &str) -> String {
    let mut v = String::with_capacity(texto.len());
    for c in texto.to_lowercase().chars() {
        match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => v.push('a'),
            'é' | 'è' | 'ê' | 'ë' | 'ē' => v.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' => v.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'ø' => v.push('o'),
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => v.push('u'),
            'ñ' => v.push('n'),
            'ç' => v.push('c'),
            // Tildes sueltas (los nombres de archivo de macOS) y apóstrofos.
            '\u{300}'..='\u{36f}' | '\'' | '’' | '`' => {}
            // Dos puntos de los nombres de Windows que para Unicode son letras.
            'ː' | '꞉' => v.push(' '),
            c if c.is_alphanumeric() => v.push(c),
            _ => v.push(' '),
        }
    }
    v
}

/// Un título preparado para buscar en él.
struct Plegado {
    /// Tal cual y, en otra línea, normalizado (si cambia algo), sin tildes ni signos.
    texto: String,
    /// Lo mismo sin espacios, y dónde empieza ahí cada palabra.
    corrido: String,
    inicios: Vec<usize>,
}

impl Plegado {
    fn new(texto: &str) -> Self {
        let mut lineas = vec![llano(texto), llano(&aw_comun::nombre::normalizar(texto))];
        if lineas[0]
            .split_whitespace()
            .eq(lineas[1].split_whitespace())
        {
            lineas.pop();
        }
        let (mut corrido, mut inicios) = (String::new(), Vec::new());
        for linea in &lineas {
            for palabra in linea.split_whitespace() {
                inicios.push(corrido.len());
                corrido.push_str(palabra);
            }
            // Que una palabra no siga en la otra línea.
            corrido.push('\n');
        }
        Self {
            texto: lineas.join("\n"),
            corrido,
            inicios,
        }
    }

    /// ¿Está `p` dentro de una palabra, o empieza por ella alguna saltándose los espacios?
    /// («rezero» en «re zero»)
    fn contiene(&self, p: &str) -> bool {
        self.texto.contains(p)
            || self
                .inicios
                .iter()
                .any(|&i| self.corrido[i..].starts_with(p))
    }
}

/// El título preparado. Se recuerda: una búsqueda mira miles cada vez que se dibuja.
fn plegado(texto: &str) -> Rc<Plegado> {
    const MAXIMO: usize = 20_000;
    thread_local! {
        static VISTOS: RefCell<HashMap<String, Rc<Plegado>>> = RefCell::default();
    }
    VISTOS.with_borrow_mut(|vistos| {
        if let Some(t) = vistos.get(texto) {
            return t.clone();
        }
        let t = Rc::new(Plegado::new(texto));
        if vistos.len() >= MAXIMO {
            vistos.clear();
        }
        vistos.insert(texto.to_string(), t.clone());
        t
    })
}

/// Entradas de tu lista que coinciden con el texto, o la que tiene ese id de AniList.
pub fn buscar<'a>(lista: &'a [Entrada], texto: &str) -> Vec<&'a Entrada> {
    if let Ok(id) = texto.trim().parse::<u64>()
        && let Some(e) = lista.iter().find(|e| e.media.id == id)
    {
        return vec![e];
    }
    let buscado = Buscado::new(texto);
    lista.iter().filter(|e| buscado.en_entrada(e)).collect()
}

/// El anime de tu lista al que se refiere el texto: el único que coincide o, si son varios, el
/// único que se llama justo así o que estás viendo. Si no está claro, todos los que coinciden,
/// primero los que estás viendo.
pub fn elegir<'a>(lista: &'a [Entrada], texto: &str) -> Result<&'a Entrada, Vec<&'a Entrada>> {
    let mut encontrados = buscar(lista, texto);
    let clave = aw_comun::nombre::normalizar(texto);
    let exacto = |e: &Entrada| claves(e).contains(&clave);
    let viendo = |e: &Entrada| matches!(e.estado, Estado::Current | Estado::Repeating);
    // Si estás viendo uno y otro se llama justo así, no se sabe cuál es.
    let (alguno_exacto, alguno_viendo) = (
        encontrados.iter().any(|e| exacto(e)),
        encontrados.iter().any(|e| viendo(e)),
    );
    let mut claros = encontrados
        .iter()
        .filter(|e| (exacto(e) || !alguno_exacto) && (viendo(e) || !alguno_viendo));
    if let (Some(e), None) = (claros.next(), claros.next()) {
        return Ok(e);
    }
    encontrados.sort_by_key(|e| Estado::TODOS.iter().position(|x| *x == e.estado));
    Err(encontrados)
}

/// Títulos normalizados del anime (con las variantes de temporada) para reconocerlo en los
/// nombres de los torrents.
pub fn claves(e: &Entrada) -> Vec<String> {
    let t = &e.media.titulo;
    claves_de(
        std::iter::once(&t.preferido)
            .chain(t.romaji.iter())
            .chain(t.english.iter())
            .chain(e.media.synonyms.iter())
            .map(String::as_str),
    )
}

/// Lo mismo, con los títulos que se sepan de él.
pub fn claves_de<'a>(titulos: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut v = Vec::new();
    for s in titulos {
        let k = aw_comun::nombre::normalizar(s);
        if k.is_empty() {
            continue;
        }
        if let Some(var) = aw_comun::nombre::variante_temporada(&k) {
            v.push(var);
        }
        v.push(k);
    }
    v
}

pub fn texto_progreso(e: &Entrada) -> String {
    match e.media.episodios {
        Some(total) => format!("{}/{}", e.progreso, total),
        None => format!("{}/?", e.progreso),
    }
}

pub fn texto_puntuacion(e: &Entrada) -> String {
    if e.puntuacion <= 0.0 {
        "-".into()
    } else {
        // De 0-100 a 0-10 con un decimal.
        let p = e.puntuacion / 10.0;
        if p.fract() == 0.0 {
            format!("{p:.0}")
        } else {
            format!("{p:.1}")
        }
    }
}

/// «ep 5 en 2d 3h», si se sabe cuándo sale el próximo.
pub fn texto_proximo(p: Option<&ProximoEpisodio>) -> Option<String> {
    let (ep, cuando) = proximo(p)?;
    Some(t!("ep %{ep} en %{cuando}", ep = ep, cuando = cuando).into())
}

/// Próximo episodio y cuánto falta para que se emita («2d 3h»).
pub fn proximo(p: Option<&ProximoEpisodio>) -> Option<(u32, String)> {
    let p = p.filter(|p| !emitido(p))?;
    Some((p.episodio, duracion_corta(p.emision - ahora())))
}

/// ¿Ha salido ya? El «próximo» lo era al cargar la lista: con aw abierto le llega la hora.
fn emitido(p: &ProximoEpisodio) -> bool {
    p.emision <= ahora()
}

/// Situación de emisión del anime, para el indicador y para ordenar
/// (el orden de las variantes es el orden al ordenar por emisión).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Emision {
    Emitiendo,
    PorEstrenar,
    Finalizado,
    Cancelado,
    Desconocida,
}

pub fn emision(e: &Entrada) -> Emision {
    emision_de(e.media.emision.as_deref())
}

/// Emisión según el `status` de AniList.
pub fn emision_de(status: Option<&str>) -> Emision {
    match status {
        // Un anime en pausa (hiatus) sigue sin terminar: se trata como en emisión.
        Some("RELEASING" | "HIATUS") => Emision::Emitiendo,
        Some("NOT_YET_RELEASED") => Emision::PorEstrenar,
        Some("FINISHED") => Emision::Finalizado,
        Some("CANCELLED") => Emision::Cancelado,
        _ => Emision::Desconocida,
    }
}

/// Último episodio emitido de algo en emisión (el anterior al próximo). None si no se emite
/// ahora o aún no ha salido ninguno.
pub fn ultimo_emitido(proximo: Option<&ProximoEpisodio>) -> Option<u32> {
    proximo
        .map(|p| p.episodio - u32::from(!emitido(p) && p.episodio > 0))
        .filter(|&n| n > 0)
}

/// Cuántos episodios ya emitidos quedan por ver (si se sabe).
pub fn episodios_disponibles(e: &Entrada) -> Option<u32> {
    let emitidos = match (&e.media.proximo, e.media.episodios) {
        (Some(p), _) => ultimo_emitido(Some(p)).unwrap_or(0),
        (None, Some(total)) if e.media.emision.as_deref() == Some("FINISHED") => total,
        _ => return None,
    };
    Some(emitidos.saturating_sub(e.progreso))
}

fn duracion_corta(segundos: i64) -> String {
    let (d, h, m) = (
        segundos / 86400,
        (segundos % 86400) / 3600,
        (segundos % 3600) / 60,
    );
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use aw_comun::anilist::{Estado, Media, Titulo};

    #[test]
    fn ultimo_emitido_de_lo_que_se_emite() {
        let p = |episodio, faltan| ProximoEpisodio {
            episodio,
            emision: ahora() + faltan,
        };
        let en_dos_dias = p(6, 2 * 86400 + 30);
        assert_eq!(ultimo_emitido(Some(&en_dos_dias)), Some(5));
        let texto = texto_proximo(Some(&en_dos_dias));
        assert_eq!(texto.as_deref(), Some("ep 6 en 2d 0h"));
        // Aún no ha salido el primero.
        assert_eq!(ultimo_emitido(Some(&p(1, 60))), None);
        assert_eq!(ultimo_emitido(None), None);
        // Le ha llegado la hora con la lista ya cargada: es el último, y no hay próximo.
        assert_eq!(ultimo_emitido(Some(&p(6, -60))), Some(6));
        assert_eq!(texto_proximo(Some(&p(6, -60))), None);
    }

    fn entrada(estado: Estado, progreso: u32, episodios: Option<u32>) -> Entrada {
        Entrada {
            id: 1,
            estado,
            progreso,
            puntuacion: 0.0,
            actualizado: 0,
            media: Media {
                id: 10,
                titulo: Titulo {
                    preferido: "Sousou no Frieren".into(),
                    romaji: None,
                    english: Some("Frieren: Beyond Journey's End".into()),
                    native: None,
                },
                episodios,
                formato: Some("TV".into()),
                emision: Some("FINISHED".into()),
                proximo: None,
                url: String::new(),
                synonyms: vec![],
                ..Default::default()
            },
        }
    }

    #[test]
    fn busca_por_titulo_ingles() {
        let lista = vec![entrada(Estado::Current, 0, None)];
        assert_eq!(buscar(&lista, "beyond").len(), 1);
        assert_eq!(buscar(&lista, "naruto").len(), 0);
        assert_eq!(buscar(&lista, " 10 ").len(), 1, "por id");
    }

    #[test]
    fn elegir_solo_si_esta_claro() {
        let anime = |id: u64, titulo: &str, estado| {
            let mut e = entrada(estado, 1, Some(12));
            e.media.id = id;
            e.media.titulo.preferido = titulo.into();
            e.media.titulo.english = None;
            e
        };
        let elegido = |lista: &[Entrada], texto: &str| match elegir(lista, texto) {
            Ok(e) => vec![e.media.id],
            Err(varios) => varios.iter().map(|e| e.media.id).collect(),
        };
        let mut lista = vec![
            anime(1, "Sousou no Frieren", Estado::Completed),
            anime(2, "Sousou no Frieren 2nd Season", Estado::Current),
            anime(3, "Dandadan", Estado::Planning),
        ];
        // El único que coincide, por su id, o el único que estás viendo.
        assert_eq!(elegido(&lista, "danda"), [3]);
        assert_eq!(elegido(&lista, "1"), [1]);
        assert_eq!(elegido(&lista, "frieren"), [2]);
        // Uno se llama justo así y se ve otro: no está claro (primero, el que se ve).
        assert_eq!(elegido(&lista, "sousou no frieren"), [2, 1]);
        // Sin ver ninguno, el que se llama justo así.
        lista[1].estado = Estado::Planning;
        assert_eq!(elegido(&lista, "sousou no frieren"), [1]);
        assert_eq!(elegido(&lista, "frieren"), [2, 1]);
        assert!(elegido(&lista, "naruto").is_empty());
    }

    #[test]
    fn primero_lo_que_mas_se_parece() {
        let distancia = |buscado: &str, texto: &str| Buscado::new(buscado).distancia(texto);
        assert_eq!(distancia("war", "War"), Some(0));
        assert_eq!(distancia("male", "Male Harem"), Some(1));
        assert_eq!(distancia("war", "Cold War"), Some(2));
        assert_eq!(distancia("male harem", "Female Harem"), Some(3));
        assert_eq!(distancia("harem male", "Male Harem"), Some(3));
        assert_eq!(distancia("war", "School"), None);
        // Con tildes, signos y espacios de más.
        assert_eq!(distancia(" accion", "Acción"), Some(0));
        assert_eq!(distancia("sci fi", "Sci-Fi"), Some(0));
        // Solo signos: están, y nada más.
        assert_eq!(distancia("-", "4-koma"), Some(1));
        assert_eq!(distancia("+", "4-koma"), None);
    }

    #[test]
    fn buscar_tolera_signos_tildes_y_orden() {
        let si = |texto: &str, titulo: &str| {
            assert!(Buscado::new(texto).esta_en(titulo), "{texto} en {titulo}");
        };
        let no = |texto: &str, titulo: &str| {
            assert!(!Buscado::new(texto).esta_en(titulo), "{texto} en {titulo}");
        };
        let rezero = "Re:ZERO -Starting Life in Another World-";
        for t in ["re zero", "rezero", "RE:ZERO", "re:z", "another zero", ""] {
            si(t, rezero);
        }
        si("re zero", "ReːZero S01E01.mkv");
        si("pokemon", "Pokémon");
        si("pokémon", "Pokemon");
        si("jojos", "JoJo's Bizarre Adventure");
        si("jojo's", "JoJo no Kimyou na Bouken: JoJo’s");
        si("sousou", "Sōsō no Frieren");
        si("soso", "Sōsō no Frieren");
        si("葬送", "葬送のフリーレン");
        // Las temporadas, se escriban como se escriban (y a medio escribir).
        for t in ["frieren s2", "frieren season 2", "frieren 2nd", "2nd sea"] {
            si(t, "Sousou no Frieren 2nd Season");
        }
        // En medio de una palabra sí, pero no a caballo entre dos.
        si("eta", "Zeta");
        no("eta", "The Tale");
        si("ababa", "Xab aba ba");
        no("frieren naruto", "Sousou no Frieren");
        // Solo signos: tal cual.
        si("!!", "K-ON!!");
        no("!!", "K-ON!");
    }
}
