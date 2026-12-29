//! Búsquedas en nyaa.si y comprobación de subtítulos (con caché).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aw_comun::nyaa::{self, Resultado};
use aw_comun::subs::Comprobacion;

use crate::bd::Bd;
use crate::seguridad::MAXIMO_TORRENT;

/// Segundos durante los que se reutiliza «la página no dice nada».
const CADUCIDAD_SIN_DATOS: i64 = 3600;

/// Las búsquedas se reutilizan durante este tiempo.
const CADUCIDAD_BUSQUEDA: Duration = Duration::from_secs(120);

pub struct Buscador {
    http: reqwest::Client,
    cache: Mutex<HashMap<String, (Instant, Vec<Resultado>)>>,
    /// De dónde se bajan los `.torrent` (nyaa.si, salvo en las pruebas).
    base: String,
}

impl Buscador {
    pub fn new(base: Option<String>) -> Self {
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
        }
    }

    async fn descargar(&self, url: &str) -> Result<String> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .context("no se pudo conectar con nyaa.si")?;
        if !resp.status().is_success() {
            bail!("nyaa.si respondió {}", resp.status());
        }
        Ok(resp.text().await?)
    }

    /// Baja el `.torrent` de `url` (ya comprobada con `url_torrent_valida`).
    pub async fn torrent(&self, url: &str) -> Result<Vec<u8>> {
        let ruta = url
            .strip_prefix(nyaa::BASE)
            .context("solo se pueden descargar torrents de nyaa.si")?;
        let mut resp = self
            .http
            .get(format!("{}{ruta}", self.base))
            .send()
            .await
            .context("no se pudo conectar con nyaa.si")?;
        if !resp.status().is_success() {
            bail!("nyaa.si respondió {}", resp.status());
        }
        let mut datos = Vec::new();
        while let Some(trozo) = resp.chunk().await? {
            if datos.len() + trozo.len() > MAXIMO_TORRENT {
                bail!("el .torrent es demasiado grande");
            }
            datos.extend_from_slice(&trozo);
        }
        Ok(datos)
    }

    pub async fn buscar(&self, consulta: &str, categoria: &str) -> Result<Vec<Resultado>> {
        let clave = format!("{categoria}|{}", consulta.trim().to_lowercase());
        if let Some((cuando, rs)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&clave)
            && cuando.elapsed() < CADUCIDAD_BUSQUEDA
        {
            return Ok(rs.clone());
        }
        let xml = self
            .descargar(&nyaa::url_busqueda(consulta, categoria))
            .await?;
        let rs = nyaa::parsear_rss(&xml);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, (t, _)| t.elapsed() < CADUCIDAD_BUSQUEDA);
        cache.insert(clave, (Instant::now(), rs.clone()));
        Ok(rs)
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
        let html = self.descargar(&format!("{}/view/{id}", nyaa::BASE)).await?;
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
