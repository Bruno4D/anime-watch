//! Por dónde ibas en cada episodio a medias, para seguir ahí al volver a abrirlo.
//!
//! mpv ya sabe guardar la posición (`save-position-on-quit`), pero la guarda por URL, y la
//! URL cambia: en modo local el puerto es nuevo en cada arranque, y con servidor depende de si
//! se entra por la LAN o por WireGuard. Aquí va por anime y episodio.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config;

/// Por debajo de esto no merece la pena seguir: se empieza de cero.
const MINIMO: f64 = 30.0;

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Guardada {
    segundos: f64,
    /// Cuándo se guardó (segundos Unix).
    fecha: u64,
}

pub struct Posiciones {
    /// «media_id:episodio» → posición.
    mapa: HashMap<String, Guardada>,
    /// Si es false (pruebas), no se toca el disco.
    en_disco: bool,
    /// Segundos que se retrocede al seguir, para recordar dónde estabas.
    pub retroceso: f64,
}

impl Default for Posiciones {
    fn default() -> Self {
        Self {
            mapa: HashMap::new(),
            en_disco: false,
            retroceso: 5.0,
        }
    }
}

fn clave(media_id: u64, episodio: u32) -> String {
    format!("{media_id}:{episodio}")
}

fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Posiciones {
    /// Las guardadas en disco, sin las que llevan más de `olvidar_dias` sin tocarse.
    pub fn cargar(retroceso: f64, olvidar_dias: u64) -> Self {
        let limite = ahora().saturating_sub(olvidar_dias * 24 * 3600);
        let mut mapa: HashMap<String, Guardada> = config::cargar_posiciones().unwrap_or_default();
        mapa.retain(|_, g| g.fecha >= limite);
        Self {
            mapa,
            en_disco: true,
            retroceso,
        }
    }

    /// Segundo por el que seguir (ya con el retroceso), si había algo guardado.
    pub fn inicio(&self, media_id: u64, episodio: u32) -> Option<f64> {
        let g = self.mapa.get(&clave(media_id, episodio))?;
        Some((g.segundos - self.retroceso).max(0.0))
    }

    /// Apunta por dónde va. Muy al principio no se guarda nada (y se olvida lo de antes).
    /// `media_id` 0 (un archivo sin anime) no se guarda nunca.
    pub fn apuntar(&mut self, media_id: u64, episodio: u32, segundos: f64) {
        if media_id == 0 {
            return;
        }
        if segundos < MINIMO {
            return self.olvidar(media_id, episodio);
        }
        let g = Guardada {
            segundos,
            fecha: ahora(),
        };
        self.mapa.insert(clave(media_id, episodio), g);
        self.guardar();
    }

    /// Olvida la posición (p. ej. porque ya está visto).
    pub fn olvidar(&mut self, media_id: u64, episodio: u32) {
        if self.mapa.remove(&clave(media_id, episodio)).is_some() {
            self.guardar();
        }
    }

    fn guardar(&self) {
        if self.en_disco {
            let _ = config::guardar_posiciones(&self.mapa);
        }
    }
}

/// «1:05:03» o «12:34».
pub fn texto_tiempo(segundos: f64) -> String {
    let s = segundos.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apunta_olvida_y_retrocede() {
        let mut p = Posiciones::default();
        p.apuntar(1, 3, 600.0);
        assert_eq!(p.inicio(1, 3), Some(595.0));
        assert_eq!(p.inicio(1, 4), None);
        // Volver al principio olvida lo de antes.
        p.apuntar(1, 3, 10.0);
        assert_eq!(p.inicio(1, 3), None);
        p.apuntar(0, 0, 600.0);
        assert_eq!(p.inicio(0, 0), None);
        p.apuntar(1, 3, 600.0);
        p.olvidar(1, 3);
        assert_eq!(p.inicio(1, 3), None);
    }

    #[test]
    fn tiempos() {
        assert_eq!(texto_tiempo(754.9), "12:34");
        assert_eq!(texto_tiempo(3903.0), "1:05:03");
        assert_eq!(texto_tiempo(5.0), "0:05");
    }
}
