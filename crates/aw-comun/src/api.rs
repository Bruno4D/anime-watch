//! Tipos de la API HTTP de `aw-servidor`, compartidos con el cliente.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::nombre::Analisis;
use crate::subs::{Comprobacion, Exigencia, Ingles, Subs};

/// Rutas de la API JSON. Todas las peticiones llevan `Authorization: Bearer <token>`.
pub const PREFIJO_API: &str = "/api";
/// Ruta de streaming: `GET /ver/<ruta relativa codificada>`.
pub const PREFIJO_VER: &str = "/ver";

/// Cómo se decidió a qué anime pertenece un archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origen {
    /// Por una regla creada por el usuario.
    Regla,
    /// Por búsqueda automática en AniList (coincidencia exacta del título).
    Automatico,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Archivo {
    /// Ruta relativa a la carpeta de la biblioteca, con `/`.
    pub ruta: String,
    pub tamaño: u64,
    /// Marca de tiempo Unix de la última modificación.
    pub modificado: i64,
    pub analisis: Analisis,
    /// Anime de AniList al que pertenece (None = sin identificar o ignorado).
    pub media_id: Option<u64>,
    /// Título del anime vinculado, para mostrarlo sin consultar AniList.
    pub titulo_anime: Option<String>,
    /// Episodio de AniList tras aplicar el desfase de la regla.
    pub episodio: Option<u32>,
    pub origen: Option<Origen>,
    /// El usuario ha marcado este archivo para ignorarlo (openings, extras…).
    pub ignorado: bool,
    /// Si qBittorrent aún lo está descargando, el progreso (0.0 – 1.0).
    #[serde(default)]
    pub descargando: Option<f32>,
    /// Subtítulos que tiene de verdad el archivo (leídos con ffprobe); None si aún no se ha
    /// analizado.
    #[serde(default)]
    pub subs: Option<crate::subs::Comprobacion>,
}

/// Carpeta de una ruta relativa con `/` («» si está en la raíz).
pub fn carpeta_de(ruta: &str) -> &str {
    ruta.rsplit_once('/').map_or("", |(c, _)| c)
}

/// Nombre del archivo de una ruta relativa con `/`.
pub fn nombre_de(ruta: &str) -> &str {
    ruta.rsplit_once('/').map_or(ruta, |(_, n)| n)
}

impl Archivo {
    pub fn nombre(&self) -> &str {
        nombre_de(&self.ruta)
    }

    pub fn carpeta(&self) -> &str {
        carpeta_de(&self.ruta)
    }

    pub fn sin_identificar(&self) -> bool {
        self.media_id.is_none() && !self.ignorado
    }

    /// Los episodios de AniList que contiene: varios, si es un lote en un solo archivo (01-12).
    pub fn episodios(&self) -> Option<RangeInclusive<u32>> {
        let ep = self.episodio?;
        let detras = match (self.analisis.episodio, self.analisis.episodio_fin) {
            (Some(primero), Some(ultimo)) => ultimo.saturating_sub(primero),
            _ => 0,
        };
        Some(ep..=ep.saturating_add(detras))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Biblioteca {
    pub archivos: Vec<Archivo>,
    /// Hay búsquedas automáticas en AniList todavía en curso.
    pub emparejando: usize,
    /// ¿Está ffprobe instalado en el servidor? (None si aún no se sabe.)
    #[serde(default)]
    pub ffprobe: Option<bool>,
    /// Anime con descarga automática de los episodios nuevos.
    #[serde(default)]
    pub seguimientos: Vec<Seguimiento>,
    /// Descargas automáticas que se han quitado solas en los últimos días, la última primero.
    #[serde(default)]
    pub terminados: Vec<Terminado>,
    /// ¿Ve el servidor los torrents de qBittorrent (interfaz web)? Sin ella solo se pueden
    /// añadir: no hay descargas automáticas, lista de descargas ni organizar.
    #[serde(default = "si")]
    pub qbit_interfaz_web: bool,
    /// Espacio del disco de la biblioteca (None si no se pudo saber).
    #[serde(default)]
    pub espacio: Option<Espacio>,
    /// Cuántos episodios tiene cada anime, de los que se sabe.
    #[serde(default)]
    pub totales: HashMap<u64, u32>,
    /// De qué código es el servidor.
    #[serde(default)]
    pub compilacion: Option<Compilacion>,
}

/// De qué código del servidor es un `aw`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compilacion {
    /// La misma si el código es el mismo, se compile donde se compile.
    pub huella: String,
    /// Cuándo se compiló (Unix).
    pub fecha: i64,
}

impl Compilacion {
    /// ¿Es de antes que este el servidor que contesta (`Less`), de después o igual?
    pub fn del_servidor(&self, servidor: Option<&Compilacion>) -> Ordering {
        match servidor {
            // Los de antes no lo decían.
            None => Ordering::Less,
            Some(s) if s.huella == self.huella => Ordering::Equal,
            Some(s) => s.fecha.cmp(&self.fecha),
        }
    }
}

/// Espacio de un disco, en bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Espacio {
    /// Lo que se puede usar (sin lo reservado para root).
    pub libre: u64,
    pub total: u64,
}

fn si() -> bool {
    true
}

/// Organizar la biblioteca en una carpeta por anime. `titulos` da el nombre de la carpeta de
/// cada anime (el título que usa el cliente, el mismo que en las descargas); si falta, el
/// servidor usa el suyo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PeticionOrganizar {
    pub titulos: std::collections::HashMap<u64, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Movimiento {
    pub desde: String,
    pub hasta: String,
}

/// Lo que se haría al organizar (sin tocar nada).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanOrganizar {
    pub movimientos: Vec<Movimiento>,
    /// Archivos que no se pueden mover y por qué.
    pub omitidos: Vec<(String, Motivo)>,
    /// Torrents terminados de qBittorrent que se quitarían de la lista (sin borrar archivos).
    pub torrents: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResultadoOrganizar {
    pub movidos: usize,
    pub errores: Vec<(String, Motivo)>,
    pub torrents_quitados: usize,
}

/// Descarga automática de los episodios nuevos de un anime, de un grupo concreto y solo si
/// el torrent tiene confirmados los subtítulos exigidos (`subs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seguimiento {
    pub media_id: u64,
    pub titulo_anime: String,
    /// Búsqueda en nyaa (normalmente el título en romaji).
    pub consulta: String,
    /// Título de la serie tal como lo escribe el grupo en sus torrents (para no confundirla
    /// con otras que salgan en la búsqueda).
    pub titulo_torrent: String,
    /// Temporada que dicen sus torrents (1 si no dicen ninguna). None en los de antes de que se
    /// guardara: vale cualquiera.
    #[serde(default)]
    pub temporada: Option<u32>,
    /// Grupo (Erai-raws, SubsPlease…).
    pub grupo: String,
    pub resolucion: Option<String>,
    /// Primer episodio que se descarga, en la numeración de los torrents.
    pub desde_episodio: u32,
    /// Lo rellena el servidor: episodios ya descargados automáticamente.
    #[serde(default)]
    pub descargados: Vec<u32>,
    /// Lo rellena el servidor: cuándo se revisó por última vez (segundos Unix).
    #[serde(default)]
    pub revisado: Option<i64>,
    /// Lo rellena el servidor: resultado de la última revisión.
    #[serde(default)]
    pub estado: Option<EstadoRevision>,
    /// Subtítulos que tiene que tener un episodio para descargarlo.
    #[serde(default)]
    pub subs: crate::subs::Exigencia,
    /// En pausa: se conserva la configuración, pero no se busca ni se descarga nada.
    #[serde(default)]
    pub pausado: bool,
}

/// Una descarga automática que el servidor ha quitado porque ya no hace falta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminado {
    pub media_id: u64,
    pub titulo_anime: String,
    pub motivo: MotivoFin,
    /// Cuándo se quitó (segundos Unix).
    pub fecha: i64,
}

/// Por qué se ha quitado sola una descarga automática.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoFin {
    /// La serie ha acabado y están todos los episodios.
    Descargado,
    /// El usuario la ha marcado como completada en AniList.
    Completado,
    /// El usuario la ha abandonado en AniList.
    Abandonado,
}

impl std::fmt::Display for MotivoFin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            MotivoFin::Descargado => t!("ya están todos los episodios"),
            MotivoFin::Completado => t!("la has completado"),
            MotivoFin::Abandonado => t!("la has abandonado"),
        })
    }
}

/// Resultado de revisar un anime seguido. Viaja como datos: el texto lo pone quien lo muestra,
/// en su idioma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoRevision {
    /// qBittorrent no respondió (con el error tal cual).
    QbitNoResponde(String),
    /// Falló la revisión (con el error tal cual).
    Error(String),
    Revisado {
        /// Episodios que se han empezado a descargar.
        descargando: Vec<u32>,
        /// Episodios que han salido pero no se descargan por no tener los subtítulos exigidos,
        /// con lo que se sabe de ellos. (El nombre es de cuando solo se exigía castellano.)
        sin_castellano: Vec<(u32, crate::subs::Subs)>,
        /// Episodios cuyos torrents se han rechazado por seguridad.
        #[serde(default)]
        rechazados: Vec<(u32, Rechazo)>,
    },
}

/// Por qué no se descarga un torrent que parece malicioso. Viaja como datos, como [`Motivo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rechazo {
    /// El `.torrent` está dañado o no se entiende.
    Ilegible,
    /// Lleva un programa, script o acceso directo (el archivo).
    Peligroso(String),
    /// Un nombre con caracteres que lo disfrazan o que se sale de su carpeta.
    NombreSospechoso(String),
    /// Lleva un enlace simbólico.
    Enlace(String),
    SinVideo,
    /// Ningún vídeo llega al mínimo (en MiB).
    VideoMuyPequeño(u64),
    /// Sobra un archivo y, sin interfaz web, no se puede dejar sin descargar.
    NoSePuedeOmitir(String),
    /// No cabe en el disco.
    SinEspacio,
}

impl std::fmt::Display for Rechazo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Rechazo::Ilegible => t!("el .torrent está dañado o no se entiende"),
            Rechazo::Peligroso(n) => t!("lleva un programa o script: «%{n}»", n = n),
            Rechazo::NombreSospechoso(n) => {
                t!("lleva un archivo con un nombre sospechoso: «%{n}»", n = n)
            }
            Rechazo::Enlace(n) => t!("lleva un enlace simbólico: «%{n}»", n = n),
            Rechazo::SinVideo => t!("no lleva ningún vídeo (mkv, mp4…)"),
            Rechazo::VideoMuyPequeño(mb) => {
                t!("sus vídeos no llegan a %{mb} MiB: parecen falsos", mb = mb)
            }
            Rechazo::NoSePuedeOmitir(n) => t!(
                "lleva «%{n}» y sin la interfaz web de qBittorrent no se puede dejar sin descargar",
                n = n
            ),
            Rechazo::SinEspacio => t!("no cabe en el disco"),
        })
    }
}

impl std::error::Error for Rechazo {}

/// Cómo de bien va un seguimiento, para elegir el color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gravedad {
    Bien,
    Aviso,
    Error,
}

impl EstadoRevision {
    pub fn gravedad(&self) -> Gravedad {
        match self {
            EstadoRevision::QbitNoResponde(_) | EstadoRevision::Error(_) => Gravedad::Error,
            EstadoRevision::Revisado {
                sin_castellano,
                rechazados,
                ..
            } if !sin_castellano.is_empty() || !rechazados.is_empty() => Gravedad::Aviso,
            EstadoRevision::Revisado { .. } => Gravedad::Bien,
        }
    }

    /// «descargando ep 4 · ep 5 salido pero solo latino: no se descarga», «al día»… según los
    /// subtítulos que exige el seguimiento.
    pub fn texto(&self, exigencia: crate::subs::Exigencia) -> String {
        use crate::subs::{Exigencia, Subs};
        match self {
            // Casi siempre ya lo dice el propio error.
            EstadoRevision::QbitNoResponde(e) if e.starts_with("qBittorrent") => e.clone(),
            EstadoRevision::QbitNoResponde(e) => t!("qBittorrent no responde: %{e}", e = e).into(),
            EstadoRevision::Error(e) => t!("error: %{e}", e = e).into(),
            EstadoRevision::Revisado {
                descargando,
                sin_castellano,
                rechazados,
            } => {
                let mut partes: Vec<String> = Vec::new();
                if !descargando.is_empty() {
                    let eps: Vec<String> = descargando.iter().map(u32::to_string).collect();
                    partes.push(t!("descargando ep %{eps}", eps = eps.join(", ")).into());
                }
                for (ep, subs) in sin_castellano {
                    let motivo = match subs {
                        Subs::No if exigencia == Exigencia::Ingles => t!("sin inglés"),
                        _ if exigencia == Exigencia::Ingles => t!("subtítulos sin confirmar"),
                        Subs::Latino => t!("solo latino"),
                        Subs::No => t!("sin español"),
                        Subs::Espanol => t!("español sin confirmar si es castellano"),
                        _ => t!("subtítulos sin confirmar"),
                    };
                    partes.push(
                        t!(
                            "ep %{ep} salido pero %{motivo}: no se descarga",
                            ep = ep,
                            motivo = motivo
                        )
                        .into(),
                    );
                }
                for (ep, motivo) in rechazados {
                    partes.push(
                        t!(
                            "ep %{ep} rechazado por seguridad: %{motivo}",
                            ep = ep,
                            motivo = motivo
                        )
                        .into(),
                    );
                }
                if partes.is_empty() {
                    t!("al día").into()
                } else {
                    partes.join(" · ")
                }
            }
        }
    }
}

/// Por qué no se pudo borrar o mover un archivo. Viaja como datos y lo traduce el cliente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motivo {
    NoEsDeLaBiblioteca,
    RutaNoValida,
    FueraDeLaBiblioteca,
    DestinoFueraDeLaBiblioteca,
    YaExisteEnDestino,
    /// Otro archivo acabaría con el mismo nombre (el nombre).
    YaHayOtro(String),
    SinTitulo,
    Descargando,
    SinPermisoParaBorrar,
    SinPermisoParaEscribir,
    YaNoExiste,
    OtroDisco,
    /// Error del sistema, tal cual.
    Sistema(String),
}

impl Motivo {
    pub fn texto(&self) -> Cow<'static, str> {
        match self {
            Motivo::NoEsDeLaBiblioteca => t!("no es un vídeo de la biblioteca"),
            Motivo::RutaNoValida => t!("ruta no válida"),
            Motivo::FueraDeLaBiblioteca => t!("está fuera de la carpeta de la biblioteca"),
            Motivo::DestinoFueraDeLaBiblioteca => {
                t!("la carpeta de destino está fuera de la biblioteca")
            }
            Motivo::YaExisteEnDestino => t!("ya existe un archivo con ese nombre en el destino"),
            Motivo::YaHayOtro(n) => t!("ya hay un «%{n}» allí", n = n),
            Motivo::SinTitulo => t!("no se sabe el título del anime"),
            Motivo::Descargando => t!("se está descargando"),
            Motivo::SinPermisoParaBorrar => {
                t!("permiso denegado: el usuario del servicio no puede borrar en esa carpeta")
            }
            Motivo::SinPermisoParaEscribir => {
                t!("permiso denegado: el usuario del servicio no puede escribir en esa carpeta")
            }
            Motivo::YaNoExiste => t!("el archivo ya no existe"),
            Motivo::OtroDisco => t!("el destino está en otro disco: no se puede mover sin copiar"),
            Motivo::Sistema(e) => e.clone().into(),
        }
    }
}

impl std::fmt::Display for Motivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texto())
    }
}

/// A qué archivos se aplica una vinculación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alcance {
    /// Solo este archivo.
    Archivo,
    /// Todos los archivos de su carpeta (y subcarpetas).
    Carpeta,
    /// Todos los archivos cuyo título analizado coincida (sirve para episodios futuros).
    Titulo,
}

impl Alcance {
    pub const TODOS: [Alcance; 3] = [Alcance::Titulo, Alcance::Carpeta, Alcance::Archivo];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Alcance::Titulo => t!("Todos los archivos con este título"),
            Alcance::Carpeta => t!("Toda la carpeta"),
            Alcance::Archivo => t!("Solo este archivo"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vincular {
    /// Archivo de referencia.
    pub ruta: String,
    pub alcance: Alcance,
    /// Anime de AniList; None = ignorar estos archivos.
    pub media_id: Option<u64>,
    pub titulo_anime: Option<String>,
    /// Se suma al episodio del nombre (p. ej. -24 si la 2.ª temporada sigue numerando desde 25).
    #[serde(default)]
    pub desfase: i32,
}

/// Qué ha pasado al vincular.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultadoVincular {
    /// Cuántos archivos son ahora de otro anime, o de otro episodio.
    pub cambiados: usize,
    /// Cuántos más se llaman igual, o están en la misma carpeta, pero se vincularon aparte a
    /// otro: se quedan como estaban.
    pub aparte: usize,
}

/// Petición de descargar un torrent de nyaa o nekoBT con qBittorrent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeticionDescarga {
    /// Enlace al `.torrent` (de nyaa o nekoBT).
    pub url_torrent: String,
    /// Subcarpeta de la biblioteca donde guardarlo (normalmente el título del anime).
    pub carpeta: Option<String>,
    /// Anime al que pertenece: la carpeta queda vinculada a él.
    pub media_id: Option<u64>,
    pub titulo_anime: Option<String>,
}

/// Torrent en qBittorrent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Descarga {
    pub hash: String,
    pub nombre: String,
    /// 0.0 – 1.0
    pub progreso: f32,
    /// Bytes por segundo.
    pub velocidad: u64,
    /// Segundos que faltan (None si no se sabe).
    pub eta: Option<i64>,
    /// Estado de qBittorrent (downloading, stalledDL, pausedUP…).
    pub estado: String,
    pub tamaño: u64,
    pub añadido: i64,
}

impl Descarga {
    /// ¿Le falta algo y va a seguir bajando, sin que nadie haga nada?
    pub fn en_curso(&self) -> bool {
        let parada = matches!(
            self.estado.as_str(),
            "pausedDL" | "stoppedDL" | "error" | "missingFiles"
        );
        self.progreso < 1.0 && !parada
    }
}

/// Petición de borrar archivos de la biblioteca (rutas relativas).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Borrar {
    pub rutas: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResultadoBorrar {
    pub borrados: Vec<String>,
    /// (ruta, motivo)
    pub errores: Vec<(String, Motivo)>,
    pub bytes_liberados: u64,
}

/// Sesión de AniList que usa el servidor para marcar episodios vistos (sin el token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SesionAnilist {
    pub usuario_id: u64,
    pub usuario: String,
    /// Episodios vistos que aún no se han podido anotar en AniList.
    pub pendientes: usize,
    /// Por qué falló el último intento, si falló.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeticionSesionAnilist {
    pub token: String,
}

/// Se ha visto un episodio: el servidor lo anota en AniList (con los cambios de estado
/// automáticos) en cuanto pueda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visto {
    pub media_id: u64,
    pub episodio: u32,
}

/// Un dispositivo vinculado al servidor, con su propio token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispositivo {
    pub id: u64,
    pub nombre: String,
    /// Cuándo se vinculó y cuándo se usó por última vez (segundos Unix; el uso, aproximado).
    pub creado: i64,
    pub usado: Option<i64>,
    /// Es el que hace la petición.
    #[serde(default)]
    pub actual: bool,
}

/// Código para vincular un dispositivo nuevo: vale una vez y caduca.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodigoVinculacion {
    /// «K7QP-3MXD».
    pub codigo: String,
    /// Segundos que vale.
    pub caduca_en: u64,
}

/// Petición de un dispositivo nuevo: cambiar el código por un token suyo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeticionVinculacion {
    pub codigo: String,
    /// Para reconocerlo en la lista de dispositivos («PC del salón», «Firefox en Windows»).
    pub nombre: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vinculado {
    pub id: u64,
    /// Token del dispositivo: se enseña solo esta vez.
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Estado {
    pub version: String,
    pub archivos: usize,
    pub sin_identificar: usize,
    /// Cómo va la búsqueda en nekoBT (None: sin clave, solo se busca en nyaa).
    #[serde(default)]
    pub nekobt: Option<EstadoNekobt>,
    /// De qué código es el servidor.
    #[serde(default)]
    pub compilacion: Option<Compilacion>,
}

/// Cómo va la búsqueda en nekoBT.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoNekobt {
    /// Hay clave, pero aún no se ha buscado nada.
    SinUsar,
    Bien,
    ClaveRechazada,
    /// Falló la última búsqueda (con el error tal cual).
    Error(String),
}

/// Codifica una ruta relativa para usarla en `/ver/…` (cada segmento por separado).
pub fn codificar_ruta(ruta: &str) -> String {
    ruta.split('/')
        .map(|seg| {
            let mut s = String::with_capacity(seg.len());
            for b in seg.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        s.push(b as char)
                    }
                    _ => s.push_str(&format!("%{b:02X}")),
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Episodios disponibles por anime: id → (episodio → archivo).
pub type Descargados = HashMap<u64, BTreeMap<u32, Archivo>>;

/// Lo que se sabe de los subtítulos de un archivo que aún no se ha analizado.
static SIN_ANALIZAR: Comprobacion = Comprobacion {
    subs: Subs::Desconocido,
    confirmado: false,
    detalle: Vec::new(),
    cabecera: false,
    ingles: Ingles::NoSe,
};

/// Agrupa los archivos por anime y episodio. De varias copias de un episodio se queda con la que
/// tenga mejores subtítulos para lo que se exige; si empatan, con la última versión (`vN`) o, si
/// no, la modificada más tarde.
pub fn agrupar(archivos: &[Archivo], subs: Exigencia) -> Descargados {
    let preferencia = |a: &Archivo| {
        let c = a.subs.as_ref().unwrap_or(&SIN_ANALIZAR);
        let subs = (subs != Exigencia::Ninguna).then(|| (subs.cumple(c), subs.puntos(c)));
        // Un lote en un solo archivo se abriría por su primer episodio.
        let suelto = a.analisis.episodio_fin.is_none();
        (subs, suelto, a.analisis.version.unwrap_or(1), a.modificado)
    };
    let mut d: Descargados = HashMap::new();
    for a in archivos {
        // Lo que qBittorrent aún está descargando no se puede ver todavía.
        let (Some(id), Some(eps), None) = (a.media_id, a.episodios(), a.descargando) else {
            continue;
        };
        let hay = d.entry(id).or_default();
        for ep in eps {
            let otro = hay.get(&ep);
            if otro.is_none_or(|otro| preferencia(a) > preferencia(otro)) {
                hay.insert(ep, a.clone());
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archivo(ruta: &str, media_id: u64, modificado: i64) -> Archivo {
        let analisis = crate::nombre::analizar(ruta);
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
    fn el_servidor_puede_ser_de_antes() {
        let c = |huella: &str, fecha| Compilacion {
            huella: huella.into(),
            fecha,
        };
        let este = c("b", 20);
        // Los que no lo dicen son de antes de que se dijera.
        assert_eq!(este.del_servidor(None), Ordering::Less);
        assert_eq!(este.del_servidor(Some(&c("a", 10))), Ordering::Less);
        assert_eq!(este.del_servidor(Some(&c("c", 30))), Ordering::Greater);
        // El mismo código, compilado otro día o en otro sitio.
        assert_eq!(este.del_servidor(Some(&c("b", 10))), Ordering::Equal);
        assert_eq!(este.del_servidor(Some(&c("b", 30))), Ordering::Equal);
    }

    #[test]
    fn agrupa_y_prefiere_version_nueva() {
        let mut desplazado = archivo("[A] Frieren - 13-15 [Batch].mkv", 3, 10);
        desplazado.episodio = Some(1);
        let archivos = [
            archivo("[A] Frieren - 01 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02 [1080p].mkv", 1, 10),
            archivo("[A] Frieren - 02v2 [1080p].mkv", 1, 5),
            archivo("[A] Frieren - 01-04 [Batch].mkv", 2, 10),
            archivo("[A] Frieren - 03 [1080p].mkv", 2, 5),
            desplazado,
        ];
        let d = agrupar(&archivos, Exigencia::default());
        assert_eq!(d[&1].len(), 2);
        assert_eq!(d[&1][&2].ruta, "[A] Frieren - 02v2 [1080p].mkv");
        assert_eq!(d[&2].keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
        // Suelto se abre por donde toca.
        assert_eq!(d[&2][&3].ruta, "[A] Frieren - 03 [1080p].mkv");
        assert_eq!(d[&3].keys().copied().collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn de_varias_copias_la_que_tenga_los_subtitulos() {
        let copia = |nombre: &str, modificado, subs: Option<(Subs, Ingles)>| Archivo {
            subs: subs.map(|(subs, ingles)| Comprobacion {
                subs,
                ingles,
                confirmado: true,
                ..SIN_ANALIZAR.clone()
            }),
            ..archivo(nombre, 1, modificado)
        };
        let castellano = copia("X - 01 [A].mkv", 1, Some((Subs::Castellano, Ingles::No)));
        let latino = copia("X - 01 [B].mkv", 2, Some((Subs::Latino, Ingles::No)));
        let ingles = copia("X - 01v2 [C].mkv", 3, Some((Subs::No, Ingles::Si)));
        let nuevo = copia("X - 01 [D].mkv", 4, None);
        let elegida = |copias: &[&Archivo], subs| {
            let copias: Vec<Archivo> = copias.iter().copied().cloned().collect();
            let al_reves: Vec<Archivo> = copias.iter().rev().cloned().collect();
            let elegida = agrupar(&copias, subs)[&1][&1].clone();
            assert_eq!(agrupar(&al_reves, subs)[&1][&1], elegida);
            elegida.ruta
        };
        let todas = [&castellano, &latino, &ingles, &nuevo];
        assert_eq!(elegida(&todas, Exigencia::Castellano), castellano.ruta);
        assert_eq!(elegida(&todas, Exigencia::Ingles), ingles.ruta);
        // Si da igual, la última versión.
        assert_eq!(elegida(&todas, Exigencia::Ninguna), ingles.ruta);
        // El que aún no se ha analizado puede tenerlos; el latino solo gana si vale.
        let dudosas = [&latino, &ingles, &nuevo];
        assert_eq!(elegida(&dudosas, Exigencia::Castellano), nuevo.ruta);
        assert_eq!(elegida(&dudosas, Exigencia::Espanol), latino.ruta);
    }

    #[test]
    fn codifica_rutas() {
        assert_eq!(
            codificar_ruta("Sousou no Frieren/[SubsPlease] Frieren - 01 (1080p).mkv"),
            "Sousou%20no%20Frieren/%5BSubsPlease%5D%20Frieren%20-%2001%20%281080p%29.mkv"
        );
        assert_eq!(
            codificar_ruta("Kusuriya/薬屋.mkv"),
            "Kusuriya/%E8%96%AC%E5%B1%8B.mkv"
        );
    }

    #[test]
    fn texto_de_la_revision() {
        let r = |descargando: Vec<u32>, sin_castellano| EstadoRevision::Revisado {
            descargando,
            sin_castellano,
            rechazados: vec![],
        };
        let cast = crate::subs::Exigencia::Castellano;
        assert_eq!(r(vec![], vec![]).texto(cast), "al día");
        assert_eq!(r(vec![], vec![]).gravedad(), Gravedad::Bien);
        let v = r(vec![4, 5], vec![(6, crate::subs::Subs::Latino)]);
        assert_eq!(
            v.texto(cast),
            "descargando ep 4, 5 · ep 6 salido pero solo latino: no se descarga"
        );
        let v = r(vec![], vec![(6, crate::subs::Subs::No)]);
        assert_eq!(
            v.texto(crate::subs::Exigencia::Ingles),
            "ep 6 salido pero sin inglés: no se descarga"
        );
        assert_eq!(v.gravedad(), Gravedad::Aviso);
        // Lo guardado antes de que hubiera rechazos se sigue leyendo.
        let viejo = r#"{"revisado":{"descargando":[],"sin_castellano":[]}}"#;
        assert_eq!(
            serde_json::from_str::<EstadoRevision>(viejo).unwrap(),
            r(vec![], vec![])
        );
        let v = EstadoRevision::Revisado {
            descargando: vec![],
            sin_castellano: vec![],
            rechazados: vec![(7, Rechazo::Peligroso("a.mkv.exe".into()))],
        };
        assert_eq!(
            v.texto(cast),
            "ep 7 rechazado por seguridad: lleva un programa o script: «a.mkv.exe»"
        );
        assert_eq!(v.gravedad(), Gravedad::Aviso);
        // Así viaja (y se guarda en la base de datos del servidor).
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<EstadoRevision>(&json).unwrap(), v);
    }
}
