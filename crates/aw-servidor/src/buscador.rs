//! Búsquedas en nekoBT y nyaa.si, y comprobación de subtítulos (con caché).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use aw_comun::api::EstadoNekobt;
use aw_comun::nekobt::{self, Filtros};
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
    /// Solo en nekoBT, con esos filtros: nyaa no los tiene.
    pub solo_nekobt: Option<Filtros>,
}

fn no_responde(e: reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!(aw_comun::red::no_responde("nyaa.si", &e))
}

impl Buscador {
    pub fn new(base: Option<String>, nekobt: &ConfigNekobt) -> Self {
        let http = aw_comun::red::cliente()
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
    /// nekoBT primero. Que falle una de las dos no impide usar la otra, salvo si solo se quería
    /// nekoBT.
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
            let filtros = c.solo_nekobt.clone().unwrap_or_default();
            Some(nekobt.buscar(c.en_nekobt, c.anilist, &filtros).await)
        };
        let en_nyaa = async {
            if c.solo_nekobt.is_some() {
                return None;
            }
            Some(self.buscar_en_nyaa(c).await)
        };
        let rs = match tokio::join!(en_nekobt, en_nyaa) {
            (Some(nekobt), None) => nekobt?,
            (None, Some(nyaa)) => nyaa?,
            (None, None) => bail!("para buscar en nekoBT hace falta su clave en [nekobt]"),
            (Some(Ok(nekobt)), Some(Ok(nyaa))) => nekobt::juntar(nekobt, nyaa),
            (Some(Ok(nekobt)), Some(Err(e))) => {
                warn!("se busca solo en nekoBT: {e:#}");
                nekobt
            }
            (Some(Err(e)), Some(nyaa)) => {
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use aw_comun::nekobt::Filtro;
    use aw_comun::nyaa::Fuente;

    use super::*;
    use crate::nekobt::pruebas::servir;

    /// Un nyaa de mentira con un torrent que también está en nekoBT (que de él solo dice que lleva
    /// inglés), y cuántas veces se le ha preguntado.
    async fn nyaa() -> (String, Arc<AtomicUsize>) {
        let veces: Arc<AtomicUsize> = Default::default();
        let v = veces.clone();
        let responder = move || async move {
            v.fetch_add(1, Ordering::Relaxed);
            let hash = "a".repeat(40);
            format!(
                "<rss><item><title>[Erai-raws] Sayonara Lara - 09 [1080p][MultiSub]</title>\
                 <link>https://nyaa.si/download/9.torrent</link>\
                 <guid>https://nyaa.si/view/9</guid><nyaa:infoHash>{hash}</nyaa:infoHash></item></rss>"
            )
        };
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", escucha.local_addr().unwrap());
        let rutas = axum::Router::new().fallback(responder);
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        (base, veces)
    }

    fn consulta(solo_nekobt: Option<Filtros>) -> Consulta<'static> {
        Consulta {
            en_nyaa: "lara",
            categoria: nyaa::CAT_ANIME,
            en_nekobt: "lara",
            anilist: None,
            solo_nekobt,
        }
    }

    fn solo_nekobt() -> Consulta<'static> {
        consulta(Some(Filtros::default()))
    }

    #[tokio::test]
    async fn solo_en_nekobt() {
        let busqueda = include_str!("../../aw-comun/tests/datos/nekobt_busqueda.json");
        let (config, pedido) = servir(busqueda.into(), vec![], 0).await;
        let (base, veces) = nyaa().await;
        let b = Buscador::new(Some(base.clone()), &config);
        let fuentes = |rs: &[Resultado]| rs.iter().map(|r| r.fuente).collect::<Vec<_>>();
        // En las dos, el repetido sale con los datos de nyaa.
        let rs = b.buscar(&consulta(None)).await.unwrap();
        assert_eq!(fuentes(&rs), [Fuente::Nekobt, Fuente::Nekobt, Fuente::Nyaa],);
        // Solo en nekoBT salen todos los suyos, también ese, y a nyaa ni se le pregunta.
        let rs = b.buscar(&solo_nekobt()).await.unwrap();
        assert_eq!(fuentes(&rs), [Fuente::Nekobt; 3]);
        assert_eq!(veces.load(Ordering::Relaxed), 1);
        // Los filtros van con los nombres de su API, y cada combinación es otra búsqueda.
        let mut filtros = Filtros::default();
        filtros.poner(Filtro::Video, "11,12");
        filtros.poner(Filtro::Subs, "es-es");
        for _ in 0..2 {
            b.buscar(&consulta(Some(filtros.clone()))).await.unwrap();
        }
        {
            let pedido = pedido.lock().unwrap();
            assert_eq!(pedido.len(), 4, "{pedido:?}");
            let con_filtros = "&query=lara&sub_lang=es-es&video_type=11%2C12";
            assert!(pedido[3].ends_with(con_filtros), "{pedido:?}");
            assert!(pedido[2].ends_with("&query=lara"), "{pedido:?}");
        }
        // Si no se puede, se dice: lo de nyaa no es lo que se ha pedido.
        let sin_clave = Buscador::new(Some(base.clone()), &Default::default());
        let e = sin_clave.buscar(&solo_nekobt()).await.unwrap_err();
        assert!(e.to_string().contains("hace falta su clave"), "{e}");
        let mala = ConfigNekobt {
            clave: Some("mala".into()),
            ..config
        };
        let e = Buscador::new(Some(base), &mala)
            .buscar(&solo_nekobt())
            .await;
        let e = e.unwrap_err().to_string();
        assert!(e.contains("rechazó la clave"), "{e}");
        assert_eq!(veces.load(Ordering::Relaxed), 1);
    }
}
