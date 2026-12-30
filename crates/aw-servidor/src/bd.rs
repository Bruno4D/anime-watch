//! Base de datos SQLite: archivos, reglas de vinculación y caché de búsquedas en AniList.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use aw_comun::ahora;
use aw_comun::anilist::InfoMedio;
use aw_comun::api::{
    Alcance, Archivo, Dispositivo, EstadoRevision, MotivoFin, Origen, Seguimiento, Terminado,
};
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

/// Identificación de un archivo antes de pasar los episodios de más a la secuela: lo que hay
/// que conservar en una regla si el archivo cambia de sitio.
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    pub desfase: i32,
    pub ignorado: bool,
}

/// Resultado guardado de buscar una clave en AniList (`media_id` None = sin coincidencia clara).
#[derive(Debug, Clone)]
pub struct Busqueda {
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    pub fecha: i64,
}

/// Cada cuánto se vuelven a pedir los datos de un anime que pueden haber cambiado…
const REPASO_DIARIO: i64 = 24 * 3600;
/// …y los de los demás: a veces una temporada de 12 acaba teniendo 13.
const REPASO_MENSUAL: i64 = 30 * 24 * 3600;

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
        // Guarda la sesión de AniList: solo para el usuario del servicio. SQLite crea sus
        // archivos -wal y -shm con los mismos permisos.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600)).with_context(
                || format!("no se pudieron ajustar los permisos de {}", ruta.display()),
            )?;
        }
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
             );
             CREATE TABLE IF NOT EXISTS meta (
                 clave TEXT PRIMARY KEY,
                 valor TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS comprobaciones (
                 id INTEGER PRIMARY KEY,
                 json TEXT NOT NULL,
                 fecha INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS cabeceras (
                 hash TEXT PRIMARY KEY,
                 json TEXT NOT NULL,
                 fecha INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS pistas (
                 ruta TEXT PRIMARY KEY,
                 tamano INTEGER NOT NULL,
                 modificado INTEGER NOT NULL,
                 json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS medios (
                 id INTEGER PRIMARY KEY,
                 episodios INTEGER,
                 titulo TEXT NOT NULL,
                 secuela INTEGER,
                 fecha INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS seguimientos (
                 media_id INTEGER PRIMARY KEY,
                 json TEXT NOT NULL,
                 revisado INTEGER,
                 estado TEXT,
                 en_curso INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS seguimientos_terminados (
                 media_id INTEGER PRIMARY KEY,
                 titulo TEXT NOT NULL,
                 motivo TEXT NOT NULL,
                 fecha INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS auto_descargas (
                 media_id INTEGER NOT NULL,
                 episodio INTEGER NOT NULL,
                 nyaa_id INTEGER NOT NULL,
                 fecha INTEGER NOT NULL,
                 PRIMARY KEY (media_id, episodio)
             );
             CREATE TABLE IF NOT EXISTS sesion_anilist (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 token TEXT NOT NULL,
                 usuario_id INTEGER NOT NULL,
                 usuario TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS vistos (
                 media_id INTEGER NOT NULL,
                 episodio INTEGER NOT NULL,
                 creado INTEGER NOT NULL,
                 intentos INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (media_id, episodio)
             );
             CREATE TABLE IF NOT EXISTS dispositivos (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 nombre TEXT NOT NULL,
                 huella BLOB NOT NULL UNIQUE,
                 creado INTEGER NOT NULL,
                 usado INTEGER
             );",
        )?;
        // Migración: título de la carpeta como alternativa al del archivo.
        let tiene_carpeta = con
            .prepare("SELECT 1 FROM pragma_table_info('archivos') WHERE name = 'clave_carpeta'")?
            .exists([])?;
        if !tiene_carpeta {
            con.execute_batch(
                "ALTER TABLE archivos ADD COLUMN clave_carpeta TEXT NOT NULL DEFAULT ''",
            )?;
        }
        // Migración: saber si el usuario ha tenido el anime sin terminar mientras se seguía.
        let tiene_en_curso = con
            .prepare("SELECT 1 FROM pragma_table_info('seguimientos') WHERE name = 'en_curso'")?
            .exists([])?;
        if !tiene_en_curso {
            con.execute_batch(
                "ALTER TABLE seguimientos ADD COLUMN en_curso INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        // Si ha cambiado la detección de subtítulos, olvidar las comprobaciones guardadas
        // (páginas de nyaa, cabeceras y pistas de la biblioteca) para que se rehagan.
        let version: Option<String> = con
            .query_row(
                "SELECT valor FROM meta WHERE clave = 'version_comprobaciones'",
                [],
                |f| f.get(0),
            )
            .optional()?;
        if version.as_deref() != Some(VERSION_COMPROBACIONES) {
            con.execute_batch(&format!(
                "DELETE FROM comprobaciones;
                 DELETE FROM cabeceras;
                 DELETE FROM pistas;
                 INSERT INTO meta (clave, valor) VALUES ('version_comprobaciones', '{VERSION_COMPROBACIONES}')
                 ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor;"
            ))?;
        }
        Ok(Bd(Mutex::new(con)))
    }

    /// Si ha cambiado el analizador de nombres, vuelve a analizar todos los archivos y olvida
    /// las búsquedas fallidas para que se reintenten con las mejoras. Devuelve si lo ha hecho.
    pub fn reanalizar_si_hace_falta(&self) -> Result<bool> {
        let mut con = self.con();
        let actual: Option<String> = con
            .query_row(
                "SELECT valor FROM meta WHERE clave = 'version_analisis'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if actual.as_deref() == Some(VERSION_ANALISIS) {
            return Ok(false);
        }
        let tx = con.transaction()?;
        let archivos: Vec<(String, String)> = {
            let mut st = tx.prepare("SELECT ruta, clave FROM archivos")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        for (ruta, clave_anterior) in &archivos {
            let a = analizar_ruta(ruta);
            // Lo que vinculaste por el título vale para el título como se lee ahora.
            if a.clave != *clave_anterior && !a.analisis.extra {
                tx.execute(
                    "INSERT OR IGNORE INTO reglas (alcance, valor, media_id, titulo, desfase, creada)
                     SELECT alcance, ?2, media_id, titulo, desfase, creada FROM reglas
                     WHERE alcance = 'titulo' AND valor = ?1",
                    [clave_anterior, &a.clave],
                )?;
            }
            tx.execute(
                "UPDATE archivos SET analisis = ?2, clave = ?3, clave_carpeta = ?4 WHERE ruta = ?1",
                params![
                    ruta,
                    serde_json::to_string(&a.analisis)?,
                    a.clave,
                    a.clave_carpeta
                ],
            )?;
        }
        tx.execute("DELETE FROM busquedas WHERE media_id IS NULL", [])?;
        tx.execute(
            "INSERT INTO meta (clave, valor) VALUES ('version_analisis', ?1)
             ON CONFLICT(clave) DO UPDATE SET valor = ?1",
            [VERSION_ANALISIS],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Series (archivo y carpeta) de los archivos sin resolver, para buscarlas en AniList.
    pub fn por_emparejar(&self) -> Result<Vec<(String, String)>> {
        let rutas: Vec<String> = self
            .biblioteca()?
            .into_iter()
            .filter(|a| a.sin_identificar())
            .map(|a| a.ruta)
            .collect();
        let mut vistas = std::collections::HashSet::new();
        let mut v = Vec::new();
        for ruta in rutas {
            for par in analizar_ruta(&ruta).busquedas() {
                if vistas.insert(par.0.clone()) {
                    v.push(par);
                }
            }
        }
        Ok(v)
    }

    /// Comprobación de subtítulos guardada de un torrent de nyaa y cuándo se hizo: None si no
    /// se ha hecho; la comprobación es None si la página no decía nada.
    pub fn comprobacion(
        &self,
        id: u64,
    ) -> Result<Option<(Option<aw_comun::subs::Comprobacion>, i64)>> {
        let fila: Option<(String, i64)> = self
            .con()
            .query_row(
                "SELECT json, fecha FROM comprobaciones WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(fila.and_then(|(j, fecha)| Some((serde_json::from_str(&j).ok()?, fecha))))
    }

    pub fn guardar_comprobacion(
        &self,
        id: u64,
        c: &Option<aw_comun::subs::Comprobacion>,
    ) -> Result<()> {
        self.con().execute(
            "INSERT INTO comprobaciones (id, json, fecha) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET json = ?2, fecha = ?3",
            params![id, serde_json::to_string(c)?, ahora()],
        )?;
        Ok(())
    }

    /// Lo que se sacó de la cabecera del vídeo de un torrent (por infohash) y cuándo: las
    /// pistas o, si no se pudo, por qué.
    pub fn cabecera(
        &self,
        hash: &str,
    ) -> Result<Option<(Result<aw_comun::subs::Comprobacion, String>, i64)>> {
        let fila: Option<(String, i64)> = self
            .con()
            .query_row(
                "SELECT json, fecha FROM cabeceras WHERE hash = ?1",
                [hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(fila.and_then(|(j, fecha)| Some((serde_json::from_str(&j).ok()?, fecha))))
    }

    pub fn guardar_cabecera(
        &self,
        hash: &str,
        r: &Result<aw_comun::subs::Comprobacion, String>,
    ) -> Result<()> {
        self.con().execute(
            "INSERT INTO cabeceras (hash, json, fecha) VALUES (?1, ?2, ?3)
             ON CONFLICT(hash) DO UPDATE SET json = ?2, fecha = ?3",
            params![hash, serde_json::to_string(r)?, ahora()],
        )?;
        Ok(())
    }

    pub fn guardar_medio(&self, m: &InfoMedio) -> Result<()> {
        self.con().execute(
            "INSERT INTO medios (id, episodios, titulo, secuela, fecha) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET episodios = ?2, titulo = ?3, secuela = ?4, fecha = ?5",
            params![m.id, m.episodios, m.titulo, m.secuela, ahora()],
        )?;
        Ok(())
    }

    fn medios(con: &Connection) -> Result<HashMap<u64, InfoMedio>> {
        let mut st = con.prepare("SELECT id, episodios, titulo, secuela FROM medios")?;
        let filas = st.query_map([], |r| {
            Ok(InfoMedio {
                id: r.get(0)?,
                episodios: r.get(1)?,
                titulo: r.get(2)?,
                secuela: r.get(3)?,
            })
        })?;
        Ok(filas.filter_map(|f| f.ok()).map(|m| (m.id, m)).collect())
    }

    /// Cuántos episodios tiene cada anime, de los que se sabe.
    pub fn totales(&self) -> Result<HashMap<u64, u32>> {
        let medios = Self::medios(&self.con())?;
        let totales = medios.into_iter().map(|(id, m)| (id, m.episodios));
        Ok(totales.filter_map(|(id, n)| Some((id, n?))).collect())
    }

    /// Los anime con archivos de los que hay que pedir a AniList cuántos episodios tienen y cuál
    /// es su secuela: los que faltan y, aparte, los que conviene volver a mirar.
    pub fn medios_por_pedir(&self) -> Result<(Vec<u64>, Vec<u64>)> {
        // Con el último episodio que hay de cada uno.
        let mut ultimos: BTreeMap<u64, u32> = BTreeMap::new();
        for a in self.biblioteca()? {
            if let Some(id) = a.media_id {
                let ultimo = ultimos.entry(id).or_default();
                *ultimo = a.episodios().map_or(0, |eps| *eps.end()).max(*ultimo);
            }
        }
        let con = self.con();
        let mut st = con.prepare("SELECT id, episodios, fecha FROM medios")?;
        let conocidos: HashMap<u64, (Option<u32>, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect::<Result<_, _>>()?;
        let (mut faltan, mut viejos) = (Vec::new(), Vec::new());
        for (id, ultimo) in ultimos {
            let Some(&(total, fecha)) = conocidos.get(&id) else {
                faltan.push(id);
                continue;
            };
            let dura = match total {
                // En emisión, sin total.
                None => REPASO_DIARIO,
                // Hay episodios de más: habrá cambiado, o se habrá anunciado ya la secuela.
                Some(total) if ultimo > total => REPASO_DIARIO,
                Some(_) => REPASO_MENSUAL,
            };
            if ahora() - fecha > dura {
                viejos.push((dura, id));
            }
        }
        viejos.sort_unstable();
        Ok((faltan, viejos.into_iter().map(|(_, id)| id).collect()))
    }

    fn con(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sincroniza la tabla de archivos con lo que hay en disco.
    /// Devuelve cuántos son nuevos o han cambiado.
    pub fn sincronizar(&self, en_disco: &[EnDisco]) -> Result<usize> {
        let mut con = self.con();
        let tx = con.transaction()?;
        let existentes: HashMap<String, (u64, i64)> = {
            let mut st = tx.prepare("SELECT ruta, tamano, modificado FROM archivos")?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<Result<_, _>>()?
        };
        let mut nuevos = 0;
        for a in en_disco {
            if existentes.get(&a.ruta) == Some(&(a.tamaño, a.modificado)) {
                continue;
            }
            let an = analizar_ruta(&a.ruta);
            tx.execute(
                "INSERT INTO archivos (ruta, tamano, modificado, analisis, clave, clave_carpeta)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(ruta) DO UPDATE SET tamano = ?2, modificado = ?3, analisis = ?4,
                     clave = ?5, clave_carpeta = ?6",
                params![
                    a.ruta,
                    a.tamaño,
                    a.modificado,
                    serde_json::to_string(&an.analisis)?,
                    an.clave,
                    an.clave_carpeta
                ],
            )?;
            nuevos += 1;
        }
        let en_disco: std::collections::HashSet<&str> =
            en_disco.iter().map(|a| a.ruta.as_str()).collect();
        for ruta in existentes.keys().filter(|r| !en_disco.contains(r.as_str())) {
            tx.execute("DELETE FROM archivos WHERE ruta = ?1", [ruta])?;
        }
        tx.commit()?;
        Ok(nuevos)
    }

    pub fn guardar_regla(&self, r: &Regla) -> Result<()> {
        insertar_regla(&self.con(), r)
    }

    /// Tras mover un archivo: su regla de archivo pasa a la ruta nueva con la identificación
    /// que tenía, y su análisis de subtítulos también.
    pub fn archivo_movido(&self, desde: &str, hasta: &str, base: &Base) -> Result<()> {
        let mut con = self.con();
        let tx = con.transaction()?;
        tx.execute(
            "DELETE FROM reglas WHERE alcance = 'archivo' AND valor = ?1",
            [desde],
        )?;
        if base.media_id.is_some() || base.ignorado {
            insertar_regla(
                &tx,
                &Regla {
                    alcance: Alcance::Archivo,
                    valor: hasta.to_string(),
                    media_id: base.media_id,
                    titulo: base.titulo.clone(),
                    desfase: base.desfase,
                },
            )?;
        }
        tx.execute(
            "UPDATE OR REPLACE pistas SET ruta = ?2 WHERE ruta = ?1",
            [desde, hasta],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// ¿Hay ya una regla para esa carpeta?
    pub fn hay_regla_carpeta(&self, carpeta: &str) -> Result<bool> {
        Ok(self
            .con()
            .prepare("SELECT 1 FROM reglas WHERE alcance = 'carpeta' AND valor = ?1")?
            .exists([carpeta])?)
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
        Ok(self
            .biblioteca_con_base()?
            .into_iter()
            .map(|(a, _)| a)
            .collect())
    }

    /// La biblioteca con la identificación base de cada archivo (ver `Base`).
    pub fn biblioteca_con_base(&self) -> Result<Vec<(Archivo, Base)>> {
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
        let medios = Self::medios(&con)?;
        // Subtítulos analizados con ffprobe (válidos si el archivo no ha cambiado).
        let pistas: HashMap<String, (u64, i64, String)> = {
            let mut st = con.prepare("SELECT ruta, tamano, modificado, json FROM pistas")?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
                .collect::<Result<_, _>>()?
        };
        let busquedas: HashMap<String, (u64, Option<String>)> = {
            let mut st = con.prepare(
                "SELECT clave, media_id, titulo FROM busquedas WHERE media_id IS NOT NULL",
            )?;
            st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<Result<_, _>>()?
        };
        let mut st = con.prepare(
            "SELECT ruta, tamano, modificado, analisis, clave, clave_carpeta
             FROM archivos ORDER BY ruta",
        )?;
        let filas = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut archivos = Vec::new();
        for fila in filas {
            let (ruta, tamaño, modificado, analisis, clave, clave_carpeta) = fila?;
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
                descargando: None,
                subs: None,
            };
            let mut desfase = 0;
            if let Some(regla) = regla_para(&reglas, &archivo.ruta, &clave) {
                desfase = regla.desfase;
                archivo.origen = Some(Origen::Regla);
                archivo.media_id = regla.media_id;
                archivo.titulo_anime = regla.titulo.clone();
                archivo.ignorado = regla.media_id.is_none();
                // En la carpeta de una serie, el episodio de un especial no es de la serie.
                let ajeno = archivo.analisis.extra && regla.alcance == Alcance::Carpeta;
                archivo.episodio = archivo
                    .analisis
                    .episodio
                    .filter(|_| !archivo.ignorado && !ajeno)
                    .and_then(|e| u32::try_from(i64::from(e) + i64::from(regla.desfase)).ok())
                    .filter(|&e| e > 0);
            } else if archivo.analisis.extra {
                // Openings, endings, especiales…: ignorados sin necesidad de regla.
                archivo.ignorado = true;
            } else if let Some((id, titulo)) = busquedas
                .get(&clave)
                .or_else(|| busquedas.get(&clave_carpeta))
            {
                archivo.origen = Some(Origen::Automatico);
                archivo.media_id = Some(*id);
                archivo.titulo_anime = titulo.clone();
                archivo.episodio = archivo.analisis.episodio;
            }
            let base = Base {
                media_id: archivo.media_id,
                titulo: archivo.titulo_anime.clone(),
                desfase,
                ignorado: archivo.ignorado,
            };
            pasar_a_secuela(&mut archivo, &medios);
            if let Some((t, m, json)) = pistas.get(&archivo.ruta)
                && (*t, *m) == (archivo.tamaño, archivo.modificado)
            {
                archivo.subs = serde_json::from_str(json).ok();
            }
            archivos.push((archivo, base));
        }
        numerar_los_de_uno(&mut archivos, &medios);
        Ok(archivos)
    }

    /// Archivos cuyos subtítulos no se han analizado (o que han cambiado desde entonces).
    pub fn pendientes_de_pistas(&self) -> Result<Vec<EnDisco>> {
        let con = self.con();
        let mut st = con.prepare(
            "SELECT a.ruta, a.tamano, a.modificado FROM archivos a
             LEFT JOIN pistas p ON p.ruta = a.ruta
             WHERE p.ruta IS NULL OR p.tamano != a.tamano OR p.modificado != a.modificado
             ORDER BY a.modificado DESC",
        )?;
        let filas = st.query_map([], |r| {
            Ok(EnDisco {
                ruta: r.get(0)?,
                tamaño: r.get(1)?,
                modificado: r.get(2)?,
            })
        })?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    pub fn guardar_pistas(&self, a: &EnDisco, c: &aw_comun::subs::Comprobacion) -> Result<()> {
        self.con().execute(
            "INSERT INTO pistas (ruta, tamano, modificado, json) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(ruta) DO UPDATE SET tamano = ?2, modificado = ?3, json = ?4",
            params![a.ruta, a.tamaño, a.modificado, serde_json::to_string(c)?],
        )?;
        Ok(())
    }

    /// Anime con descarga automática, con lo ya descargado y el estado de la última revisión.
    pub fn seguimientos(&self) -> Result<Vec<Seguimiento>> {
        let con = self.con();
        let mut st = con.prepare(
            "SELECT json, revisado, estado FROM seguimientos ORDER BY json ->> 'titulo_anime'",
        )?;
        let filas = st.query_map([], |f| {
            Ok((
                f.get::<_, String>(0)?,
                f.get::<_, Option<i64>>(1)?,
                f.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut eps = con
            .prepare("SELECT episodio FROM auto_descargas WHERE media_id = ?1 ORDER BY episodio")?;
        let mut v = Vec::new();
        for fila in filas {
            let (json, revisado, estado) = fila?;
            let mut s: Seguimiento = serde_json::from_str(&json)?;
            s.revisado = revisado;
            // Lo que no se entienda (de una versión anterior) se da por no revisado.
            s.estado = estado.and_then(|e| serde_json::from_str(&e).ok());
            s.descargados = eps
                .query_map([s.media_id], |f| f.get(0))?
                .collect::<Result<_, _>>()?;
            v.push(s);
        }
        Ok(v)
    }

    /// Crea o cambia un seguimiento (solo la configuración: el estado lo pone el servidor).
    pub fn guardar_seguimiento(&self, s: &Seguimiento) -> Result<()> {
        let config = solo_configuracion(s);
        let con = self.con();
        con.execute(
            "DELETE FROM seguimientos_terminados WHERE media_id = ?1",
            [s.media_id],
        )?;
        con.execute(
            "INSERT INTO seguimientos (media_id, json) VALUES (?1, ?2)
             ON CONFLICT(media_id) DO UPDATE SET json = excluded.json,
                 revisado = NULL, estado = NULL",
            params![s.media_id, serde_json::to_string(&config)?],
        )?;
        Ok(())
    }

    pub fn borrar_seguimiento(&self, media_id: u64) -> Result<bool> {
        Ok(self
            .con()
            .execute("DELETE FROM seguimientos WHERE media_id = ?1", [media_id])?
            > 0)
    }

    /// ¿Ha terminado o abandonado el usuario el anime mientras se seguía? `acabado` es si lo
    /// tiene ahora en AniList como completado o abandonado. Si ya lo estaba al activar la
    /// descarga automática no cuenta: la quiere igualmente.
    pub fn acabado_durante_seguimiento(&self, media_id: u64, acabado: bool) -> Result<bool> {
        let con = self.con();
        if !acabado {
            con.execute(
                "UPDATE seguimientos SET en_curso = 1 WHERE media_id = ?1",
                [media_id],
            )?;
            return Ok(false);
        }
        Ok(con
            .query_row(
                "SELECT en_curso FROM seguimientos WHERE media_id = ?1",
                [media_id],
                |f| f.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Quita un seguimiento que ya no hace falta y anota por qué. Si el usuario lo ha quitado o
    /// cambiado desde que se leyó `s`, no hace nada y devuelve false.
    pub fn terminar_seguimiento(&self, s: &Seguimiento, motivo: MotivoFin) -> Result<bool> {
        let con = self.con();
        let actual: Option<String> = con
            .query_row(
                "SELECT json FROM seguimientos WHERE media_id = ?1",
                [s.media_id],
                |f| f.get(0),
            )
            .optional()?;
        let Some(actual) = actual else {
            return Ok(false);
        };
        if serde_json::from_str::<Seguimiento>(&actual)? != solo_configuracion(s) {
            return Ok(false);
        }
        let t = con.unchecked_transaction()?;
        t.execute("DELETE FROM seguimientos WHERE media_id = ?1", [s.media_id])?;
        t.execute(
            "INSERT OR REPLACE INTO seguimientos_terminados (media_id, titulo, motivo, fecha)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                s.media_id,
                s.titulo_anime,
                serde_json::to_string(&motivo)?,
                ahora()
            ],
        )?;
        t.commit()?;
        Ok(true)
    }

    /// Descargas automáticas que se han quitado solas en el último mes, la última primero.
    pub fn terminados(&self) -> Result<Vec<Terminado>> {
        let con = self.con();
        let mut st = con.prepare(
            "SELECT media_id, titulo, motivo, fecha FROM seguimientos_terminados
             WHERE fecha > ?1 ORDER BY fecha DESC, titulo",
        )?;
        let filas = st.query_map([ahora() - 30 * 24 * 3600], |f| {
            Ok((f.get(0)?, f.get(1)?, f.get::<_, String>(2)?, f.get(3)?))
        })?;
        let mut v = Vec::new();
        for fila in filas {
            let (media_id, titulo_anime, motivo, fecha) = fila?;
            v.push(Terminado {
                media_id,
                titulo_anime,
                motivo: serde_json::from_str(&motivo)?,
                fecha,
            });
        }
        Ok(v)
    }

    /// Deja pendientes de revisar los que no están en pausa: lo de la vez anterior ya no vale.
    pub fn seguimientos_por_revisar(&self) -> Result<()> {
        self.con().execute(
            "UPDATE seguimientos SET revisado = NULL, estado = NULL
             WHERE json ->> 'pausado' IS NOT 1",
            [],
        )?;
        Ok(())
    }

    /// Anota el resultado de una revisión (si el seguimiento sigue existiendo).
    pub fn estado_seguimiento(&self, media_id: u64, estado: &EstadoRevision) -> Result<()> {
        self.con().execute(
            "UPDATE seguimientos SET revisado = ?2, estado = ?3 WHERE media_id = ?1",
            params![media_id, ahora(), serde_json::to_string(estado)?],
        )?;
        Ok(())
    }

    /// Anota un episodio descargado automáticamente: no se vuelve a descargar aunque se borre.
    pub fn anotar_auto_descarga(&self, media_id: u64, episodio: u32, nyaa_id: u64) -> Result<()> {
        self.con().execute(
            "INSERT OR REPLACE INTO auto_descargas (media_id, episodio, nyaa_id, fecha)
             VALUES (?1, ?2, ?3, ?4)",
            params![media_id, episodio, nyaa_id, ahora()],
        )?;
        Ok(())
    }

    /// Sesión de AniList guardada: token, id y nombre del usuario.
    pub fn sesion_anilist(&self) -> Result<Option<(String, u64, String)>> {
        Ok(self
            .con()
            .query_row(
                "SELECT token, usuario_id, usuario FROM sesion_anilist WHERE id = 1",
                [],
                |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
            )
            .optional()?)
    }

    pub fn guardar_sesion_anilist(
        &self,
        token: &str,
        usuario_id: u64,
        usuario: &str,
    ) -> Result<()> {
        self.con().execute(
            "INSERT INTO sesion_anilist (id, token, usuario_id, usuario) VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET token = ?1, usuario_id = ?2, usuario = ?3",
            params![token, usuario_id, usuario],
        )?;
        Ok(())
    }

    /// Quita la sesión y lo que quedaba por anotar con ella.
    pub fn borrar_sesion_anilist(&self) -> Result<()> {
        self.con()
            .execute_batch("DELETE FROM sesion_anilist; DELETE FROM vistos;")?;
        Ok(())
    }

    pub fn encolar_visto(&self, media_id: u64, episodio: u32) -> Result<()> {
        self.con().execute(
            "INSERT OR IGNORE INTO vistos (media_id, episodio, creado) VALUES (?1, ?2, ?3)",
            params![media_id, episodio, ahora()],
        )?;
        Ok(())
    }

    /// Episodios vistos por anotar: (anime, episodio, cuándo, intentos), por orden.
    pub fn vistos_pendientes(&self) -> Result<Vec<(u64, u32, i64, u32)>> {
        let con = self.con();
        let mut st = con.prepare(
            "SELECT media_id, episodio, creado, intentos FROM vistos ORDER BY creado, episodio",
        )?;
        let filas = st.query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)))?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    pub fn num_vistos_pendientes(&self) -> Result<usize> {
        Ok(self
            .con()
            .query_row("SELECT COUNT(*) FROM vistos", [], |f| f.get(0))?)
    }

    pub fn quitar_visto(&self, media_id: u64, episodio: u32) -> Result<()> {
        self.con().execute(
            "DELETE FROM vistos WHERE media_id = ?1 AND episodio = ?2",
            params![media_id, episodio],
        )?;
        Ok(())
    }

    pub fn fallo_visto(&self, media_id: u64, episodio: u32) -> Result<()> {
        self.con().execute(
            "UPDATE vistos SET intentos = intentos + 1 WHERE media_id = ?1 AND episodio = ?2",
            params![media_id, episodio],
        )?;
        Ok(())
    }

    /// Da de alta un dispositivo con la huella de su token. Devuelve su id.
    pub fn crear_dispositivo(&self, nombre: &str, huella: &[u8]) -> Result<u64> {
        let con = self.con();
        con.execute(
            "INSERT INTO dispositivos (nombre, huella, creado, usado) VALUES (?1, ?2, ?3, ?3)",
            params![nombre, huella, ahora()],
        )?;
        Ok(con.last_insert_rowid() as u64)
    }

    /// Dispositivo con esa huella de token: su id y cuándo se usó por última vez.
    pub fn dispositivo_por_huella(&self, huella: &[u8]) -> Result<Option<(u64, Option<i64>)>> {
        Ok(self
            .con()
            .query_row(
                "SELECT id, usado FROM dispositivos WHERE huella = ?1",
                [huella],
                |f| Ok((f.get(0)?, f.get(1)?)),
            )
            .optional()?)
    }

    pub fn anotar_uso_dispositivo(&self, id: u64) -> Result<()> {
        self.con().execute(
            "UPDATE dispositivos SET usado = ?2 WHERE id = ?1",
            params![id, ahora()],
        )?;
        Ok(())
    }

    pub fn dispositivos(&self) -> Result<Vec<Dispositivo>> {
        let con = self.con();
        let mut st =
            con.prepare("SELECT id, nombre, creado, usado FROM dispositivos ORDER BY id")?;
        let filas = st.query_map([], |f| {
            Ok(Dispositivo {
                id: f.get(0)?,
                nombre: f.get(1)?,
                creado: f.get(2)?,
                usado: f.get(3)?,
                actual: false,
            })
        })?;
        Ok(filas.collect::<Result<_, _>>()?)
    }

    pub fn existe_dispositivo(&self, id: u64) -> Result<bool> {
        Ok(self
            .con()
            .query_row("SELECT 1 FROM dispositivos WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Clave para firmar enlaces (ver `firmas`): se crea la primera vez y no cambia.
    pub fn clave_firmas(&self, nueva: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
        let con = self.con();
        let guardada: Option<String> = con
            .query_row(
                "SELECT valor FROM meta WHERE clave = 'clave_firmas'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(hex) = guardada
            && let Some(clave) = (0..hex.len())
                .step_by(2)
                .map(|i| {
                    hex.get(i..i + 2)
                        .and_then(|b| u8::from_str_radix(b, 16).ok())
                })
                .collect::<Option<Vec<u8>>>()
            && clave.len() >= 32
        {
            return Ok(clave);
        }
        let clave = nueva()?;
        let hex: String = clave.iter().map(|b| format!("{b:02x}")).collect();
        con.execute(
            "INSERT OR REPLACE INTO meta (clave, valor) VALUES ('clave_firmas', ?1)",
            [hex],
        )?;
        Ok(clave)
    }

    pub fn borrar_dispositivo(&self, id: u64) -> Result<bool> {
        Ok(self
            .con()
            .execute("DELETE FROM dispositivos WHERE id = ?1", [id])?
            > 0)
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

fn insertar_regla(con: &Connection, r: &Regla) -> Result<()> {
    con.execute(
        "INSERT INTO reglas (alcance, valor, media_id, titulo, desfase, creada)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(alcance, valor) DO UPDATE SET media_id = ?3, titulo = ?4, desfase = ?5, creada = ?6",
        params![alcance_texto(r.alcance), r.valor, r.media_id, r.titulo, r.desfase, ahora()],
    )?;
    Ok(())
}

/// Lo que elige el usuario de un seguimiento, sin lo que rellena el servidor.
fn solo_configuracion(s: &Seguimiento) -> Seguimiento {
    Seguimiento {
        descargados: vec![],
        revisado: None,
        estado: None,
        ..s.clone()
    }
}

/// Numeración continua entre temporadas (p. ej. Erai-raws «01 ~ 24» con el título de la 1.ª):
/// si el episodio pasa del total del anime, corresponde a su secuela. Se repite para series
/// con más de dos temporadas.
fn pasar_a_secuela(archivo: &mut Archivo, medios: &HashMap<u64, InfoMedio>) {
    for _ in 0..10 {
        let (Some(id), Some(ep)) = (archivo.media_id, archivo.episodio) else {
            return;
        };
        let Some(InfoMedio {
            episodios: Some(total),
            secuela: Some(secuela),
            ..
        }) = medios.get(&id)
        else {
            return;
        };
        if ep <= *total || *total == 0 {
            return;
        }
        archivo.media_id = Some(*secuela);
        archivo.episodio = Some(ep - total);
        archivo.titulo_anime = medios.get(secuela).map(|m| m.titulo.clone());
    }
}

/// Las películas y los especiales de un solo episodio no llevan número en el nombre: su episodio 1
/// es el archivo más grande, y los que se llamen como él. (Lo demás serán extras de la edición.)
fn numerar_los_de_uno(archivos: &mut [(Archivo, Base)], medios: &HashMap<u64, InfoMedio>) {
    let de_uno = |id: &u64| medios.get(id).is_some_and(|m| m.episodios == Some(1));
    // De cada anime, el mayor de los que no tienen número (None: ya hay uno que sí).
    let mut mayores: HashMap<u64, Option<(u64, String)>> = HashMap::new();
    for (a, _) in archivos.iter().filter(|(a, _)| !a.analisis.extra) {
        let Some(id) = a.media_id.filter(de_uno) else {
            continue;
        };
        let este = (a.tamaño, nombre::normalizar(&a.analisis.titulo));
        mayores
            .entry(id)
            .and_modify(|m| *m = m.take().map(|m| m.max(este.clone())))
            .or_insert(Some(este));
        if a.episodio.is_some() {
            mayores.insert(id, None);
        }
    }
    for (a, _) in archivos.iter_mut().filter(|(a, _)| !a.analisis.extra) {
        let mayor = a.media_id.and_then(|id| mayores.get(&id)?.as_ref());
        if mayor.is_some_and(|(_, titulo)| *titulo == nombre::normalizar(&a.analisis.titulo)) {
            a.episodio = Some(1);
        }
    }
}

/// Cambiar al modificar el análisis de nombres: fuerza a reanalizar la biblioteca al arrancar.
const VERSION_ANALISIS: &str = "4";

/// Cambiar al modificar `nyaa::subs_por_pagina` o `pistas::clasificar`: borra las
/// comprobaciones guardadas. (5: «ESP» y «Sub_Esp» son español.)
const VERSION_COMPROBACIONES: &str = "5";

/// Resultado de analizar la ruta de un archivo.
pub struct AnalisisRuta {
    pub analisis: Analisis,
    pub clave: String,
    /// Clave del título de la carpeta que lo contiene ("" si no hay carpeta o no aporta nada).
    pub clave_carpeta: String,
    texto_carpeta: String,
}

impl AnalisisRuta {
    /// Pares (clave, texto) que hay que buscar en AniList para este archivo.
    pub fn busquedas(&self) -> Vec<(String, String)> {
        if self.analisis.extra {
            return Vec::new();
        }
        let mut v = vec![(self.clave.clone(), self.analisis.busqueda())];
        if !self.clave_carpeta.is_empty() {
            v.push((self.clave_carpeta.clone(), self.texto_carpeta.clone()));
        }
        v
    }
}

/// Analiza el nombre del archivo y, como alternativa, el de su carpeta
/// (p. ej. «KiseKoi - S02E01.mkv» dentro de «Sono Bisque Doll wa Koi o Suru (Season 02)»).
pub fn analizar_ruta(ruta: &str) -> AnalisisRuta {
    let (carpeta, nombre_archivo) = ruta.rsplit_once('/').unwrap_or(("", ruta));
    let analisis = nombre::analizar(nombre_archivo);
    let c = analisis.clave();
    let (mut clave_carpeta, mut texto_carpeta) = (String::new(), String::new());
    if let Some(dir) = carpeta.rsplit('/').next().filter(|d| !d.is_empty()) {
        let mut a = nombre::analizar(dir);
        // Si el archivo indica la temporada (S02E01), vale también para la carpeta.
        if a.temporada.is_none() {
            a.temporada = analisis.temporada;
        }
        let cc = a.clave();
        if !cc.is_empty() && cc != c && !a.extra {
            clave_carpeta = cc;
            texto_carpeta = a.busqueda();
        }
    }
    AnalisisRuta {
        analisis,
        clave: c,
        clave_carpeta,
        texto_carpeta,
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
    use aw_comun::subs::Exigencia;

    fn disco(ruta: &str) -> EnDisco {
        EnDisco {
            ruta: ruta.into(),
            tamaño: 100,
            modificado: 1,
        }
    }

    #[test]
    fn titulo_de_carpeta_como_alternativa_y_extras() {
        let bd = Bd::en_memoria().unwrap();
        let carpeta = "[Judas] Sono Bisque Doll wa Koi o Suru (My Dress-Up Darling) (Season 02) [1080p][HEVC x265 10bit]";
        bd.sincronizar(&[
            disco(&format!("{carpeta}/[Judas] KiseKoi - S02E01v2.mkv")),
            disco(&format!(
                "{carpeta}/Extras/[Judas] Sono Bisque Doll wa Koi wo Suru - NCED.mkv"
            )),
        ])
        .unwrap();
        // «KiseKoi» no está en AniList, pero el título de la carpeta sí.
        bd.guardar_busqueda(
            &nombre::normalizar("Sono Bisque Doll wa Koi wo Suru Season 2"),
            Some(154768),
            Some("Sono Bisque Doll wa Koi wo Suru Season 2"),
        )
        .unwrap();
        let b = bd.biblioteca().unwrap();
        let ep = b.iter().find(|a| a.ruta.ends_with("S02E01v2.mkv")).unwrap();
        assert_eq!((ep.media_id, ep.episodio), (Some(154768), Some(1)));
        let nced = b.iter().find(|a| a.ruta.ends_with("NCED.mkv")).unwrap();
        assert!(nced.ignorado && nced.media_id.is_none());
        assert!(bd.por_emparejar().unwrap().is_empty());
    }

    #[test]
    fn los_especiales_no_son_episodios_de_la_serie() {
        let bd = Bd::en_memoria().unwrap();
        let especial = "Lote/[G] Serie - S00E02 [1080p].mkv";
        let episodio = "Lote/[G] Serie - S01E02 [1080p].mkv";
        let ova = "[G] Serie S2 OVA [1080p]/[G] Serie S2 OVA - 01 [1080p].mkv";
        bd.sincronizar(&[disco(especial), disco(episodio), disco(ova)])
            .unwrap();
        for (clave, id) in [("serie", 7), ("serie season 2", 8)] {
            bd.guardar_busqueda(clave, Some(id), Some("Serie")).unwrap();
        }
        let visto = |ruta: &str| {
            let b = bd.biblioteca().unwrap();
            let a = b.iter().find(|a| a.ruta == ruta).unwrap();
            (a.media_id, a.episodio, a.ignorado)
        };
        let vincular = |alcance, valor: &str, id| {
            bd.guardar_regla(&Regla {
                alcance,
                valor: valor.into(),
                media_id: Some(id),
                titulo: Some("Serie".into()),
                desfase: 0,
            })
            .unwrap();
        };
        assert_eq!(visto(episodio), (Some(7), Some(2), false));
        assert_eq!(visto(especial), (None, None, true));
        // Ni la carpeta de unas OVA dice que lo de dentro sea la temporada.
        assert_eq!(visto(ova), (None, None, false));
        // Lo que se vincula por el título de la serie, o por su carpeta, no es para ellos.
        vincular(Alcance::Titulo, "serie", 9);
        assert_eq!(visto(episodio), (Some(9), Some(2), false));
        assert_eq!(visto(especial), (None, None, true));
        vincular(Alcance::Carpeta, "Lote", 10);
        assert_eq!(visto(especial), (Some(10), None, false));
        // Y al revés: por el suyo, todos los especiales, con su número.
        let clave = bd.clave_de(especial).unwrap().unwrap();
        vincular(Alcance::Titulo, &clave, 11);
        assert_eq!(visto(especial), (Some(11), Some(2), false));
        assert_eq!(visto(episodio), (Some(9), Some(2), false));
    }

    #[test]
    fn numeracion_continua_pasa_a_las_secuelas() {
        let bd = Bd::en_memoria().unwrap();
        let carpeta = "[Erai-raws] Akagami no Shirayuki-hime - 01 ~ 24 [1080p]";
        let eps: Vec<EnDisco> = (1..=30)
            .map(|n| {
                disco(&format!(
                    "{carpeta}/[Erai-raws] Akagami no Shirayuki-hime - {n:02} [1080p].mkv"
                ))
            })
            .collect();
        bd.sincronizar(&eps).unwrap();
        bd.guardar_busqueda("akagami no shirayuki hime", Some(21058), Some("Akagami S1"))
            .unwrap();
        // Sin datos de episodios todavía: todo a la 1.ª temporada y hay que pedirlos.
        assert_eq!(bd.medios_por_pedir().unwrap(), (vec![21058], vec![]));

        let medio = |id, episodios, secuela| InfoMedio {
            id,
            episodios: Some(episodios),
            titulo: format!("Akagami {id}"),
            secuela,
        };
        bd.guardar_medio(&medio(21058, 12, Some(21258))).unwrap();
        // Los episodios 13+ pasan a la secuela, de la que aún no se sabe nada.
        assert_eq!(bd.medios_por_pedir().unwrap(), (vec![21258], vec![]));
        bd.guardar_medio(&medio(21258, 12, Some(99999))).unwrap();
        bd.guardar_medio(&medio(99999, 12, None)).unwrap();
        assert_eq!(bd.medios_por_pedir().unwrap(), (vec![], vec![]));

        let b = bd.biblioteca().unwrap();
        let ep = |n: u32| {
            let a = b.iter().find(|a| a.analisis.episodio == Some(n)).unwrap();
            (a.media_id.unwrap(), a.episodio.unwrap())
        };
        assert_eq!(ep(12), (21058, 12));
        assert_eq!(ep(13), (21258, 1));
        assert_eq!(ep(24), (21258, 12));
        assert_eq!(ep(25), (99999, 1));
        let ep13 = b.iter().find(|a| a.analisis.episodio == Some(13)).unwrap();
        assert_eq!(ep13.titulo_anime.as_deref(), Some("Akagami 21258"));
    }

    /// Los datos de un anime se guardaron cuando aún no tenía secuela, o iba a durar menos.
    #[test]
    fn los_datos_viejos_se_vuelven_a_pedir() {
        let bd = Bd::en_memoria().unwrap();
        let eps: Vec<EnDisco> = (1..=12)
            .map(|n| disco(&format!("[A] Frieren - {n:02}.mkv")))
            .collect();
        bd.sincronizar(&eps).unwrap();
        bd.guardar_busqueda("frieren", Some(1), Some("Frieren"))
            .unwrap();
        let guardar = |id, episodios, secuela, hace_dias: i64| {
            bd.guardar_medio(&InfoMedio {
                id,
                episodios,
                titulo: "Frieren".into(),
                secuela,
            })
            .unwrap();
            let fecha = ahora() - hace_dias * 24 * 3600;
            let sql = "UPDATE medios SET fecha = ?2 WHERE id = ?1";
            bd.con().execute(sql, params![id, fecha]).unwrap();
        };
        let viejos = || {
            let (faltan, viejos) = bd.medios_por_pedir().unwrap();
            assert!(faltan.is_empty());
            viejos
        };
        // En emisión sin total, cada día; con él, de vez en cuando.
        guardar(1, None, None, 2);
        assert_eq!(viejos(), [1]);
        guardar(1, Some(12), None, 20);
        assert!(viejos().is_empty());
        guardar(1, Some(12), None, 40);
        assert_eq!(viejos(), [1]);
        // Llega el 13: o tiene uno más, o ya hay segunda temporada. Se mira enseguida…
        guardar(1, Some(12), None, 20);
        bd.sincronizar(&[&eps[..], &[disco("[A] Frieren - 13.mkv")]].concat())
            .unwrap();
        assert_eq!(viejos(), [1]);
        // …pero, si sigue igual, no a todas horas.
        guardar(1, Some(12), None, 0);
        assert!(viejos().is_empty());
        assert_eq!(bd.totales().unwrap(), HashMap::from([(1, 12)]));
    }

    #[test]
    fn las_peliculas_son_su_unico_episodio() {
        let bd = Bd::en_memoria().unwrap();
        let archivo = |ruta: &str, tamaño| EnDisco {
            tamaño,
            ..disco(ruta)
        };
        bd.sincronizar(&[
            archivo("[A] Look Back - Movie [1080p].mkv", 900),
            archivo("[B] Look Back (BD 720p).mkv", 500),
            // Los extras que no se reconocen por el nombre, en la carpeta de la película.
            archivo("[A] Suzume [BD]/Suzume.mkv", 900),
            archivo("[A] Suzume [BD]/Entrevista al director.mkv", 200),
            archivo("[A] Suzume [BD]/NCED.mkv", 20),
            archivo("[A] Mugenjou Hen - Movie 01.mkv", 900),
            archivo("[A] Mugenjou Hen - Movie 02.mkv", 900),
            archivo("[A] Serie larga [1080p].mkv", 900),
        ])
        .unwrap();
        for (clave, id) in [
            ("look back", 1),
            ("suzume", 2),
            ("mugenjou hen", 3),
            ("serie larga", 5),
        ] {
            bd.guardar_busqueda(clave, Some(id), None).unwrap();
        }
        let visto = |ruta: &str| {
            let b = bd.biblioteca().unwrap();
            let a = b.iter().find(|a| a.ruta.contains(ruta)).unwrap();
            (a.media_id, a.episodio)
        };
        // Mientras no se sabe cuántos episodios tienen, tampoco cuál es.
        assert_eq!(visto("[A] Look Back"), (Some(1), None));
        for (id, episodios, secuela) in [
            (1, 1, None),
            (2, 1, None),
            (3, 1, Some(4)),
            (4, 1, None),
            (5, 12, None),
        ] {
            bd.guardar_medio(&InfoMedio {
                id,
                episodios: Some(episodios),
                titulo: String::new(),
                secuela,
            })
            .unwrap();
        }
        assert_eq!(visto("[A] Look Back"), (Some(1), Some(1)));
        assert_eq!(visto("[B] Look Back"), (Some(1), Some(1)));
        assert_eq!(visto("Suzume.mkv"), (Some(2), Some(1)));
        assert_eq!(visto("Entrevista"), (Some(2), None));
        assert_eq!(visto("NCED"), (None, None));
        assert_eq!(visto("Movie 01"), (Some(3), Some(1)));
        assert_eq!(visto("Movie 02"), (Some(4), Some(1)));
        assert_eq!(visto("Serie larga"), (Some(5), None));
    }

    #[test]
    fn reanaliza_al_cambiar_la_version() {
        let bd = Bd::en_memoria().unwrap();
        bd.sincronizar(&[disco(
            "X/[A] ReːZero kara Hajimeru Isekai Seikatsu - 01 [BD].mkv",
        )])
        .unwrap();
        bd.guardar_busqueda("rezero", None, None).unwrap();
        // Simular una base de datos de una versión anterior, con la serie vinculada a mano.
        bd.con()
            .execute(
                "UPDATE archivos SET clave = 'rezero', clave_carpeta = ''",
                [],
            )
            .unwrap();
        bd.guardar_regla(&Regla {
            alcance: Alcance::Titulo,
            valor: "rezero".into(),
            media_id: Some(21355),
            titulo: Some("Re:Zero".into()),
            desfase: 0,
        })
        .unwrap();
        assert!(bd.reanalizar_si_hace_falta().unwrap());
        assert!(!bd.reanalizar_si_hace_falta().unwrap());
        let clave = bd
            .clave_de("X/[A] ReːZero kara Hajimeru Isekai Seikatsu - 01 [BD].mkv")
            .unwrap()
            .unwrap();
        assert_eq!(clave, "re zero kara hajimeru isekai seikatsu");
        // La búsqueda fallida se olvida para reintentarla; lo vinculado, sigue vinculado.
        assert!(bd.busqueda("rezero").unwrap().is_none());
        assert_eq!(bd.biblioteca().unwrap()[0].media_id, Some(21355));
    }

    #[test]
    fn sincroniza_y_resuelve_reglas() {
        let bd = Bd::en_memoria().unwrap();
        let en_disco = [
            disco("Frieren/[SubsPlease] Sousou no Frieren - 01 (1080p).mkv"),
            disco("Frieren/[SubsPlease] Sousou no Frieren - 02 (1080p).mkv"),
            disco("Otros/[Grupo] Algo Raro - 25 [1080p].mkv"),
            disco("Otros/NCOP.mkv"),
        ];
        assert_eq!(bd.sincronizar(&en_disco).unwrap(), 4);
        // Título del archivo y de la carpeta de cada uno; el NCOP es un extra y no se busca.
        let por_buscar = bd.por_emparejar().unwrap();
        let claves: Vec<&str> = por_buscar.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(
            claves,
            ["sousou no frieren", "frieren", "algo raro", "otros"]
        );
        // Sin cambios: nada nuevo.
        assert_eq!(bd.sincronizar(&en_disco).unwrap(), 0);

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

    #[test]
    fn seguimientos() {
        let bd = Bd::en_memoria().unwrap();
        let s = Seguimiento {
            media_id: 9,
            titulo_anime: "Sayonara Lara".into(),
            consulta: "Sayonara Lara".into(),
            titulo_torrent: "Sayonara Lara".into(),
            temporada: None,
            grupo: "Erai-raws".into(),
            resolucion: None,
            desde_episodio: 3,
            descargados: vec![99],
            revisado: Some(1),
            estado: Some(EstadoRevision::Error("lo pone el servidor".into())),
            subs: Exigencia::Ingles,
            pausado: true,
        };
        bd.guardar_seguimiento(&s).unwrap();
        bd.anotar_auto_descarga(9, 4, 123).unwrap();
        bd.anotar_auto_descarga(9, 3, 122).unwrap();
        let al_dia = EstadoRevision::Revisado {
            descargando: vec![],
            sin_castellano: vec![],
            rechazados: vec![],
        };
        bd.estado_seguimiento(9, &al_dia).unwrap();
        let v = bd.seguimientos().unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].descargados, [3, 4]);
        assert_eq!(v[0].estado.as_ref(), Some(&al_dia));
        assert_eq!(v[0].grupo, "Erai-raws");
        assert_eq!((v[0].subs, v[0].pausado), (Exigencia::Ingles, true));
        // «Revisar ya» olvida lo de la vez anterior, salvo en los que están en pausa.
        bd.seguimientos_por_revisar().unwrap();
        assert!(bd.seguimientos().unwrap()[0].revisado.is_some());
        let activo = Seguimiento {
            media_id: 10,
            pausado: false,
            ..s.clone()
        };
        bd.guardar_seguimiento(&activo).unwrap();
        bd.estado_seguimiento(10, &al_dia).unwrap();
        assert!(bd.seguimientos().unwrap()[1].revisado.is_some());
        bd.seguimientos_por_revisar().unwrap();
        let revisados: Vec<_> = bd.seguimientos().unwrap();
        let revisados: Vec<_> = revisados.iter().map(|s| s.revisado.is_some()).collect();
        assert_eq!(revisados, [true, false]);
        assert!(bd.borrar_seguimiento(10).unwrap());
        // Cambiar la configuración reinicia el estado pero no lo descargado.
        bd.guardar_seguimiento(&Seguimiento {
            grupo: "SubsPlease".into(),
            ..s
        })
        .unwrap();
        let v = bd.seguimientos().unwrap();
        assert_eq!(
            (v[0].grupo.as_str(), v[0].estado.as_ref()),
            ("SubsPlease", None)
        );
        assert_eq!(v[0].descargados, [3, 4]);
        // Una revisión que acaba después de borrarlo no lo resucita.
        assert!(bd.borrar_seguimiento(9).unwrap());
        bd.estado_seguimiento(9, &al_dia).unwrap();
        assert!(bd.seguimientos().unwrap().is_empty());
        assert!(!bd.borrar_seguimiento(9).unwrap());

        // Terminarlo lo quita y lo deja apuntado, salvo que haya cambiado mientras tanto.
        bd.guardar_seguimiento(&v[0]).unwrap();
        let viejo = Seguimiento {
            desde_episodio: 1,
            ..v[0].clone()
        };
        assert!(
            !bd.terminar_seguimiento(&viejo, MotivoFin::Descargado)
                .unwrap()
        );
        assert!(
            bd.terminar_seguimiento(&v[0], MotivoFin::Descargado)
                .unwrap()
        );
        assert!(bd.seguimientos().unwrap().is_empty());
        let t = bd.terminados().unwrap();
        assert_eq!((t.len(), t[0].motivo), (1, MotivoFin::Descargado));
        // Volver a activarlo lo quita de los terminados.
        bd.guardar_seguimiento(&v[0]).unwrap();
        assert!(bd.terminados().unwrap().is_empty());
    }

    #[test]
    fn anade_en_curso_a_una_base_de_datos_antigua() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("bd.sqlite");
        Connection::open(&ruta)
            .unwrap()
            .execute_batch(
                "CREATE TABLE seguimientos (
                     media_id INTEGER PRIMARY KEY, json TEXT NOT NULL, revisado INTEGER, estado TEXT
                 );
                 INSERT INTO seguimientos (media_id, json) VALUES (9, '{}');",
            )
            .unwrap();
        let bd = Bd::abrir(&ruta).unwrap();
        // Completado desde el principio no cuenta; tras verlo sin completar, sí.
        assert!(!bd.acabado_durante_seguimiento(9, true).unwrap());
        assert!(!bd.acabado_durante_seguimiento(9, false).unwrap());
        assert!(bd.acabado_durante_seguimiento(9, true).unwrap());
    }
}
