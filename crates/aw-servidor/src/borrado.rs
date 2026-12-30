//! Borrado de episodios de la biblioteca a petición del cliente.
//!
//! Por seguridad solo se borran vídeos que el servidor tiene indexados y que, una vez
//! resueltos los enlaces, siguen estando dentro de la carpeta de la biblioteca. Con cada vídeo
//! se borran sus subtítulos externos (mismo nombre) y, si la carpeta queda vacía, también ella.
//!
//! Antes se quitan de qBittorrent (sin que borre nada) los torrents que se quedan sin vídeos: si no,
//! seguiría con los archivos abiertos, ocupando disco, hasta acabar en «faltan archivos».

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use aw_comun::api::{Archivo, Motivo, ResultadoBorrar};
use tracing::{info, warn};

use crate::bd::Bd;
use crate::qbit::Torrent;
use crate::{Estado, disco};

/// Borra esos archivos de la biblioteca y lo que queda de ellos en qBittorrent.
pub async fn ejecutar(estado: &Arc<Estado>, rutas: Vec<String>) -> Result<ResultadoBorrar> {
    let est = estado.clone();
    let biblioteca = tokio::task::spawn_blocking(move || est.bd.biblioteca()).await??;
    if estado.qbit.interfaz_web() {
        // Que qBittorrent no conteste no impide borrar.
        if let Err(e) = soltar_torrents(estado, &biblioteca, &rutas).await {
            warn!("no se han quitado de qBittorrent los torrents de lo borrado: {e:#}");
        }
    }
    let est = estado.clone();
    tokio::task::spawn_blocking(move || {
        let indexados = biblioteca.iter().map(|a| a.ruta.clone()).collect();
        let r = borrar(&est.config.biblioteca, &indexados, &rutas);
        no_volver_a_bajar(&est.bd, &biblioteca, &r.borrados)?;
        Ok(r)
    })
    .await?
}

async fn soltar_torrents(estado: &Estado, biblioteca: &[Archivo], rutas: &[String]) -> Result<()> {
    let torrents = estado.qbit.torrents().await?;
    let vacios = torrents_vacios(&estado.config.biblioteca, biblioteca, rutas, &torrents);
    estado.qbit.quitar(&vacios).await?;
    if !vacios.is_empty() {
        info!("{} torrent(s) quitado(s) de qBittorrent", vacios.len());
    }
    Ok(())
}

/// Los torrents (su hash) que se quedan sin vídeos si se borran `rutas`. De los que aún se están
/// bajando, solo los de un archivo: a un lote le pueden faltar episodios por llegar.
fn torrents_vacios(
    raiz: &Path,
    biblioteca: &[Archivo],
    rutas: &[String],
    torrents: &[Torrent],
) -> Vec<String> {
    let borrar: HashSet<&str> = rutas.iter().map(String::as_str).collect();
    let videos: Vec<(PathBuf, bool)> = biblioteca
        .iter()
        .map(|a| (raiz.join(&a.ruta), borrar.contains(a.ruta.as_str())))
        .collect();
    torrents
        .iter()
        .filter(|t| !t.content_path.is_empty())
        .filter(|t| {
            let mut suyos = videos
                .iter()
                .filter(|(v, _)| v.starts_with(&t.content_path))
                .filter(|(v, _)| t.completo() || v == Path::new(&t.content_path))
                .peekable();
            suyos.peek().is_some() && suyos.all(|(_, se_borra)| *se_borra)
        })
        .map(|t| t.hash.clone())
        .collect()
}

/// Un episodio borrado no lo vuelve a bajar la descarga automática, aunque no lo bajara ella: hasta
/// ahora lo sabía porque estaba en la biblioteca o en qBittorrent.
fn no_volver_a_bajar(bd: &Bd, biblioteca: &[Archivo], borrados: &[String]) -> Result<()> {
    for s in bd.seguimientos()? {
        let episodios = biblioteca
            .iter()
            .filter(|a| a.media_id == Some(s.media_id) && borrados.contains(&a.ruta))
            .filter_map(|a| a.analisis.episodios())
            .flatten()
            .filter(|ep| *ep >= s.desde_episodio && !s.descargados.contains(ep));
        for ep in episodios {
            bd.anotar_auto_descarga(s.media_id, ep, 0)?;
        }
    }
    Ok(())
}

fn borrar(raiz: &Path, indexados: &HashSet<String>, rutas: &[String]) -> ResultadoBorrar {
    let mut r = ResultadoBorrar::default();
    for ruta in rutas {
        match borrar_uno(raiz, indexados, ruta) {
            Ok(bytes) => {
                r.borrados.push(ruta.clone());
                r.bytes_liberados += bytes;
            }
            Err(motivo) => r.errores.push((ruta.clone(), motivo)),
        }
    }
    r
}

fn borrar_uno(raiz: &Path, indexados: &HashSet<String>, ruta: &str) -> Result<u64, Motivo> {
    if !indexados.contains(ruta) {
        return Err(Motivo::NoEsDeLaBiblioteca);
    }
    if !disco::ruta_relativa_valida(ruta) {
        return Err(Motivo::RutaNoValida);
    }
    let archivo = raiz.join(ruta);
    // Comprobar que, resolviendo enlaces simbólicos, sigue dentro de la biblioteca.
    let raiz_real = raiz
        .canonicalize()
        .map_err(|e| Motivo::Sistema(e.to_string()))?;
    let real = archivo.canonicalize().map_err(|e| describir(&e))?;
    if !real.starts_with(&raiz_real) {
        return Err(Motivo::FueraDeLaBiblioteca);
    }

    let bytes = std::fs::metadata(&archivo).map(|m| m.len()).unwrap_or(0);
    std::fs::remove_file(&archivo).map_err(|e| describir(&e))?;

    for sub in disco::subtitulos_de(&archivo) {
        let _ = std::fs::remove_file(sub);
    }
    disco::borrar_carpetas_vacias(raiz, archivo.parent());
    Ok(bytes)
}

fn describir(e: &std::io::Error) -> Motivo {
    match e.kind() {
        ErrorKind::PermissionDenied => Motivo::SinPermisoParaBorrar,
        ErrorKind::NotFound => Motivo::YaNoExiste,
        _ => Motivo::Sistema(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use aw_comun::api::Alcance;
    use serde_json::json;

    use crate::Servicio;
    use crate::identificar::Regla;
    use crate::tests::{config, qbit_con};

    fn torrent(hash: &str, contenido: &str, progreso: f32) -> serde_json::Value {
        json!({"hash": hash, "name": hash, "progress": progreso, "dlspeed": 0, "eta": 0,
            "state": "stalledUP", "size": 1, "added_on": 0, "content_path": contenido})
    }

    #[tokio::test]
    async fn los_torrents_sin_videos_salen_de_qbittorrent() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("anime");
        let archivos = [
            "Serie/[G] Serie - 01.mkv",
            "Serie/[G] Serie - 02.mkv",
            "Lote/[G] Lote - 01.mkv",
            "Lote/[G] Lote - 02.mkv",
            "A medias/[G] A medias - 01.mkv",
            "Serie/[G] Serie S00E03.mkv",
        ];
        for a in archivos {
            fs::create_dir_all(raiz.join(a).parent().unwrap()).unwrap();
            fs::write(raiz.join(a), b"x").unwrap();
        }
        let en = |r: &str| raiz.join(r).to_string_lossy().into_owned();
        let torrents = json!([
            torrent("uno", &en(archivos[0]), 1.0),
            torrent("dos", &en(archivos[1]), 0.4),
            torrent("lote", &en("Lote"), 1.0),
            torrent("a-medias", &en("A medias"), 0.1),
            torrent("de-otra-cosa", "/otra/parte", 1.0),
        ]);
        let (url, pedido) = qbit_con(torrents, json!([])).await;
        let mut c = config(dir.path());
        c.biblioteca = raiz.clone();
        c.qbittorrent.url = url;
        let estado = Servicio::abrir(c).unwrap().estado;
        estado
            .bd
            .sincronizar(&crate::escaner::recorrer(&raiz))
            .unwrap();
        // La serie tiene descarga automática, pero el 1 no lo bajó ella.
        estado
            .bd
            .guardar_regla(&Regla {
                alcance: Alcance::Carpeta,
                valor: "Serie".into(),
                media_id: Some(7),
                titulo: Some("Serie".into()),
                desfase: 0,
            })
            .unwrap();
        estado
            .bd
            .guardar_seguimiento(&aw_comun::api::Seguimiento {
                media_id: 7,
                titulo_anime: "Serie".into(),
                consulta: "Serie".into(),
                titulo_torrent: "Serie".into(),
                temporada: None,
                grupo: "G".into(),
                resolucion: None,
                desde_episodio: 1,
                revisado: None,
                estado: None,
                descargados: vec![],
                subs: Default::default(),
                pausado: false,
            })
            .unwrap();
        let borrar = async |cuales: &[usize]| {
            let rutas = cuales.iter().map(|&i| archivos[i].to_string()).collect();
            let r = ejecutar(&estado, rutas).await.unwrap();
            assert_eq!(r.borrados.len(), cuales.len(), "{:?}", r.errores);
            estado
                .bd
                .sincronizar(&crate::escaner::recorrer(&raiz))
                .unwrap();
            std::mem::take(&mut *pedido.lock().unwrap())
        };
        // Los de un archivo se van con él, terminados o no.
        let quitar = |h: &str| vec![format!("delete hashes={h}&deleteFiles=false")];
        assert_eq!(borrar(&[0]).await, quitar("uno"));
        assert_eq!(borrar(&[1]).await, quitar("dos"));
        // Un especial no es el episodio 3, que aún se tiene que bajar.
        assert!(borrar(&[5]).await.is_empty());
        assert_eq!(estado.bd.seguimientos().unwrap()[0].descargados, [1, 2]);
        // Un lote, cuando ya no le queda ninguno.
        assert!(borrar(&[2]).await.is_empty());
        assert_eq!(borrar(&[3]).await, quitar("lote"));
        // Si aún se está bajando, faltan los demás.
        assert!(borrar(&[4]).await.is_empty());
    }

    #[test]
    fn borra_video_subtitulos_y_carpeta_vacia() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path();
        fs::create_dir_all(raiz.join("Serie/S1")).unwrap();
        fs::write(raiz.join("Serie/S1/Ep 01.mkv"), b"12345").unwrap();
        fs::write(raiz.join("Serie/S1/Ep 01.es.ass"), b"x").unwrap();
        fs::write(raiz.join("Serie/S1/Ep 02.mkv"), b"x").unwrap();
        // Otro episodio cuyo nombre empieza igual: sus subtítulos no se tocan.
        fs::write(raiz.join("Serie/S1/Ep 010.ass"), b"x").unwrap();
        fs::write(raiz.join("Serie/Otra.mkv"), b"x").unwrap();
        let indexados: HashSet<String> =
            ["Serie/S1/Ep 01.mkv", "Serie/S1/Ep 02.mkv", "Serie/Otra.mkv"]
                .map(String::from)
                .into();

        let r = borrar(raiz, &indexados, &["Serie/S1/Ep 01.mkv".into()]);
        assert_eq!(r.borrados, ["Serie/S1/Ep 01.mkv"]);
        assert_eq!(r.bytes_liberados, 5);
        assert!(!raiz.join("Serie/S1/Ep 01.es.ass").exists());
        assert!(raiz.join("Serie/S1/Ep 010.ass").exists());
        assert!(raiz.join("Serie/S1/Ep 02.mkv").exists());

        // Al borrar el último de S1, la carpeta S1 desaparece; «Serie» no (tiene más cosas).
        fs::remove_file(raiz.join("Serie/S1/Ep 010.ass")).unwrap();
        let r = borrar(raiz, &indexados, &["Serie/S1/Ep 02.mkv".into()]);
        assert!(r.errores.is_empty());
        assert!(!raiz.join("Serie/S1").exists());
        assert!(raiz.join("Serie").exists());
        assert!(raiz.exists());
    }

    #[cfg(unix)]
    #[test]
    fn rechaza_lo_que_no_es_de_la_biblioteca() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("anime");
        fs::create_dir_all(&raiz).unwrap();
        fs::write(dir.path().join("fuera.mkv"), b"x").unwrap();
        fs::write(raiz.join("notas.txt"), b"x").unwrap();
        // Un enlace dentro de la biblioteca que apunta fuera.
        std::os::unix::fs::symlink(dir.path().join("fuera.mkv"), raiz.join("enlace.mkv")).unwrap();
        let indexados: HashSet<String> = ["../fuera.mkv", "enlace.mkv"].map(String::from).into();

        let r = borrar(
            &raiz,
            &indexados,
            &[
                "../fuera.mkv".into(),
                "notas.txt".into(),
                "enlace.mkv".into(),
            ],
        );
        assert!(r.borrados.is_empty());
        assert_eq!(r.errores.len(), 3);
        assert!(dir.path().join("fuera.mkv").exists());
        assert!(raiz.join("notas.txt").exists());
    }
}
