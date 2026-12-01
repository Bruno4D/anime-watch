//! Lógica sobre la lista que no depende de la interfaz.

use std::time::{SystemTime, UNIX_EPOCH};

use aw_comun::anilist::{Cambios, Entrada, Estado};

/// Aplica un nuevo progreso a la entrada (localmente) y devuelve los cambios a enviar a AniList,
/// incluyendo cambios de estado automáticos:
/// - avanzar en algo Pendiente/En pausa → Viendo
/// - llegar al último episodio → Completado
pub fn cambiar_progreso(entrada: &mut Entrada, nuevo: i64) -> Option<Cambios> {
    let max = entrada.media.episodios.map(i64::from).unwrap_or(i64::MAX);
    let nuevo = nuevo.clamp(0, max) as u32;
    if nuevo == entrada.progreso {
        return None;
    }
    let mut cambios = Cambios {
        progreso: Some(nuevo),
        ..Default::default()
    };
    if nuevo > entrada.progreso && matches!(entrada.estado, Estado::Planning | Estado::Paused) {
        cambios.estado = Some(Estado::Current);
    }
    if Some(nuevo) == entrada.media.episodios && entrada.estado != Estado::Completed {
        cambios.estado = Some(Estado::Completed);
    }
    entrada.progreso = nuevo;
    if let Some(e) = cambios.estado {
        entrada.estado = e;
    }
    Some(cambios)
}

/// Une dos conjuntos de cambios pendientes; `nuevos` tiene prioridad.
pub fn combinar(previos: Cambios, nuevos: Cambios) -> Cambios {
    Cambios {
        progreso: nuevos.progreso.or(previos.progreso),
        estado: nuevos.estado.or(previos.estado),
        puntuacion: nuevos.puntuacion.or(previos.puntuacion),
    }
}

/// Busca entradas cuyo título contenga el texto (sin distinguir mayúsculas).
pub fn buscar<'a>(lista: &'a [Entrada], texto: &str) -> Vec<&'a Entrada> {
    if let Ok(id) = texto.parse::<u64>()
        && let Some(e) = lista.iter().find(|e| e.media.id == id)
    {
        return vec![e];
    }
    let texto = texto.to_lowercase();
    lista.iter().filter(|e| coincide(e, &texto)).collect()
}

/// `texto` debe venir ya en minúsculas.
pub fn coincide(e: &Entrada, texto: &str) -> bool {
    let t = &e.media.titulo;
    std::iter::once(&t.preferido)
        .chain(t.romaji.iter())
        .chain(t.english.iter())
        .chain(t.native.iter())
        .chain(e.media.synonyms.iter())
        .any(|s| s.to_lowercase().contains(texto))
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

pub fn texto_formato(e: &Entrada) -> &'static str {
    match e.media.formato.as_deref() {
        Some("TV") => "TV",
        Some("TV_SHORT") => "TV corto",
        Some("MOVIE") => "Película",
        Some("SPECIAL") => "Especial",
        Some("OVA") => "OVA",
        Some("ONA") => "ONA",
        Some("MUSIC") => "Música",
        _ => "-",
    }
}

pub fn texto_emision(e: &Entrada) -> &'static str {
    match e.media.emision.as_deref() {
        Some("FINISHED") => "Finalizado",
        Some("RELEASING") => "En emisión",
        Some("NOT_YET_RELEASED") => "Sin estrenar",
        Some("CANCELLED") => "Cancelado",
        Some("HIATUS") => "En pausa",
        _ => "-",
    }
}

/// "Ep 5 en 2d 3h", o vacío si no hay próximo episodio.
pub fn texto_proximo(e: &Entrada) -> String {
    let Some(p) = &e.media.proximo else {
        return String::new();
    };
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format!("Ep {} en {}", p.episodio, duracion_corta(p.emision - ahora))
}

/// Cuántos episodios ya emitidos quedan por ver (si se sabe).
pub fn episodios_disponibles(e: &Entrada) -> Option<u32> {
    let emitidos = match (&e.media.proximo, e.media.episodios) {
        (Some(p), _) => p.episodio.saturating_sub(1),
        (None, Some(total)) if e.media.emision.as_deref() == Some("FINISHED") => total,
        _ => return None,
    };
    Some(emitidos.saturating_sub(e.progreso))
}

fn duracion_corta(segundos: i64) -> String {
    if segundos <= 0 {
        return "ya".into();
    }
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
    use aw_comun::anilist::{Media, Titulo};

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
            },
        }
    }

    #[test]
    fn pendiente_pasa_a_viendo() {
        let mut e = entrada(Estado::Planning, 0, Some(28));
        let c = cambiar_progreso(&mut e, 1).unwrap();
        assert_eq!(c.estado, Some(Estado::Current));
        assert_eq!(e.estado, Estado::Current);
    }

    #[test]
    fn ultimo_episodio_completa() {
        let mut e = entrada(Estado::Current, 27, Some(28));
        let c = cambiar_progreso(&mut e, 28).unwrap();
        assert_eq!(c.estado, Some(Estado::Completed));
    }

    #[test]
    fn no_pasa_del_total_ni_de_cero() {
        let mut e = entrada(Estado::Current, 28, Some(28));
        assert!(cambiar_progreso(&mut e, 29).is_none());
        let mut e = entrada(Estado::Current, 0, Some(28));
        assert!(cambiar_progreso(&mut e, -1).is_none());
    }

    #[test]
    fn retroceder_no_cambia_estado() {
        let mut e = entrada(Estado::Paused, 5, Some(28));
        let c = cambiar_progreso(&mut e, 4).unwrap();
        assert_eq!(c.estado, None);
    }

    #[test]
    fn busca_por_titulo_ingles() {
        let lista = vec![entrada(Estado::Current, 0, None)];
        assert_eq!(buscar(&lista, "beyond").len(), 1);
        assert_eq!(buscar(&lista, "naruto").len(), 0);
    }
}
