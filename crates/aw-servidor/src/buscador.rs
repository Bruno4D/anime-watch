//! Búsquedas en nekoBT y nyaa.si, y comprobación de subtítulos (con caché).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aw_comun::api::EstadoNekobt;
use aw_comun::nekobt;
use aw_comun::nyaa::{self, Resultado};
use aw_comun::subs::Comprobacion;
use tracing::warn;

use crate::bd::Bd;
use crate::nekobt::{ConfigNekobt, Nekobt};
use crate::seguridad::MAXIMO_TORRENT;

/// Segundos durante los que se reutiliza «la página no dice nada».
const CADUCIDAD_SIN_DATOS: i64 = 3600;

/// Las búsquedas se reutilizan durante este tiempo.
const CADUCIDAD_BUSQUEDA: Duration = Duration::from_secs(120);

pub struct Buscador {
    http: reqwest::Client,
    cache: Mutex<HashMap<String, (Instant, Vec<Resultado>)>>,
    /// Dónde está nyaa.si (otra dirección en las pruebas).
    base: String,
    /// None sin clave: solo se busca en nyaa.
    nekobt: Option<Nekobt>,
}

/// Qué buscar en cada web.
#[derive(Debug)]
pub struct Consulta<'a> {
    pub en_nyaa: &'a str,
    /// Categoría de nyaa.
    pub categoria: &'a str,
    /// Puede ir vacío si se filtra por anime.
    pub en_nekobt: &'a str,
    /// En nekoBT, solo los torrents de este anime de AniList.
    pub anilist: Option<u64>,
}

fn no_responde(e: reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!(aw_comun::red::no_responde("nyaa.si", &e))
}

impl Buscador {
    pub fn new(base: Option<String>, nekobt: &ConfigNekobt) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw-servidor/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self {
            http,
            cache: Mutex::new(HashMap::new()),
            base: base.unwrap_or_else(|| nyaa::BASE.into()),
            nekobt: Nekobt::new(nekobt),
        }
    }

    async fn descargar(&self, url: &str) -> Result<String> {
        let resp = self.http.get(url).send().await.map_err(no_responde)?;
        if !resp.status().is_success() {
            bail!("nyaa.si respondió {}", resp.status());
        }
        Ok(resp.text().await?)
    }

    /// Cómo va nekoBT (None si no hay clave).
    pub fn estado_nekobt(&self) -> Option<EstadoNekobt> {
        self.nekobt.as_ref().map(Nekobt::estado)
    }

    /// Baja el `.torrent` de `url` (ya comprobada con `url_torrent_valida`).
    pub async fn torrent(&self, url: &str) -> Result<Vec<u8>> {
        let mut resp = if let Some(ruta) = url.strip_prefix(nekobt::BASE) {
            let nekobt = self
                .nekobt
                .as_ref()
                .context("para descargar de nekoBT hace falta su clave en [nekobt]")?;
            nekobt.pedir(ruta, &[]).await?
        } else {
            let ruta = url
                .strip_prefix(nyaa::BASE)
                .context("solo se pueden descargar torrents de nyaa.si y nekobt.to")?;
            let resp = self
                .http
                .get(format!("{}{ruta}", self.base))
                .send()
                .await
                .map_err(no_responde)?;
            if !resp.status().is_success() {
                bail!("nyaa.si respondió {}", resp.status());
            }
            resp
        };
        let mut datos = Vec::new();
        while let Some(trozo) = resp.chunk().await? {
            if datos.len() + trozo.len() > MAXIMO_TORRENT {
                bail!("el .torrent es demasiado grande");
            }
            datos.extend_from_slice(&trozo);
        }
        Ok(datos)
    }

    /// Busca a la vez en nekoBT (si hay clave) y en nyaa, y junta los resultados con los de
    /// nekoBT primero. Que falle una de las dos no impide usar la otra.
    pub async fn buscar(&self, c: &Consulta<'_>) -> Result<Vec<Resultado>> {
        let clave = format!("{c:?}").to_lowercase();
        if let Some((cuando, rs)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&clave)
            && cuando.elapsed() < CADUCIDAD_BUSQUEDA
        {
            return Ok(rs.clone());
        }
        let en_nekobt = async {
            // Solo tiene anime, y sin las categorías de nyaa.
            let nekobt = self
                .nekobt
                .as_ref()
                .filter(|_| c.categoria == nyaa::CAT_ANIME)?;
            Some(nekobt.buscar(c.en_nekobt, c.anilist).await)
        };
        let (de_nekobt, de_nyaa) = tokio::join!(en_nekobt, self.buscar_en_nyaa(c));
        let rs = match (de_nekobt, de_nyaa) {
            (None, nyaa) => nyaa?,
            (Some(Ok(nekobt)), Ok(nyaa)) => nekobt::juntar(nekobt, nyaa),
            (Some(Ok(nekobt)), Err(e)) => {
                warn!("se busca solo en nekoBT: {e:#}");
                nekobt
            }
            (Some(Err(e)), nyaa) => {
                warn!("se busca solo en nyaa: {e:#}");
                nyaa?
            }
        };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, (t, _)| t.elapsed() < CADUCIDAD_BUSQUEDA);
        cache.insert(clave, (Instant::now(), rs.clone()));
        Ok(rs)
    }

    async fn buscar_en_nyaa(&self, c: &Consulta<'_>) -> Result<Vec<Resultado>> {
        let url = nyaa::url_busqueda(c.en_nyaa.trim(), c.categoria);
        let ruta = url.strip_prefix(nyaa::BASE).unwrap_or(&url);
        let xml = self.descargar(&format!("{}{ruta}", self.base)).await?;
        Ok(nyaa::parsear_rss(&xml))
    }

    /// Lee la página del torrent y comprueba los subtítulos. None si la página no dice nada.
    /// Lo que se encuentra se guarda para siempre (un torrent publicado casi nunca cambia); que
    /// la página no diga nada, solo un rato, por si el autor completa la descripción después.
    /// Con `forzar` se vuelve a leer la página siempre.
    pub async fn comprobar(&self, bd: &Bd, id: u64, forzar: bool) -> Result<Option<Comprobacion>> {
        if !forzar
            && let Some((guardada, fecha)) = bd.comprobacion(id)?
            && (guardada.is_some() || aw_comun::ahora() - fecha < CADUCIDAD_SIN_DATOS)
        {
            return Ok(guardada);
        }
        let html = self.descargar(&format!("{}/view/{id}", self.base)).await?;
        // Sin esto, una página de error (o comprimida sin descomprimir) pasaría por «no dice nada».
        if !html.contains("torrent-description") {
            bail!("nyaa.si no devolvió la página del torrent");
        }
        let (descripcion, archivos) = nyaa::parsear_vista(&html);
        let c = nyaa::subs_por_pagina(&descripcion, &archivos);
        bd.guardar_comprobacion(id, &c)?;
        Ok(c)
    }
}
