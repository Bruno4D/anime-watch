//! Descargas automáticas: cada cierto tiempo busca en nekoBT y nyaa los episodios nuevos de los anime
//! seguidos y descarga los del grupo elegido que tengan castellano confirmado en la página del
//! torrent o, si la página no lo dice, en la cabecera del vídeo (ver `cabecera`).
//!
//! Un anime deja de seguirse solo cuando ha acabado y están todos sus episodios, o cuando el
//! usuario lo completa o lo abandona en AniList.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use aw_comun::anilist::{self, Situacion};
use aw_comun::api::{Archivo, EstadoRevision, MotivoFin, PeticionDescarga, Rechazo, Seguimiento};
use aw_comun::nombre::{self, Analisis, normalizar};
use aw_comun::nyaa::{self, Fuente, Resultado};
use aw_comun::subs::Subs;
use tracing::{info, warn};

use crate::Estado;
use crate::buscador::Consulta;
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

async fn pasada(estado: &Arc<Estado>) -> Result<()> {
    let mut seguimientos = estado.bd.seguimientos()?;
    if seguimientos.is_empty() {
        return Ok(());
    }
    let ids: Vec<u64> = seguimientos.iter().map(|s| s.media_id).collect();
    let situaciones = situaciones(estado, &ids).await;
    for s in &seguimientos {
        if let Some(motivo) = situaciones.get(&s.media_id).and_then(|m| dejado(m.lista)) {
            if estado.bd.acabado_durante_seguimiento(s.media_id, true)? {
                terminar(estado, s, motivo)?;
            }
        } else if situaciones.contains_key(&s.media_id) {
            estado.bd.acabado_durante_seguimiento(s.media_id, false)?;
        }
    }
    seguimientos = activos(estado)?;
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
            let e = EstadoRevision::QbitNoResponde(e.to_string());
            for s in &seguimientos {
                estado.bd.estado_seguimiento(s.media_id, &e)?;
            }
            return Ok(());
        }
    };
    let biblioteca = estado.bd.biblioteca()?;
    for id in seguimientos.iter().map(|s| s.media_id) {
        // Revisar los anteriores puede tardar minutos: mientras tanto el usuario puede haberlo
        // quitado, pausado o cambiado.
        let actuales = activos(estado)?;
        let Some(s) = actuales.iter().find(|s| s.media_id == id) else {
            continue;
        };
        let total = situaciones
            .get(&id)
            .filter(|m| m.finalizado)
            .and_then(|m| m.episodios);
        if total.is_some_and(|total| completo(s, total, &biblioteca, &torrents))
            && terminar(estado, s, MotivoFin::Descargado)?
        {
            continue;
        }
        let e = match revisar(estado, s, &biblioteca, &torrents).await {
            Ok(e) => e,
            Err(e) => EstadoRevision::Error(format!("{e:#}")),
        };
        estado.bd.estado_seguimiento(s.media_id, &e)?;
    }
    Ok(())
}

/// Los seguimientos que no están en pausa.
fn activos(estado: &Estado) -> Result<Vec<Seguimiento>> {
    let mut v = estado.bd.seguimientos()?;
    v.retain(|s| !s.pausado);
    Ok(v)
}

/// Cómo está cada anime en AniList. Si no responde se sigue sin saberlo: solo sirve para
/// quitar lo que ya no hace falta, y puede esperar.
async fn situaciones(estado: &Estado, ids: &[u64]) -> HashMap<u64, Situacion> {
    let token = match estado.bd.sesion_anilist() {
        Ok(s) => s.map(|(token, _, _)| token),
        Err(e) => {
            warn!("sesión de AniList: {e:#}");
            None
        }
    };
    let con_sesion = token.is_some();
    let mut r = estado.cliente_anilist(token).situaciones(ids).await;
    // Con la sesión caducada aún se puede saber si han acabado de emitirse.
    if con_sesion && matches!(r, Err(anilist::Error::NoAutorizado)) {
        r = estado.cliente_anilist(None).situaciones(ids).await;
    }
    match r {
        Ok(v) => v.into_iter().map(|m| (m.id, m)).collect(),
        Err(e) => {
            warn!("descargas automáticas: no se pudo consultar AniList: {e}");
            HashMap::new()
        }
    }
}

/// El usuario ya no espera más episodios, según su lista.
fn dejado(lista: Option<anilist::Estado>) -> Option<MotivoFin> {
    match lista? {
        anilist::Estado::Completed => Some(MotivoFin::Completado),
        anilist::Estado::Dropped => Some(MotivoFin::Abandonado),
        _ => None,
    }
}

fn terminar(estado: &Estado, s: &Seguimiento, motivo: MotivoFin) -> Result<bool> {
    let hecho = estado.bd.terminar_seguimiento(s, motivo)?;
    if hecho {
        info!(
            "descarga automática de «{}» terminada: {motivo}",
            s.titulo_anime
        );
    }
    Ok(hecho)
}

/// Cómo llama el grupo a la serie, para reconocer sus torrents.
struct Serie {
    titulo: String,
    temporada: Option<u32>,
}

impl Serie {
    fn de(s: &Seguimiento) -> Self {
        Self {
            // Los de antes pueden llevar los dos nombres de la serie: «Romaji | English».
            titulo: normalizar(nombre::primera_parte(&s.titulo_torrent)),
            temporada: s.temporada,
        }
    }

    fn es(&self, a: &Analisis) -> bool {
        // El título no lleva la temporada: sin mirarla, valdría un episodio de otra.
        self.temporada.is_none_or(|t| a.temporada.unwrap_or(1) == t)
            && normalizar(&a.titulo) == self.titulo
    }
}

/// ¿Están ya, bajados del todo, los episodios desde el que se eligió hasta el último (`total`,
/// en la numeración de AniList)? Los descargados automáticamente cuentan aunque se hayan
/// borrado después.
fn completo(s: &Seguimiento, total: u32, biblioteca: &[Archivo], torrents: &[Torrent]) -> bool {
    let carpeta = nombre_carpeta(&s.titulo_anime);
    let serie = Serie::de(s);
    let bajando = torrents.iter().any(|t| {
        t.progress < 1.0
            && (serie.es(&nombre::analizar(&t.name))
                || t.content_path.split(['/', '\\']).any(|c| c == carpeta))
    });
    if bajando {
        return false;
    }
    let propios: Vec<&Archivo> = biblioteca
        .iter()
        .filter(|a| a.media_id == Some(s.media_id) && !a.ignorado && !a.analisis.extra)
        .collect();
    // Los torrents pueden seguir la cuenta de la temporada anterior (13, 14… en vez de 1, 2…):
    // la diferencia se saca de lo que ya hay de ese grupo.
    let desfase = propios
        .iter()
        .filter(|a| {
            let grupo = a.analisis.grupo.as_deref();
            grupo.is_some_and(|g| g.eq_ignore_ascii_case(&s.grupo))
        })
        .find_map(|a| a.analisis.episodio?.checked_sub(a.episodio?))
        .unwrap_or(0);
    let descargados = || s.descargados.iter().map(|e| e.saturating_sub(desfase));
    // Si alguno se pasa del total, la numeración es otra y no se sabe cuál es el último.
    if descargados().any(|e| e > total) {
        return false;
    }
    let hay: HashSet<u32> = propios
        .iter()
        .filter_map(|a| a.episodio)
        .chain(descargados())
        .collect();
    let desde = s.desde_episodio.saturating_sub(desfase).max(1);
    desde <= total && (desde..=total).all(|e| hay.contains(&e))
}

/// Episodios (en la numeración de los torrents) que ya están o vienen de camino.
fn episodios_que_hay(
    s: &Seguimiento,
    biblioteca: &[Archivo],
    torrents: &[Torrent],
) -> HashSet<u32> {
    let mut ya: HashSet<u32> = s.descargados.iter().copied().collect();
    let carpeta = format!("{}/", nombre_carpeta(&s.titulo_anime));
    let serie = Serie::de(s);
    for a in biblioteca {
        if a.media_id == Some(s.media_id) || a.ruta.starts_with(&carpeta) {
            ya.extend(a.analisis.episodios().into_iter().flatten());
            ya.extend(a.episodio);
        }
    }
    for t in torrents {
        let an = nombre::analizar(&t.name);
        if serie.es(&an) {
            ya.extend(an.episodios().into_iter().flatten());
        }
    }
    ya
}

/// Candidatos de cada episodio que falta, de menor a mayor episodio y, dentro de cada uno,
/// del preferido al peor (versión más nueva, HEVC, subtítulos ya confirmados, más semillas).
fn candidatos<'a>(
    s: &Seguimiento,
    resultados: &'a [Resultado],
    ya: &HashSet<u32>,
) -> BTreeMap<u32, Vec<&'a Resultado>> {
    let serie = Serie::de(s);
    let mut por_episodio: BTreeMap<u32, Vec<&Resultado>> = BTreeMap::new();
    for r in resultados {
        let a = &r.analisis;
        // Uno suelto: de los lotes no se baja solo lo que falta.
        let Some(ep) = a
            .episodios()
            .filter(|e| e.start() == e.end())
            .map(|e| *e.start())
        else {
            continue;
        };
        let del_grupo = a
            .grupo
            .as_deref()
            .is_some_and(|g| g.eq_ignore_ascii_case(&s.grupo));
        let resolucion = match (&s.resolucion, &a.resolucion) {
            (Some(quiero), Some(es)) => nombre::resolucion(quiero) == *es,
            (Some(_), None) => false,
            (None, _) => true,
        };
        if del_grupo
            && resolucion
            && !r.remake
            && ep >= s.desde_episodio
            && !ya.contains(&ep)
            // nekoBT sabe de qué anime es, aunque el título esté en inglés.
            && (r.anilist == Some(s.media_id) || serie.es(a))
        {
            por_episodio.entry(ep).or_default().push(r);
        }
    }
    for v in por_episodio.values_mut() {
        v.sort_by_key(|r| {
            (
                std::cmp::Reverse(r.analisis.version.unwrap_or(1)),
                std::cmp::Reverse(es_hevc(&r.titulo)),
                // Con los subtítulos ya confirmados (nekoBT) no hay que comprobar nada.
                std::cmp::Reverse(s.subs.acepta(&r.comprobacion)),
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

/// Revisa un anime y descarga lo que toque. Devuelve cómo ha ido.
async fn revisar(
    estado: &Arc<Estado>,
    s: &Seguimiento,
    biblioteca: &[Archivo],
    torrents: &[Torrent],
) -> Result<EstadoRevision> {
    let ya = episodios_que_hay(s, biblioteca, torrents);
    let mut resultados = estado
        .buscador
        .buscar(&Consulta {
            en_nyaa: &format!("{} {}", s.grupo, s.consulta),
            categoria: nyaa::CAT_ANIME,
            en_nekobt: &s.grupo,
            anilist: Some(s.media_id),
            solo_nekobt: false,
        })
        .await?;
    // Puede estar ya en qBittorrent con otra numeración que en la búsqueda.
    resultados.retain(|r| {
        !torrents
            .iter()
            .any(|t| t.hash.eq_ignore_ascii_case(&r.info_hash))
    });
    if estado.config.seguridad.solo_confiables {
        resultados.retain(|r| r.trusted);
    }
    let mut descargados = Vec::new();
    let mut sin_castellano = Vec::new();
    let mut rechazados = Vec::new();
    let mut cabeceras = 0;
    for (ep, mut opciones) in candidatos(s, &resultados, &ya) {
        if descargados.len() >= MAXIMO_POR_REVISION {
            break;
        }
        let mut descartes = Descartes::default();
        // Si uno se rechaza por seguridad, se prueba con el siguiente.
        let descargado = loop {
            let elegido = elegir(estado, s, &opciones, &mut cabeceras, &mut descartes).await?;
            let Some(r) = elegido else { break None };
            let peticion = PeticionDescarga {
                url_torrent: r.url_torrent.clone(),
                carpeta: Some(s.titulo_anime.clone()),
                media_id: Some(s.media_id),
                titulo_anime: Some(s.titulo_anime.clone()),
            };
            match estado.descargar(&peticion).await {
                Ok(()) => break Some(r),
                Err(e) => {
                    let motivo = e.downcast::<Rechazo>()?;
                    warn!("torrent rechazado: «{}»: {motivo}", r.titulo);
                    descartes.seguridad.get_or_insert(motivo);
                    opciones.retain(|o| o.id != r.id);
                }
            }
        };
        let Some(r) = descargado else {
            match descartes.seguridad {
                Some(motivo) => rechazados.push((ep, motivo)),
                None => sin_castellano.push((ep, descartes.subs.unwrap_or(Subs::Desconocido))),
            }
            continue;
        };
        estado.bd.anotar_auto_descarga(s.media_id, ep, r.id)?;
        info!(
            "descarga automática: «{}» ep {ep} ({})",
            s.titulo_anime, r.titulo
        );
        descargados.push(ep);
    }
    Ok(EstadoRevision::Revisado {
        descargando: descargados,
        sin_castellano,
        rechazados,
    })
}

/// Por qué se han descartado los torrents de un episodio.
#[derive(Default)]
struct Descartes {
    subs: Option<Subs>,
    seguridad: Option<Rechazo>,
}

/// El primero de `opciones` con los subtítulos exigidos confirmados.
async fn elegir<'a>(
    estado: &Arc<Estado>,
    s: &Seguimiento,
    opciones: &[&'a Resultado],
    cabeceras: &mut usize,
    descartes: &mut Descartes,
) -> Result<Option<&'a Resultado>> {
    let mut por_cabecera = Vec::new();
    for &r in opciones {
        let pagina = match r.fuente {
            Fuente::Nyaa => estado.buscador.comprobar(&estado.bd, r.id, false).await?,
            Fuente::Nekobt => None,
        };
        let c = pagina.map_or_else(|| r.comprobacion.clone(), |c| c.con_titulo(&r.comprobacion));
        // Solo con los subtítulos exigidos confirmados en la página del torrent…
        if s.subs.acepta(&c) {
            return Ok(Some(r));
        }
        descartes.subs.get_or_insert(rechazo(s.subs, &c));
        // …o en la cabecera del vídeo, si la página no deja claro que no los hay.
        let descartado = c.confirmado && s.subs.descarta(&c);
        if !descartado && cabecera::hash_valido(&r.info_hash) {
            por_cabecera.push(r);
        }
    }
    for r in por_cabecera {
        if *cabeceras >= MAXIMO_CABECERAS {
            break;
        }
        *cabeceras += 1;
        match cabecera::comprobar(estado, &r.url_torrent, &r.info_hash, false).await {
            Ok(c) if s.subs.cumple(&c) => return Ok(Some(r)),
            Ok(c) => descartes.subs = Some(rechazo(s.subs, &c)),
            Err(e) => {
                warn!("cabecera de «{}»: {e:#}", r.titulo);
                if let Ok(motivo) = e.downcast::<Rechazo>() {
                    descartes.seguridad.get_or_insert(motivo);
                }
            }
        }
    }
    Ok(None)
}

/// Lo que se cuenta de un torrent rechazado (en `Subs`, que es como viaja): con inglés
/// exigido, «No» si seguro que no tiene y «Desconocido» si no está confirmado.
fn rechazo(exigencia: aw_comun::subs::Exigencia, c: &aw_comun::subs::Comprobacion) -> Subs {
    use aw_comun::subs::{Exigencia, Ingles};
    match exigencia {
        Exigencia::Ingles if c.ingles == Ingles::No => Subs::No,
        Exigencia::Ingles => Subs::Desconocido,
        _ => c.subs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::subs::Comprobacion;

    fn resultado(id: u64, titulo: &str, seeders: u32) -> Resultado {
        Resultado {
            fuente: Fuente::Nyaa,
            anilist: None,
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
                cabecera: false,
                ingles: Default::default(),
            },
        }
    }

    fn seguimiento() -> Seguimiento {
        Seguimiento {
            media_id: 1,
            titulo_anime: "Sayonara Lara".into(),
            consulta: "Sayonara Lara".into(),
            titulo_torrent: "Sayonara Lara".into(),
            temporada: Some(1),
            grupo: "Erai-raws".into(),
            resolucion: Some("1080p".into()),
            desde_episodio: 3,
            descargados: vec![],
            revisado: None,
            estado: None,
            subs: Default::default(),
            pausado: false,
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

    fn torrent(nombre: &str, progreso: f32) -> Torrent {
        serde_json::from_value(serde_json::json!({
            "hash": "x", "name": nombre, "progress": progreso, "dlspeed": 0, "eta": 0,
            "state": "", "size": 1, "added_on": 0
        }))
        .unwrap()
    }

    #[test]
    fn cada_temporada_por_su_lado() {
        let de = |temporada| Seguimiento {
            temporada,
            desde_episodio: 1,
            ..seguimiento()
        };
        let rs = [
            resultado(1, "[Erai-raws] Sayonara Lara - 01 [1080p][MultiSub]", 9),
            resultado(2, "[Erai-raws] Sayonara Lara 2nd Season - 01 [1080p]", 5),
            resultado(3, "[Erai-raws] Sayonara Lara S2 - 02 [1080p]", 5),
        ];
        let elegidos = |temporada| -> Vec<u64> {
            let c = candidatos(&de(temporada), &rs, &HashSet::new());
            c.values().flatten().map(|r| r.id).collect()
        };
        assert_eq!(elegidos(Some(1)), [1]);
        assert_eq!(elegidos(Some(2)), [2, 3]);
        assert!(elegidos(Some(3)).is_empty());
        // De antes de que se guardara: cualquiera.
        assert_eq!(elegidos(None), [1, 2, 3]);

        // Que la primera esté en qBittorrent no quiere decir que haya algo de la segunda.
        let primera = [torrent("[Erai-raws] Sayonara Lara - 05 [1080p].mkv", 0.5)];
        assert_eq!(episodios_que_hay(&de(Some(1)), &[], &primera), [5].into());
        assert!(episodios_que_hay(&de(Some(2)), &[], &primera).is_empty());
        let toda = |temporada| Seguimiento {
            descargados: vec![1, 2],
            ..de(temporada)
        };
        assert!(!completo(&toda(Some(1)), 2, &[], &primera));
        assert!(completo(&toda(Some(2)), 2, &[], &primera));
    }

    #[test]
    fn se_escriba_como_se_escriba() {
        let ids = |s: &Seguimiento, nombres: &[&str]| -> Vec<u64> {
            let rs: Vec<_> = (1..)
                .zip(nombres)
                .map(|(id, n)| resultado(id, n, 5))
                .collect();
            let c = candidatos(s, &rs, &HashSet::new());
            c.values().flatten().map(|r| r.id).collect()
        };
        // De cuando se guardaba la resolución como venía, y los dos nombres de la serie.
        let antiguo = Seguimiento {
            resolucion: Some("1920x1080".into()),
            titulo_torrent: "Sayonara Lara | Goodbye Lara".into(),
            ..seguimiento()
        };
        let nombres = [
            "[Erai-raws] Sayonara Lara - 04 [1080p]",
            "[Erai-raws] Sayonara Lara | Goodbye Lara - 05 [BD 1920x1080 x265]",
            "[Erai-raws] Sayonara Lara - 06 [720p]",
            // Un especial no es el episodio 7.
            "[Erai-raws] Sayonara Lara - S00E07 [1080p]",
        ];
        assert_eq!(ids(&antiguo, &nombres), [1, 2]);
        assert_eq!(ids(&seguimiento(), &nombres), [1, 2]);

        // De un lote que se está bajando vienen todos; de un especial, ninguno de la serie.
        let bajando = [
            torrent("[Erai-raws] Sayonara Lara - 01 ~ 04 [1080p][Batch]", 0.5),
            torrent("[Erai-raws] Sayonara Lara - S00E07 [1080p].mkv", 0.5),
        ];
        let hay = episodios_que_hay(&seguimiento(), &[], &bajando);
        assert_eq!(hay, (1..=4).collect());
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
        let bajando = torrent("[Erai-raws] Sayonara Lara - 06 [1080p][MultiSub].mkv", 0.3);
        let ya = episodios_que_hay(&s, &[archivo], &[bajando]);
        assert_eq!(ya, [5, 6, 7].into());
    }

    /// Una revisión de «Sayonara Lara» con nekoBT y qBittorrent simulados y nyaa caído.
    async fn revisar_simulado(clave: &str) -> (Result<EstadoRevision>, Vec<String>, Vec<String>) {
        use crate::seguridad::pruebas::suelto;
        let busqueda = include_str!("../../aw-comun/tests/datos/nekobt_busqueda.json");
        let torrent = suelto("[Erai-raws] Sayonara Lara - 12.mkv", 300 << 20);
        let (mut nekobt, en_nekobt) =
            crate::nekobt::pruebas::servir(busqueda.into(), torrent, 0).await;
        nekobt.clave = Some(clave.into());
        let (url, en_qbit) = crate::tests::qbit_simulado(serde_json::json!([])).await;
        let dir = tempfile::tempdir().unwrap();
        let servicio = crate::Servicio::abrir(crate::Config {
            biblioteca: dir.path().into(),
            escuchar: String::new(),
            token: "t".into(),
            bd: dir.path().join("bd.sqlite"),
            qbittorrent: crate::ConfigQbit {
                url,
                ..Default::default()
            },
            nekobt,
            seguridad: Default::default(),
            api_anilist: None,
            nyaa: Some("http://127.0.0.1:9".into()),
        })
        .unwrap();
        let s = Seguimiento {
            // Escrito de otra manera que en el torrent: vale por el id de AniList.
            titulo_torrent: "Goodbye, Lara".into(),
            ..seguimiento()
        };
        let r = revisar(&servicio.estado, &s, &[], &[]).await;
        let (a, b) = (en_nekobt.lock().unwrap(), en_qbit.lock().unwrap());
        (r, a.clone(), b.clone())
    }

    #[tokio::test]
    async fn descarga_de_nekobt_aunque_nyaa_no_responda() {
        let (r, en_nekobt, en_qbit) = revisar_simulado(crate::nekobt::pruebas::CLAVE).await;
        let Ok(EstadoRevision::Revisado { descargando, .. }) = r else {
            panic!("{r:?}");
        };
        assert_eq!(descargando, [12]);
        assert_eq!(en_qbit.last().unwrap(), "add");
        assert!(en_nekobt[1].contains("query=Erai-raws&media_id=anilist-1"));
        assert_eq!(
            en_nekobt.last().unwrap(),
            "/api/v1/torrents/13887837243919/download?public=true"
        );
    }

    #[tokio::test]
    async fn sin_ninguna_de_las_dos_webs_da_error() {
        let (r, en_nekobt, en_qbit) = revisar_simulado("mala").await;
        assert!(r.is_err());
        assert_eq!(en_nekobt.len(), 1);
        assert!(!en_qbit.iter().any(|p| p.starts_with("add")));
    }

    fn en_biblioteca(nombre: &str, episodio: u32) -> Archivo {
        Archivo {
            ruta: format!("Sayonara Lara/{nombre}"),
            tamaño: 1,
            modificado: 0,
            episodio: Some(episodio),
            analisis: nombre::analizar(nombre),
            media_id: Some(1),
            titulo_anime: None,
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        }
    }

    #[test]
    fn completo_cuando_estan_todos_y_bajados() {
        let lara = |ep: u32, anilist: u32| {
            en_biblioteca(
                &format!("[Erai-raws] Sayonara Lara - {ep:02} [1080p].mkv"),
                anilist,
            )
        };
        let bajando = |progreso: f32| -> Torrent {
            serde_json::from_value(serde_json::json!({
                "hash": "x", "name": "Otro nombre", "progress": progreso, "dlspeed": 0,
                "eta": 0, "state": "", "size": 1, "added_on": 0,
                "content_path": "/anime/Sayonara Lara/x.mkv"
            }))
            .unwrap()
        };
        // Desde el 3: los anteriores no hacen falta; el 4 se bajó solo y ya no está.
        let s = Seguimiento {
            descargados: vec![4],
            ..seguimiento()
        };
        let b = [lara(3, 3), lara(5, 5)];
        assert!(completo(&s, 5, &b, &[]));
        assert!(completo(&s, 5, &b, &[bajando(1.0)]));
        assert!(!completo(&s, 5, &b, &[bajando(0.9)]));
        assert!(!completo(&s, 6, &b, &[]));
        assert!(!completo(&seguimiento(), 5, &b, &[]));

        // Con la cuenta de la temporada anterior: del 13 al 15 son el 1, el 2 y el 3.
        let s = Seguimiento {
            desde_episodio: 13,
            descargados: vec![15],
            ..seguimiento()
        };
        let b = [lara(13, 1), lara(14, 2)];
        assert!(completo(&s, 3, &b, &[]));
        assert!(!completo(&s, 4, &b, &[]));
        // Sin archivos no se sabe la diferencia.
        assert!(!completo(&s, 3, &[], &[]));
        assert!(!completo(&s, 14, &[], &[]));
    }

    /// Un AniList de mentira que da siempre la respuesta que haya en ese momento.
    async fn anilist_simulado() -> (String, Arc<std::sync::Mutex<serde_json::Value>>) {
        let respuesta: Arc<std::sync::Mutex<serde_json::Value>> = Default::default();
        let r = respuesta.clone();
        let rutas = axum::Router::new().route(
            "/",
            axum::routing::post(move || async move { axum::Json(r.lock().unwrap().clone()) }),
        );
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(escucha, rutas).await });
        (url, respuesta)
    }

    #[tokio::test]
    async fn se_quita_sola_al_acabar() {
        let (anilist, respuesta) = anilist_simulado().await;
        let responder = |estado: &str, lista: serde_json::Value| {
            *respuesta.lock().unwrap() = serde_json::json!({ "data": { "Page": { "media": [
                { "id": 1, "status": estado, "episodes": 4, "mediaListEntry": lista }
            ] } } });
        };
        let lista = |e: &str| serde_json::json!({ "status": e });
        let (qbit, _) = crate::tests::qbit_simulado(serde_json::json!([])).await;
        let dir = tempfile::tempdir().unwrap();
        let servicio = crate::Servicio::abrir(crate::Config {
            biblioteca: dir.path().into(),
            escuchar: String::new(),
            token: "t".into(),
            bd: dir.path().join("bd.sqlite"),
            qbittorrent: crate::ConfigQbit {
                url: qbit,
                ..Default::default()
            },
            nekobt: Default::default(),
            seguridad: Default::default(),
            api_anilist: Some(anilist),
            nyaa: Some("http://127.0.0.1:9".into()),
        })
        .unwrap();
        let estado = &servicio.estado;
        let bd = &estado.bd;
        let motivos = || -> Vec<MotivoFin> {
            let v = bd.terminados().unwrap();
            v.iter().map(|t| t.motivo).collect()
        };

        // Ya completado al activarla: la quiere igualmente.
        bd.guardar_seguimiento(&seguimiento()).unwrap();
        responder("RELEASING", lista("COMPLETED"));
        pasada(estado).await.unwrap();
        assert_eq!(bd.seguimientos().unwrap().len(), 1);
        // Lo está viendo y luego lo completa. En pausa también se quita.
        let en_pausa = Seguimiento {
            pausado: true,
            ..seguimiento()
        };
        bd.guardar_seguimiento(&en_pausa).unwrap();
        responder("RELEASING", lista("CURRENT"));
        pasada(estado).await.unwrap();
        assert_eq!(bd.seguimientos().unwrap()[0].revisado, None);
        responder("RELEASING", lista("COMPLETED"));
        pasada(estado).await.unwrap();
        assert!(bd.seguimientos().unwrap().is_empty());
        assert_eq!(motivos(), [MotivoFin::Completado]);

        // Todos los episodios bajados: solo cuenta cuando la serie ha acabado.
        bd.guardar_seguimiento(&seguimiento()).unwrap();
        bd.anotar_auto_descarga(1, 3, 1).unwrap();
        bd.anotar_auto_descarga(1, 4, 2).unwrap();
        responder("RELEASING", serde_json::Value::Null);
        pasada(estado).await.unwrap();
        assert_eq!(bd.seguimientos().unwrap().len(), 1);
        // Si AniList falla, tampoco.
        *respuesta.lock().unwrap() = serde_json::json!({ "errors": [{ "message": "caído" }] });
        pasada(estado).await.unwrap();
        assert_eq!(bd.seguimientos().unwrap().len(), 1);
        responder("FINISHED", serde_json::Value::Null);
        pasada(estado).await.unwrap();
        assert!(bd.seguimientos().unwrap().is_empty());
        assert_eq!(motivos(), [MotivoFin::Descargado]);
    }

    /// Contra nyaa de verdad (solo lee): `cargo test -p aw-servidor nyaa_real -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn nyaa_real() {
        let bd = crate::bd::Bd::en_memoria().unwrap();
        let buscador = crate::buscador::Buscador::new(None, &Default::default());
        let s = Seguimiento {
            desde_episodio: 1,
            ..seguimiento()
        };
        let rs = buscador
            .buscar(&Consulta {
                en_nyaa: &format!("{} {}", s.grupo, s.consulta),
                categoria: nyaa::CAT_ANIME,
                en_nekobt: &s.grupo,
                anilist: Some(s.media_id),
                solo_nekobt: false,
            })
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
}
