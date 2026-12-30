//! Organizar la biblioteca en una carpeta por anime (`<base>/<título>/`), la misma estructura
//! que usan las descargas.
//!
//! Al mover un archivo se conserva cómo estaba identificado (anime, desfase de episodios,
//! ignorado) con una regla para la ruta nueva, porque las reglas de carpeta y el título de la
//! carpeta dependen de dónde está. Sus subtítulos externos se mueven con él. Los torrents ya
//! terminados de qBittorrent que apuntaban a esos archivos se quitan de la lista (sin borrar
//! nada), porque si no se quedarían como «archivos no encontrados».

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use aw_comun::api::{
    Archivo, Motivo, Movimiento, PlanOrganizar, ResultadoOrganizar, carpeta_de, nombre_de,
};
use tracing::{info, warn};

use crate::identificar::{Base, Regla};
use crate::qbit::{Torrent, nombre_carpeta};
use crate::{Estado, disco};

/// Carpeta (relativa a la biblioteca) de cada anime.
fn carpeta_anime(base: &str, titulo: &str) -> String {
    let n = nombre_carpeta(titulo);
    if base.is_empty() {
        n
    } else {
        format!("{base}/{n}")
    }
}

/// Qué mover a dónde. `base` es la carpeta (relativa) donde van las series, como en las
/// descargas; `titulos`, el nombre que se quiere para cada anime.
pub fn planificar(
    archivos: &[Archivo],
    base: &str,
    titulos: &HashMap<u64, String>,
) -> (Vec<Movimiento>, Vec<(String, Motivo)>) {
    let mut movs = Vec::new();
    let mut omitidos = Vec::new();
    let titulo = |a: &Archivo| -> Option<String> {
        let id = a.media_id?;
        titulos
            .get(&id)
            .cloned()
            .or_else(|| a.titulo_anime.clone())
            .filter(|t| !nombre_carpeta(t).is_empty())
    };
    // Carpetas con un solo anime (más extras ignorados): sus extras se van con él.
    let mut animes_por_carpeta: HashMap<&str, HashSet<Option<u64>>> = HashMap::new();
    for a in archivos.iter().filter(|a| !a.ignorado) {
        animes_por_carpeta
            .entry(carpeta_de(&a.ruta))
            .or_default()
            .insert(a.media_id);
    }
    let destino_extras: HashMap<&str, &Archivo> = archivos
        .iter()
        .filter(|a| !a.ignorado && a.media_id.is_some())
        .filter(|a| {
            let c = carpeta_de(&a.ruta);
            !c.is_empty() && animes_por_carpeta.get(c).is_some_and(|s| s.len() == 1)
        })
        .map(|a| (carpeta_de(&a.ruta), a))
        .collect();

    for a in archivos {
        let destino = if a.ignorado {
            // Extra: solo si su carpeta es de un único anime.
            match destino_extras
                .get(carpeta_de(&a.ruta))
                .and_then(|x| titulo(x))
            {
                Some(t) => carpeta_anime(base, &t),
                None => continue,
            }
        } else if a.media_id.is_none() {
            continue; // sin identificar: se queda donde está
        } else {
            match titulo(a) {
                Some(t) => carpeta_anime(base, &t),
                None => {
                    omitidos.push((a.ruta.clone(), Motivo::SinTitulo));
                    continue;
                }
            }
        };
        // Ya dentro de su carpeta (también en subcarpetas suyas, p. ej. «Serie/S1/»).
        if a.ruta.starts_with(&format!("{destino}/")) {
            continue;
        }
        if a.descargando.is_some() {
            omitidos.push((a.ruta.clone(), Motivo::Descargando));
            continue;
        }
        movs.push(Movimiento {
            desde: a.ruta.clone(),
            hasta: format!("{destino}/{}", nombre_de(&a.ruta)),
        });
    }

    // Choques: dos archivos con el mismo nombre al mismo sitio, o uno que ya está allí.
    let quedan: HashSet<&str> = {
        let mueven: HashSet<&str> = movs.iter().map(|m| m.desde.as_str()).collect();
        archivos
            .iter()
            .map(|a| a.ruta.as_str())
            .filter(|r| !mueven.contains(r))
            .collect()
    };
    let mut ocupados: HashSet<String> = HashSet::new();
    movs.retain(|m| {
        let clave = m.hasta.to_lowercase();
        if quedan.iter().any(|r| r.to_lowercase() == clave) || !ocupados.insert(clave) {
            omitidos.push((
                m.desde.clone(),
                Motivo::YaHayOtro(nombre_de(&m.hasta).to_string()),
            ));
            false
        } else {
            true
        }
    });
    (movs, omitidos)
}

/// Carpeta base de las series (relativa a la biblioteca): la de descargas si está dentro.
fn base_relativa(estado: &Estado) -> String {
    estado
        .config
        .qbittorrent
        .carpeta
        .as_ref()
        .and_then(|c| c.strip_prefix(&estado.config.biblioteca).ok())
        .map(|p| {
            p.to_string_lossy()
                .replace('\\', "/")
                .trim_matches('/')
                .to_string()
        })
        .unwrap_or_default()
}

/// Torrents terminados cuyos archivos se mueven.
fn torrents_afectados<'a>(
    raiz: &Path,
    movs: &[Movimiento],
    torrents: &'a [Torrent],
) -> Vec<&'a Torrent> {
    torrents
        .iter()
        .filter(|t| t.completo() && !t.content_path.is_empty())
        .filter(|t| {
            movs.iter()
                .any(|m| raiz.join(&m.desde).starts_with(&t.content_path))
        })
        .collect()
}

pub async fn plan(
    estado: &std::sync::Arc<Estado>,
    titulos: &HashMap<u64, String>,
) -> Result<PlanOrganizar> {
    let est = estado.clone();
    let archivos = tokio::task::spawn_blocking(move || est.bd.biblioteca()).await??;
    let torrents = torrents(estado).await?;
    let archivos = marcar_descargas(estado, archivos, &torrents);
    let (movimientos, omitidos) = planificar(&archivos, &base_relativa(estado), titulos);
    let n = torrents_afectados(&estado.config.biblioteca, &movimientos, &torrents).len();
    Ok(PlanOrganizar {
        movimientos,
        omitidos,
        torrents: n,
    })
}

/// Los torrents de qBittorrent. Si no contesta no se organiza nada: se moverían archivos a medio
/// descargar sin saberlo.
async fn torrents(estado: &Estado) -> Result<Vec<Torrent>> {
    let torrents = estado.qbit.torrents().await;
    torrents.context("sin saber qué se está descargando no se mueve nada")
}

/// Marca lo que qBittorrent aún descarga (no se mueve).
fn marcar_descargas(
    estado: &Estado,
    mut archivos: Vec<Archivo>,
    torrents: &[Torrent],
) -> Vec<Archivo> {
    for a in &mut archivos {
        let ruta = estado.config.biblioteca.join(&a.ruta);
        a.descargando = torrents
            .iter()
            .filter(|t| !t.completo() && !t.content_path.is_empty())
            .find(|t| ruta.starts_with(&t.content_path))
            .map(|t| t.progress);
    }
    archivos
}

pub async fn ejecutar(
    estado: &std::sync::Arc<Estado>,
    titulos: &HashMap<u64, String>,
) -> Result<ResultadoOrganizar> {
    let est = estado.clone();
    let con_base = tokio::task::spawn_blocking(move || est.bd.biblioteca_con_base()).await??;
    let bases: HashMap<String, Base> = con_base
        .iter()
        .map(|(a, b)| (a.ruta.clone(), b.clone()))
        .collect();
    let torrents = torrents(estado).await?;
    let archivos = con_base.into_iter().map(|(a, _)| a).collect();
    let archivos = marcar_descargas(estado, archivos, &torrents);
    let base = base_relativa(estado);
    let (movs, _) = planificar(&archivos, &base, titulos);
    let raiz = estado.config.biblioteca.clone();
    let quitar: Vec<String> = torrents_afectados(&raiz, &movs, &torrents)
        .iter()
        .map(|t| t.hash.clone())
        .collect();
    // Quitar primero de qBittorrent, para que no los toque mientras se mueven.
    estado
        .qbit
        .quitar(&quitar)
        .await
        .context("no se han podido quitar los torrents: no se mueve nada")?;
    let mut r = ResultadoOrganizar {
        torrents_quitados: quitar.len(),
        ..Default::default()
    };

    let medio_de: HashMap<String, (Option<u64>, Option<String>)> = archivos
        .iter()
        .map(|a| (a.ruta.clone(), (a.media_id, a.titulo_anime.clone())))
        .collect();
    let est = estado.clone();
    let hechos =
        tokio::task::spawn_blocking(move || aplicar(&est.bd, &raiz, &movs, &bases, &medio_de))
            .await?;
    r.movidos = hechos.movidos;
    r.errores = hechos.errores;
    info!(
        "organizado: {} movido(s), {} error(es), {} torrent(s) quitado(s) de qBittorrent",
        r.movidos,
        r.errores.len(),
        r.torrents_quitados
    );
    crate::escaner::escanear(estado).await?;
    Ok(r)
}

/// Mueve los archivos y deja cada uno identificado como estaba; las carpetas nuevas quedan
/// vinculadas a su anime, como las de las descargas.
fn aplicar(
    bd: &crate::bd::Bd,
    raiz: &Path,
    movs: &[Movimiento],
    bases: &HashMap<String, Base>,
    medio_de: &HashMap<String, (Option<u64>, Option<String>)>,
) -> ResultadoOrganizar {
    let mut r = ResultadoOrganizar::default();
    let mut carpetas_nuevas: HashMap<String, (u64, Option<String>)> = HashMap::new();
    for m in movs {
        let Some(b) = bases.get(&m.desde) else {
            continue;
        };
        match mover(raiz, &m.desde, &m.hasta) {
            Ok(()) => {
                if let Err(e) = bd.archivo_movido(&m.desde, &m.hasta, b) {
                    warn!("{} movido pero sin regla: {e:#}", m.hasta);
                }
                r.movidos += 1;
                if let Some((Some(id), t)) = medio_de.get(&m.desde) {
                    carpetas_nuevas
                        .entry(carpeta_de(&m.hasta).to_string())
                        .or_insert((*id, t.clone()));
                }
            }
            Err(e) => r.errores.push((m.desde.clone(), e)),
        }
    }
    for (c, (id, titulo)) in carpetas_nuevas {
        if matches!(bd.regla_de_carpeta(&c), Ok(None)) {
            let _ = bd.guardar_regla(&Regla {
                alcance: aw_comun::api::Alcance::Carpeta,
                valor: c,
                media_id: Some(id),
                titulo,
                desfase: 0,
            });
        }
    }
    r
}

/// Mueve un vídeo (y sus subtítulos externos) dentro de la biblioteca, sin sobrescribir nada
/// y sin salir nunca de ella. Borra las carpetas que queden vacías.
fn mover(raiz: &Path, desde: &str, hasta: &str) -> Result<(), Motivo> {
    if !disco::ruta_relativa_valida(desde) || !disco::ruta_relativa_valida(hasta) {
        return Err(Motivo::RutaNoValida);
    }
    let origen = raiz.join(desde);
    let destino = raiz.join(hasta);
    let raiz_real = raiz
        .canonicalize()
        .map_err(|e| Motivo::Sistema(e.to_string()))?;
    let real = origen
        .canonicalize()
        .map_err(|e| Motivo::Sistema(e.to_string()))?;
    if !real.starts_with(&raiz_real) {
        return Err(Motivo::FueraDeLaBiblioteca);
    }
    if destino.exists() {
        return Err(Motivo::YaExisteEnDestino);
    }
    let dir_destino = destino.parent().ok_or(Motivo::RutaNoValida)?;
    std::fs::create_dir_all(dir_destino).map_err(|e| describir(&e))?;
    // Que la carpeta de destino, resolviendo enlaces simbólicos, también esté en la biblioteca.
    let dir_real = dir_destino
        .canonicalize()
        .map_err(|e| Motivo::Sistema(e.to_string()))?;
    if !dir_real.starts_with(&raiz_real) {
        return Err(Motivo::DestinoFueraDeLaBiblioteca);
    }
    std::fs::rename(&origen, &destino).map_err(|e| describir(&e))?;

    for sub in disco::subtitulos_de(&origen) {
        if let Some(n) = sub.file_name() {
            let otro = dir_destino.join(n);
            if !otro.exists() {
                let _ = std::fs::rename(&sub, otro);
            }
        }
    }
    disco::borrar_carpetas_vacias(raiz, origen.parent());
    Ok(())
}

fn describir(e: &std::io::Error) -> Motivo {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => Motivo::SinPermisoParaEscribir,
        std::io::ErrorKind::CrossesDevices => Motivo::OtroDisco,
        _ => Motivo::Sistema(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bd::Bd;
    use aw_comun::anilist::InfoMedio;
    use std::fs;

    fn archivo(ruta: &str, media_id: Option<u64>) -> Archivo {
        Archivo {
            ruta: ruta.into(),
            tamaño: 1,
            modificado: 0,
            analisis: Default::default(),
            media_id,
            titulo_anime: media_id.map(|id| format!("Anime {id}")),
            episodio: Some(1),
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        }
    }

    #[test]
    fn plan() {
        let ignorado = |r: &str| Archivo {
            ignorado: true,
            ..archivo(r, None)
        };
        let archivos = vec![
            archivo("Bien/01.mkv", Some(1)),         // ya en su carpeta
            archivo("Bien/S1/02.mkv", Some(1)),      // en una subcarpeta suya: tampoco
            archivo("[Grupo] Lote/03.mkv", Some(1)), // a «Bien»
            ignorado("[Grupo] Lote/NCOP.mkv"),       // su extra, con él
            archivo("Suelto 04.mkv", Some(2)),       // en la raíz → «Otro»
            ignorado("Trailer.mkv"),                 // extra en la raíz: no
            archivo("Mezcla/05.mkv", Some(2)),
            archivo("Mezcla/06.mkv", Some(3)),
            ignorado("Mezcla/NCED.mkv"), // carpeta con dos anime: no
            archivo("X/sin.mkv", None),  // sin identificar: no
            Archivo {
                descargando: Some(0.5),
                ..archivo("Bajando/07.mkv", Some(2))
            },
            archivo("Choque/01.mkv", Some(1)), // ya hay un «Bien/01.mkv»
            archivo("Sin titulo/08.mkv", Some(9)),
        ];
        let mut titulos: HashMap<u64, String> = [
            (1, "Bien".into()),
            (2, "Otro".into()),
            (3, "Tercero: el regreso".into()),
        ]
        .into();
        titulos.insert(9, "///".into());
        let mut archivos = archivos;
        archivos.last_mut().unwrap().titulo_anime = None;
        let (movs, omitidos) = planificar(&archivos, "", &titulos);
        let pares: Vec<(&str, &str)> = movs
            .iter()
            .map(|m| (m.desde.as_str(), m.hasta.as_str()))
            .collect();
        assert_eq!(
            pares,
            [
                ("[Grupo] Lote/03.mkv", "Bien/03.mkv"),
                ("[Grupo] Lote/NCOP.mkv", "Bien/NCOP.mkv"),
                ("Suelto 04.mkv", "Otro/Suelto 04.mkv"),
                ("Mezcla/05.mkv", "Otro/05.mkv"),
                ("Mezcla/06.mkv", "Tercero el regreso/06.mkv"),
            ]
        );
        let motivos: Vec<&str> = omitidos.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(
            motivos,
            ["Bajando/07.mkv", "Sin titulo/08.mkv", "Choque/01.mkv"]
        );
        // Con carpeta base para las series (la de descargas).
        let (movs, _) = planificar(&archivos[..3], "Anime", &titulos);
        assert!(movs.iter().all(|m| m.hasta.starts_with("Anime/Bien/")));
    }

    /// Sin saber qué está descargando qBittorrent, o si no suelta los torrents, no se mueve nada.
    #[tokio::test]
    async fn sin_qbittorrent_no_se_mueve_nada() {
        use axum::routing::{get, post};
        use axum::{Json, Router, http::StatusCode};

        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("[G] Serie - 01.mkv");
        fs::write(&video, b"x").unwrap();
        let abrir = |url: &str| {
            let mut c = crate::tests::config(dir.path());
            c.qbittorrent.url = url.into();
            let estado = crate::Servicio::abrir(c).unwrap().estado;
            let en_disco = crate::escaner::recorrer(dir.path());
            estado.bd.sincronizar(&en_disco).unwrap();
            estado
                .bd
                .guardar_busqueda("serie", Some(7), Some("Serie"))
                .unwrap();
            estado
        };
        let titulos = HashMap::new();

        let estado = abrir("http://127.0.0.1:9");
        assert!(super::plan(&estado, &titulos).await.is_err());
        assert!(ejecutar(&estado, &titulos).await.is_err());
        assert!(video.exists());

        // Contesta, pero no quita los torrents.
        let torrent = serde_json::json!([{"hash": "h", "name": "n", "progress": 1.0, "dlspeed": 0,
            "eta": 0, "state": "stalledUP", "size": 1, "added_on": 0, "content_path": video}]);
        let rutas = Router::new()
            .route("/api/v2/torrents/info", get(|| async { Json(torrent) }))
            .route(
                "/api/v2/torrents/delete",
                post(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
            );
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let estado = abrir(&format!("http://{}", escucha.local_addr().unwrap()));
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        let plan = super::plan(&estado, &titulos).await.unwrap();
        assert_eq!((plan.movimientos.len(), plan.torrents), (1, 1));
        let e = ejecutar(&estado, &titulos).await.unwrap_err();
        assert!(format!("{e:#}").contains("no se mueve nada"), "{e:#}");
        assert!(video.exists());
    }

    #[test]
    fn mover_conserva_la_identificacion() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path();
        let crear = |r: &str| {
            let p = raiz.join(r);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        };
        let akagami =
            |n: u32| format!("Akagami/[Erai-raws] Akagami no Shirayuki-hime - {n} [1080p].mkv");
        crear(&akagami(12));
        crear(&akagami(13)); // numeración continua: es el 1 de la 2.ª temporada
        crear("Sousou no Frieren/01.mkv"); // identificado solo por el nombre de la carpeta
        crear("Sousou no Frieren/01.es.ass");
        crear("Sousou no Frieren/NCOP.mkv");
        crear("Kusuriya S2/[A] Kusuriya no Hitorigoto - 25.mkv"); // regla con desfase −24
        crear("Raro/[X] Cosa Rara - 01.mkv");

        let bd = Bd::en_memoria().unwrap();
        bd.sincronizar(&crate::escaner::recorrer(raiz)).unwrap();
        bd.guardar_busqueda("akagami no shirayuki hime", Some(21058), Some("Akagami S1"))
            .unwrap();
        let medio = |id, secuela| InfoMedio {
            id,
            episodios: Some(12),
            titulo: format!("Akagami {id}"),
            secuela,
        };
        bd.guardar_medio(&medio(21058, Some(21258))).unwrap();
        bd.guardar_medio(&medio(21258, None)).unwrap();
        bd.guardar_busqueda("sousou no frieren", Some(154587), Some("Sousou no Frieren"))
            .unwrap();
        bd.guardar_regla(&Regla {
            alcance: aw_comun::api::Alcance::Carpeta,
            valor: "Kusuriya S2".into(),
            media_id: Some(176301),
            titulo: Some("Kusuriya 2".into()),
            desfase: -24,
        })
        .unwrap();

        let resumen = |bd: &Bd| -> Vec<(String, Option<u64>, Option<u32>, bool)> {
            bd.biblioteca()
                .unwrap()
                .into_iter()
                .map(|a| {
                    let nombre = a.ruta.rsplit('/').next().unwrap().to_string();
                    (nombre, a.media_id, a.episodio, a.ignorado)
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        let antes = resumen(&bd);

        let con_base = bd.biblioteca_con_base().unwrap();
        let archivos: Vec<Archivo> = con_base.iter().map(|(a, _)| a.clone()).collect();
        let bases = con_base
            .iter()
            .map(|(a, b)| (a.ruta.clone(), b.clone()))
            .collect();
        let medio_de = archivos
            .iter()
            .map(|a| (a.ruta.clone(), (a.media_id, a.titulo_anime.clone())))
            .collect();
        let titulos: HashMap<u64, String> = [
            (21058, "Akagami no Shirayuki-hime".into()),
            (21258, "Akagami no Shirayuki-hime 2nd Season".into()),
            (154587, "Frieren".into()),
            (176301, "Kusuriya no Hitorigoto 2nd Season".into()),
        ]
        .into();
        let (movs, omitidos) = planificar(&archivos, "", &titulos);
        assert!(omitidos.is_empty(), "{omitidos:?}");
        assert_eq!(movs.len(), 5, "{movs:?}");
        let r = aplicar(&bd, raiz, &movs, &bases, &medio_de);
        assert_eq!((r.movidos, r.errores.len()), (5, 0), "{:?}", r.errores);
        bd.sincronizar(&crate::escaner::recorrer(raiz)).unwrap();

        // Cada archivo sigue siendo el mismo anime y episodio (y el extra, ignorado).
        assert_eq!(resumen(&bd), antes);
        let rutas: Vec<String> = bd
            .biblioteca()
            .unwrap()
            .into_iter()
            .map(|a| a.ruta)
            .collect();
        assert!(rutas.contains(&format!(
            "Akagami no Shirayuki-hime 2nd Season/{}",
            akagami(13).rsplit('/').next().unwrap()
        )));
        assert!(rutas.contains(&"Frieren/NCOP.mkv".to_string()));
        assert!(rutas.contains(&"Raro/[X] Cosa Rara - 01.mkv".to_string()));
        // Subtítulos con su vídeo, carpetas viejas vacías borradas.
        assert!(raiz.join("Frieren/01.es.ass").exists());
        for viejo in ["Akagami", "Sousou no Frieren", "Kusuriya S2"] {
            assert!(
                !raiz.join(viejo).exists(),
                "{viejo} debería haberse borrado"
            );
        }
        // Un episodio nuevo en la carpeta nueva se reconoce por la regla de carpeta.
        crear("Frieren/[B] Algo - 02.mkv");
        bd.sincronizar(&crate::escaner::recorrer(raiz)).unwrap();
        let nuevo = bd
            .biblioteca()
            .unwrap()
            .into_iter()
            .find(|a| a.ruta == "Frieren/[B] Algo - 02.mkv")
            .unwrap();
        assert_eq!((nuevo.media_id, nuevo.episodio), (Some(154587), Some(2)));
    }

    #[cfg(unix)]
    #[test]
    fn mover_no_sobrescribe_ni_sale_de_la_biblioteca() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path();
        fs::create_dir_all(raiz.join("A")).unwrap();
        fs::create_dir_all(raiz.join("B")).unwrap();
        fs::write(raiz.join("A/01.mkv"), b"nuevo").unwrap();
        fs::write(raiz.join("B/01.mkv"), b"viejo").unwrap();
        assert!(mover(raiz, "A/01.mkv", "B/01.mkv").is_err());
        assert_eq!(fs::read(raiz.join("B/01.mkv")).unwrap(), b"viejo");
        assert!(mover(raiz, "A/01.mkv", "../fuera.mkv").is_err());
        assert!(mover(raiz, "../x.mkv", "A/x.mkv").is_err());
        assert!(raiz.join("A/01.mkv").exists());

        // Una carpeta de destino que es un enlace hacia fuera de la biblioteca.
        let fuera = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(fuera.path(), raiz.join("Enlace")).unwrap();
        assert!(mover(raiz, "A/01.mkv", "Enlace/01.mkv").is_err());
        assert!(raiz.join("A/01.mkv").exists());
        assert!(!fuera.path().join("01.mkv").exists());
    }
}
