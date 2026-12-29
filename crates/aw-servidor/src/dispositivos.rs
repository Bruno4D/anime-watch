//! Dispositivos vinculados: cada uno (un navegador, el `aw` de otro PC) tiene su propio token,
//! que se puede revocar sin tocar los demás. Se vinculan con un código de un solo uso que se
//! pide desde un dispositivo ya autorizado.
//!
//! - Los tokens solo se guardan como su SHA-256: una copia de la base de datos no da acceso.
//! - Los códigos viven en memoria (se pierden al reiniciar el servidor), caducan a los
//!   10 minutos y valen una sola vez.
//! - Contra la fuerza bruta: tras `MAX_FALLOS` intentos fallidos en `VENTANA_FALLOS` se anulan
//!   todos los códigos activos. Con 40 bits por código, acertar uno es imposible en la práctica.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use sha2::{Digest, Sha256};

/// Cuánto vale un código.
pub const DURACION_CODIGO: Duration = Duration::from_secs(10 * 60);
/// Códigos activos a la vez como mucho (el más viejo se descarta).
const MAX_CODIGOS: usize = 5;
const MAX_FALLOS: usize = 10;
const VENTANA_FALLOS: Duration = Duration::from_secs(10 * 60);
/// Caracteres de un código: base32 de Crockford (sin I, L, O ni U, que se confunden).
const ALFABETO: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LARGO_CODIGO: usize = 8;
/// Prefijo de los tokens de dispositivo (para reconocerlos si aparecen en algún sitio).
const PREFIJO_TOKEN: &str = "awd_";

/// Quién hace una petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identidad {
    /// Con el token de la configuración del servidor.
    Maestro,
    /// Con el token de un dispositivo vinculado (su id).
    Dispositivo(u64),
}

struct Codigo {
    /// Normalizado (sin guion, en mayúsculas).
    texto: String,
    caduca: Instant,
}

/// Códigos de vinculación pendientes.
#[derive(Default)]
pub struct Codigos {
    activos: Mutex<Vec<Codigo>>,
    fallos: Mutex<VecDeque<Instant>>,
}

impl Codigos {
    /// Crea un código nuevo y lo devuelve para enseñarlo («K7QP-3MXD»).
    pub fn nuevo(&self) -> Result<String> {
        let mut bytes = [0u8; LARGO_CODIGO];
        getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("sin números aleatorios: {e}"))?;
        // 256 es múltiplo de 32: tomar el resto no sesga los caracteres.
        let texto: String = bytes
            .iter()
            .map(|b| ALFABETO[usize::from(*b) % 32] as char)
            .collect();
        let ahora = Instant::now();
        let mut activos = self.activos.lock().unwrap_or_else(|e| e.into_inner());
        activos.retain(|c| c.caduca > ahora);
        if activos.len() >= MAX_CODIGOS {
            activos.remove(0);
        }
        activos.push(Codigo {
            texto: texto.clone(),
            caduca: ahora + DURACION_CODIGO,
        });
        Ok(format!("{}-{}", &texto[..4], &texto[4..]))
    }

    /// Gasta un código: true si era válido (y ya no vale más).
    pub fn canjear(&self, escrito: &str) -> bool {
        let ahora = Instant::now();
        let escrito = normalizar(escrito);
        let mut activos = self.activos.lock().unwrap_or_else(|e| e.into_inner());
        activos.retain(|c| c.caduca > ahora);
        // Comparar con todos, sin parar en el primero que coincida.
        let pos = activos.iter().fold(None, |pos, c| {
            if iguales(c.texto.as_bytes(), escrito.as_bytes()) {
                Some(&c.texto)
            } else {
                pos
            }
        });
        if let Some(texto) = pos.cloned() {
            activos.retain(|c| c.texto != texto);
            return true;
        }
        let mut fallos = self.fallos.lock().unwrap_or_else(|e| e.into_inner());
        fallos.retain(|t| ahora.duration_since(*t) < VENTANA_FALLOS);
        fallos.push_back(ahora);
        if fallos.len() >= MAX_FALLOS {
            tracing::warn!(
                "{MAX_FALLOS} códigos de vinculación erróneos seguidos: se anulan los activos"
            );
            activos.clear();
            fallos.clear();
        }
        false
    }
}

/// Lo escrito por el usuario, tal como se guarda: sin espacios ni guiones, en mayúsculas y con
/// las letras que se confunden pasadas a su número (O → 0, I y L → 1).
fn normalizar(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect()
}

/// Token nuevo para un dispositivo.
pub fn nuevo_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("sin números aleatorios: {e}"))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{PREFIJO_TOKEN}{hex}"))
}

/// Huella de un token, que es lo que se guarda.
pub fn huella(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// ¿Puede ser un token de dispositivo? (Para no consultar la base de datos con cualquier cosa.)
pub fn parece_token(token: &str) -> bool {
    token
        .strip_prefix(PREFIJO_TOKEN)
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Nombre válido para un dispositivo: lo escrito, sin caracteres de control y sin pasar de
/// 60 caracteres.
pub fn limpiar_nombre(nombre: &str) -> Option<String> {
    let limpio: String = nombre
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    let limpio = limpio.trim();
    (!limpio.is_empty()).then(|| limpio.to_string())
}

/// Comparación en tiempo constante para no filtrar secretos por tiempos de respuesta.
pub fn iguales(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_codigo_vale_una_vez() {
        let c = Codigos::default();
        let codigo = c.nuevo().unwrap();
        assert_eq!(codigo.len(), 9);
        assert_eq!(&codigo[4..5], "-");
        // Se acepta como se haya escrito: minúsculas, sin guion, O por 0…
        let escrito = codigo.to_lowercase().replace('-', " ").replace('0', "o");
        assert!(c.canjear(&escrito));
        assert!(!c.canjear(&codigo));
    }

    #[test]
    fn demasiados_fallos_anulan_los_codigos() {
        let c = Codigos::default();
        let codigo = c.nuevo().unwrap();
        for _ in 0..MAX_FALLOS {
            assert!(!c.canjear("AAAA-AAAA"));
        }
        assert!(!c.canjear(&codigo));
        // Uno nuevo sí vale.
        let otro = c.nuevo().unwrap();
        assert!(c.canjear(&otro));
    }

    #[test]
    fn caducan() {
        let c = Codigos::default();
        let codigo = c.nuevo().unwrap();
        c.activos.lock().unwrap()[0].caduca = Instant::now() - Duration::from_secs(1);
        assert!(!c.canjear(&codigo));
    }

    #[test]
    fn como_mucho_unos_pocos_a_la_vez() {
        let c = Codigos::default();
        let primero = c.nuevo().unwrap();
        for _ in 0..MAX_CODIGOS {
            c.nuevo().unwrap();
        }
        assert!(!c.canjear(&primero));
    }

    #[test]
    fn tokens_y_nombres() {
        let t = nuevo_token().unwrap();
        assert!(parece_token(&t));
        assert_ne!(t, nuevo_token().unwrap());
        assert!(!parece_token("awd_123"));
        assert!(!parece_token(&t.replace("awd_", "xxx_")));
        assert_eq!(huella(&t).len(), 32);
        assert_eq!(
            limpiar_nombre("  Firefox\n en Windows ").as_deref(),
            Some("Firefox en Windows")
        );
        assert_eq!(limpiar_nombre(" \u{7} "), None);
        assert_eq!(limpiar_nombre(&"x".repeat(100)).unwrap().len(), 60);
    }
}
