//! Cliente de la API de `aw-servidor`.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use aw_comun::api::{Archivo, Biblioteca, Borrar, ResultadoBorrar, Vincular, codificar_ruta};

#[derive(Clone)]
pub struct Servidor {
    http: reqwest::Client,
    url: String,
    token: String,
}

impl Servidor {
    pub fn new(url: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self {
            http,
            url: url.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// URL de streaming de un archivo (necesita la cabecera de autenticación).
    pub fn url_ver(&self, ruta: &str) -> String {
        format!("{}/ver/{}", self.url, codificar_ruta(ruta))
    }

    async fn comprobar(resp: reqwest::Response) -> Result<reqwest::Response> {
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            bail!("el servidor rechazó el token; revisa [servidor] en config.toml");
        }
        if !status.is_success() {
            let cuerpo = resp.text().await.unwrap_or_default();
            bail!("el servidor respondió {status}: {cuerpo}");
        }
        Ok(resp)
    }

    pub async fn biblioteca(&self) -> Result<Biblioteca> {
        let resp = self
            .http
            .get(format!("{}/api/biblioteca", self.url))
            .bearer_auth(&self.token)
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Ok(Self::comprobar(resp).await?.json().await?)
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, ruta: &str) -> Result<T> {
        let resp = self
            .http
            .get(format!("{}{ruta}", self.url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(40))
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Ok(Self::comprobar(resp).await?.json().await?)
    }

    pub async fn nyaa_buscar(&self, consulta: &str) -> Result<Vec<aw_comun::nyaa::Resultado>> {
        let q: String = consulta
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect();
        self.get_json(&format!("/api/nyaa/buscar?q={q}")).await
    }

    /// Con `forzar`, el servidor vuelve a leer la página aunque ya la tuviera comprobada.
    pub async fn nyaa_comprobar(
        &self,
        id: u64,
        forzar: bool,
    ) -> Result<Option<aw_comun::nyaa::Comprobacion>> {
        let extra = if forzar { "?forzar=true" } else { "" };
        self.get_json(&format!("/api/nyaa/comprobar/{id}{extra}"))
            .await
    }

    pub async fn descargas(&self) -> Result<Vec<aw_comun::api::Descarga>> {
        self.get_json("/api/descargas").await
    }

    pub async fn descargar(&self, p: &aw_comun::api::PeticionDescarga) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/descargar", self.url))
            .bearer_auth(&self.token)
            .json(p)
            .timeout(Duration::from_secs(40))
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Self::comprobar(resp).await?;
        Ok(())
    }

    /// Activa (o cambia) la descarga automática de un anime.
    pub async fn seguir(&self, s: &aw_comun::api::Seguimiento) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/seguimientos", self.url))
            .bearer_auth(&self.token)
            .json(s)
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Self::comprobar(resp).await?;
        Ok(())
    }

    pub async fn dejar_de_seguir(&self, media_id: u64) -> Result<()> {
        let resp = self
            .http
            .delete(format!("{}/api/seguimientos/{media_id}", self.url))
            .bearer_auth(&self.token)
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Self::comprobar(resp).await?;
        Ok(())
    }

    pub async fn organizar_plan(
        &self,
        p: &aw_comun::api::PeticionOrganizar,
    ) -> Result<aw_comun::api::PlanOrganizar> {
        let resp = self
            .http
            .post(format!("{}/api/organizar/plan", self.url))
            .bearer_auth(&self.token)
            .json(p)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Ok(Self::comprobar(resp).await?.json().await?)
    }

    pub async fn organizar(
        &self,
        p: &aw_comun::api::PeticionOrganizar,
    ) -> Result<aw_comun::api::ResultadoOrganizar> {
        let resp = self
            .http
            .post(format!("{}/api/organizar", self.url))
            .bearer_auth(&self.token)
            .json(p)
            // Mover cientos de archivos y volver a escanear puede tardar.
            .timeout(Duration::from_secs(600))
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Ok(Self::comprobar(resp).await?.json().await?)
    }

    pub async fn borrar(&self, rutas: Vec<String>) -> Result<ResultadoBorrar> {
        let resp = self
            .http
            .post(format!("{}/api/borrar", self.url))
            .bearer_auth(&self.token)
            .json(&Borrar { rutas })
            // Borrar muchos archivos y volver a escanear puede tardar.
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Ok(Self::comprobar(resp).await?.json().await?)
    }

    pub async fn vincular(&self, v: &Vincular) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/vincular", self.url))
            .bearer_auth(&self.token)
            .json(v)
            .send()
            .await
            .context("no se pudo conectar con el servidor")?;
        Self::comprobar(resp).await?;
        Ok(())
    }
}

/// Episodios disponibles por anime: id → (episodio → archivo).
pub type Descargados = HashMap<u64, BTreeMap<u32, Archivo>>;

/// Agrupa los archivos por anime y episodio. Si hay varias versiones de un episodio, se
/// queda con la más reciente (mayor `vN`, y si no, la modificada más tarde).
pub fn agrupar(archivos: &[Archivo]) -> Descargados {
    let mut d: Descargados = HashMap::new();
    for a in archivos {
        let (Some(id), Some(ep)) = (a.media_id, a.episodio) else {
            continue;
        };
        // Lo que qBittorrent aún está descargando no se puede ver todavía.
        if a.descargando.is_some() {
            continue;
        }
        let eps = d.entry(id).or_default();
        let mejor = match eps.get(&ep) {
            None => true,
            Some(otro) => {
                (a.analisis.version.unwrap_or(1), a.modificado)
                    > (otro.analisis.version.unwrap_or(1), otro.modificado)
            }
        };
        if mejor {
            eps.insert(ep, a.clone());
        }
        // Un lote (01-12) cuenta para todos sus episodios.
        if let Some(fin) = a.analisis.episodio_fin {
            let desfase = i64::from(ep) - i64::from(a.analisis.episodio.unwrap_or(ep));
            let fin = (i64::from(fin) + desfase).max(0) as u32;
            for e in ep + 1..=fin {
                eps.entry(e).or_insert_with(|| a.clone());
            }
        }
    }
    d
}

/// Tamaño legible: «850 MB», «4.2 GB».
pub fn texto_tamaño(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

/// Texto compacto con los episodios: «1-5, 7, 9-12».
pub fn rangos(eps: impl IntoIterator<Item = u32>) -> String {
    let mut partes = Vec::new();
    let mut iter = eps.into_iter().peekable();
    while let Some(inicio) = iter.next() {
        let mut fin = inicio;
        while iter.peek() == Some(&(fin + 1)) {
            fin = iter.next().unwrap();
        }
        partes.push(if inicio == fin {
            inicio.to_string()
        } else {
            format!("{inicio}-{fin}")
        });
    }
    partes.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aw_comun::nombre::analizar;

    fn archivo(ruta: &str, media_id: u64, modificado: i64) -> Archivo {
        let analisis = analizar(ruta);
        Archivo {
            ruta: ruta.into(),
            tamaño: 1,
            modificado,
            episodio: analisis.episodio,
            analisis,
            media_id: Some(media_id),
            titulo_anime: None,
            origen: None,
            ignorado: false,
            descargando: None,
            subs: None,
        }
    }

    #[test]
    fn agrupa_y_prefiere_version_nueva() {
        let d = agrupar(&[
            archivo("[A] Frieren - 01 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02v2 [1080p].mkv", 1, 5),
            archivo("[A] Frieren - 01-04 [Batch].mkv", 2, 10),
        ]);
        assert_eq!(d[&1].len(), 2);
        assert_eq!(d[&1][&2].ruta, "[A] Frieren - 02v2 [1080p].mkv");
        assert_eq!(d[&2].keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
    }

    #[test]
    fn texto_de_rangos() {
        assert_eq!(rangos([1, 2, 3, 5, 7, 8]), "1-3, 5, 7-8");
        assert_eq!(rangos([]), "");
    }
}
