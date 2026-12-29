//! Cliente mínimo de la API web de qBittorrent (v2), o, sin interfaz web, el programa
//! qBittorrent de este equipo al que se le pasan los torrents.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use aw_comun::api::Descarga;
use reqwest::StatusCode;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;

use crate::config::ConfigQbit;
use crate::seguridad::{ConfigSeguridad, Revisado};

/// Categoría con la que se añaden los torrents de aw.
pub const CATEGORIA: &str = "anime";

/// Error de lo que necesita la interfaz web cuando no la hay.
pub const SIN_INTERFAZ_WEB: &str = "esto necesita la interfaz web de qBittorrent (actívala con \
                                    `aw configurar`)";

/// Cuánto se espera a que qBittorrent tenga un torrent recién añadido.
const ESPERA_ARCHIVOS: Duration = Duration::from_secs(15);

pub struct Qbit {
    http: reqwest::Client,
    url: String,
    usuario: Option<String>,
    contraseña: Option<String>,
    /// Cookie de sesión (`SID=…`) tras iniciar sesión.
    sesion: Mutex<Option<String>>,
    interfaz_web: bool,
}

#[derive(Debug, Deserialize)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub progress: f32,
    pub dlspeed: u64,
    pub eta: i64,
    pub state: String,
    pub size: u64,
    pub added_on: i64,
    /// Ruta absoluta del archivo (torrent de un archivo) o de la carpeta raíz.
    #[serde(default)]
    pub content_path: String,
    #[serde(default)]
    pub category: String,
}

/// Un archivo dentro de un torrent (`torrents/files`), en el orden del torrent.
#[derive(Debug, Deserialize)]
pub struct ArchivoTorrent {
    /// Ruta relativa a la carpeta de guardado (con la carpeta raíz del torrent, si la hay).
    pub name: String,
    pub size: u64,
    /// Primera y última pieza del archivo.
    pub piece_range: [u32; 2],
}

impl Torrent {
    pub fn completo(&self) -> bool {
        self.progress >= 1.0
    }

    pub fn a_descarga(&self) -> Descarga {
        Descarga {
            hash: self.hash.clone(),
            nombre: self.name.clone(),
            progreso: self.progress,
            velocidad: self.dlspeed,
            // qBittorrent usa 8640000 (100 días) para «infinito».
            eta: (self.eta >= 0 && self.eta < 8_640_000).then_some(self.eta),
            estado: self.state.clone(),
            tamaño: self.size,
            añadido: self.added_on,
        }
    }
}

fn no_responde(e: reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!(aw_comun::red::no_responde("qBittorrent", &e))
}

impl Qbit {
    pub fn new(config: &ConfigQbit) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("aw-servidor/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("no se pudo crear el cliente HTTP");
        Self {
            http,
            url: config.url.trim_end_matches('/').to_string(),
            usuario: config.usuario.clone(),
            contraseña: config.contraseña.clone(),
            sesion: Mutex::new(None),
            interfaz_web: config.interfaz_web,
        }
    }

    /// Sin interfaz web solo se pueden añadir torrents (no verlos ni quitarlos).
    pub fn interfaz_web(&self) -> bool {
        self.interfaz_web
    }

    fn sesion(&self) -> Option<String> {
        self.sesion
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    async fn iniciar_sesion(&self) -> Result<()> {
        let (Some(u), Some(c)) = (&self.usuario, &self.contraseña) else {
            bail!(
                "qBittorrent pide contraseña: añade usuario y contraseña en [qbittorrent] o \
                 permite el acceso sin contraseña desde el servidor"
            );
        };
        let resp = self
            .http
            .post(format!("{}/api/v2/auth/login", self.url))
            // qBittorrent comprueba que la petición venga de su propia web.
            .header("Referer", &self.url)
            .form(&[("username", u), ("password", c)])
            .send()
            .await
            .map_err(no_responde)?;
        let cookie = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(|v| v.split(';').next().filter(|c| c.starts_with("SID=")))
            .map(str::to_string);
        let texto = resp.text().await.unwrap_or_default();
        match cookie {
            Some(c) if texto.trim() == "Ok." => {
                *self.sesion.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
                Ok(())
            }
            _ => bail!("qBittorrent rechazó el usuario o la contraseña"),
        }
    }

    /// Hace una petición; si qBittorrent responde 403 (sin sesión), inicia sesión y repite.
    async fn peticion(
        &self,
        construir: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        for intento in 0..2 {
            let mut req = construir(&self.http).header("Referer", &self.url);
            if let Some(s) = self.sesion() {
                req = req.header("Cookie", s);
            }
            let resp = req.send().await.map_err(no_responde)?;
            if resp.status() == StatusCode::FORBIDDEN && intento == 0 {
                self.iniciar_sesion().await?;
                continue;
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let cuerpo = resp.text().await.unwrap_or_default();
                match cuerpo.trim() {
                    "" => bail!("qBittorrent respondió {status}"),
                    c => bail!("qBittorrent respondió {status}: {c}"),
                }
            }
            return Ok(resp);
        }
        bail!("qBittorrent rechazó la petición")
    }

    pub async fn torrents(&self) -> Result<Vec<Torrent>> {
        if !self.interfaz_web {
            bail!(SIN_INTERFAZ_WEB);
        }
        let url = format!("{}/api/v2/torrents/info", self.url);
        let resp = self.peticion(|h| h.get(&url)).await?;
        Ok(resp.json().await?)
    }

    /// Quita torrents de la lista de qBittorrent **sin borrar sus archivos**.
    pub async fn quitar(&self, hashes: &[String]) -> Result<()> {
        if hashes.is_empty() {
            return Ok(());
        }
        if !self.interfaz_web {
            bail!(SIN_INTERFAZ_WEB);
        }
        let url = format!("{}/api/v2/torrents/delete", self.url);
        let lista = hashes.join("|");
        self.peticion(|h| {
            h.post(&url)
                .form(&[("hashes", lista.as_str()), ("deleteFiles", "false")])
        })
        .await?;
        Ok(())
    }

    fn exigir_interfaz_web(&self) -> Result<()> {
        if !self.interfaz_web {
            bail!(SIN_INTERFAZ_WEB);
        }
        Ok(())
    }

    /// El torrent con ese hash, si está en qBittorrent.
    pub async fn torrent(&self, hash: &str) -> Result<Option<Torrent>> {
        self.exigir_interfaz_web()?;
        let url = format!("{}/api/v2/torrents/info", self.url);
        let resp = self
            .peticion(|h| h.get(&url).query(&[("hashes", hash)]))
            .await?;
        let ts: Vec<Torrent> = resp.json().await?;
        Ok(ts.into_iter().next())
    }

    /// Sube un `.torrent` (sus bytes, ya revisados) con esas opciones.
    async fn subir(&self, torrent: &[u8], carpeta: &Path, opciones: &[(&str, &str)]) -> Result<()> {
        self.exigir_interfaz_web()?;
        let url = format!("{}/api/v2/torrents/add", self.url);
        let carpeta = carpeta.to_string_lossy().to_string();
        let resp = self
            .peticion(|h| {
                let archivo = Part::bytes(torrent.to_vec()).file_name("aw.torrent");
                let mut f = Form::new()
                    .part("torrents", archivo)
                    .text("savepath", carpeta.clone());
                for (clave, valor) in opciones {
                    f = f.text(clave.to_string(), valor.to_string());
                }
                h.post(&url).multipart(f)
            })
            .await?;
        if resp.text().await.unwrap_or_default().trim() == "Fails." {
            bail!("qBittorrent no pudo añadir el torrent");
        }
        Ok(())
    }

    /// Añade un torrent **en pausa** y con descarga secuencial (para bajar solo el principio
    /// de un archivo), en `carpeta` y con la categoría `categoria`.
    pub async fn añadir_en_pausa(
        &self,
        torrent: &[u8],
        carpeta: &Path,
        categoria: &str,
    ) -> Result<()> {
        let opciones = [
            ("category", categoria),
            // `paused` hasta qBittorrent 4.6, `stopped` desde la 5.
            ("paused", "true"),
            ("stopped", "true"),
            ("sequentialDownload", "true"),
            ("autoTMM", "false"),
        ];
        self.subir(torrent, carpeta, &opciones).await
    }

    /// Archivos de un torrent. None si qBittorrent aún no lo tiene (o no tiene sus datos).
    pub async fn archivos(&self, hash: &str) -> Result<Option<Vec<ArchivoTorrent>>> {
        self.exigir_interfaz_web()?;
        let url = format!("{}/api/v2/torrents/files", self.url);
        match self
            .peticion(|h| h.get(&url).query(&[("hash", hash)]))
            .await
        {
            Ok(resp) => {
                let v: Vec<ArchivoTorrent> = resp.json().await?;
                Ok((!v.is_empty()).then_some(v))
            }
            Err(e) if e.to_string().contains("404") => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Cambia la prioridad de esos archivos (por posición; 0 = no descargar).
    pub async fn prioridad(&self, hash: &str, archivos: &[usize], prioridad: u8) -> Result<()> {
        self.exigir_interfaz_web()?;
        if archivos.is_empty() {
            return Ok(());
        }
        let url = format!("{}/api/v2/torrents/filePrio", self.url);
        let ids: Vec<String> = archivos.iter().map(usize::to_string).collect();
        let ids = ids.join("|");
        let prioridad = prioridad.to_string();
        self.peticion(|h| {
            h.post(&url).form(&[
                ("hash", hash),
                ("id", ids.as_str()),
                ("priority", prioridad.as_str()),
            ])
        })
        .await?;
        Ok(())
    }

    /// Reanuda un torrent en pausa.
    pub async fn reanudar(&self, hash: &str) -> Result<()> {
        self.exigir_interfaz_web()?;
        // `start` desde qBittorrent 5; antes, `resume`.
        let start = format!("{}/api/v2/torrents/start", self.url);
        if self
            .peticion(|h| h.post(&start).form(&[("hashes", hash)]))
            .await
            .is_ok()
        {
            return Ok(());
        }
        let resume = format!("{}/api/v2/torrents/resume", self.url);
        self.peticion(|h| h.post(&resume).form(&[("hashes", hash)]))
            .await?;
        Ok(())
    }

    /// Estado de cada pieza: 0 sin bajar, 1 bajándose, 2 bajada.
    pub async fn piezas(&self, hash: &str) -> Result<Vec<u8>> {
        self.exigir_interfaz_web()?;
        let url = format!("{}/api/v2/torrents/pieceStates", self.url);
        let resp = self
            .peticion(|h| h.get(&url).query(&[("hash", hash)]))
            .await?;
        Ok(resp.json().await?)
    }

    /// Quita un torrent de qBittorrent **y borra lo que haya bajado**.
    pub async fn borrar_con_archivos(&self, hash: &str) -> Result<()> {
        self.exigir_interfaz_web()?;
        let url = format!("{}/api/v2/torrents/delete", self.url);
        self.peticion(|h| {
            h.post(&url)
                .form(&[("hashes", hash), ("deleteFiles", "true")])
        })
        .await?;
        Ok(())
    }

    /// Añade un torrent ya revisado para guardarlo en `carpeta`, sin descargar lo que sobra
    /// (ver `seguridad`).
    pub async fn añadir(
        &self,
        torrent: &[u8],
        revisado: &Revisado,
        carpeta: &Path,
        seguridad: &ConfigSeguridad,
    ) -> Result<()> {
        for hash in &revisado.hashes {
            if self.torrent(hash).await?.is_some() {
                bail!("ese torrent ya está en qBittorrent");
            }
        }
        // Crear la categoría si no existe (si ya existe, qBittorrent responde 409; da igual).
        let url_cat = format!("{}/api/v2/torrents/createCategory", self.url);
        let _ = self
            .peticion(|h| h.post(&url_cat).form(&[("category", CATEGORIA)]))
            .await;
        if revisado.completo() {
            return self
                .subir(torrent, carpeta, &[("category", CATEGORIA)])
                .await;
        }
        // En pausa hasta quitar lo que sobra: que no llegue a bajar nada de eso.
        let opciones = [
            ("category", CATEGORIA),
            ("paused", "true"),
            ("stopped", "true"),
        ];
        self.subir(torrent, carpeta, &opciones).await?;
        let r = match tokio::time::timeout(
            ESPERA_ARCHIVOS,
            self.elegir_y_reanudar(&revisado.hashes, seguridad),
        )
        .await
        {
            Ok(r) => r,
            Err(_) => Err(anyhow::anyhow!("qBittorrent no responde con los archivos")),
        };
        if let Err(e) = r {
            // Sin borrar archivos: en esa carpeta podría haber episodios de antes.
            for hash in &revisado.hashes {
                let _ = self.quitar(std::slice::from_ref(hash)).await;
            }
            return Err(e.context("no se pudo elegir qué archivos descargar"));
        }
        Ok(())
    }

    /// Espera a que qBittorrent tenga el torrent, le quita los archivos que sobran y lo reanuda.
    async fn elegir_y_reanudar(
        &self,
        hashes: &[String],
        seguridad: &ConfigSeguridad,
    ) -> Result<()> {
        loop {
            for hash in hashes {
                let Some(archivos) = self.archivos(hash).await? else {
                    continue;
                };
                // Por posición en la lista de qBittorrent, que no siempre es la del .torrent
                // (no cuenta los archivos de relleno).
                let sobran: Vec<usize> = archivos
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| !seguridad.se_descarga(&a.name, a.size))
                    .map(|(i, _)| i)
                    .collect();
                self.prioridad(hash, &sobran, 0).await?;
                return self.reanudar(hash).await;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}

/// Sin interfaz web: le pasa el torrent al qBittorrent de escritorio (al que esté abierto, o
/// lo abre), sin el diálogo de «Añadir torrent».
pub async fn abrir_en_qbittorrent(url_torrent: &str, carpeta: &Path) -> Result<()> {
    let programa = aw_comun::qbittorrent::buscar()
        .context("no encuentro qBittorrent en este equipo; ¿está instalado?")?;
    let mut orden = programa.orden();
    // url_torrent_valida: es de nyaa o nekoBT, así que no puede pasar por una opción.
    orden
        .arg(format!("--save-path={}", carpeta.display()))
        .arg(format!("--category={CATEGORIA}"))
        .arg("--skip-dialog=true")
        .arg(url_torrent);
    let mut hijo = tokio::process::Command::from(orden)
        .spawn()
        .context("no se pudo abrir qBittorrent")?;
    // Si ya estaba abierto, le pasa el torrent y termina enseguida; si no, se queda abierto.
    if let Ok(Ok(estado)) = tokio::time::timeout(Duration::from_secs(2), hijo.wait()).await
        && !estado.success()
    {
        bail!("qBittorrent no aceptó el torrent ({estado})");
    }
    Ok(())
}

/// ¿Es un torrent que se puede pedir a qBittorrent? Solo el `.torrent` de un torrent de nyaa
/// (`https://nyaa.si/download/<número>.torrent`) o de nekoBT. Los magnet no: no se sabe qué llevan hasta
/// que qBittorrent los empieza a bajar, así que no se pueden revisar antes.
pub fn url_torrent_valida(url: &str) -> bool {
    let id = if let Some(resto) = url.strip_prefix("https://nyaa.si/download/") {
        Some(resto.strip_suffix(".torrent").unwrap_or(resto))
    } else {
        // Solo la versión pública: la otra lleva dentro la clave de la cuenta.
        url.strip_prefix("https://nekobt.to/api/v1/torrents/")
            .and_then(|resto| resto.strip_suffix("/download?public=true"))
    };
    id.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

/// Nombre de carpeta seguro a partir del título de un anime.
pub fn nombre_carpeta(titulo: &str) -> String {
    let limpio: String = titulo
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpio = limpio.trim_matches(['.', ' ']);
    limpio.chars().take(120).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_de_torrent() {
        assert!(url_torrent_valida(
            "https://nyaa.si/download/1234567.torrent"
        ));
        assert!(url_torrent_valida("https://nyaa.si/download/1234567"));
        assert!(!url_torrent_valida(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=x"
        ));
        assert!(!url_torrent_valida(
            "https://nyaa.si/download/1.torrent\nhttp://192.168.0.1/x.torrent"
        ));
        assert!(!url_torrent_valida("https://nyaa.si/download/../../x"));
        assert!(!url_torrent_valida(
            "https://nyaa.si.evil.com/download/1.torrent"
        ));
        assert!(!url_torrent_valida("http://nyaa.si/download/1.torrent"));
        assert!(!url_torrent_valida("https://nyaa.si/download/.torrent"));
        assert!(!url_torrent_valida("file:///etc/passwd"));
        assert!(url_torrent_valida(&aw_comun::nekobt::url_torrent(7)));
        for mala in [
            "https://nekobt.to/api/v1/torrents/7/download",
            "https://nekobt.to/api/v1/torrents/7/download?public=false",
            "https://nekobt.to/api/v1/torrents/../users/download?public=true",
        ] {
            assert!(!url_torrent_valida(mala), "{mala}");
        }
        // Los enlaces reales del RSS de nyaa pasan.
        let rs =
            aw_comun::nyaa::parsear_rss(include_str!("../../aw-comun/tests/datos/nyaa_rss.xml"));
        assert!(!rs.is_empty());
        assert!(rs.iter().all(|r| url_torrent_valida(&r.url_torrent)));
    }

    #[test]
    fn nombres_de_carpeta_seguros() {
        assert_eq!(
            nombre_carpeta("Re:Zero kara Hajimeru Isekai Seikatsu"),
            "Re Zero kara Hajimeru Isekai Seikatsu"
        );
        assert_eq!(nombre_carpeta("../../etc"), "etc");
        assert_eq!(nombre_carpeta("Fate/stay night"), "Fate stay night");
        assert_eq!(
            nombre_carpeta("Yahari… Machigatteiru."),
            "Yahari… Machigatteiru"
        );
    }
}
