//! Emparejamiento automático: busca en AniList el título de cada serie nueva y lo acepta
//! solo si hay una coincidencia exacta e inequívoca. Lo demás queda «sin identificar».

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use aw_comun::ahora;
use aw_comun::anilist::{self, Cliente, ResultadoBusqueda};
use aw_comun::nombre;
use tokio::sync::mpsc::UnboundedReceiver;
use tracing::{info, warn};

use crate::Estado;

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

/// Trabajo para el proceso que consulta AniList (de uno en uno, respetando el límite).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tarea {
    /// Buscar el título de una serie: (clave normalizada, texto de búsqueda).
    Buscar(String, String),
    /// Averiguar episodios y secuela de un anime (para la numeración continua).
    Medio(u64),
}

pub async fn trabajar(estado: Arc<Estado>, mut rx: UnboundedReceiver<Tarea>) {
    let cliente = Cliente::new(None);
    let mut hechas: HashSet<Tarea> = HashSet::new();
    while let Some(tarea) = rx.recv().await {
        let consultado = if hechas.contains(&tarea) {
            false
        } else {
            match &tarea {
                Tarea::Buscar(clave, texto) => buscar(&estado, &cliente, clave, texto).await,
                Tarea::Medio(id) => medio(&estado, &cliente, *id).await,
            }
        };
        hechas.insert(tarea);
        if consultado {
            // Lo nuevo puede haber vinculado archivos a anime de los que aún no se sabe el
            // número de episodios, o haber pasado episodios a una secuela desconocida.
            match estado.bd.medios_que_faltan() {
                Ok(ids) => {
                    for id in ids {
                        if !hechas.contains(&Tarea::Medio(id)) {
                            estado.encolar(Tarea::Medio(id));
                        }
                    }
                }
                Err(e) => warn!("error buscando anime sin datos: {e:#}"),
            }
        }
        estado.emparejando.fetch_sub(1, Ordering::Relaxed);
        if consultado {
            tokio::time::sleep(PAUSA).await;
        }
    }
}

/// Repite una consulta a AniList mientras el problema sea el límite de peticiones.
async fn con_reintentos<T, F, Fut>(mut consulta: F) -> Result<T, anilist::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, anilist::Error>>,
{
    loop {
        match consulta().await {
            Err(anilist::Error::Limite(s)) => {
                warn!("límite de AniList; esperando {s} s");
                tokio::time::sleep(Duration::from_secs(s.max(5))).await;
            }
            r => return r,
        }
    }
}

/// Devuelve si ha consultado AniList.
async fn buscar(estado: &Estado, cliente: &Cliente, clave: &str, texto: &str) -> bool {
    if clave.is_empty() {
        return false;
    }
    match estado.bd.busqueda(clave) {
        Ok(Some(b)) if b.media_id.is_some() || ahora() - b.fecha < REINTENTAR_FALLIDAS => {
            return false;
        }
        Err(e) => warn!("error leyendo búsquedas: {e:#}"),
        _ => {}
    }
    let consulta = texto_busqueda(texto);
    match con_reintentos(|| cliente.buscar(&consulta, 10)).await {
        Ok(resultados) => {
            let elegido = elegir(clave, &resultados);
            match &elegido {
                Some((id, titulo)) => info!("«{texto}» → {titulo} ({id})"),
                None => info!("«{texto}»: sin coincidencia clara, queda sin identificar"),
            }
            let (id, titulo) = elegido.unzip();
            if let Err(e) = estado.bd.guardar_busqueda(clave, id, titulo.as_deref()) {
                warn!("error guardando búsqueda: {e:#}");
            }
        }
        // Sin conexión u otro error: se reintentará en el próximo arranque o escaneo.
        Err(e) => warn!("no se pudo buscar «{texto}»: {e}"),
    }
    true
}

async fn medio(estado: &Estado, cliente: &Cliente, id: u64) -> bool {
    match con_reintentos(|| cliente.info_medio(id)).await {
        Ok(m) => {
            info!(
                "{} ({id}): {} episodios, secuela {:?}",
                m.titulo,
                m.episodios.map_or("?".to_string(), |n| n.to_string()),
                m.secuela
            );
            if let Err(e) = estado.bd.guardar_medio(&m) {
                warn!("error guardando datos del anime {id}: {e:#}");
            }
        }
        Err(e) => warn!("no se pudieron consultar los datos del anime {id}: {e}"),
    }
    true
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
            nota_media: None,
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
