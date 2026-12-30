//! Defensa contra torrents maliciosos.
//!
//! El `.torrent` se baja y se revisa **antes** de dárselo a qBittorrent (que recibe esos mismos
//! bytes, no la URL). Un torrent con programas, nombres disfrazados, rutas que se salen de su
//! carpeta o enlaces simbólicos se rechaza entero; de los demás solo se descargan los vídeos a
//! partir de un tamaño mínimo y sus subtítulos. Después, el escáner no admite en la biblioteca
//! lo que se llama como un vídeo pero por dentro es otra cosa.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use aw_comun::api::Rechazo;
use aw_comun::nombre;
use serde::{Deserialize, Serialize};
use sha1::Digest;

/// Tamaño máximo de un `.torrent` (los de lotes enormes no pasan de unos pocos MiB).
pub const MAXIMO_TORRENT: usize = 10 << 20;
/// Anidamiento máximo de un `.torrent`: los de verdad no pasan de 5 o 6 niveles.
const MAXIMO_NIVELES: usize = 32;

/// Lo que acompaña a un vídeo y también se descarga: subtítulos y pistas sueltas.
const ACOMPAÑANTES: [&str; 9] = [
    "ass", "ssa", "srt", "vtt", "sub", "idx", "sup", "mks", "mka",
];

/// Programas, scripts, instaladores y accesos directos: en un torrent de anime no pintan nada.
const PELIGROSAS: [&str; 62] = [
    "exe",
    "msi",
    "msp",
    "mst",
    "msix",
    "appx",
    "scr",
    "com",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "mjs",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "hta",
    "cpl",
    "dll",
    "ocx",
    "sys",
    "drv",
    "lnk",
    "scf",
    "reg",
    "inf",
    "chm",
    "gadget",
    "xll",
    "docm",
    "xlsm",
    "pptm",
    "jar",
    "jnlp",
    "apk",
    "ipa",
    "app",
    "dmg",
    "pkg",
    "command",
    "deb",
    "rpm",
    "appimage",
    "flatpakref",
    "run",
    "sh",
    "bash",
    "zsh",
    "fish",
    "py",
    "pyw",
    "pl",
    "rb",
    "lua",
    "so",
    "desktop",
];

/// Lo que se puede dejar pasar cuando no se puede elegir qué archivos bajar (sin interfaz web).
const INOFENSIVAS: [&str; 14] = [
    "txt", "nfo", "md", "md5", "sfv", "sha1", "jpg", "jpeg", "png", "webp", "ttf", "otf", "ttc",
    "flac",
];

/// Ajustes de `[seguridad]` (en el PC, `[local.seguridad]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigSeguridad {
    /// Los vídeos más pequeños (en MiB) no se descargan. 0 = sin mínimo.
    pub minimo_video_mb: u64,
    /// Descargas automáticas solo de quien nyaa marca como «trusted».
    pub solo_confiables: bool,
}

impl Default for ConfigSeguridad {
    fn default() -> Self {
        Self {
            minimo_video_mb: 5,
            solo_confiables: false,
        }
    }
}

impl ConfigSeguridad {
    fn minimo(&self) -> u64 {
        self.minimo_video_mb.saturating_mul(1 << 20)
    }

    /// ¿Hay que descargar este archivo de un torrent ya revisado?
    pub fn se_descarga(&self, ruta: &str, tamaño: u64) -> bool {
        if nombre::es_video(ruta) {
            tamaño >= self.minimo()
        } else {
            ACOMPAÑANTES.contains(&extension(ruta).as_str())
        }
    }
}

/// Extensión en minúsculas. Windows quita los puntos y espacios del final de los nombres, así
/// que «x.exe. » también es un `.exe`.
fn extension(ruta: &str) -> String {
    let nombre = ruta.rsplit(['/', '\\']).next().unwrap_or(ruta);
    nombre
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .rsplit_once('.')
        .map_or(String::new(), |(_, e)| e.trim().to_lowercase())
}

/// Caracteres que hacen que un nombre se vea distinto de como es («gpj.exe» → «exe.jpg»).
fn disfraza(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Nombre para enseñarlo en un mensaje o en el registro: corto y sin caracteres raros.
fn para_mostrar(ruta: &str) -> String {
    ruta.rsplit('/')
        .next()
        .unwrap_or(ruta)
        .chars()
        .map(|c| if disfraza(c) { '\u{FFFD}' } else { c })
        .take(120)
        .collect()
}

#[derive(Debug)]
struct ArchivoRevisado {
    ruta: String,
    tamaño: u64,
}

/// Un `.torrent` que ha pasado la revisión.
#[derive(Debug)]
pub struct Revisado {
    /// Con qué hash lo puede conocer qBittorrent: el v1 y, si es híbrido, el v2 recortado.
    pub hashes: Vec<String>,
    /// Bytes que se van a descargar.
    pub tamaño: u64,
    /// Archivos que no hay que descargar.
    omitidos: Vec<String>,
}

impl Revisado {
    /// ¿Se descarga entero, sin tener que elegir archivos?
    pub fn completo(&self) -> bool {
        self.omitidos.is_empty()
    }

    /// Sin poder elegir archivos, lo que sobra tiene que ser inofensivo.
    pub fn exigir_inofensivo(&self) -> Result<(), Rechazo> {
        match self
            .omitidos
            .iter()
            .find(|r| !nombre::es_video(r) && !INOFENSIVAS.contains(&extension(r).as_str()))
        {
            Some(r) => Err(Rechazo::NoSePuedeOmitir(para_mostrar(r))),
            None => Ok(()),
        }
    }
}

/// Revisa el contenido de un `.torrent`.
pub fn revisar(datos: &[u8], config: &ConfigSeguridad) -> Result<Revisado, Rechazo> {
    let (hashes, archivos) = leer_torrent(datos).ok_or(Rechazo::Ilegible)??;
    let mut omitidos = Vec::new();
    let (mut tamaño, mut videos, mut hay_video) = (0u64, 0usize, false);
    for a in archivos {
        let es_video = nombre::es_video(&a.ruta);
        hay_video |= es_video;
        if config.se_descarga(&a.ruta, a.tamaño) {
            videos += usize::from(es_video);
            tamaño = tamaño.checked_add(a.tamaño).ok_or(Rechazo::Ilegible)?;
        } else {
            omitidos.push(a.ruta);
        }
    }
    match (videos, hay_video) {
        (0, true) => Err(Rechazo::VideoMuyPequeño(config.minimo_video_mb)),
        (0, false) => Err(Rechazo::SinVideo),
        _ => Ok(Revisado {
            hashes,
            tamaño,
            omitidos,
        }),
    }
}

type Contenido = (Vec<String>, Vec<ArchivoRevisado>);

/// Hashes y archivos de un `.torrent`, con todos sus nombres ya revisados. None si no se
/// entiende.
fn leer_torrent(datos: &[u8]) -> Option<Result<Contenido, Rechazo>> {
    let mut lector = Lector { datos, pos: 0 };
    let raiz = lector.valor(0)?;
    if lector.pos != datos.len() {
        return None;
    }
    let info = raiz.dic()?.get(b"info".as_slice())?;
    let crudo = info.crudo;
    let info = info.dic()?;
    // Sin `pieces` es solo v2, que nyaa no admite y aquí no se sabría revisar.
    info.get(b"pieces".as_slice())?.texto()?;
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let mut hashes = vec![hex(&sha1::Sha1::digest(crudo))];
    if info.contains_key(b"meta version".as_slice()) {
        hashes.push(hex(&sha2::Sha256::digest(crudo)[..20]));
    }

    // Los nombres pueden venir dos veces (`name` y `name.utf-8`): se revisan los dos y manda
    // el segundo, como en libtorrent.
    let raices: Vec<String> = [b"name".as_slice(), b"name.utf-8"]
        .iter()
        .filter_map(|c| info.get(*c)?.texto())
        .collect();
    let nombre = raices.last()?;
    let mut archivos = Vec::new();
    let revisar_nombre = |partes: &[String]| {
        let ruta = partes.join("/");
        let malo = partes.is_empty()
            || ruta.chars().any(disfraza)
            || partes
                .iter()
                .any(|p| p.trim().is_empty() || p.split(['/', '\\']).any(|t| t.trim() == ".."));
        if malo {
            Err(Rechazo::NombreSospechoso(para_mostrar(&ruta)))
        } else {
            Ok(ruta)
        }
    };
    for r in &raices {
        if let Err(e) = revisar_nombre(std::slice::from_ref(r)) {
            return Some(Err(e));
        }
    }
    let Some(lista) = info.get(b"files".as_slice()) else {
        if es_enlace(info) {
            return Some(Err(Rechazo::Enlace(para_mostrar(nombre))));
        }
        let tamaño = info.get(b"length".as_slice())?.entero()?;
        for ruta in raices {
            // El tamaño cuenta una vez: el alias solo se mira.
            if PELIGROSAS.contains(&extension(&ruta).as_str()) {
                return Some(Err(Rechazo::Peligroso(para_mostrar(&ruta))));
            }
            archivos = vec![ArchivoRevisado { ruta, tamaño }];
        }
        return Some(Ok((hashes, archivos)));
    };
    for f in lista.lista()? {
        let f = f.dic()?;
        let tamaño = f.get(b"length".as_slice())?.entero()?;
        // Relleno para alinear piezas (BEP 47): no se escribe en disco.
        if atributo(f, b'p') {
            continue;
        }
        let mut elegida = None;
        for clave in [b"path".as_slice(), b"path.utf-8"] {
            let Some(v) = f.get(clave) else { continue };
            let partes: Option<Vec<String>> = v.lista()?.iter().map(Valor::texto).collect();
            let ruta = match revisar_nombre(&partes?) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            if PELIGROSAS.contains(&extension(&ruta).as_str()) {
                return Some(Err(Rechazo::Peligroso(para_mostrar(&ruta))));
            }
            elegida = Some(ruta);
        }
        let ruta = elegida?;
        if es_enlace(f) {
            return Some(Err(Rechazo::Enlace(para_mostrar(&ruta))));
        }
        archivos.push(ArchivoRevisado { ruta, tamaño });
    }
    Some(Ok((hashes, archivos)))
}

type Dic<'a> = BTreeMap<&'a [u8], Valor<'a>>;

fn atributo(d: &Dic, letra: u8) -> bool {
    matches!(d.get(b"attr".as_slice()).map(|v| &v.dato), Some(Dato::Texto(t)) if t.contains(&letra))
}

/// Enlace simbólico (BEP 47): podría apuntar a cualquier archivo del servidor.
fn es_enlace(d: &Dic) -> bool {
    atributo(d, b'l') || d.contains_key(b"symlink path".as_slice())
}

/// Un valor bencode y los bytes de los que sale.
struct Valor<'a> {
    crudo: &'a [u8],
    dato: Dato<'a>,
}

enum Dato<'a> {
    Entero(i64),
    Texto(&'a [u8]),
    Lista(Vec<Valor<'a>>),
    Dic(Dic<'a>),
}

impl<'a> Valor<'a> {
    fn dic(&self) -> Option<&Dic<'a>> {
        match &self.dato {
            Dato::Dic(d) => Some(d),
            _ => None,
        }
    }
    fn lista(&self) -> Option<&[Valor<'a>]> {
        match &self.dato {
            Dato::Lista(l) => Some(l),
            _ => None,
        }
    }
    fn texto(&self) -> Option<String> {
        match &self.dato {
            Dato::Texto(t) => Some(String::from_utf8_lossy(t).into_owned()),
            _ => None,
        }
    }
    fn entero(&self) -> Option<u64> {
        match self.dato {
            Dato::Entero(n) => n.try_into().ok(),
            _ => None,
        }
    }
}

struct Lector<'a> {
    datos: &'a [u8],
    pos: usize,
}

impl<'a> Lector<'a> {
    fn valor(&mut self, nivel: usize) -> Option<Valor<'a>> {
        if nivel > MAXIMO_NIVELES {
            return None;
        }
        let inicio = self.pos;
        let dato = match self.datos.get(self.pos)? {
            b'i' => {
                self.pos += 1;
                Dato::Entero(self.hasta(b'e')?.parse().ok()?)
            }
            b'l' => {
                self.pos += 1;
                let mut l = Vec::new();
                while !self.fin()? {
                    l.push(self.valor(nivel + 1)?);
                }
                Dato::Lista(l)
            }
            b'd' => {
                self.pos += 1;
                let mut d = BTreeMap::new();
                while !self.fin()? {
                    let clave = self.cadena()?;
                    // Una clave repetida la podría leer qBittorrent de otra manera.
                    if d.insert(clave, self.valor(nivel + 1)?).is_some() {
                        return None;
                    }
                }
                Dato::Dic(d)
            }
            _ => Dato::Texto(self.cadena()?),
        };
        Some(Valor {
            crudo: &self.datos[inicio..self.pos],
            dato,
        })
    }

    /// ¿Se acaba aquí la lista o el diccionario?
    fn fin(&mut self) -> Option<bool> {
        let fin = *self.datos.get(self.pos)? == b'e';
        self.pos += usize::from(fin);
        Some(fin)
    }

    fn hasta(&mut self, fin: u8) -> Option<&'a str> {
        let resto = &self.datos[self.pos..];
        let n = resto.iter().take(21).position(|&b| b == fin)?;
        self.pos += n + 1;
        std::str::from_utf8(&resto[..n]).ok()
    }

    fn cadena(&mut self) -> Option<&'a [u8]> {
        let n: usize = self.hasta(b':')?.parse().ok()?;
        let fin = self.pos.checked_add(n)?;
        let t = self.datos.get(self.pos..fin)?;
        self.pos = fin;
        Some(t)
    }
}

/// ¿Es seguro que este archivo con nombre de vídeo es otra cosa? Se miran sus primeros bytes. Solo
/// lo inconfundible: un vídeo a medio bajar (todo ceros) o de un formato raro no cuenta.
pub fn video_falso(ruta: &Path) -> bool {
    let mut b = Vec::with_capacity(32);
    std::fs::File::open(ruta)
        .and_then(|f| f.take(32).read_to_end(&mut b))
        .is_ok()
        && contenido_ajeno(&b)
}

fn contenido_ajeno(b: &[u8]) -> bool {
    const FIRMAS: [&[u8]; 16] = [
        b"MZ",                    // programa de Windows
        b"\x7fELF",               // programa de Linux
        b"\xcf\xfa\xed\xfe",      // programa de macOS
        b"\xca\xfe\xba\xbe",      // ídem (o clase de Java)
        b"#!",                    // script
        b"L\0\0\0\x01\x14\x02\0", // acceso directo de Windows
        b"\xd0\xcf\x11\xe0",      // instalador .msi, Office antiguo
        b"PK\x03\x04",            // zip, jar, apk
        b"Rar!",
        b"7z\xbc\xaf\x27\x1c",
        b"MSCF", // .cab
        b"%PDF",
        b"#EXTM3U", // lista de reproducción: podría abrir otras direcciones
        b"[playlist]",
        b"<?xml",
        b"<!DOCTYPE",
    ];
    let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
    FIRMAS.iter().any(|f| b.starts_with(f))
}

/// Construye `.torrent` para las pruebas.
#[cfg(test)]
pub mod pruebas {
    /// Un nyaa.si de mentira que da siempre ese `.torrent`. Devuelve su dirección.
    pub async fn nyaa(torrent: Vec<u8>) -> String {
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", escucha.local_addr().unwrap());
        let rutas = axum::Router::new().route(
            "/download/{id}",
            axum::routing::get(move || async move { torrent }),
        );
        tokio::spawn(axum::serve(escucha, rutas).into_future());
        url
    }

    /// Los campos de texto de un formulario multipart (y el nombre del archivo que lleva).
    pub fn campos(cuerpo: &[u8]) -> std::collections::HashMap<String, String> {
        let texto = String::from_utf8_lossy(cuerpo);
        let separador = texto.lines().next().unwrap_or_default().to_string();
        texto
            .split(&separador)
            .filter_map(|p| {
                let (cabecera, valor) = p.split_once("\r\n\r\n")?;
                let nombre = cabecera.split("name=\"").nth(1)?.split('"').next()?;
                Some((nombre.into(), valor.trim_end_matches("\r\n").into()))
            })
            .collect()
    }

    pub fn torrent(raiz: &str, archivos: &[(&str, u64)]) -> Vec<u8> {
        let lista: String = archivos
            .iter()
            .map(|(ruta, t)| {
                let partes: String = ruta.split('/').map(cadena).collect();
                format!("d6:lengthi{t}e4:pathl{partes}ee")
            })
            .collect();
        con_info(&format!("5:filesl{lista}e4:name{}", cadena(raiz)))
    }

    pub fn suelto(nombre: &str, tamaño: u64) -> Vec<u8> {
        con_info(&format!("6:lengthi{tamaño}e4:name{}", cadena(nombre)))
    }

    pub fn cadena(s: &str) -> String {
        format!("{}:{s}", s.len())
    }

    pub fn con_info(campos: &str) -> Vec<u8> {
        format!("d4:infod{campos}12:piece lengthi262144e6:pieces20:aaaaaaaaaaaaaaaaaaaaee")
            .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::*;
    use super::*;

    const MB: u64 = 1 << 20;

    fn r(datos: &[u8]) -> Result<Revisado, Rechazo> {
        revisar(datos, &ConfigSeguridad::default())
    }

    #[test]
    fn deja_pasar_lo_normal() {
        let v = r(&suelto("[G] Serie - 01 [1080p].mkv", 300 * MB)).unwrap();
        assert!(v.completo());
        assert_eq!((v.tamaño, v.hashes.len()), (300 * MB, 1));
        assert_eq!(v.hashes[0].len(), 40);
        // Dos torrents distintos, dos hashes distintos.
        assert_ne!(v.hashes, r(&suelto("b.mkv", 300 * MB)).unwrap().hashes);
    }

    #[test]
    fn omite_lo_que_no_es_video_ni_subtitulos() {
        let v = r(&torrent(
            "Lote",
            &[
                ("01.mkv", 300 * MB),
                ("01.es.ass", 1000),
                ("sample.mkv", MB),
                ("leeme.txt", 10),
                ("fuentes.zip", 10),
            ],
        ))
        .unwrap();
        assert_eq!(v.omitidos, ["sample.mkv", "leeme.txt", "fuentes.zip"]);
        assert_eq!(v.tamaño, 300 * MB + 1000);
        // Sin poder elegir archivos, un .zip ya no pasa; un .txt sí.
        assert_eq!(
            v.exigir_inofensivo(),
            Err(Rechazo::NoSePuedeOmitir("fuentes.zip".into()))
        );
        let v = r(&torrent("L", &[("1.mkv", 9 * MB), ("a.txt", 1)])).unwrap();
        assert_eq!(v.exigir_inofensivo(), Ok(()));
    }

    #[test]
    fn rechaza_programas_aunque_se_disfracen() {
        for n in [
            "a.exe",
            "Serie - 01.mkv.exe",
            "a.SCR",
            "a.mkv.lnk",
            "a.exe. ",
        ] {
            let t = torrent("Lote", &[("01.mkv", 300 * MB), (n, 5)]);
            assert!(matches!(r(&t), Err(Rechazo::Peligroso(_))), "{n:?}");
            assert!(
                matches!(r(&suelto(n, 300 * MB)), Err(Rechazo::Peligroso(_))),
                "{n:?}"
            );
        }
        // «Serie \u{202E}vkm.exe» se ve como «Serie exe.mkv».
        for n in ["Serie \u{202E}vkm.exe", "a\n.mkv"] {
            assert!(matches!(
                r(&suelto(n, 300 * MB)),
                Err(Rechazo::NombreSospechoso(_))
            ));
        }
        // El nombre alternativo es el que usa libtorrent.
        let t = con_info("6:lengthi99999999e4:name5:a.mkv10:name.utf-85:a.exe");
        assert!(matches!(r(&t), Err(Rechazo::Peligroso(_))));
    }

    #[test]
    fn rechaza_rutas_que_se_salen_y_enlaces() {
        for t in [
            torrent("Lote", &[("../../.bashrc/a.mkv", 300 * MB)]),
            torrent("..", &[("a.mkv", 300 * MB)]),
            torrent("Lote", &[("..\\..\\a.mkv", 300 * MB)]),
        ] {
            assert!(matches!(r(&t), Err(Rechazo::NombreSospechoso(_))));
        }
        // Los puntos suspensivos de un título no son una ruta.
        assert!(r(&suelto("Yahari... - 01.mkv", 300 * MB)).is_ok());
        let t = con_info(
            "5:filesld4:attr1:l6:lengthi0e4:pathl5:a.mkve12:symlink pathl3:etcee\
             d6:lengthi99999999e4:pathl5:b.mkveee4:name4:Lote",
        );
        assert_eq!(r(&t).unwrap_err(), Rechazo::Enlace("a.mkv".into()));
    }

    #[test]
    fn exige_un_video_de_verdad() {
        assert_eq!(
            r(&suelto("a.mkv", MB)).unwrap_err(),
            Rechazo::VideoMuyPequeño(5)
        );
        assert_eq!(
            r(&suelto("a.zip", 300 * MB)).unwrap_err(),
            Rechazo::SinVideo
        );
        let sin_minimo = ConfigSeguridad {
            minimo_video_mb: 0,
            ..Default::default()
        };
        assert!(revisar(&suelto("a.mkv", 1), &sin_minimo).is_ok());
    }

    #[test]
    fn rechaza_torrents_rotos() {
        let bueno = suelto("a.mkv", 300 * MB);
        // Cortado por cualquier sitio, ni se acepta ni revienta.
        for n in 0..bueno.len() {
            assert_eq!(r(&bueno[..n]).unwrap_err(), Rechazo::Ilegible);
        }
        for t in [
            b"<html>".to_vec(),
            [bueno.as_slice(), b"x"].concat(),
            vec![b'l'; 1 << 20],
            b"99999999999999999999:a".to_vec(),
            // Clave repetida y tamaño negativo.
            con_info("6:lengthi99999999e6:lengthi1e4:name5:a.mkv"),
            con_info("6:lengthi-1e4:name5:a.mkv"),
        ] {
            assert_eq!(r(&t).unwrap_err(), Rechazo::Ilegible);
        }
    }

    #[test]
    fn hash_de_los_hibridos() {
        let t = con_info("6:lengthi99999999e12:meta versioni2e4:name5:a.mkv");
        assert_eq!(r(&t).unwrap().hashes.len(), 2);
    }

    #[test]
    fn reconoce_videos_falsos() {
        for b in [
            b"MZ\x90\0".as_slice(),
            b"#!/bin/sh\n",
            b"\xef\xbb\xbf#EXTM3U\n",
        ] {
            assert!(contenido_ajeno(b));
        }
        for b in [
            b"\x1a\x45\xdf\xa3".as_slice(), // mkv
            b"\0\0\0\x20ftypisom",
            b"RIFF\0\0\0\0AVI ",
            &[0; 32], // reservado, aún sin bajar
            b"",
        ] {
            assert!(!contenido_ajeno(b));
        }
    }

    /// Con lo último publicado en nyaa de verdad: que lo normal no se rechace.
    /// `cargo test -p aw-servidor seguridad_nyaa_real -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn seguridad_nyaa_real() {
        use crate::buscador::Consulta;
        let b = crate::buscador::Buscador::new(None, &Default::default());
        let nyaa = |q, categoria| Consulta {
            en_nyaa: q,
            categoria,
            en_nekobt: "",
            anilist: None,
            solo_nekobt: false,
        };
        let mut rs = b.buscar(&nyaa("", "1_0")).await.unwrap();
        rs.truncate(12);
        rs.extend(
            b.buscar(&nyaa("batch", "1_2"))
                .await
                .unwrap()
                .into_iter()
                .take(8),
        );
        for x in rs {
            let v = r(&b.torrent(&x.url_torrent).await.unwrap());
            if let Ok(v) = &v {
                assert!(v.hashes.contains(&x.info_hash.to_lowercase()));
            }
            println!("{:?}  {}", v.map(|v| v.omitidos), x.titulo);
        }
    }

    /// Con un qBittorrent de verdad (vacío, sin contraseña):
    /// `AW_QBIT=http://127.0.0.1:18099 cargo test -p aw-servidor seguridad_qbit_real -- --ignored`
    #[tokio::test]
    #[ignore = "necesita un qBittorrent de pruebas"]
    async fn seguridad_qbit_real() {
        let config = ConfigSeguridad::default();
        let qbit = crate::qbit::Qbit::new(&crate::ConfigQbit {
            url: std::env::var("AW_QBIT").unwrap(),
            ..Default::default()
        });
        let dir = tempfile::tempdir().unwrap();
        // `pieces` no tiene que cuadrar con el contenido, pero sí con el número de piezas.
        let archivos = [("a.txt", 9), ("01.mkv", 6 * MB), ("b.zip", 9)];
        let total: u64 = archivos.iter().map(|a| a.1).sum();
        let n = total.div_ceil(262_144) as usize * 20;
        let t = String::from_utf8(torrent("Lote", &archivos)).unwrap();
        let t = t.replace(
            &format!("20:{}", "a".repeat(20)),
            &format!("{n}:{}", "a".repeat(n)),
        );
        let v = r(t.as_bytes()).unwrap();
        qbit.añadir(t.as_bytes(), &v, dir.path(), &config)
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let en_qbit = qbit.torrent(&v.hashes[0]).await.unwrap().unwrap();
        // Solo se baja el vídeo (`size` no vale: qBittorrent tarda en recalcularlo)…
        let url = std::env::var("AW_QBIT").unwrap();
        let url = format!("{url}/api/v2/torrents/files?hash={}", v.hashes[0]);
        let fs: serde_json::Value = reqwest::get(url).await.unwrap().json().await.unwrap();
        for f in fs.as_array().unwrap() {
            let es_video = f["name"].as_str().unwrap().ends_with(".mkv");
            assert_eq!(f["priority"] != 0, es_video, "{f}");
        }
        // …y ya no está en pausa.
        assert!(!en_qbit.state.starts_with("stopped") && !en_qbit.state.starts_with("paused"));
        // Repetido, no.
        assert!(
            qbit.añadir(t.as_bytes(), &v, dir.path(), &config)
                .await
                .is_err()
        );
        qbit.borrar_con_archivos(&v.hashes[0]).await.unwrap();
    }
}
