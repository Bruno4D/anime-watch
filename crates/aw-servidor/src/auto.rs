//! Descargas automáticas: cada cierto tiempo busca en nyaa los episodios nuevos de los anime
//! seguidos y descarga los del grupo elegido que tengan castellano confirmado en la página del
//! torrent o, si la página no lo dice, en la cabecera del vídeo (ver `cabecera`).

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use aw_comun::api::{Archivo, PeticionDescarga, Seguimiento};
use aw_comun::nombre::{self, normalizar};
use aw_comun::nyaa::{self, Resultado};
use aw_comun::subs::Subs;
use tracing::{info, warn};

use crate::Estado;
use crate::cabecera;
use crate::qbit::{Torrent, nombre_carpeta};

/// Cada cuánto se revisan los anime seguidos.
const INTERVALO: Duration = Duration::from_secs(15 * 60);
/// Máximo de episodios por anime en cada revisión (por si se sigue desde muy atrás).
const MAXIMO_POR_REVISION: usize = 6;
/// Máximo de cabeceras de vídeo que se comprueban por anime en cada revisión (cada una
/// puede tardar minutos).
const MAXIMO_CABECERAS: usize = 2;

pub async fn trabajar(estado: Arc<Estado>) {
    // Sin la interfaz web de qBittorrent no se sabe qué está ya en camino.
    if !estado.qbit.interfaz_web() {
        return;
    }
    // Dar tiempo a que termine el primer escaneo y se identifique la biblioteca.
    tokio::time::sleep(Duration::from_secs(30)).await;
    loop {
        if let Err(e) = pasada(&estado).await {
            warn!("error en las descargas automáticas: {e:#}");
        }
        tokio::select! {
            _ = estado.aviso_auto.notified() => {}
            _ = tokio::time::sleep(INTERVALO) => {}
        }
    }
}

async fn pasada(estado: &Estado) -> Result<()> {
    let seguimientos = estado.bd.seguimientos()?;
    if seguimientos.is_empty() {
        return Ok(());
    }
    let torrents = match estado.qbit.torrents().await {
        Ok(mut t) => {
            t.retain(|t| t.category != crate::cabecera::CATEGORIA);
            t
        }
        Err(e) => {
            // Sin qBittorrent no se puede descargar ni saber qué está en curso.
            let texto = format!("qBittorrent no responde: {e}");
            for s in &seguimientos {
                estado.bd.estado_seguimiento(s.media_id, &texto)?;
            }
            return Ok(());
        }
    };
    let biblioteca = estado.bd.biblioteca()?;
    for s in &seguimientos {
        let texto = match revisar(estado, s, &biblioteca, &torrents).await {
            Ok(t) => t,
            Err(e) => format!("error: {e:#}"),
        };
        estado.bd.estado_seguimiento(s.media_id, &texto)?;
    }
    Ok(())
}

/// Episodios (en la numeración de los torrents) que ya están o vienen de camino.
fn episodios_que_hay(
    s: &Seguimiento,
    biblioteca: &[Archivo],
    torrents: &[Torrent],
) -> HashSet<u32> {
    let mut ya: HashSet<u32> = s.descargados.iter().copied().collect();
    let carpeta = format!("{}/", nombre_carpeta(&s.titulo_anime));
    let titulo = normalizar(&s.titulo_torrent);
    for a in biblioteca {
        if a.media_id == Some(s.media_id) || a.ruta.starts_with(&carpeta) {
            ya.extend(a.analisis.episodio);
            ya.extend(a.episodio);
        }
    }
    for t in torrents {
        let an = nombre::analizar(&t.name);
        if normalizar(&an.titulo) == titulo {
            ya.extend(an.episodio);
        }
    }
    ya
}

/// Candidatos de cada episodio que falta, de menor a mayor episodio y, dentro de cada uno,
/// del preferido al peor (versión más nueva, HEVC, más semillas).
fn candidatos<'a>(
    s: &Seguimiento,
    resultados: &'a [Resultado],
    ya: &HashSet<u32>,
) -> BTreeMap<u32, Vec<&'a Resultado>> {
    let titulo = normalizar(&s.titulo_torrent);
    let mut por_episodio: BTreeMap<u32, Vec<&Resultado>> = BTreeMap::new();
    for r in resultados {
        let a = &r.analisis;
        let Some(ep) = a.episodio else { continue };
        let del_grupo = a
            .grupo
            .as_deref()
            .is_some_and(|g| g.eq_ignore_ascii_case(&s.grupo));
        let resolucion = match (&s.resolucion, &a.resolucion) {
            (Some(quiero), Some(es)) => quiero.eq_ignore_ascii_case(es),
            (Some(_), None) => false,
            (None, _) => true,
        };
        let suelto = a.episodio_fin.is_none_or(|f| f == ep);
        if del_grupo
            && resolucion
            && suelto
            && !a.extra
            && !r.remake
            && ep >= s.desde_episodio
            && !ya.contains(&ep)
            && normalizar(&a.titulo) == titulo
        {
            por_episodio.entry(ep).or_default().push(r);
        }
    }
    for v in por_episodio.values_mut() {
        v.sort_by_key(|r| {
            (
                std::cmp::Reverse(r.analisis.version.unwrap_or(1)),
                std::cmp::Reverse(es_hevc(&r.titulo)),
                std::cmp::Reverse(r.seeders),
            )
        });
    }
    por_episodio
}

/// Si el título dice que el vídeo es HEVC (H.265, x265): ocupa menos con la misma calidad.
fn es_hevc(titulo: &str) -> bool {
    let t = titulo.to_lowercase().replace(['.', '-', ' '], "");
    ["hevc", "x265", "h265"].iter().any(|c| t.contains(c))
}

/// Revisa un anime y descarga lo que toque. Devuelve el texto de estado.
async fn revisar(
    estado: &Estado,
    s: &Seguimiento,
    biblioteca: &[Archivo],
    torrents: &[Torrent],
) -> Result<String> {
    let ya = episodios_que_hay(s, biblioteca, torrents);
    let resultados = estado
        .buscador
        .buscar(&format!("{} {}", s.grupo, s.consulta), nyaa::CAT_ANIME)
        .await?;
    let mut descargados = Vec::new();
    let mut sin_castellano = Vec::new();
    let mut cabeceras = 0;
    for (ep, opciones) in candidatos(s, &resultados, &ya) {
        if descargados.len() >= MAXIMO_POR_REVISION {
            break;
        }
        let mut elegido = None;
        let mut mejor_rechazo = None;
        let mut por_cabecera = Vec::new();
        for r in opciones {
            let c = estado
                .buscador
                .comprobar(&estado.bd, r.id, false)
                .await?
                .unwrap_or_else(|| r.comprobacion.clone());
            // Solo con castellano confirmado en la página del torrent…
            if c.subs == Subs::Castellano && c.confirmado {
                elegido = Some(r);
                break;
            }
            mejor_rechazo.get_or_insert(c.subs);
            // …o en la cabecera del vídeo, si la página no deja claro que no lo hay.
            let descartado = c.confirmado && matches!(c.subs, Subs::Latino | Subs::No);
            if !descartado && cabecera::hash_valido(&r.info_hash) {
                por_cabecera.push(r);
            }
        }
        if elegido.is_none() {
            for r in por_cabecera {
                if cabeceras >= MAXIMO_CABECERAS {
                    break;
                }
                cabeceras += 1;
                match cabecera::comprobar(estado, r.id, &r.info_hash, false).await {
                    Ok(c) if c.subs == Subs::Castellano => {
                        elegido = Some(r);
                        break;
                    }
                    Ok(c) => mejor_rechazo = Some(c.subs),
                    Err(e) => warn!("cabecera de «{}»: {e:#}", r.titulo),
                }
            }
        }
        let Some(r) = elegido else {
            sin_castellano.push((ep, mejor_rechazo.unwrap_or(Subs::Desconocido)));
            continue;
        };
        estado
            .descargar(&PeticionDescarga {
                url_torrent: r.url_torrent.clone(),
                carpeta: Some(s.titulo_anime.clone()),
                media_id: Some(s.media_id),
                titulo_anime: Some(s.titulo_anime.clone()),
            })
            .await?;
        estado.bd.anotar_auto_descarga(s.media_id, ep, r.id)?;
        info!(
            "descarga automática: «{}» ep {ep} ({})",
            s.titulo_anime, r.titulo
        );
        descargados.push(ep);
    }
    Ok(texto_estado(&descargados, &sin_castellano))
}

fn texto_estado(descargados: &[u32], sin_castellano: &[(u32, Subs)]) -> String {
    let mut partes = Vec::new();
    if !descargados.is_empty() {
        let eps: Vec<String> = descargados.iter().map(u32::to_string).collect();
        partes.push(format!("descargando ep {}", eps.join(", ")));
    }
    for (ep, subs) in sin_castellano {
        let motivo = match subs {
            Subs::Latino => "solo latino",
            Subs::No => "sin español",
            Subs::Espanol => "español sin confirmar si es castellano",
            _ => "castellano sin confirmar",
        };
        partes.push(format!("ep {ep} salido pero {motivo}: no se descarga"));
    }
    if partes.is_empty() {
        "al día".into()
    } else {
        partes.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::subs::Comprobacion;

    fn resultado(id: u64, titulo: &str, seeders: u32) -> Resultado {
        Resultado {
            id,
            titulo: titulo.into(),
            url_torrent: format!("https://nyaa.si/download/{id}.torrent"),
            info_hash: String::new(),
            fecha: 0,
            seeders,
            leechers: 0,
            descargas: 0,
            categoria: String::new(),
            tamaño: 0,
            trusted: false,
            remake: false,
            analisis: nombre::analizar(titulo),
            comprobacion: Comprobacion {
                subs: Subs::Desconocido,
                confirmado: false,
                detalle: vec![],
            },
        }
    }

    fn seguimiento() -> Seguimiento {
        Seguimiento {
            media_id: 1,
            titulo_anime: "Sayonara Lara".into(),
            consulta: "Sayonara Lara".into(),
            titulo_torrent: "Sayonara Lara".into(),
            grupo: "Erai-raws".into(),
            resolucion: Some("1080p".into()),
            desde_episodio: 3,
            descargados: vec![],
            revisado: None,
            estado: None,
        }
    }

    #[test]
    fn elige_grupo_resolucion_y_episodios_que_faltan() {
        let rs = [
            resultado(
                1,
                "[Erai-raws] Sayonara Lara - 02 [1080p CR WEB-DL AVC AAC][MultiSub]",
                50,
            ),
            resultado(
                2,
                "[Erai-raws] Sayonara Lara - 03 [1080p CR WEB-DL AVC AAC][MultiSub]",
                50,
            ),
            resultado(
                3,
                "[Erai-raws] Sayonara Lara - 04 [720p CR WEB-DL AVC AAC][MultiSub]",
                90,
            ),
            resultado(
                4,
                "[Erai-raws] Sayonara Lara - 04 [1080p CR WEB-DL AVC AAC][MultiSub]",
                40,
            ),
            resultado(
                5,
                "[Erai-raws] Sayonara Lara - 04v2 [1080p CR WEB-DL AVC AAC][MultiSub]",
                5,
            ),
            resultado(
                6,
                "[SubsPlease] Sayonara Lara - 05 (1080p) [ABCD1234].mkv",
                300,
            ),
            resultado(
                7,
                "[Erai-raws] Sayonara Lara Special - 05 [1080p CR WEB-DL][MultiSub]",
                9,
            ),
            resultado(8, "[Erai-raws] Sayonara Lara - 01 ~ 04 [1080p][Batch]", 99),
        ];
        let ya: HashSet<u32> = [3].into();
        let c = candidatos(&seguimiento(), &rs, &ya);
        // Ep 2 es anterior a «desde», el 3 ya está, el 5 es de otro grupo u otra serie.
        assert_eq!(c.keys().copied().collect::<Vec<_>>(), [4]);
        // La v2 primero aunque tenga menos semillas; la de 720p fuera.
        let ids: Vec<u64> = c[&4].iter().map(|r| r.id).collect();
        assert_eq!(ids, [5, 4]);
    }

    #[test]
    fn prefiere_hevc_tras_la_version() {
        let rs = [
            resultado(
                1,
                "[Erai-raws] Sayonara Lara - 04 [1080p CR WEB-DL AVC AAC]",
                90,
            ),
            resultado(
                2,
                "[Erai-raws] Sayonara Lara - 04 [1080p CR WEBRip HEVC AAC]",
                10,
            ),
            resultado(
                3,
                "[Erai-raws] Sayonara Lara - 04v2 [1080p CR WEB-DL AVC AAC]",
                5,
            ),
            resultado(4, "[Erai-raws] Sayonara Lara - 05 [1080p x264]", 50),
        ];
        let c = candidatos(&seguimiento(), &rs, &HashSet::new());
        let ids: Vec<u64> = c[&4].iter().map(|r| r.id).collect();
        assert_eq!(ids, [3, 2, 1]);
        // Sin HEVC se sigue descargando el que haya.
        assert_eq!(c[&5].len(), 1);
    }

    #[test]
    fn detecta_hevc() {
        assert!(es_hevc("[Judas] Serie - 01 [1080p][HEVC x265 10bit]"));
        assert!(es_hevc("Serie.S01E01.1080p.WEB.H.265-Grupo"));
        assert!(es_hevc("Serie S01E01 1080p H 265"));
        assert!(!es_hevc("[Erai-raws] Serie - 01 [1080p CR WEB-DL AVC AAC]"));
        assert!(!es_hevc("Serie.S01E01.1080p.WEB.x264"));
    }

    #[test]
    fn episodios_ya_presentes() {
        let s = Seguimiento {
            descargados: vec![7],
            ..seguimiento()
        };
        let analisis = nombre::analizar("[Erai-raws] Sayonara Lara - 05 [1080p].mkv");
        let archivo = Archivo {
            ruta: "Sayonara Lara/[Erai-raws] Sayonara Lara - 05 [1080p].mkv".into(),
            tamaño: 1,
            modificado: 0,
            episodio: analisis.episodio,
            analisis,
            media_id: None,
            titulo_anime: None,
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        };
        let torrent: Torrent = serde_json::from_value(serde_json::json!({
            "hash": "x", "name": "[Erai-raws] Sayonara Lara - 06 [1080p][MultiSub].mkv",
            "progress": 0.3, "dlspeed": 0, "eta": 0, "state": "downloading",
            "size": 1, "added_on": 0
        }))
        .unwrap();
        let ya = episodios_que_hay(&s, &[archivo], &[torrent]);
        assert_eq!(ya, [5, 6, 7].into());
    }

    /// Contra nyaa de verdad (solo lee): `cargo test -p aw-servidor nyaa_real -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn nyaa_real() {
        let bd = crate::bd::Bd::en_memoria().unwrap();
        let buscador = crate::buscador::Buscador::new();
        let s = Seguimiento {
            desde_episodio: 1,
            ..seguimiento()
        };
        let rs = buscador
            .buscar(&format!("{} {}", s.grupo, s.consulta), nyaa::CAT_ANIME)
            .await
            .unwrap();
        println!("{} resultados", rs.len());
        let c = candidatos(&s, &rs, &HashSet::new());
        assert!(!c.is_empty(), "ningún candidato");
        for (ep, opciones) in c {
            let r = opciones[0];
            let cmp = buscador.comprobar(&bd, r.id, false).await.unwrap();
            println!("ep {ep}: {} → {:?}", r.titulo, cmp);
        }
    }

    #[test]
    fn textos() {
        assert_eq!(texto_estado(&[], &[]), "al día");
        assert_eq!(
            texto_estado(&[4, 5], &[(6, Subs::Latino)]),
            "descargando ep 4, 5 · ep 6 salido pero solo latino: no se descarga"
        );
    }
}
