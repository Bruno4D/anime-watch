//! Emparejamiento automático: busca en AniList el título de cada serie nueva y lo acepta
//! solo si hay una coincidencia exacta e inequívoca. Lo demás queda «sin identificar».

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use aw_comun::anilist::{self, Cliente, ResultadoBusqueda};
use aw_comun::nombre;
use tokio::sync::mpsc::UnboundedReceiver;
use tracing::{info, warn};

use crate::Estado;
use crate::bd::ahora;

/// Pausa entre búsquedas para respetar el límite de AniList (~30 por minuto).
const PAUSA: Duration = Duration::from_millis(2500);
/// Volver a intentar las series sin coincidencia pasado este tiempo.
const REINTENTAR_FALLIDAS: i64 = 7 * 24 * 3600;

/// Elige el resultado cuyo título normalizado coincide exactamente con la búsqueda.
/// Si varios coinciden, se prefiere el de formato TV; si sigue habiendo empate, ninguno.
/// Si no hay ninguno, prueba a interpretar un número final suelto como temporada
/// («… Seikatsu 2» → «… Seikatsu 2nd Season»).
pub fn elegir(clave: &str, resultados: &[ResultadoBusqueda]) -> Option<(u64, String)> {
    elegir_exacto(clave, resultados).or_else(|| {
        let variante = nombre::variante_temporada(clave)?;
        elegir_exacto(&variante, resultados)
    })
}

/// Texto para la búsqueda en AniList: devuelve los «:» que Windows no admite en nombres.
pub fn texto_busqueda(texto: &str) -> String {
    texto.replace(['ː', '꞉', '∶', '：'], ":")
}

fn elegir_exacto(clave: &str, resultados: &[ResultadoBusqueda]) -> Option<(u64, String)> {
    let exactos: Vec<&ResultadoBusqueda> = resultados
        .iter()
        .filter(|r| r.titulos().any(|t| nombre::normalizar(t) == clave))
        .collect();
    let elegido = match exactos.as_slice() {
        [uno] => *uno,
        [] => return None,
        varios => {
            let tv: Vec<_> = varios
                .iter()
                .filter(|r| r.format.as_deref() == Some("TV"))
                .collect();
            match tv.as_slice() {
                [uno] => **uno,
                _ => return None,
            }
        }
    };
    Some((elegido.id, elegido.titulo.preferido.clone()))
}

pub async fn trabajar(estado: Arc<Estado>, mut rx: UnboundedReceiver<(String, String)>) {
    let cliente = Cliente::new(None);
    let mut hechas: HashSet<String> = HashSet::new();
    while let Some((clave, texto)) = rx.recv().await {
        let pendiente = || {
            estado.emparejando.fetch_sub(1, Ordering::Relaxed);
        };
        if clave.is_empty() || hechas.contains(&clave) {
            pendiente();
            continue;
        }
        match estado.bd.busqueda(&clave) {
            Ok(Some(b)) if b.media_id.is_some() || ahora() - b.fecha < REINTENTAR_FALLIDAS => {
                hechas.insert(clave);
                pendiente();
                continue;
            }
            Err(e) => warn!("error leyendo búsquedas: {e:#}"),
            _ => {}
        }

        loop {
            match cliente.buscar(&texto_busqueda(&texto), 10).await {
                Ok(resultados) => {
                    let elegido = elegir(&clave, &resultados);
                    match &elegido {
                        Some((id, titulo)) => info!("«{texto}» → {titulo} ({id})"),
                        None => info!("«{texto}»: sin coincidencia clara, queda sin identificar"),
                    }
                    let (id, titulo) = elegido.unzip();
                    if let Err(e) = estado.bd.guardar_busqueda(&clave, id, titulo.as_deref()) {
                        warn!("error guardando búsqueda: {e:#}");
                    }
                    hechas.insert(clave.clone());
                    break;
                }
                Err(anilist::Error::Limite(s)) => {
                    warn!("límite de AniList; esperando {s} s");
                    tokio::time::sleep(Duration::from_secs(s.max(5))).await;
                }
                Err(e) => {
                    // Sin conexión u otro error: se reintentará en el próximo escaneo.
                    warn!("no se pudo buscar «{texto}»: {e}");
                    break;
                }
            }
        }
        pendiente();
        tokio::time::sleep(PAUSA).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::anilist::Titulo;

    fn r(id: u64, romaji: &str, english: Option<&str>, format: &str) -> ResultadoBusqueda {
        ResultadoBusqueda {
            id,
            titulo: Titulo {
                preferido: romaji.into(),
                romaji: Some(romaji.into()),
                english: english.map(Into::into),
                native: None,
            },
            synonyms: vec![],
            format: Some(format.into()),
            episodes: None,
            season_year: None,
            status: None,
        }
    }

    #[test]
    fn elige_coincidencia_exacta() {
        let rs = [
            r(
                176301,
                "Kusuriya no Hitorigoto 2nd Season",
                Some("The Apothecary Diaries Season 2"),
                "TV",
            ),
            r(186148, "Maomao no Hitorigoto 2nd Season", None, "ONA"),
        ];
        let clave = nombre::normalizar("Kusuriya no Hitorigoto Season 2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(176301));
        // Por título inglés también.
        let clave = nombre::normalizar("The Apothecary Diaries S2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(176301));
    }

    #[test]
    fn sin_coincidencia_exacta_no_adivina() {
        let rs = [r(1, "Sousou no Frieren 2nd Season", None, "TV")];
        assert_eq!(elegir(&nombre::normalizar("Sousou no Frieren"), &rs), None);
    }

    #[test]
    fn numero_final_como_temporada() {
        let rs = [
            r(21355, "Re:Zero kara Hajimeru Isekai Seikatsu", None, "TV"),
            r(
                108632,
                "Re:Zero kara Hajimeru Isekai Seikatsu 2nd Season",
                None,
                "TV",
            ),
        ];
        let clave = nombre::normalizar("ReːZero kara Hajimeru Isekai Seikatsu 2");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(108632));
        let clave = nombre::normalizar("ReːZero kara Hajimeru Isekai Seikatsu");
        assert_eq!(elegir(&clave, &rs).map(|e| e.0), Some(21355));
        assert_eq!(
            texto_busqueda("ReːZero kara Hajimeru"),
            "Re:Zero kara Hajimeru"
        );
    }

    #[test]
    fn empate_se_resuelve_por_tv_o_nada() {
        let rs = [r(1, "Hyouka", None, "TV"), r(2, "Hyouka", None, "OVA")];
        assert_eq!(elegir("hyouka", &rs).map(|e| e.0), Some(1));
        let rs = [r(1, "Hyouka", None, "TV"), r(2, "Hyouka", None, "TV")];
        assert_eq!(elegir("hyouka", &rs), None);
    }
}
