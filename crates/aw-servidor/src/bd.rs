//! Base de datos SQLite: archivos, reglas de vinculación y caché de búsquedas en AniList.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use aw_comun::api::{Alcance, Archivo, Origen};
use aw_comun::nombre::{self, Analisis};
use rusqlite::{Connection, OptionalExtension, params};

pub struct Bd(Mutex<Connection>);

/// Archivo tal como está en disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnDisco {
    pub ruta: String,
    pub tamaño: u64,
    pub modificado: i64,
}

#[derive(Debug, Clone)]
pub struct Regla {
    pub alcance: Alcance,
    pub valor: String,
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    pub desfase: i32,
}

/// Resultado guardado de buscar una clave en AniList (`media_id` None = sin coincidencia clara).
#[derive(Debug, Clone)]
pub struct Busqueda {
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    pub fecha: i64,
}

pub fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Clave con la que se agrupan los archivos de una misma serie.
pub fn clave(a: &Analisis) -> String {
    nombre::normalizar(&a.busqueda())
}

fn alcance_texto(a: Alcance) -> &'static str {
    match a {
        Alcance::Archivo => "archivo",
        Alcance::Carpeta => "carpeta",
        Alcance::Titulo => "titulo",
    }
}

fn alcance_desde(s: &str) -> Option<Alcance> {
    match s {
        "archivo" => Some(Alcance::Archivo),
        "carpeta" => Some(Alcance::Carpeta),
        "titulo" => Some(Alcance::Titulo),
        _ => None,
    }
}

impl Bd {
    pub fn abrir(ruta: &Path) -> Result<Bd> {
        if let Some(dir) = ruta.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        }
        let con = Connection::open(ruta)
            .with_context(|| format!("no se pudo abrir la base de datos {}", ruta.display()))?;
        Self::preparar(con)
    }

    #[cfg(test)]
    pub fn en_memoria() -> Result<Bd> {
        Self::preparar(Connection::open_in_memory()?)
    }

    fn preparar(con: Connection) -> Result<Bd> {
        con.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS archivos (
                 ruta TEXT PRIMARY KEY,
                 tamano INTEGER NOT NULL,
                 modificado INTEGER NOT NULL,
                 analisis TEXT NOT NULL,
                 clave TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS reglas (
                 alcance TEXT NOT NULL,
                 valor TEXT NOT NULL,
                 media_id INTEGER,
                 titulo TEXT,
                 desfase INTEGER NOT NULL DEFAULT 0,
                 creada INTEGER NOT NULL,
                 PRIMARY KEY (alcance, valor)
             );
             CREATE TABLE IF NOT EXISTS busquedas (
                 clave TEXT PRIMARY KEY,
                 media_id INTEGER,
                 titulo TEXT,
                 fecha INTEGER NOT NULL
             );",
        )?;
        Ok(Bd(Mutex::new(con)))
    }

    fn con(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sincroniza la tabla de archivos con lo que hay en disco.
    /// Devuelve las claves de los archivos nuevos o cambiados (con su texto de búsqueda).
    pub fn sincronizar(&self, en_disco: &[EnDisco]) -> Result<Vec<(String, String)>> {
        let mut con = self.con();
        let tx = con.transaction()?;
        let existentes: HashMap<String, (u64, i64)> = {
            let mut st = tx.prepare("SELECT ruta, tamano, modificado FROM archivos")?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<Result<_, _>>()?
        };
        let mut nuevas = Vec::new();
        for a in en_disco {
            if existentes.get(&a.ruta) == Some(&(a.tamaño, a.modificado)) {
                continue;
            }
            let nombre = a.ruta.rsplit('/').next().unwrap_or(&a.ruta);
            let analisis = nombre::analizar(nombre);
            let c = clave(&analisis);
            tx.execute(
                "INSERT INTO archivos (ruta, tamano, modificado, analisis, clave)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(ruta) DO UPDATE SET tamano = ?2, modificado = ?3, analisis = ?4, clave = ?5",
                params![a.ruta, a.tamaño, a.modificado, serde_json::to_string(&analisis)?, c],
            )?;
            nuevas.push((c, analisis.busqueda()));
        }
        let en_disco: std::collections::HashSet<&str> =
            en_disco.iter().map(|a| a.ruta.as_str()).collect();
        for ruta in existentes.keys().filter(|r| !en_disco.contains(r.as_str())) {
            tx.execute("DELETE FROM archivos WHERE ruta = ?1", [ruta])?;
        }
        tx.commit()?;
        Ok(nuevas)
    }

    pub fn guardar_regla(&self, r: &Regla) -> Result<()> {
        self.con().execute(
            "INSERT INTO reglas (alcance, valor, media_id, titulo, desfase, creada)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(alcance, valor) DO UPDATE SET media_id = ?3, titulo = ?4, desfase = ?5, creada = ?6",
            params![alcance_texto(r.alcance), r.valor, r.media_id, r.titulo, r.desfase, ahora()],
        )?;
        Ok(())
    }

    pub fn busqueda(&self, clave: &str) -> Result<Option<Busqueda>> {
        Ok(self
            .con()
            .query_row(
                "SELECT media_id, titulo, fecha FROM busquedas WHERE clave = ?1",
                [clave],
                |r| {
                    Ok(Busqueda {
                        media_id: r.get(0)?,
                        titulo: r.get(1)?,
                        fecha: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn guardar_busqueda(
        &self,
        clave: &str,
        media_id: Option<u64>,
        titulo: Option<&str>,
    ) -> Result<()> {
        self.con().execute(
            "INSERT INTO busquedas (clave, media_id, titulo, fecha) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(clave) DO UPDATE SET media_id = ?2, titulo = ?3, fecha = ?4",
            params![clave, media_id, titulo, ahora()],
        )?;
        Ok(())
    }

    /// Lista de archivos con su anime resuelto (reglas del usuario > búsqueda automática).
    pub fn biblioteca(&self) -> Result<Vec<Archivo>> {
        let con = self.con();
        let reglas: Vec<Regla> = {
            let mut st =
                con.prepare("SELECT alcance, valor, media_id, titulo, desfase FROM reglas")?;
            st.query_map([], |r| {
                let alcance: String = r.get(0)?;
                Ok((alcance, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .filter_map(|r| r.ok())
            .filter_map(|(a, valor, media_id, titulo, desfase)| {
                Some(Regla {
                    alcance: alcance_desde(&a)?,
                    valor,
                    media_id,
                    titulo,
                    desfase,
                })
            })
            .collect()
        };
        let busquedas: HashMap<String, (u64, Option<String>)> = {
            let mut st = con.prepare(
                "SELECT clave, media_id, titulo FROM busquedas WHERE media_id IS NOT NULL",
            )?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<Result<_, _>>()?
        };
        let mut st = con.prepare(
            "SELECT ruta, tamano, modificado, analisis, clave FROM archivos ORDER BY ruta",
        )?;
        let filas = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut archivos = Vec::new();
        for fila in filas {
            let (ruta, tamaño, modificado, analisis, clave) = fila?;
            let analisis: Analisis = serde_json::from_str(&analisis).unwrap_or_default();
            let mut archivo = Archivo {
                ruta,
                tamaño,
                modificado,
                analisis,
                media_id: None,
                titulo_anime: None,
                episodio: None,
                origen: None,
                ignorado: false,
            };
            if let Some(regla) = regla_para(&reglas, &archivo.ruta, &clave) {
                archivo.origen = Some(Origen::Regla);
                archivo.media_id = regla.media_id;
                archivo.titulo_anime = regla.titulo.clone();
                archivo.ignorado = regla.media_id.is_none();
                archivo.episodio = archivo
                    .analisis
                    .episodio
                    .filter(|_| !archivo.ignorado)
                    .and_then(|e| u32::try_from(i64::from(e) + i64::from(regla.desfase)).ok())
                    .filter(|&e| e > 0);
            } else if let Some((id, titulo)) = busquedas.get(&clave) {
                archivo.origen = Some(Origen::Automatico);
                archivo.media_id = Some(*id);
                archivo.titulo_anime = titulo.clone();
                archivo.episodio = archivo.analisis.episodio;
            }
            archivos.push(archivo);
        }
        Ok(archivos)
    }

    pub fn clave_de(&self, ruta: &str) -> Result<Option<String>> {
        Ok(self
            .con()
            .query_row("SELECT clave FROM archivos WHERE ruta = ?1", [ruta], |r| {
                r.get(0)
            })
            .optional()?)
    }
}

/// Regla aplicable a un archivo: la de archivo gana a la de título, y esta a la de carpeta
/// (entre carpetas, la más profunda).
fn regla_para<'a>(reglas: &'a [Regla], ruta: &str, clave: &str) -> Option<&'a Regla> {
    let por = |alcance: Alcance, valor: &str| {
        reglas
            .iter()
            .find(|r| r.alcance == alcance && r.valor == valor)
    };
    por(Alcance::Archivo, ruta)
        .or_else(|| por(Alcance::Titulo, clave))
        .or_else(|| {
            reglas
                .iter()
                .filter(|r| r.alcance == Alcance::Carpeta)
                .filter(|r| r.valor.is_empty() || ruta.starts_with(&format!("{}/", r.valor)))
                .max_by_key(|r| r.valor.len())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disco(ruta: &str) -> EnDisco {
        EnDisco {
            ruta: ruta.into(),
            tamaño: 100,
            modificado: 1,
        }
    }

    #[test]
    fn sincroniza_y_resuelve_reglas() {
        let bd = Bd::en_memoria().unwrap();
        let nuevas = bd
            .sincronizar(&[
                disco("Frieren/[SubsPlease] Sousou no Frieren - 01 (1080p).mkv"),
                disco("Frieren/[SubsPlease] Sousou no Frieren - 02 (1080p).mkv"),
                disco("Otros/[Grupo] Algo Raro - 25 [1080p].mkv"),
                disco("Otros/NCOP.mkv"),
            ])
            .unwrap();
        assert_eq!(nuevas.len(), 4);
        // Sin cambios: nada nuevo.
        let nuevas = bd
            .sincronizar(&[
                disco("Frieren/[SubsPlease] Sousou no Frieren - 01 (1080p).mkv"),
                disco("Frieren/[SubsPlease] Sousou no Frieren - 02 (1080p).mkv"),
                disco("Otros/[Grupo] Algo Raro - 25 [1080p].mkv"),
                disco("Otros/NCOP.mkv"),
            ])
            .unwrap();
        assert!(nuevas.is_empty());

        // Búsqueda automática para Frieren.
        bd.guardar_busqueda("sousou no frieren", Some(154587), Some("Sousou no Frieren"))
            .unwrap();
        // Regla de título con desfase para la serie con numeración continua.
        let clave_raro = bd
            .clave_de("Otros/[Grupo] Algo Raro - 25 [1080p].mkv")
            .unwrap()
            .unwrap();
        bd.guardar_regla(&Regla {
            alcance: Alcance::Titulo,
            valor: clave_raro,
            media_id: Some(99),
            titulo: Some("Algo Raro 2".into()),
            desfase: -24,
        })
        .unwrap();
        // Ignorar el opening.
        bd.guardar_regla(&Regla {
            alcance: Alcance::Archivo,
            valor: "Otros/NCOP.mkv".into(),
            media_id: None,
            titulo: None,
            desfase: 0,
        })
        .unwrap();

        let b = bd.biblioteca().unwrap();
        let por_ruta = |r: &str| b.iter().find(|a| a.ruta == r).unwrap();
        let f = por_ruta("Frieren/[SubsPlease] Sousou no Frieren - 02 (1080p).mkv");
        assert_eq!(
            (f.media_id, f.episodio, f.origen),
            (Some(154587), Some(2), Some(Origen::Automatico))
        );
        let r = por_ruta("Otros/[Grupo] Algo Raro - 25 [1080p].mkv");
        assert_eq!(
            (r.media_id, r.episodio, r.origen),
            (Some(99), Some(1), Some(Origen::Regla))
        );
        let n = por_ruta("Otros/NCOP.mkv");
        assert!(n.ignorado && !n.sin_identificar());

        // Una regla de carpeta gana a la búsqueda automática.
        bd.guardar_regla(&Regla {
            alcance: Alcance::Carpeta,
            valor: "Frieren".into(),
            media_id: Some(1),
            titulo: None,
            desfase: 0,
        })
        .unwrap();
        let b = bd.biblioteca().unwrap();
        assert!(
            b.iter()
                .filter(|a| a.ruta.starts_with("Frieren/"))
                .all(|a| a.media_id == Some(1))
        );

        // Borrar un archivo del disco lo quita de la base de datos.
        bd.sincronizar(&[disco("Otros/NCOP.mkv")]).unwrap();
        assert_eq!(bd.biblioteca().unwrap().len(), 1);
    }
}
