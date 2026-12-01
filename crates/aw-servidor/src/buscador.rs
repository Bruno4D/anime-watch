//! Búsquedas en nyaa.si y comprobación de subtítulos (con caché).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aw_comun::nyaa::{self, Comprobacion, Resultado};

use crate::bd::Bd;

/// Las búsquedas se reutilizan durante este tiempo.
const CADUCIDAD_BUSQUEDA: Duration = Duration::from_secs(120);

pub struct Buscador {
    http: reqwest::Client,
    cache: Mutex<HashMap<String, (Instant, Vec<Resultado>)>>,
}

impl Buscador {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw-servidor/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self {
            http,
            cache: Mutex::new(HashMap::new()),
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
    /// El resultado se guarda en la base de datos: un torrent publicado no cambia.
    pub async fn comprobar(&self, bd: &Bd, id: u64) -> Result<Option<Comprobacion>> {
        if let Some(guardada) = bd.comprobacion(id)? {
            return Ok(guardada);
        }
        let html = self.descargar(&format!("{}/view/{id}", nyaa::BASE)).await?;
        let (descripcion, archivos) = nyaa::parsear_vista(&html);
        let c = nyaa::subs_por_pagina(&descripcion, &archivos);
        bd.guardar_comprobacion(id, &c)?;
        Ok(c)
    }
}
