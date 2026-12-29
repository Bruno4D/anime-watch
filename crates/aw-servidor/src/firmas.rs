//! Enlaces firmados a un vídeo, para los reproductores que no pueden mandar la cabecera
//! `Authorization` (VLC y casi todos menos mpv).
//!
//! La URL lleva la ruta, cuándo caduca, quién la pidió y una firma HMAC-SHA256 de las tres
//! cosas con una clave aleatoria que solo conoce el servidor. Vale para ese archivo y nada
//! más, caduca sola (`DURACION`) y deja de valer si se quita el dispositivo que la pidió. El
//! token nunca va en la URL.

use std::time::Duration;

use anyhow::Result;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::dispositivos::Identidad;

/// Lo que vale un enlace: de sobra para ver un episodio (o dejarlo en pausa un rato).
pub const DURACION: Duration = Duration::from_secs(12 * 3600);

pub struct Firmador {
    clave: Vec<u8>,
}

/// Datos de un enlace firmado (los de la query, ya leídos).
#[derive(Debug, PartialEq)]
pub struct Enlace {
    pub caduca: i64,
    /// Id del dispositivo que lo pidió; 0 = el token maestro.
    pub quien: u64,
    pub firma: String,
}

impl Firmador {
    pub fn new(clave: Vec<u8>) -> Self {
        Self { clave }
    }

    /// Clave nueva para guardar (32 bytes aleatorios).
    pub fn clave_nueva() -> Result<Vec<u8>> {
        let mut c = vec![0u8; 32];
        getrandom::fill(&mut c).map_err(|e| anyhow::anyhow!("sin números aleatorios: {e}"))?;
        Ok(c)
    }

    fn calcular(&self, ruta: &str, caduca: i64, quien: u64) -> Hmac<Sha256> {
        let mut m =
            Hmac::<Sha256>::new_from_slice(&self.clave).expect("HMAC acepta cualquier clave");
        // Separadores que no pueden salir en los números: la ruta va al final.
        m.update(format!("{caduca}\n{quien}\n{ruta}").as_bytes());
        m
    }

    /// Query de un enlace a `ruta` (relativa a la biblioteca) para `quien`, desde `ahora`.
    pub fn firmar(&self, ruta: &str, quien: Identidad, ahora: i64) -> String {
        let caduca = ahora + DURACION.as_secs() as i64;
        let quien = id(quien);
        let firma = hex(&self.calcular(ruta, caduca, quien).finalize().into_bytes());
        format!("caduca={caduca}&quien={quien}&firma={firma}")
    }

    /// ¿Vale el enlace para `ruta` ahora? (Que el dispositivo siga existiendo lo mira quien
    /// llama.)
    pub fn valido(&self, ruta: &str, e: &Enlace, ahora: i64) -> bool {
        if e.caduca < ahora {
            return false;
        }
        let Some(firma) = de_hex(&e.firma) else {
            return false;
        };
        // verify_slice compara en tiempo constante.
        self.calcular(ruta, e.caduca, e.quien)
            .verify_slice(&firma)
            .is_ok()
    }
}

fn id(quien: Identidad) -> u64 {
    match quien {
        Identidad::Maestro => 0,
        Identidad::Dispositivo(id) => id,
    }
}

/// Los parámetros de un enlace firmado en una query, si están todos.
pub fn leer_query(query: &str) -> Option<Enlace> {
    let (mut caduca, mut quien, mut firma) = (None, None, None);
    for par in query.split('&') {
        match par.split_once('=') {
            Some(("caduca", v)) => caduca = v.parse().ok(),
            Some(("quien", v)) => quien = v.parse().ok(),
            Some(("firma", v)) => firma = Some(v.to_string()),
            _ => {}
        }
    }
    Some(Enlace {
        caduca: caduca?,
        quien: quien?,
        firma: firma?,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn de_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firma_y_comprueba() {
        let f = Firmador::new(vec![7; 32]);
        let q = f.firmar("Serie/01.mkv", Identidad::Dispositivo(3), 1000);
        let e = leer_query(&q).unwrap();
        assert_eq!(e.quien, 3);
        assert!(f.valido("Serie/01.mkv", &e, 1000));
        // Otro archivo, caducado, otra clave, otro dispositivo o firma tocada: no.
        assert!(!f.valido("Serie/02.mkv", &e, 1000));
        assert!(!f.valido("Serie/01.mkv", &e, 1000 + DURACION.as_secs() as i64 + 1));
        assert!(!Firmador::new(vec![8; 32]).valido("Serie/01.mkv", &e, 1000));
        let otro = Enlace {
            quien: 4,
            ..leer_query(&q).unwrap()
        };
        assert!(!f.valido("Serie/01.mkv", &otro, 1000));
        let mut tocada = leer_query(&q).unwrap();
        tocada.firma.replace_range(
            0..1,
            if tocada.firma.starts_with('0') {
                "1"
            } else {
                "0"
            },
        );
        assert!(!f.valido("Serie/01.mkv", &tocada, 1000));
        assert!(leer_query("caduca=1&quien=2").is_none());
        let mut corta = leer_query(&q).unwrap();
        corta.firma.truncate(10);
        assert!(!f.valido("Serie/01.mkv", &corta, 1000));
    }
}
