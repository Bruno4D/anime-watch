//! Sección «Torrents»: búsqueda en nekoBT y nyaa con comprobación de subtítulos en español,
//! descarga en qBittorrent (a una carpeta por serie) y descargas en curso.

use std::ops::RangeInclusive;

use aw_comun::api::{Descarga, PeticionDescarga, Seguimiento, Terminado};
use aw_comun::nyaa::{Fuente, Resultado};
use aw_comun::subs::{Comprobacion, Subs};

use super::orden::OrdenTorrents;
use super::*;
use crate::config::ConfigDescargas;

/// Cuántos de los primeros resultados se comprueban automáticamente.
const COMPROBAR_AUTOMATICOS: usize = 8;
/// Espera antes de comprobar el resultado seleccionado al moverse por la lista.
const ESPERA_COMPROBAR: Duration = Duration::from_millis(300);
/// Lo que tarda el servidor en ver un archivo que acaba de bajarse.
const ESPERA_RECIEN_BAJADO: Duration = Duration::from_secs(5);

/// Con algo bajando pero sin Torrents a la vista, cada cuánto se mira si ha acabado.
const DESCARGAS_DE_FONDO: Duration = Duration::from_secs(10);

/// Lo que no se puede hacer sin la interfaz web de qBittorrent.
pub fn sin_interfaz_web() -> String {
    t!("Necesita la interfaz web de qBittorrent: actívala con `aw configurar`").into()
}

/// Anime para el que se buscan torrents (al llegar desde la Lista o la ficha).
#[derive(Clone)]
pub struct Objetivo {
    pub media_id: u64,
    pub titulo: String,
    /// Episodio que se busca (el siguiente por ver).
    pub episodio: Option<u32>,
}

/// Un torrent de los resultados que ya no hace falta bajar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum YaEsta {
    /// En qBittorrent, por ese tanto (0.0 – 1.0).
    Bajando(f32),
    /// Ese mismo torrent está bajado.
    Bajado,
    /// Tienes ese episodio en el servidor, de este torrent o de otro.
    EnServidor,
}

/// Por qué un torrent puede no ser del anime que se buscaba: al buscar salen también los de
/// las demás temporadas.
#[derive(Clone, PartialEq, Debug)]
pub enum Duda {
    /// Se llama como otro de tu lista, y es el que se usa.
    EsDeOtro,
    /// En su título pone esa temporada, y en los del anime no.
    Temporada(u32),
}

pub struct ConfirmarDescarga {
    /// Subtítulos exigidos (para avisar si este torrent no los tiene).
    pub subs: aw_comun::subs::Exigencia,
    pub resultado: Resultado,
    pub comprobacion: Comprobacion,
    pub carpeta: String,
    pub objetivo: Option<Objetivo>,
    pub duda: Option<Duda>,
}

/// Ventana para ordenar, añadir y quitar los grupos preferidos.
pub struct EditorGrupos {
    pub grupos: Vec<String>,
    pub lista: ListState,
    /// Escribiendo un grupo nuevo.
    pub nuevo: Option<Campo>,
}

/// Diálogo de la descarga automática del anime buscado.
pub struct ConfirmarSeguir {
    pub titulo_anime: String,
    /// Configuración nueva sacada del torrent seleccionado (None si no sirve, ver `motivo`).
    pub nuevo: Option<Seguimiento>,
    /// Por qué el torrent seleccionado no sirve para seguir el anime.
    pub motivo: Option<String>,
    /// Torrent seleccionado (id de nyaa) y sus subtítulos.
    pub torrent: Option<u64>,
    pub comprobacion: Option<Comprobacion>,
    /// Lo que hay ahora en el servidor.
    pub actual: Option<Seguimiento>,
    pub duda: Option<Duda>,
}

/// Ventana para gestionar las descargas automáticas (`S`).
#[derive(Default)]
pub struct GestorAutomaticas {
    /// Anime elegido (por id: la lista puede cambiar con la ventana abierta).
    pub media_id: Option<u64>,
    /// Escribiendo desde qué episodio se descarga.
    pub episodio: Option<Campo>,
    /// Se ha pedido quitar el elegido y falta confirmarlo.
    pub quitar: bool,
}

#[derive(Default)]
pub struct VistaTorrents {
    pub consulta: Campo,
    pub resultados: Vec<Resultado>,
    pub tabla: TableState,
    pub buscando: bool,
    pub error: Option<String>,
    /// Comprobaciones de la página de cada torrent (por id de nyaa).
    pub comprobaciones: HashMap<u64, Carga<Option<Comprobacion>>>,
    pub objetivo: Option<Objetivo>,
    /// La consulta con la que se empezó a buscar `objetivo`: mientras no se cambie, vale
    /// buscar por el anime y no por el texto.
    consulta_objetivo: String,
    /// El texto de la última búsqueda lanzada (vacío: lo último publicado).
    buscado: String,
    pub orden: OrdenTorrents,
    /// Torrents que son de un anime que estás viendo (id de nyaa → id de AniList).
    pub de_mi_lista: HashMap<u64, u64>,
    /// De qué anime es cada torrent, si se sabe seguro (id de nyaa → id de AniList).
    anime: HashMap<u64, u64>,
    /// Los que son un anime entero, y de cuántos episodios (id de nyaa → total).
    enteros: HashMap<u64, u32>,
    /// Ya se ha hecho la primera búsqueda (lo último publicado) al abrir la sección.
    cargado: bool,
    pub descargas: Vec<Descarga>,
    pub error_descargas: Option<String>,
    peticion: u64,
    /// Se ha repetido con «r»: al llegar no se pierde la fila elegida.
    repetida: bool,
    comprobar_en: Option<(u64, Instant)>,
    /// Cuándo se han pedido las descargas.
    descargas_pedidas: Option<Instant>,
}

impl VistaTorrents {
    pub fn seleccionado(&self) -> Option<&Resultado> {
        self.resultados.get(self.tabla.selected()?)
    }

    /// ¿Hay que volver a buscar aunque no cambie el texto? (Aún no se ha buscado o falló.)
    pub(super) fn falta_buscar(&self) -> bool {
        !self.cargado || self.error.is_some()
    }

    /// Lo que se ve ya no vale: hay que volver a buscarlo al entrar en la sección.
    pub(super) fn por_buscar(&mut self) {
        self.cargado = false;
    }

    /// ¿Se ve lo último publicado, y no una búsqueda?
    pub fn lo_ultimo(&self) -> bool {
        self.buscado.is_empty()
    }

    /// Comprobación vigente de un resultado: la de su página si ya se hizo y dijo algo, y si
    /// no, la estimación por el título.
    pub fn comprobacion(&self, r: &Resultado) -> Comprobacion {
        match self.comprobaciones.get(&r.id) {
            Some(Carga::Lista(Some(c))) => c.clone().con_titulo(&r.comprobacion),
            _ => r.comprobacion.clone(),
        }
    }

    pub fn comprobando(&self, id: u64) -> bool {
        matches!(self.comprobaciones.get(&id), Some(Carga::Cargando))
    }

    /// Los episodios que trae un torrent. Sin número en el título son todos: una película o una
    /// temporada entera.
    pub fn episodios(&self, r: &Resultado) -> Option<RangeInclusive<u32>> {
        let todos = || self.enteros.get(&r.id).map(|total| 1..=*total);
        r.analisis.episodios().or_else(todos)
    }

    /// ¿Contiene el resultado el episodio buscado (suelto o dentro de un lote)?
    pub fn tiene_episodio(&self, r: &Resultado) -> bool {
        let Some((ep, o)) = self.objetivo.as_ref().and_then(|o| Some((o.episodio?, o))) else {
            return false;
        };
        // El mismo número, pero de otro anime.
        if self.anime.get(&r.id).is_some_and(|id| *id != o.media_id) {
            return false;
        }
        self.episodios(r).is_some_and(|e| e.contains(&ep))
    }

    /// Ordena los resultados: siempre primero lo que estás viendo y, después, tus grupos
    /// preferidos (en su orden); dentro de eso, el orden elegido. Las comprobaciones que
    /// llegan después solo cambian la etiqueta, no la posición.
    fn ordenar(&mut self, prefs: &ConfigDescargas) {
        let grupo = |r: &Resultado| {
            let g = r.analisis.grupo.as_deref().unwrap_or("").to_lowercase();
            prefs
                .grupos_preferidos
                .iter()
                .position(|p| p.to_lowercase() == g)
                .unwrap_or(usize::MAX)
        };
        let resolucion = |r: &Resultado| match (&prefs.resolucion, &r.analisis.resolucion) {
            (Some(p), Some(x)) => p.eq_ignore_ascii_case(x),
            _ => false,
        };
        use std::cmp::Reverse;
        let mut v = std::mem::take(&mut self.resultados);
        // sort_by es estable, así que basta ordenar dos veces.
        match self.orden {
            OrdenTorrents::Fecha => v.sort_by_key(|r| (Reverse(r.fecha), Reverse(r.seeders))),
            OrdenTorrents::Semillas => v.sort_by_key(|r| (Reverse(r.seeders), Reverse(r.fecha))),
            OrdenTorrents::Tamaño => v.sort_by_key(|r| (r.tamaño, Reverse(r.seeders))),
            OrdenTorrents::Recomendado => v.sort_by_cached_key(|r| {
                let c = &r.comprobacion;
                (
                    Reverse(self.tiene_episodio(r)),
                    Reverse(prefs.subs.cumple(c)),
                    Reverse(prefs.subs.puntos(c)),
                    Reverse(c.confirmado),
                    grupo(r),
                    Reverse(resolucion(r)),
                    Reverse(r.seeders),
                )
            }),
        }
        v.sort_by_cached_key(|r| (Reverse(self.de_mi_lista.contains_key(&r.id)), grupo(r)));
        self.resultados = v;
    }
}

impl App {
    /// Buscar torrents del siguiente episodio del anime de la fila elegida o de la ficha.
    /// Si no está en tu lista (Buscar, relacionados), se busca desde el episodio 1.
    pub(super) fn buscar_torrents_de(&mut self) {
        if let Some(media_id) = self.media_o_aviso() {
            self.buscar_torrents_episodio(media_id, None);
        }
    }

    /// Busca en nyaa el episodio `episodio` del anime (sin él, el siguiente por ver).
    pub(super) fn buscar_torrents_episodio(&mut self, media_id: u64, episodio: Option<u32>) {
        let Some(datos) = self.datos_anime(media_id) else {
            return self
                .avisar_error(t!("Aún no se sabe qué anime es; espera a que cargue").into());
        };
        let progreso = self.entrada(media_id).map_or(0, |e| e.progreso);
        // Mejor el título tal como lo escriben los torrents que ya se han bajado de este anime;
        // si no hay ninguno, el romaji (en nyaa casi todo lo usa).
        let consulta = self
            .titulo_torrents_descargados(media_id)
            .or_else(|| self.seguimiento(media_id).map(|s| s.consulta.clone()))
            .or(datos.romaji)
            .unwrap_or_else(|| datos.titulo.clone());
        let episodio = episodio.or(match datos.episodios {
            Some(total) if progreso >= total => None,
            _ => Some(progreso + 1),
        });
        self.buscar_torrents_para(
            Objetivo {
                media_id,
                titulo: datos.titulo,
                episodio,
            },
            consulta,
        );
    }

    /// Va a Torrents a buscar `consulta` para ese anime.
    fn buscar_torrents_para(&mut self, objetivo: Objetivo, consulta: String) {
        self.torrents.objetivo = Some(objetivo);
        self.torrents.consulta_objetivo = consulta.trim().to_string();
        self.torrents.consulta = Campo::new(consulta);
        self.seccion = Seccion::Torrents;
        // Si es desde una ficha abierta en Torrents, cerrarla para ver los resultados.
        self.cerrar_ficha();
        self.buscar_torrents();
    }

    /// Título de la serie según el nombre del último archivo descargado de este anime.
    fn titulo_torrents_descargados(&self, media_id: u64) -> Option<String> {
        self.archivos
            .iter()
            .filter(|a| a.media_id == Some(media_id) && !a.ignorado && !a.analisis.extra)
            .filter(|a| !a.analisis.titulo.trim().is_empty())
            .max_by_key(|a| a.modificado)
            .map(|a| a.analisis.titulo.trim().to_string())
    }

    /// Busca lo que hay escrito; sin nada, lo último publicado.
    pub(super) fn buscar_torrents(&mut self) {
        if !self.hay_servidor() {
            return;
        }
        let consulta = self.torrents.consulta.trim().to_string();
        let anilist = self
            .torrents
            .objetivo
            .as_ref()
            .filter(|_| consulta == self.torrents.consulta_objetivo)
            .map(|o| o.media_id);
        self.torrents.cargado = true;
        self.torrents.buscado = consulta.clone();
        self.busquedas += 1;
        let n = self.busquedas;
        self.torrents.peticion = n;
        self.torrents.repetida = false;
        self.torrents.buscando = true;
        self.torrents.error = None;
        let solo_nekobt = self.config_descargas.solo_nekobt;
        self.al_servidor(
            move |s| async move { s.nyaa_buscar(&consulta, anilist, solo_nekobt).await },
            move |r| Mensaje::Nyaa(n, r),
        );
    }

    /// Lo mismo otra vez, sin perder la fila elegida.
    fn repetir_torrents(&mut self) {
        self.buscar_torrents();
        self.torrents.repetida = true;
    }

    pub(super) fn nyaa_recibido(&mut self, n: u64, r: Result<Vec<Resultado>, String>) {
        if n != self.torrents.peticion {
            return;
        }
        self.torrents.buscando = false;
        match r {
            Ok(rs) => {
                let s = Seccion::Torrents;
                let fila = self.fila_elegida(s).filter(|_| self.torrents.repetida);
                self.torrents.resultados = rs;
                self.calcular_de_mi_lista();
                self.ordenar_torrents();
                self.elegir_fila_o_primera(s, fila.as_ref());
                // Comprobar automáticamente los primeros.
                let ids: Vec<u64> = self
                    .torrents
                    .resultados
                    .iter()
                    .take(COMPROBAR_AUTOMATICOS)
                    .map(|r| r.id)
                    .collect();
                for id in ids {
                    self.comprobar_torrent(id);
                }
            }
            Err(e) => self.torrents.error = Some(e),
        }
    }

    /// Vuelve a ordenar los resultados con tus preferencias.
    pub(super) fn ordenar_torrents(&mut self) {
        self.torrents.ordenar(&self.config_descargas);
    }

    /// Comprueba los subtítulos del torrent de esa fila si te quedas un momento en ella.
    pub(super) fn comprobar_luego(&mut self, fila: usize) {
        self.torrents.comprobar_en = self
            .torrents
            .resultados
            .get(fila)
            .map(|r| (r.id, Instant::now() + ESPERA_COMPROBAR));
    }

    pub(super) fn comprobar_torrent(&mut self, id: u64) {
        self.comprobar_torrent_con(id, false);
    }

    fn comprobar_torrent_con(&mut self, id: u64, forzar: bool) {
        if !forzar && self.torrents.comprobaciones.contains_key(&id) {
            return;
        }
        // nekoBT ya dice los idiomas en la búsqueda: no hay página que leer.
        let de_nekobt = |r: &Resultado| r.id == id && r.fuente == Fuente::Nekobt;
        if self.torrents.resultados.iter().any(de_nekobt) {
            return;
        }
        let pedida = self.al_servidor(
            move |s| async move { s.nyaa_comprobar(id, forzar).await },
            move |r| Mensaje::Comprobado(id, r),
        );
        if pedida {
            self.torrents.comprobaciones.insert(id, Carga::Cargando);
        }
    }

    /// `c`: vuelve a leer la página y, si no confirma castellano (y se puede), mira la
    /// cabecera del vídeo bajando su principio en el servidor.
    fn comprobar_a_fondo(&mut self) {
        let Some(r) = self.torrents.seleccionado() else {
            return;
        };
        let (fuente, id, hash) = (r.fuente, r.id, r.info_hash.to_ascii_lowercase());
        if !self.qbit_interfaz_web || hash.is_empty() {
            return self.comprobar_torrent_con(id, true);
        }
        let pedida = self.al_servidor(
            move |s| async move { s.nyaa_comprobar_cabecera(fuente, id, &hash).await },
            move |r| Mensaje::Cabecera(id, r),
        );
        if pedida {
            self.torrents.comprobaciones.insert(id, Carga::Cargando);
            self.avisar(
                t!(
                    "Comprobando… si la página no confirma %{subs}, el servidor baja el principio \
                     del vídeo para leer sus pistas (puede tardar unos minutos)",
                    subs = crate::textos::subs_exigidos(self.config_descargas.subs)
                )
                .into(),
            );
        }
    }

    pub(super) fn cabecera_recibida(&mut self, id: u64, r: Result<Option<Comprobacion>, String>) {
        match r {
            Ok(c) => {
                if let Some(c) = c.as_ref().filter(|c| c.cabecera) {
                    self.avisar(
                        t!(
                            "Cabecera del vídeo leída: %{valor}",
                            valor = etiqueta_subs(c, self.config_descargas.subs).0
                        )
                        .to_string(),
                    );
                }
                self.comprobado_recibido(id, Ok(c));
            }
            Err(e) => {
                self.avisar_error(
                    t!("No se pudo leer la cabecera del vídeo: %{e}", e = e).to_string(),
                );
                // Volver a lo que dice la página.
                self.torrents.comprobaciones.remove(&id);
                self.comprobar_torrent(id);
            }
        }
    }

    pub(super) fn comprobado_recibido(&mut self, id: u64, r: Result<Option<Comprobacion>, String>) {
        let carga = match r {
            Ok(c) => Carga::Lista(c),
            Err(e) => Carga::Error(e),
        };
        // Si el diálogo de descarga de ese torrent está abierto, actualizarlo.
        if let Carga::Lista(Some(nueva)) = &carga {
            match &mut self.modo {
                Modo::Descargar(c) if c.resultado.id == id => c.comprobacion = nueva.clone(),
                Modo::Seguir(c) if c.torrent == Some(id) => c.comprobacion = Some(nueva.clone()),
                _ => {}
            }
        }
        self.torrents.comprobaciones.insert(id, carga);
    }

    pub(super) fn refrescar_descargas(&mut self) {
        if !self.qbit_interfaz_web {
            return;
        }
        if self.al_servidor(|s| async move { s.descargas().await }, Mensaje::Descargas) {
            self.torrents.descargas_pedidas = Some(Instant::now());
        }
    }

    pub(super) fn descargas_recibidas(&mut self, r: Result<Vec<Descarga>, String>) {
        match r {
            Ok(d) => {
                let entera = |d: &&Descarga| d.progreso >= 1.0;
                let antes = std::mem::replace(&mut self.torrents.descargas, d);
                let habia: HashSet<&str> = antes
                    .iter()
                    .filter(entera)
                    .map(|d| d.hash.as_str())
                    .collect();
                let mut enteras = self.torrents.descargas.iter().filter(entera);
                // Ha acabado alguna: que se vea ya que está en el servidor.
                if enteras.any(|d| !habia.contains(d.hash.as_str())) {
                    let pronto = Instant::now() + ESPERA_RECIEN_BAJADO;
                    self.proxima_biblioteca = self.proxima_biblioteca.min(pronto);
                }
                self.torrents.error_descargas = None;
            }
            Err(e) => self.torrents.error_descargas = Some(e),
        }
    }

    /// De qué anime son los resultados y cuáles son de los que estás viendo.
    fn calcular_de_mi_lista(&mut self) {
        let mut claves = self.claves_lista(false);
        // Si varios se llaman igual, es el que se busca.
        if let Some(id) = self.torrents.objetivo.as_ref().map(|o| o.media_id) {
            claves.extend(self.claves_de(id).into_iter().map(|k| (k, id)));
        }
        let resultados = &self.torrents.resultados;
        self.torrents.anime = resultados
            .iter()
            .filter_map(|r| Some((r.id, r.anilist.or_else(|| anime_exacto(&claves, r))?)))
            .collect();
        self.torrents.enteros = resultados
            .iter()
            .filter(|r| r.analisis.episodio.is_none() && !r.analisis.extra)
            .filter_map(|r| {
                let anime = self.torrents.anime.get(&r.id)?;
                Some((r.id, self.datos_anime(*anime)?.episodios?))
            })
            .collect();
        let claves = self.claves_lista(true);
        self.torrents.de_mi_lista = self
            .torrents
            .resultados
            .iter()
            .filter_map(|r| {
                let conocido = r.anilist.filter(|id| claves.values().any(|v| v == id));
                Some((r.id, conocido.or_else(|| emparejar_con_lista(&claves, r))?))
            })
            .collect();
    }

    /// Títulos normalizados de tu lista → id de AniList (solo lo que estás viendo, o todo).
    fn claves_lista(&self, solo_viendo: bool) -> HashMap<String, u64> {
        let mut claves = HashMap::new();
        for e in self
            .mi_lista
            .entradas
            .iter()
            .filter(|e| !solo_viendo || matches!(e.estado, Estado::Current | Estado::Repeating))
        {
            for k in entradas::claves(e) {
                claves.entry(k).or_insert(e.media.id);
            }
        }
        claves
    }

    /// Títulos normalizados de un anime, esté o no en tu lista.
    fn claves_de(&self, media_id: u64) -> Vec<String> {
        match (self.entrada(media_id), self.datos_anime(media_id)) {
            (Some(e), _) => entradas::claves(e),
            (None, Some(d)) => {
                let titulos = std::iter::once(&d.titulo).chain(&d.romaji);
                entradas::claves_de(titulos.map(String::as_str))
            }
            (None, None) => vec![],
        }
    }

    /// `i`: ficha del anime del torrent seleccionado. Se busca en tu lista y, si no está,
    /// en AniList por el título del torrent.
    fn info_torrent(&mut self) {
        let Some(r) = self.torrents.seleccionado().cloned() else {
            return;
        };
        let id = r
            .anilist
            .or_else(|| emparejar_con_lista(&self.claves_lista(false), &r));
        if let Some(id) = id {
            return self.abrir_ficha(id);
        }
        let texto = r.analisis.busqueda();
        if texto.trim().is_empty() {
            return self.avisar_error(t!("No se sabe de qué anime es este torrent").into());
        }
        self.avisar(t!("Buscando «%{texto}» en AniList…", texto = texto).to_string());
        let cliente = self.cliente.clone();
        self.lanzar(async move {
            let r = cliente.buscar(&texto, 8).await;
            let r = r
                .map(|rs| elegir_resultado(&texto, &rs))
                .map_err(|e| e.to_string());
            Mensaje::InfoTorrent(texto, r)
        });
    }

    pub(super) fn info_torrent_recibida(&mut self, texto: String, r: Result<Option<u64>, String>) {
        match r {
            // Solo si sigues en Torrents, sin otra ficha abierta ni nada a medias.
            Ok(Some(id))
                if self.seccion == Seccion::Torrents
                    && self.ficha().is_none()
                    && matches!(self.modo, Modo::Normal) =>
            {
                self.aviso = None;
                self.abrir_ficha(id);
            }
            Ok(Some(_)) => {}
            Ok(None) => {
                self.avisar_error(t!("«%{texto}» no aparece en AniList", texto = texto).to_string())
            }
            Err(e) => {
                self.avisar_error(t!("No se pudo buscar en AniList: %{e}", e = e).to_string())
            }
        }
    }

    /// El anime para el que se baja o se sigue un torrent: el de tu lista que se llama como él
    /// (aunque se buscara otro: la temporada siguiente también sale) o, si no se sabe, el que
    /// se buscaba.
    pub fn objetivo_de(&self, r: &Resultado) -> Option<Objetivo> {
        let buscado = self.torrents.objetivo.as_ref();
        let suyo = self.torrents.anime.get(&r.id).copied();
        let otro = suyo
            .filter(|&id| buscado.is_none_or(|o| o.media_id != id))
            .and_then(|id| self.entrada(id))
            .map(|e| Objetivo {
                media_id: e.media.id,
                titulo: e.media.titulo.preferido.clone(),
                episodio: None,
            });
        otro.or_else(|| buscado.cloned())
    }

    /// Por qué puede que un torrent no sea del anime que se busca.
    pub fn duda_de(&self, r: &Resultado) -> Option<Duda> {
        let buscado = self.torrents.objetivo.as_ref()?.media_id;
        if self.objetivo_de(r).is_some_and(|o| o.media_id != buscado) {
            return Some(Duda::EsDeOtro);
        }
        if self.torrents.anime.contains_key(&r.id) {
            return None;
        }
        // Las series larguísimas van en AniList en una sola, con temporadas o sin ellas.
        let n = r.analisis.temporada.filter(|&n| n > 1)?;
        let larguisima = r.analisis.episodio.is_some_and(|ep| ep >= 100);
        let sin_temporada = aw_comun::nombre::normalizar(&r.analisis.titulo);
        (!larguisima && self.claves_de(buscado).contains(&sin_temporada))
            .then_some(Duda::Temporada(n))
    }

    /// ¿Se sabe para qué anime activar la descarga automática?
    pub fn se_puede_seguir(&self) -> bool {
        let elegido = || {
            self.torrents
                .seleccionado()
                .and_then(|r| self.objetivo_de(r))
        };
        self.torrents.objetivo.is_some() || elegido().is_some()
    }

    /// ¿Se está bajando ya ese torrent, o tienes lo que lleva?
    pub fn ya_esta(&self, r: &Resultado) -> Option<YaEsta> {
        let t = &self.torrents;
        let mismo = |d: &&Descarga| d.hash.eq_ignore_ascii_case(&r.info_hash);
        if let Some(d) = t.descargas.iter().find(mismo) {
            return Some(match d.progreso {
                p if p < 1.0 => YaEsta::Bajando(p),
                _ => YaEsta::Bajado,
            });
        }
        let hay = self.descargados.get(t.anime.get(&r.id)?)?;
        let mut episodios = t.episodios(r)?;
        episodios
            .all(|ep| hay.contains_key(&ep))
            .then_some(YaEsta::EnServidor)
    }

    /// Anime de tu lista al que pertenece un torrent (si lo estás viendo).
    pub fn anime_de_torrent(&self, r: &Resultado) -> Option<&Entrada> {
        let id = self.torrents.de_mi_lista.get(&r.id)?;
        self.mi_lista.entradas.iter().find(|e| e.media.id == *id)
    }

    /// Posición del grupo del torrent entre tus preferidos.
    pub fn grupo_preferido(&self, r: &Resultado) -> Option<usize> {
        let g = r.analisis.grupo.as_deref()?;
        self.config_descargas
            .grupos_preferidos
            .iter()
            .position(|p| p.eq_ignore_ascii_case(g))
    }

    pub(super) fn tick_torrents(&mut self, ahora: Instant) {
        // Al abrir la sección por primera vez, lo último publicado.
        if self.seccion == Seccion::Torrents
            && !self.torrents.cargado
            && !self.buscando()
            && self.servidor.is_some()
        {
            self.buscar_torrents();
        }
        if let Some((id, t)) = self.torrents.comprobar_en
            && t <= ahora
        {
            self.torrents.comprobar_en = None;
            self.comprobar_torrent(id);
        }
        // Fuera de la sección, solo para saber cuándo acaba lo que se está bajando.
        let mut cada = Duration::from_secs(self.config_interfaz.intervalo_descargas.max(1));
        let a_la_vista = self.seccion == Seccion::Torrents;
        if !a_la_vista {
            cada = cada.max(DESCARGAS_DE_FONDO);
        }
        let pedidas = self.torrents.descargas_pedidas;
        if (a_la_vista || self.torrents.descargas.iter().any(Descarga::en_curso))
            && pedidas.is_none_or(|t| ahora.saturating_duration_since(t) >= cada)
        {
            self.refrescar_descargas();
        }
    }

    fn preparar_descarga(&mut self) {
        let Some(r) = self.torrents.seleccionado().cloned() else {
            return;
        };
        // Si aún no se ha mirado su página, comprobarlo ya (el diálogo se actualiza al llegar).
        self.torrents.comprobar_en = None;
        self.comprobar_torrent(r.id);
        let comprobacion = self.torrents.comprobacion(&r);
        let objetivo = self.objetivo_de(&r);
        let duda = self.duda_de(&r);
        // Carpeta de la serie: el título del anime en AniList, o el del torrent.
        let carpeta = objetivo
            .as_ref()
            .map(|o| o.titulo.clone())
            .unwrap_or_else(|| r.analisis.titulo.clone());
        self.modo = Modo::Descargar(Box::new(ConfirmarDescarga {
            subs: self.config_descargas.subs,
            resultado: r,
            comprobacion,
            carpeta,
            objetivo,
            duda,
        }));
    }

    /// `s`: activar, cambiar o quitar la descarga automática del anime buscado (o del que sea
    /// el torrent seleccionado), con el grupo y la resolución de ese torrent.
    fn preparar_seguir(&mut self) {
        if !self.qbit_interfaz_web {
            return self.avisar_error(sin_interfaz_web());
        }
        let r = self.torrents.seleccionado().cloned();
        let buscado = self.torrents.objetivo.as_ref();
        let objetivo = match &r {
            Some(r) => self.objetivo_de(r),
            None => buscado.cloned(),
        };
        // Lo escrito solo sirve para encontrar sus episodios si es ese anime lo que se buscaba.
        let es_el_buscado = buscado.map(|o| o.media_id) == objetivo.as_ref().map(|o| o.media_id);
        let consulta = if es_el_buscado {
            self.torrents.consulta.trim().to_string()
        } else {
            String::new()
        };
        let duda = r.as_ref().and_then(|r| self.duda_de(r));
        let Some(o) = objetivo else {
            // Sin ningún torrent, al menos se pueden gestionar las que hay.
            if r.is_none() && !self.seguimientos.is_empty() {
                return self.gestionar_automaticas();
            }
            return self.avisar_error(
                t!(
                    "No se sabe de qué anime es: para la descarga automática, búscalo desde la Lista o su ficha (%{tecla})",
                    tecla = self.teclado.texto(Contexto::Anime, Accion::BuscarTorrents)
                )
                .into(),
            );
        };
        let actual = self.seguimiento(o.media_id).cloned();
        if let Some(r) = &r {
            self.comprobar_torrent(r.id);
        }
        let comprobacion = r.as_ref().map(|r| self.torrents.comprobacion(r));
        let (nuevo, motivo) = match &r {
            None => (
                None,
                Some(t!("No hay ningún torrent seleccionado.").to_string()),
            ),
            Some(r) => match nuevo_seguimiento(&o, r, &consulta) {
                Ok(s) => (
                    Some(Seguimiento {
                        subs: self.config_descargas.subs,
                        ..s
                    }),
                    None,
                ),
                Err(m) => (None, Some(m)),
            },
        };
        self.modo = Modo::Seguir(Box::new(ConfirmarSeguir {
            titulo_anime: o.titulo,
            nuevo,
            motivo,
            torrent: r.map(|r| r.id),
            comprobacion,
            actual,
            duda,
        }));
    }

    pub(super) fn tecla_seguir(&mut self, t: KeyEvent, c: ConfirmarSeguir) {
        match (self.teclado.accion(Contexto::Seguir, &t), c.nuevo, c.actual) {
            (Some(Accion::Si), Some(mut s), actual) => {
                // Cambiar de grupo no la reanuda.
                s.pausado = actual.is_some_and(|a| a.pausado);
                let aviso = self.aviso_seguimiento(&s);
                // Se ve ya; el estado real llega con la siguiente recarga de la biblioteca.
                self.seguimientos.retain(|x| x.media_id != s.media_id);
                self.seguimientos.push(s.clone());
                self.al_servidor(
                    move |srv| async move { srv.seguir(&s).await.map(|()| aviso) },
                    Mensaje::Seguido,
                );
            }
            (Some(Accion::Quitar), _, Some(s)) => {
                self.dejar_de_seguir(&s);
            }
            _ => {}
        }
    }

    /// El título del anime de una descarga automática, como se muestra en todas partes.
    pub fn titulo_seguido(&self, s: &Seguimiento) -> String {
        self.titulo_visible_o(s.media_id, &s.titulo_anime)
    }

    fn aviso_seguimiento(&self, s: &Seguimiento) -> String {
        t!(
            "Descarga automática de «%{titulo_anime}» (%{grupo}) desde el ep %{desde_episodio}",
            titulo_anime = self.titulo_seguido(s),
            grupo = s.grupo,
            desde_episodio = s.desde_episodio
        )
        .into()
    }

    fn dejar_de_seguir(&mut self, s: &Seguimiento) {
        let id = s.media_id;
        self.seguimientos.retain(|x| x.media_id != id);
        let aviso = t!(
            "Descarga automática de «%{titulo_anime}» quitada",
            titulo_anime = self.titulo_seguido(s)
        )
        .to_string();
        self.al_servidor(
            move |srv| async move { srv.dejar_de_seguir(id).await.map(|()| aviso) },
            Mensaje::Seguido,
        );
    }

    /// Guarda un seguimiento cambiado desde la ventana de gestión.
    fn cambiar_seguimiento(&mut self, s: Seguimiento, aviso: String) {
        if let Some(x) = self
            .seguimientos
            .iter_mut()
            .find(|x| x.media_id == s.media_id)
        {
            *x = s.clone();
        }
        self.al_servidor(
            move |srv| async move { srv.seguir(&s).await.map(|()| aviso) },
            Mensaje::Seguido,
        );
    }

    /// Lo que llega del servidor: avisa de las que se han quitado solas desde la última vez.
    pub(super) fn seguimientos_recibidos(
        &mut self,
        nuevos: Vec<Seguimiento>,
        terminados: Vec<Terminado>,
    ) {
        for t in &terminados {
            let sigue = nuevos.iter().any(|s| s.media_id == t.media_id);
            if sigue || self.seguimiento(t.media_id).is_none() {
                continue;
            }
            let texto = t!(
                "Descarga automática de «%{titulo}» terminada: %{motivo}",
                titulo = self.titulo_visible_o(t.media_id, &t.titulo_anime),
                motivo = t.motivo
            );
            self.noticia(texto.into(), false);
        }
        self.seguimientos = nuevos;
        self.terminados = terminados;
    }

    /// ¿Tiene el servidor por revisar alguna descarga automática de las que se están viendo?
    pub(super) fn revisando_automaticas(&self) -> bool {
        self.seccion == Seccion::Torrents
            && self.qbit_interfaz_web
            && self
                .seguimientos
                .iter()
                .any(|s| !s.pausado && s.revisado.is_none())
    }

    /// `S`: ver y gestionar todas las descargas automáticas.
    fn gestionar_automaticas(&mut self) {
        if !self.qbit_interfaz_web {
            return self.avisar_error(sin_interfaz_web());
        }
        // Cómo van ahora, no cuando se cargó la biblioteca.
        self.refrescar_biblioteca();
        // Empieza en el anime que se está buscando, si se sigue.
        let media_id = self
            .torrents
            .objetivo
            .as_ref()
            .map(|o| o.media_id)
            .filter(|&id| self.seguimiento(id).is_some())
            .or(self.seguimientos.first().map(|s| s.media_id));
        self.modo = Modo::Automaticas(Box::new(GestorAutomaticas {
            media_id,
            ..Default::default()
        }));
    }

    pub(super) fn tecla_automaticas(&mut self, t: KeyEvent, mut g: Box<GestorAutomaticas>) {
        let n = self.seguimientos.len();
        // Si el elegido ya no está (se ha quitado solo), el primero; pero sin aplicarle una
        // confirmación o un episodio que eran para otro.
        let pos = self
            .seguimientos
            .iter()
            .position(|s| Some(s.media_id) == g.media_id);
        if pos.is_none() {
            g.quitar = false;
            g.episodio = None;
        }
        let pos = pos.unwrap_or(0);
        let elegido = self.seguimientos.get(pos).cloned();
        g.media_id = elegido.as_ref().map(|s| s.media_id);

        if let Some(campo) = &mut g.episodio {
            if t.code == KeyCode::Esc {
                g.episodio = None;
            } else if self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) {
                match (campo.trim().parse::<u32>(), elegido) {
                    (Ok(ep), Some(s)) if ep > 0 => {
                        g.episodio = None;
                        if ep != s.desde_episodio {
                            let s = Seguimiento {
                                desde_episodio: ep,
                                revisado: None,
                                estado: None,
                                ..s
                            };
                            let aviso = self.aviso_seguimiento(&s);
                            self.cambiar_seguimiento(s, aviso);
                        }
                    }
                    _ => self.avisar_error(t!("Escribe un número de episodio").into()),
                }
            } else {
                campo.tecla_de(&t, &self.teclado, 4, |c| c.is_ascii_digit());
            }
            self.modo = Modo::Automaticas(g);
            return;
        }

        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Cerrar)
        } else {
            self.teclado.accion(Contexto::Automaticas, &t)
        };
        // Cualquier otra tecla cancela la confirmación.
        let confirmado = std::mem::take(&mut g.quitar);
        match (accion, elegido) {
            (Some(Accion::Cerrar), _) => {
                if !confirmado {
                    return;
                }
            }
            (Some(Accion::Recargar), _) => {
                let aviso = t!("El servidor está revisando las descargas automáticas").into();
                self.al_servidor(
                    move |srv| async move { srv.revisar_seguimientos().await.map(|()| aviso) },
                    Mensaje::Seguido,
                );
            }
            (Some(Accion::Quitar), Some(s)) => {
                if confirmado {
                    self.dejar_de_seguir(&s);
                    let siguiente = pos.min(self.seguimientos.len().saturating_sub(1));
                    g.media_id = self.seguimientos.get(siguiente).map(|s| s.media_id);
                } else {
                    g.quitar = true;
                }
            }
            (Some(Accion::Pausar), Some(s)) => {
                let titulo = self.titulo_seguido(&s);
                let aviso = if s.pausado {
                    t!(
                        "Descarga automática de «%{titulo}» reanudada",
                        titulo = titulo
                    )
                } else {
                    t!(
                        "Descarga automática de «%{titulo}» en pausa",
                        titulo = titulo
                    )
                }
                .into();
                let s = Seguimiento {
                    pausado: !s.pausado,
                    revisado: None,
                    estado: None,
                    ..s
                };
                self.cambiar_seguimiento(s, aviso);
            }
            (Some(Accion::EpisodioInicial), Some(s)) => {
                g.episodio = Some(Campo::con_valor(s.desde_episodio.to_string()));
            }
            (Some(Accion::AbrirFicha), Some(s)) => return self.abrir_ficha(s.media_id),
            // Para cambiar de grupo o resolución: buscar y pulsar «s» en otro torrent.
            (Some(Accion::BuscarTorrents), Some(s)) => {
                return self.buscar_torrents_seguimiento(&s);
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    let nuevo = pos.saturating_add_signed(d).min(n.saturating_sub(1));
                    g.media_id = self.seguimientos.get(nuevo).map(|s| s.media_id);
                }
            }
        }
        self.modo = Modo::Automaticas(g);
    }

    /// Busca los torrents de un anime seguido (aunque no esté en la lista).
    fn buscar_torrents_seguimiento(&mut self, s: &Seguimiento) {
        self.buscar_torrents_para(
            Objetivo {
                media_id: s.media_id,
                titulo: s.titulo_anime.clone(),
                episodio: None,
            },
            s.consulta.clone(),
        );
    }

    pub(super) fn seguido_recibido(&mut self, r: Result<String, String>) {
        match r {
            Ok(aviso) => self.avisar(aviso),
            Err(e) => self.avisar_error(
                t!("No se pudo cambiar la descarga automática: %{e}", e = e).to_string(),
            ),
        }
        self.refrescar_biblioteca();
    }

    pub(super) fn tecla_grupos(&mut self, t: KeyEvent, mut ed: Box<EditorGrupos>) {
        if let Some(campo) = &mut ed.nuevo {
            match t.code {
                KeyCode::Esc => ed.nuevo = None,
                _ if self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) => {
                    let g = campo.trim().to_string();
                    ed.nuevo = None;
                    if !g.is_empty() {
                        match ed.grupos.iter().position(|x| x.eq_ignore_ascii_case(&g)) {
                            Some(i) => ed.lista.select(Some(i)),
                            None => {
                                ed.grupos.push(g);
                                ed.lista.select(Some(ed.grupos.len() - 1));
                            }
                        }
                    }
                }
                _ => {
                    campo.tecla(&t, &self.teclado);
                }
            }
            self.modo = Modo::Grupos(ed);
            return;
        }
        let n = ed.grupos.len();
        let sel = ed.lista.selected().filter(|&i| i < n);
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Cerrar)
        } else {
            self.teclado.accion(Contexto::Grupos, &t)
        };
        match accion {
            Some(Accion::Cerrar) => return self.guardar_grupos(ed.grupos),
            Some(Accion::MoverArriba) => {
                if let Some(i) = sel.filter(|&i| i > 0) {
                    ed.grupos.swap(i, i - 1);
                    ed.lista.select(Some(i - 1));
                }
            }
            Some(Accion::MoverAbajo) => {
                if let Some(i) = sel.filter(|&i| i + 1 < n) {
                    ed.grupos.swap(i, i + 1);
                    ed.lista.select(Some(i + 1));
                }
            }
            Some(Accion::Añadir) => {
                // Propone el grupo del torrent seleccionado si aún no está.
                let propuesto = self
                    .torrents
                    .seleccionado()
                    .and_then(|r| r.analisis.grupo.clone())
                    .filter(|g| !ed.grupos.iter().any(|x| x.eq_ignore_ascii_case(g)))
                    .unwrap_or_default();
                ed.nuevo = Some(Campo::con_valor(propuesto));
            }
            Some(Accion::Quitar) => {
                if let Some(i) = sel {
                    ed.grupos.remove(i);
                    let n = ed.grupos.len();
                    ed.lista.select((n > 0).then(|| i.min(n - 1)));
                }
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    mover_lista(&mut ed.lista, n, d);
                }
            }
        }
        self.modo = Modo::Grupos(ed);
    }

    /// Abre el editor de grupos preferidos (desde Torrents o desde Opciones).
    pub(super) fn abrir_grupos(&mut self) {
        let grupos = self.config_descargas.grupos_preferidos.clone();
        let sel = (!grupos.is_empty()).then_some(0);
        self.modo = Modo::Grupos(Box::new(EditorGrupos {
            grupos,
            lista: ListState::default().with_selected(sel),
            nuevo: None,
        }));
    }

    pub(super) fn guardar_grupos(&mut self, grupos: Vec<String>) {
        if grupos == self.config_descargas.grupos_preferidos {
            return;
        }
        self.config_descargas.grupos_preferidos = grupos.clone();
        self.conservando_fila(Seccion::Torrents, Self::ordenar_torrents);
        if !self.guardar_config {
            return;
        }
        match crate::config::guardar_grupos_preferidos(&grupos) {
            Ok(()) => self.avisar(t!("Grupos preferidos guardados").into()),
            Err(e) => self.avisar_error(
                t!("No se pudieron guardar los grupos: %{e}", e = e : {:#}).to_string(),
            ),
        }
    }

    pub(super) fn tecla_descargar(&mut self, t: KeyEvent, c: ConfirmarDescarga) {
        // Abrir la página del torrent en nyaa no cierra el diálogo.
        match self.teclado.accion(Contexto::Descargar, &t) {
            Some(Accion::AbrirNyaa) => {
                self.abrir_en_el_navegador(&c.resultado.url_vista());
                self.modo = Modo::Descargar(Box::new(c));
                return;
            }
            Some(Accion::Si) => {}
            _ => return,
        }
        let peticion = PeticionDescarga {
            url_torrent: c.resultado.url_torrent.clone(),
            carpeta: Some(c.carpeta.clone()),
            media_id: c.objetivo.as_ref().map(|o| o.media_id),
            titulo_anime: c.objetivo.as_ref().map(|o| o.titulo.clone()),
        };
        self.avisar(t!("Enviando a qBittorrent…").into());
        self.al_servidor(
            move |s| async move { s.descargar(&peticion).await },
            Mensaje::Descargado,
        );
    }

    pub(super) fn descargado_recibido(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.avisar(if self.qbit_interfaz_web {
                    t!("Descarga añadida a qBittorrent").into()
                } else {
                    t!("Torrent enviado a qBittorrent").into()
                });
                self.refrescar_descargas();
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(t!("No se pudo descargar: %{e}", e = e).to_string()),
        }
    }

    pub(super) fn accion_torrents(&mut self, a: Accion) {
        match a {
            Accion::EditarBusqueda => self.corregir_busqueda(),
            Accion::AbrirFicha => self.info_torrent(),
            Accion::Descargar => self.preparar_descarga(),
            // Volver a leer la página (p. ej. si falló o no decía nada) y, si hace falta, la
            // cabecera del vídeo.
            Accion::Comprobar => self.comprobar_a_fondo(),
            Accion::AbrirNyaa => {
                if let Some(url) = self.torrents.seleccionado().map(Resultado::url_vista) {
                    self.abrir_en_el_navegador(&url);
                }
            }
            Accion::Recargar => self.repetir_torrents(),
            Accion::SoloNekobt => {
                self.cambiar_opcion(Opcion::BuscarEn, 1);
                self.repetir_torrents();
            }
            Accion::Seguir => self.preparar_seguir(),
            Accion::GestionarAutomaticas => self.gestionar_automaticas(),
            Accion::Grupos => self.abrir_grupos(),
            _ => {}
        }
    }
}

/// Anime de la lista (`claves` de `claves_lista`) que se llama justo como dice el torrent
/// (con las variantes de temporada).
fn anime_exacto(claves: &HashMap<String, u64>, r: &Resultado) -> Option<u64> {
    let k = aw_comun::nombre::normalizar(&r.analisis.busqueda());
    let variante = || aw_comun::nombre::variante_temporada(&k).and_then(|v| claves.get(&v));
    claves.get(&k).or_else(variante).copied()
}

/// Lo mismo o, si ninguno se llama así, el que lleve al principio el título del torrent, si lo
/// que sigue no es otra temporada («Sayonara Lara さよならララ», «… 2026 S01E12»).
fn emparejar_con_lista(claves: &HashMap<String, u64>, r: &Resultado) -> Option<u64> {
    let k = aw_comun::nombre::normalizar(&r.analisis.busqueda());
    anime_exacto(claves, r).or_else(|| {
        claves
            .iter()
            .filter(|(clave, _)| {
                k.strip_prefix(clave.as_str())
                    .and_then(|resto| resto.strip_prefix(' '))
                    .is_some_and(|resto| !resto.contains("season"))
            })
            .max_by_key(|(clave, _)| clave.len())
            .map(|(_, id)| *id)
    })
}

/// De los resultados de AniList, el que tiene exactamente ese título; si ninguno, el primero
/// (AniList los ordena por parecido).
fn elegir_resultado(texto: &str, rs: &[aw_comun::anilist::ResultadoBusqueda]) -> Option<u64> {
    let k = aw_comun::nombre::normalizar(texto);
    rs.iter()
        .find(|r| r.titulos().any(|t| aw_comun::nombre::normalizar(t) == k))
        .or(rs.first())
        .map(|r| r.id)
}

/// Descarga automática con el grupo y la resolución del torrent `r`, desde su episodio (o el
/// siguiente al lote), aunque ya lo hayas visto: el usuario elige desde dónde.
fn nuevo_seguimiento(o: &Objetivo, r: &Resultado, consulta: &str) -> Result<Seguimiento, String> {
    let a = &r.analisis;
    let grupo = a
        .grupo
        .clone()
        .ok_or(t!("El torrent no indica el grupo que lo publica."))?;
    let (ep, fin) = a
        .episodios()
        .ok_or(t!(
            "No se sabe qué episodio es este torrent: elige uno de un episodio."
        ))?
        .into_inner();
    let desde = if fin > ep { fin + 1 } else { ep };
    Ok(Seguimiento {
        media_id: o.media_id,
        titulo_anime: o.titulo.clone(),
        consulta: if consulta.is_empty() {
            a.titulo.clone()
        } else {
            consulta.to_string()
        },
        titulo_torrent: a.titulo.clone(),
        temporada: Some(a.temporada.unwrap_or(1)),
        grupo,
        resolucion: a.resolucion.clone(),
        desde_episodio: desde,
        descargados: vec![],
        revisado: None,
        estado: None,
        subs: Default::default(),
        pausado: false,
    })
}

/// Etiqueta corta de subtítulos para la tabla y su color (de inglés si es lo que se exige).
pub fn etiqueta_subs(
    c: &Comprobacion,
    exigencia: aw_comun::subs::Exigencia,
) -> (&'static str, ratatui::style::Color) {
    use aw_comun::subs::{Exigencia, Ingles};
    use ratatui::style::Color;
    if exigencia == Exigencia::Ingles {
        return match (c.ingles, c.confirmado) {
            (Ingles::Si, true) => ("✔ ENG", Color::Green),
            (Ingles::Si, false) => ("ENG?", Color::Green),
            (Ingles::Probable, _) => ("ENG?", Color::Yellow),
            (Ingles::NoSe, _) => ("?", Color::Gray),
            (Ingles::No, _) => ("✗", Color::Red),
        };
    }
    match (c.subs, c.confirmado) {
        (Subs::Castellano, true) => ("✔ CAST", Color::Green),
        (Subs::Castellano, false) => ("CAST?", Color::Green),
        (Subs::Espanol, true) => ("✔ ESP", Color::LightGreen),
        (Subs::Espanol, false) => ("ESP?", Color::LightGreen),
        (Subs::Probable, _) => ("MULTI?", Color::Yellow),
        (Subs::Desconocido, _) => ("?", Color::Gray),
        (Subs::Latino, _) => ("LAT", Color::Rgb(250, 165, 60)),
        (Subs::No, _) => ("✗", Color::Red),
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{
        app_con, biblioteca, config_con_servidor, entrada, escribir, pantalla, pulsar, pulsar_ctrl,
        rss,
    };
    use super::*;
    use aw_comun::api::Biblioteca;

    /// App en Torrents, sin haber buscado nada.
    fn app() -> App {
        let mut app = app_con(config_con_servidor());
        app.seccion = Seccion::Torrents;
        app.torrents.cargado = true;
        app
    }

    fn ids(app: &App) -> Vec<u64> {
        app.torrents.resultados.iter().map(|r| r.id).collect()
    }

    fn descarga(hash: &str, progreso: f32, estado: &str) -> Descarga {
        Descarga {
            hash: hash.into(),
            nombre: "Serie - 01.mkv".into(),
            progreso,
            velocidad: 0,
            eta: None,
            estado: estado.into(),
            tamaño: 1,
            añadido: 0,
        }
    }

    #[tokio::test]
    async fn buscar_torrents_usa_el_titulo_de_lo_descargado() {
        use super::super::pruebas::{app_con_servidor, archivo};
        let mut app = app_con_servidor();
        app.mi_lista.entradas[0].media.titulo.romaji = Some("Serie Romaji".into());
        // Sin nada analizable descargado: el romaji.
        app.buscar_torrents_episodio(7, None);
        assert_eq!(app.torrents.consulta.trim(), "Serie Romaji");
        // Con torrents bajados: el título como lo escribe el último (no los extras).
        let mut viejo = archivo("Serie/[Grupo] Nombre Viejo - 01 (1080p).mkv");
        viejo.media_id = Some(7);
        viejo.modificado = 10;
        let mut nuevo = archivo("Serie/[Grupo] Nombre Torrent - 02 (1080p).mkv");
        nuevo.media_id = Some(7);
        nuevo.modificado = 20;
        let mut extra = archivo("Serie/[Grupo] Nombre Torrent - NCOP (1080p).mkv");
        extra.media_id = Some(7);
        extra.modificado = 30;
        assert!(extra.analisis.extra);
        app.archivos.extend([viejo, nuevo, extra]);
        app.buscar_torrents_episodio(7, None);
        assert_eq!(app.torrents.consulta.trim(), "Nombre Torrent");
    }

    #[tokio::test]
    async fn las_comprobaciones_no_mueven_los_resultados() {
        let mut app = app();
        let rs = rss();
        assert!(rs.len() >= 3);
        app.nyaa_recibido(0, Ok(rs));
        let antes = ids(&app);
        pulsar(&mut app, KeyCode::Down);
        let ultimo = *antes.last().unwrap();
        // Llega «castellano confirmado» para el último: cambia su etiqueta, no su sitio.
        app.comprobado_recibido(
            ultimo,
            Ok(Some(Comprobacion {
                subs: Subs::Castellano,
                confirmado: true,
                detalle: vec![],
                cabecera: false,
                ingles: Default::default(),
            })),
        );
        assert_eq!(ids(&app), antes);
        assert_eq!(app.torrents.tabla.selected(), Some(1));
        let r = app.torrents.resultados.last().unwrap().clone();
        assert_eq!(app.torrents.comprobacion(&r).subs, Subs::Castellano);
    }

    #[tokio::test]
    async fn repetir_la_busqueda_no_pierde_la_fila() {
        let mut app = app();
        app.nyaa_recibido(0, Ok(rss()[1..].to_vec()));
        pulsar(&mut app, KeyCode::Down);
        let elegido = app.torrents.seleccionado().map(|r| r.id);
        // Con «r» llega uno más, y se sigue en el mismo.
        pulsar(&mut app, KeyCode::Char('r'));
        app.nyaa_recibido(app.torrents.peticion, Ok(rss()));
        assert_eq!(app.torrents.seleccionado().map(|r| r.id), elegido);
        // Si es otra búsqueda, a la primera.
        app.buscar_torrents();
        app.nyaa_recibido(app.torrents.peticion, Ok(rss()));
        assert_eq!(app.torrents.tabla.selected(), Some(0));
    }

    #[test]
    fn desde_que_episodio_se_sigue() {
        let o = Objetivo {
            media_id: 7,
            titulo: "Sayonara Lara".into(),
            episodio: Some(4),
        };
        let r = |t: &str| {
            let mut r = rss().remove(0);
            r.analisis = aw_comun::nombre::analizar(t);
            r
        };
        // Del torrent seleccionado.
        let s = nuevo_seguimiento(
            &o,
            &r("[Erai-raws] Sayonara Lara - 06 [1080p][MultiSub]"),
            "",
        )
        .unwrap();
        assert_eq!(
            (s.grupo.as_str(), s.resolucion.as_deref(), s.desde_episodio),
            ("Erai-raws", Some("1080p"), 6)
        );
        assert_eq!(s.consulta, "Sayonara Lara");
        // La temporada que dice el torrent, para no bajar los de otra.
        assert_eq!(s.temporada, Some(1));
        let segunda = r("[Erai-raws] Sayonara Lara 2nd Season - 01 [1080p]");
        let segunda = nuevo_seguimiento(&o, &segunda, "").unwrap();
        assert_eq!(segunda.temporada, Some(2));
        // También antes del siguiente que te toca: así se baja la serie entera.
        let s =
            nuevo_seguimiento(&o, &r("[Erai-raws] Sayonara Lara - 01 [1080p]"), "lara").unwrap();
        assert_eq!((s.desde_episodio, s.consulta.as_str()), (1, "lara"));
        // Un lote: desde el siguiente al último.
        let s =
            nuevo_seguimiento(&o, &r("[Erai-raws] Sayonara Lara - 01 ~ 08 [1080p]"), "").unwrap();
        assert_eq!(s.desde_episodio, 9);
        assert!(nuevo_seguimiento(&o, &r("Sayonara Lara - 05"), "").is_err());
        // Un especial no dice por qué episodio va el grupo.
        let especial = r("[Erai-raws] Sayonara Lara - S00E05 [1080p]");
        assert!(nuevo_seguimiento(&o, &especial, "").is_err());
    }

    #[test]
    fn que_torrents_traen_el_episodio() {
        let mut app = app();
        app.torrents.objetivo = Some(Objetivo {
            media_id: 7,
            titulo: "Sayonara Lara".into(),
            episodio: Some(4),
        });
        let trae = |t: &str| {
            let mut r = rss().remove(0);
            r.analisis = aw_comun::nombre::analizar(t);
            app.torrents.tiene_episodio(&r)
        };
        assert!(trae("[X] Sayonara Lara - 04 [1080p]"));
        assert!(trae("[X] Sayonara Lara - 01 ~ 08 [1080p]"));
        assert!(!trae("[X] Sayonara Lara - 05 [1080p]"));
        assert!(!trae("[X] Sayonara Lara S00E04 [1080p]"));
        assert!(!trae("[X] Sayonara Lara [1080p]"));
    }

    #[test]
    fn al_acabar_una_descarga_se_mira_el_servidor() {
        let mut app = app();
        let minuto = Duration::from_secs(60);
        let bajando = |hash, progreso| descarga(hash, progreso, "downloading");
        // ¿Se adelanta la recarga de la biblioteca?
        let mut se_mira = |d: Vec<Descarga>| {
            app.proxima_biblioteca = Instant::now() + minuto;
            app.descargas_recibidas(Ok(d));
            app.proxima_biblioteca < Instant::now() + minuto / 2
        };
        assert!(!se_mira(vec![bajando("a", 0.2)]));
        assert!(!se_mira(vec![bajando("a", 0.9), bajando("b", 0.1)]));
        assert!(se_mira(vec![bajando("a", 1.0), bajando("b", 0.1)]));
        assert!(!se_mira(vec![bajando("a", 1.0), bajando("b", 0.8)]));
        // Una pequeña puede empezar y acabar entre dos vistazos.
        assert!(se_mira(vec![bajando("a", 1.0), bajando("c", 1.0)]));
        assert!(!se_mira(vec![]));
    }

    #[tokio::test]
    async fn lo_que_se_baja_se_mira_tambien_desde_otras_secciones() {
        let mut app = app();
        let hace = |s| Instant::now().checked_sub(Duration::from_secs(s));
        // ¿Se piden, si la última vez fue hace tantos segundos?
        let se_piden = |app: &mut App, segundos| {
            app.torrents.descargas_pedidas = hace(segundos);
            app.tick_torrents(Instant::now());
            app.torrents.descargas_pedidas > hace(segundos / 2)
        };
        app.seccion = Seccion::Lista;
        assert!(!se_piden(&mut app, 60), "no hay nada bajando");
        for (progreso, estado, queda) in [
            (0.4, "downloading", true),
            (0.4, "stoppedDL", false),
            (1.0, "stalledUP", false),
        ] {
            app.torrents.descargas = vec![descarga("a", progreso, estado)];
            assert_eq!(se_piden(&mut app, 60), queda);
            assert!(!se_piden(&mut app, 5));
        }
        // Al entrar en Torrents no hay que esperar a que toque de fondo.
        app.seccion = Seccion::Torrents;
        assert!(se_piden(&mut app, 5));
    }

    #[tokio::test]
    async fn dialogo_de_descarga_automatica() {
        let mut app = app();
        let rs = rss();
        app.nyaa_recibido(0, Ok(rs));
        // Sin anime buscado desde la Lista no se sabe a qué anime aplicarlo.
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.aviso.as_ref().is_some_and(|a| a.error));

        app.torrents.objetivo = Some(Objetivo {
            media_id: 7,
            titulo: "Anime".into(),
            episodio: Some(1),
        });
        pulsar(&mut app, KeyCode::Char('s'));
        let Modo::Seguir(c) = &app.modo else {
            panic!("no se abrió el diálogo");
        };
        assert!(c.actual.is_none());
        assert_eq!(
            c.nuevo.is_some(),
            c.motivo.is_none(),
            "{:?} {:?}",
            c.nuevo,
            c.motivo
        );
        // Cualquier otra tecla lo cierra sin hacer nada.
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.seguimientos.is_empty());
    }

    #[tokio::test]
    async fn se_ve_el_panel_y_el_dialogo() {
        let mut app = app();
        app.nyaa_recibido(0, Ok(rss()));
        // Un torrent con grupo y episodio.
        let pos = app
            .torrents
            .resultados
            .iter()
            .position(|r| r.analisis.grupo.is_some() && r.analisis.episodio.is_some())
            .unwrap();
        app.torrents.tabla.select(Some(pos));
        app.torrents.objetivo = Some(Objetivo {
            media_id: 7,
            titulo: "Sayonara Lara".into(),
            episodio: Some(11),
        });
        app.seguimientos = vec![Seguimiento {
            media_id: 7,
            titulo_anime: "Sayonara Lara".into(),
            consulta: "Sayonara Lara".into(),
            titulo_torrent: "Sayonara Lara".into(),
            temporada: None,
            grupo: "Erai-raws".into(),
            resolucion: Some("1080p".into()),
            desde_episodio: 11,
            descargados: vec![11, 12],
            revisado: Some(aw_comun::ahora() - 120),
            estado: Some(aw_comun::api::EstadoRevision::Revisado {
                descargando: vec![],
                sin_castellano: vec![],
                rechazados: vec![],
            }),
            subs: Default::default(),
            pausado: false,
        }];
        pulsar(&mut app, KeyCode::Char('s'));
        let pantalla = pantalla(&mut app, 130, 40);
        if std::env::var("AW_VER").is_ok() {
            println!("{pantalla}");
        }
        assert!(pantalla.contains("Descargas automáticas"));
        assert!(pantalla.contains("bajados: 11-12"));
        assert!(pantalla.contains("auto: Erai-raws"));
        assert!(pantalla.contains("Ahora:"));
        assert!(pantalla.contains("Cambiar a:"));
        assert!(pantalla.contains("Intro cambiar · d quitar · otra tecla cancelar"));
    }

    fn seguido(media_id: u64, titulo: &str) -> Seguimiento {
        Seguimiento {
            media_id,
            titulo_anime: titulo.into(),
            consulta: titulo.into(),
            titulo_torrent: titulo.into(),
            temporada: None,
            grupo: "Erai-raws".into(),
            resolucion: Some("1080p".into()),
            desde_episodio: 3,
            descargados: vec![3, 4],
            revisado: Some(aw_comun::ahora() - 120),
            estado: Some(aw_comun::api::EstadoRevision::Error("algo falló".into())),
            subs: Default::default(),
            pausado: false,
        }
    }

    #[tokio::test]
    async fn gestionar_las_automaticas() {
        use aw_comun::api::MotivoFin;
        let mut app = app();
        app.seguimientos = vec![seguido(1, "Alfa"), seguido(2, "Beta"), seguido(3, "Gamma")];
        app.terminados = vec![Terminado {
            media_id: 9,
            titulo_anime: "Omega".into(),
            motivo: MotivoFin::Descargado,
            fecha: aw_comun::ahora() - 7200,
        }];
        // Sin anime buscado, «s» también la abre.
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(matches!(app.modo, Modo::Automaticas(_)));
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));

        pulsar(&mut app, KeyCode::Char('S'));
        pulsar(&mut app, KeyCode::Down);
        for (ancho, alto) in [(130, 40), (100, 30), (40, 10)] {
            let p = pantalla(&mut app, ancho, alto);
            if std::env::var("AW_VER").is_ok() {
                println!("{p}");
            }
            if ancho >= 100 {
                assert!(p.contains("› Beta"), "{p}");
                assert!(p.contains("Bajados: 3-4"));
                assert!(p.contains("Omega: ya están todos los episodios (hace 2 h)"));
                assert!(p.contains("revisar ya · d quitar"), "{p}");
            }
        }
        // Pausar y reanudar la elegida.
        pulsar(&mut app, KeyCode::Char('p'));
        assert!(app.seguimiento(2).unwrap().pausado);
        assert!(!app.seguimiento(1).unwrap().pausado);
        pulsar(&mut app, KeyCode::Char('p'));
        assert!(!app.seguimiento(2).unwrap().pausado);
        // Cambiar el episodio: lo que no es un número no se escribe, y vacío no se guarda.
        pulsar(&mut app, KeyCode::Char('e'));
        pulsar(&mut app, KeyCode::Char('x'));
        pulsar(&mut app, KeyCode::Backspace);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.seguimiento(2).unwrap().desde_episodio, 3);
        escribir(&mut app, "30");
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.seguimiento(2).unwrap().desde_episodio, 30);
        // Quitar pide confirmación; Esc la cancela sin cerrar.
        pulsar(&mut app, KeyCode::Char('d'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Automaticas(_)));
        pulsar(&mut app, KeyCode::Char('d'));
        assert!(app.seguimiento(2).is_some());
        // Si mientras tanto se quita sola, la confirmación no vale para otra.
        app.seguimientos_recibidos(vec![seguido(1, "Alfa"), seguido(3, "Gamma")], vec![]);
        pulsar(&mut app, KeyCode::Char('d'));
        assert_eq!(app.seguimientos.len(), 2);
        pulsar(&mut app, KeyCode::Char('d'));
        assert!(app.seguimiento(1).is_none());
        // «b» busca sus torrents aunque no esté en la lista.
        pulsar(&mut app, KeyCode::Char('b'));
        assert!(matches!(app.modo, Modo::Normal));
        assert_eq!(app.torrents.objetivo.as_ref().unwrap().media_id, 3);
        assert_eq!(app.torrents.consulta.trim(), "Gamma");
    }

    #[tokio::test]
    async fn lo_que_queda_por_revisar_se_mira_a_menudo() {
        let mut app = app();
        let minuto = Duration::from_secs(60);
        let pendiente = Seguimiento {
            revisado: None,
            estado: None,
            ..seguido(1, "Alfa")
        };
        let en_pausa = Seguimiento {
            pausado: true,
            ..pendiente.clone()
        };
        // ¿Se vuelve a mirar pronto, tras llegar así del servidor?
        let pronto = |app: &mut App, s: &Seguimiento| {
            app.proxima_biblioteca = Instant::now() + minuto;
            app.recibir(Mensaje::Biblioteca(Ok(Biblioteca {
                seguimientos: vec![s.clone()],
                ..biblioteca(vec![])
            })));
            app.proxima_biblioteca < Instant::now() + minuto / 2
        };
        assert!(pronto(&mut app, &pendiente));
        assert!(!pronto(&mut app, &en_pausa));
        assert!(!pronto(&mut app, &seguido(1, "Alfa")));
        // Al abrir la ventana, lo de ahora.
        assert!(!app.cargando_biblioteca);
        pulsar(&mut app, KeyCode::Char('S'));
        assert!(app.cargando_biblioteca);
        // Sin tenerlas a la vista no hay prisa.
        app.seccion = Seccion::Lista;
        assert!(!pronto(&mut app, &pendiente));
    }

    #[tokio::test]
    async fn avisa_de_las_que_se_quitan_solas() {
        let mut app = app();
        let fin = |media_id, titulo: &str| Terminado {
            media_id,
            titulo_anime: titulo.into(),
            motivo: aw_comun::api::MotivoFin::Completado,
            fecha: 0,
        };
        let terminados = vec![fin(1, "Alfa"), fin(2, "Beta"), fin(3, "Gamma")];
        let sigue = || vec![seguido(3, "Gamma")];
        // Al abrir no se avisa de las antiguas.
        app.seguimientos_recibidos(sigue(), terminados.clone());
        assert!(app.aviso.is_none());
        app.seguimientos = [vec![seguido(1, "Alfa"), seguido(2, "Beta")], sigue()].concat();
        app.seguimientos_recibidos(sigue(), terminados);
        for titulo in ["Alfa", "Beta"] {
            let aviso = app.aviso.take().unwrap().texto;
            let dice = format!("«{titulo}» terminada: la has completado");
            assert!(aviso.contains(&dice), "{aviso}");
            app.tick();
        }
        assert!(app.aviso.is_none());
    }

    #[tokio::test]
    async fn orden_por_fecha_y_menu() {
        let mut app = app();
        let rs = rss();
        app.nyaa_recibido(0, Ok(rs));
        // Por defecto, lo más nuevo primero.
        let fechas: Vec<i64> = app.torrents.resultados.iter().map(|r| r.fecha).collect();
        assert!(fechas.windows(2).all(|w| w[0] >= w[1]), "{fechas:?}");
        pulsar(&mut app, KeyCode::Down);
        let sel = app.torrents.seleccionado().unwrap().id;
        // «o» y elegir «semillas» (3): reordena y sigue seleccionado el mismo torrent.
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(matches!(app.modo, Modo::Orden(_)));
        pulsar(&mut app, KeyCode::Char('3'));
        assert_eq!(app.torrents.orden, OrdenTorrents::Semillas);
        let semillas: Vec<u32> = app.torrents.resultados.iter().map(|r| r.seeders).collect();
        assert!(semillas.windows(2).all(|w| w[0] >= w[1]), "{semillas:?}");
        assert_eq!(app.torrents.seleccionado().unwrap().id, sel);
    }

    fn viendo(id: u64, titulo: &str, progreso: u32) -> Entrada {
        let mut e = entrada(id, titulo);
        e.progreso = progreso;
        e.media.titulo.romaji = Some(titulo.into());
        e.media.episodios = Some(12);
        e
    }

    fn resultado(id: u64, titulo: &str, fecha: i64) -> Resultado {
        let mut r = rss().remove(0);
        r.id = id;
        r.titulo = titulo.into();
        r.fecha = fecha;
        r.analisis = aw_comun::nombre::analizar(titulo);
        r
    }

    #[tokio::test]
    async fn solo_en_nekobt() {
        let mut app = app();
        let dos = || {
            let r = |id, titulo| resultado(id, titulo, 900 - id as i64);
            vec![r(1, "[X] Uno - 01 [1080p]"), r(2, "[X] Dos - 01 [1080p]")]
        };
        app.nyaa_recibido(0, Ok(dos()));
        pulsar(&mut app, KeyCode::Down);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Lo último publicado · 2"), "{p}");
        assert!(p.contains("solo nekoBT"), "{p}");
        // Se vuelve a buscar en el momento, sin perder la fila.
        pulsar(&mut app, KeyCode::Char('f'));
        assert!(app.config_descargas.solo_nekobt && app.torrents.buscando);
        let n = app.torrents.peticion;
        assert!(n > 0);
        app.nyaa_recibido(n, Ok(dos()));
        assert_eq!(app.torrents.seleccionado().unwrap().id, 2);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Lo último en nekoBT · 2"), "{p}");
        assert!(p.contains("nekoBT y nyaa"), "{p}");
        // Si allí no hay nada, se dice cómo buscar en las dos.
        app.nyaa_recibido(n, Ok(vec![]));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Pulsa f para buscar también en nyaa"), "{p}");
        // Desde Opciones es lo mismo: al ir a Torrents se busca otra vez.
        assert_eq!(app.valor_opcion(Opcion::BuscarEn), "solo nekoBT");
        assert!(!app.torrents.falta_buscar());
        app.cambiar_opcion(Opcion::BuscarEn, 1);
        assert_eq!(app.valor_opcion(Opcion::BuscarEn), "nekoBT y nyaa");
        assert!(app.torrents.falta_buscar());
    }

    #[tokio::test]
    async fn resultados_de_nekobt() {
        let mut app = app();
        app.mi_lista.entradas = vec![viendo(7, "Sayonara Lara", 5)];
        // Con el título en inglés: se sabe que es el que estás viendo por el id.
        let mut r = resultado(1, "[X] Goodbye, Lara - 06 [1080p]", 900);
        r.fuente = Fuente::Nekobt;
        r.anilist = Some(7);
        r.comprobacion.subs = Subs::Castellano;
        r.comprobacion.confirmado = true;
        r.comprobacion.detalle = vec!["nekoBT: en, pt-br, es-419, es-es, ar".into()];
        let otro = resultado(2, "[X] Otra - 01 [1080p]", 950);
        app.nyaa_recibido(0, Ok(vec![r, otro]));
        assert_eq!(app.torrents.resultados[0].id, 1);
        assert!(app.anime_de_torrent(&app.torrents.resultados[0]).is_some());
        let pantalla = pantalla(&mut app, 130, 40);
        if std::env::var("AW_VER").is_ok() {
            println!("{pantalla}");
        }
        assert!(pantalla.contains("nekoBT") && pantalla.contains("según nekoBT"));
        assert!(pantalla.contains("nyaa"));
        assert!(pantalla.contains("✔ CAST  según nekoBT · español de España y latino"));
        assert!(!pantalla.contains("pt-br"));
    }

    #[tokio::test]
    async fn lo_que_estas_viendo_y_tus_grupos_primero() {
        let mut app = app();
        app.mi_lista.entradas = vec![
            viendo(1, "Sayonara Lara", 5),
            viendo(2, "Kusuriya no Hitorigoto 2nd Season", 3),
            Entrada {
                estado: Estado::Planning,
                ..viendo(3, "Otra Serie", 0)
            },
        ];
        app.config_descargas.grupos_preferidos = vec!["SubsPlease".into(), "Erai-raws".into()];
        app.nyaa_recibido(
            0,
            Ok(vec![
                resultado(10, "[ASW] Algo Nuevo - 01 [1080p]", 900),
                resultado(11, "[Erai-raws] Otra Serie - 03 [1080p]", 800),
                resultado(
                    12,
                    "[Erai-raws] Kusuriya no Hitorigoto S2 - 04 [1080p]",
                    700,
                ),
                resultado(13, "[SubsPlease] Kusuriya no Hitorigoto - 30 (1080p)", 650),
                resultado(14, "[SubsPlease] Algo Nuevo - 02 (1080p)", 600),
                resultado(15, "Sayonara.Lara.2026.S01E04.1080p.WEB", 500),
                resultado(16, "[X] Sayonara Lara Season 2 - 01", 400),
            ]),
        );
        let ids: Vec<u64> = app.torrents.resultados.iter().map(|r| r.id).collect();
        // Primero lo que estás viendo (12: S2 = «2nd Season»; 15: con cosas detrás del título),
        // por fecha; después SubsPlease, después Erai-raws y el resto, por fecha.
        // 13 no es de tu lista: «Kusuriya no Hitorigoto» sin temporada es la primera.
        // 16 tampoco: es otra temporada de Sayonara Lara.
        assert_eq!(ids, [12, 15, 13, 14, 11, 10, 16]);
        let r15 = app.torrents.resultados[1].clone();
        assert_eq!(app.anime_de_torrent(&r15).unwrap().media.id, 1);
        let r12 = app.torrents.resultados[0].clone();
        assert_eq!(app.grupo_preferido(&r12), Some(1));
    }

    #[tokio::test]
    async fn se_marca_lo_que_ya_esta() {
        let mut app = app();
        app.mi_lista.entradas = vec![viendo(7, "Sayonara Lara", 2)];
        let a = |ep: u32| super::super::pruebas::archivo_de(&format!("S/{ep}.mkv"), 7, ep);
        app.descargados = servidor::agrupar(&[a(1), a(2), a(3)], Default::default());
        let de = |id: u64, titulo: &str, hash: &str| {
            let mut r = resultado(id, titulo, 100 - id as i64);
            r.info_hash = hash.into();
            r
        };
        app.nyaa_recibido(
            0,
            Ok(vec![
                de(1, "[A] Sayonara Lara - 03 [1080p]", "a1"),
                de(2, "[A] Sayonara Lara - 04 [1080p]", "a2"),
                de(3, "[A] Sayonara Lara - 05 [1080p]", "A3"),
                de(4, "[A] Sayonara Lara - 06 [1080p]", "a4"),
                de(5, "[A] Sayonara Lara - 01 ~ 03 [1080p]", "a5"),
                de(6, "[A] Sayonara Lara - 01 ~ 04 [1080p]", "a6"),
                // Otra temporada: no se sabe que sea esa.
                de(7, "[A] Sayonara Lara S2 - 03 [1080p]", "a7"),
                // La temporada entera, y un especial.
                de(8, "[A] Sayonara Lara [BD 1080p]", "a8"),
                de(9, "[A] Sayonara Lara S00E03 [1080p]", "a9"),
            ]),
        );
        let baja = |hash, progreso| descarga(hash, progreso, "downloading");
        app.torrents.descargas = vec![baja("a3", 0.45), baja("a4", 1.0)];
        let ya = |app: &App, id: u64| {
            let mut rs = app.torrents.resultados.iter();
            app.ya_esta(rs.find(|r| r.id == id).unwrap())
        };
        assert_eq!(ya(&app, 1), Some(YaEsta::EnServidor));
        assert_eq!(ya(&app, 2), None);
        assert_eq!(ya(&app, 3), Some(YaEsta::Bajando(0.45)));
        assert_eq!(ya(&app, 4), Some(YaEsta::Bajado));
        assert_eq!(ya(&app, 5), Some(YaEsta::EnServidor));
        assert_eq!(ya(&app, 6), None);
        assert_eq!(ya(&app, 7), None);
        assert_eq!(ya(&app, 8), None);
        assert_eq!(ya(&app, 9), None);
        // De tres episodios: ya están todos.
        app.mi_lista.entradas[0].media.episodios = Some(3);
        app.calcular_de_mi_lista();
        assert_eq!(ya(&app, 8), Some(YaEsta::EnServidor));
        assert_eq!(ya(&app, 9), None);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("★ ✓ [A] Sayonara Lara - 03"), "{p}");
        assert!(p.contains("★ ⬇ 45% [A] Sayonara Lara - 05"), "{p}");
        assert!(p.contains("✓ ya lo tienes en el servidor"), "{p}");
        // Y en la ventana de descargarlo, que es donde se decide.
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Descargar(_)));
        let p = pantalla(&mut app, 120, 30);
        assert_eq!(p.matches("✓ ya lo tienes en el servidor").count(), 2, "{p}");
    }

    #[tokio::test]
    async fn sin_buscar_para_un_anime_se_usa_el_del_torrent() {
        let mut app = app();
        app.mi_lista.entradas = vec![viendo(7, "Sayonara Lara", 2)];
        let conocido = resultado(1, "[A] Sayonara Lara - 03 [1080p]", 10);
        let otro = resultado(2, "[A] Otra Serie - 01 [1080p]", 5);
        app.nyaa_recibido(0, Ok(vec![conocido, otro]));
        // Descargar: a la carpeta del anime, vinculado.
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Descargar(c) = &app.modo else {
            panic!("debería preguntar")
        };
        assert_eq!(c.objetivo.as_ref().map(|o| o.media_id), Some(7));
        assert_eq!(c.carpeta, "Sayonara Lara");
        pulsar(&mut app, KeyCode::Esc);
        // Y la descarga automática, también.
        pulsar(&mut app, KeyCode::Char('s'));
        let Modo::Seguir(c) = &app.modo else {
            panic!("debería preguntar")
        };
        let nuevo = c.nuevo.as_ref().unwrap();
        assert_eq!((nuevo.media_id, nuevo.desde_episodio), (7, 3));
        assert_eq!(nuevo.consulta, "Sayonara Lara");
        pulsar(&mut app, KeyCode::Esc);
        // Del que no se sabe, no: se dice qué hacer.
        pulsar(&mut app, KeyCode::Down);
        assert!(!app.se_puede_seguir());
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(matches!(app.modo, Modo::Normal));
        let aviso = &app.aviso.as_ref().unwrap().texto;
        assert!(aviso.contains("No se sabe de qué anime es"), "{aviso}");
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Descargar(c) = &app.modo else {
            panic!("debería preguntar")
        };
        assert!(c.objetivo.is_none());
    }

    #[tokio::test]
    async fn el_de_otra_temporada_va_a_su_anime() {
        let mut app = app();
        let segunda = Entrada {
            estado: Estado::Planning,
            ..viendo(8, "Sayonara Lara 2nd Season", 0)
        };
        app.mi_lista.entradas = vec![viendo(7, "Sayonara Lara", 2), segunda];
        app.torrents.objetivo = Some(Objetivo {
            media_id: 7,
            titulo: "Sayonara Lara".into(),
            episodio: Some(3),
        });
        app.torrents.consulta = Campo::new("sayonara lara");
        let resultados = || {
            vec![
                resultado(1, "[A] Sayonara Lara S2 - 03 [1080p]", 100),
                resultado(2, "[A] Sayonara Lara - 03 [1080p]", 1),
                resultado(3, "[A] Sayonara Lara S22 - 1122 [1080p]", 1),
            ]
        };
        app.nyaa_recibido(0, Ok(resultados()));
        // Lo que se busca es el 3 de la primera.
        assert_eq!(app.torrents.seleccionado().unwrap().id, 2);
        assert_eq!(app.duda_de(app.torrents.seleccionado().unwrap()), None);
        let elegir = |app: &mut App, id: u64| {
            let mut rs = app.torrents.resultados.iter();
            let pos = rs.position(|r| r.id == id);
            app.torrents.tabla.select(pos);
        };
        elegir(&mut app, 1);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("es de «Sayonara Lara 2nd Season»"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Descargar(c) = &app.modo else {
            panic!("debería preguntar")
        };
        assert_eq!(c.objetivo.as_ref().map(|o| o.media_id), Some(8));
        assert_eq!(c.carpeta, "Sayonara Lara 2nd Season");
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("⚠ No es «Sayonara Lara», el que buscabas"),
            "{p}"
        );
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Char('s'));
        let Modo::Seguir(c) = &app.modo else {
            panic!("debería preguntar")
        };
        let nuevo = c.nuevo.as_ref().unwrap();
        assert_eq!((nuevo.media_id, c.duda.clone()), (8, Some(Duda::EsDeOtro)));
        // Lo escrito era para buscar la primera.
        assert_eq!(nuevo.consulta, "Sayonara Lara");
        pulsar(&mut app, KeyCode::Esc);

        // Sin saber cuál es, se deja el que se buscaba y se avisa; menos en las larguísimas,
        // que en AniList van en una sola.
        app.mi_lista.entradas.pop();
        app.nyaa_recibido(0, Ok(resultados()));
        elegir(&mut app, 1);
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Descargar(c) = &app.modo else {
            panic!("debería preguntar")
        };
        assert_eq!(c.objetivo.as_ref().map(|o| o.media_id), Some(7));
        assert_eq!(c.duda, Some(Duda::Temporada(2)));
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("⚠ En su título pone temporada 2"), "{p}");
        pulsar(&mut app, KeyCode::Esc);
        elegir(&mut app, 3);
        assert_eq!(app.duda_de(app.torrents.seleccionado().unwrap()), None);
    }

    #[tokio::test]
    async fn ficha_del_anime_del_torrent() {
        let mut app = app();
        // En tu lista aunque no lo estés viendo.
        app.mi_lista.entradas = vec![Entrada {
            estado: Estado::Planning,
            ..viendo(5, "Sayonara Lara", 0)
        }];
        app.nyaa_recibido(
            0,
            Ok(vec![resultado(
                1,
                "[Erai-raws] Sayonara Lara - 03 [1080p]",
                1,
            )]),
        );
        pulsar(&mut app, KeyCode::Char('i'));
        assert_eq!(app.ficha().map(|f| f.media_id), Some(5));
        // La ficha es de Torrents: la Lista sigue sin ficha.
        app.seccion = Seccion::Lista;
        assert!(app.ficha().is_none());
        app.seccion = Seccion::Torrents;
        // Esc vuelve a los resultados (sin salir de la app).
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.ficha().is_none());
        assert!(!app.saliendo());
        // «e» corrige la búsqueda.
        pulsar(&mut app, KeyCode::Char('e'));
        assert!(app.buscando());
    }

    #[test]
    fn elige_el_resultado_de_anilist_con_ese_titulo() {
        let r = |id: u64, titulo: &str| aw_comun::anilist::ResultadoBusqueda {
            id,
            titulo: aw_comun::anilist::Titulo {
                preferido: titulo.into(),
                romaji: None,
                english: None,
                native: None,
            },
            synonyms: vec![],
            format: None,
            episodes: None,
            season_year: None,
            status: None,
            nota_media: None,
        };
        let rs = [r(1, "Dark Machine"), r(2, "Dark Machine the Animation")];
        assert_eq!(elegir_resultado("Dark Machine the Animation", &rs), Some(2));
        assert_eq!(elegir_resultado("Algo distinto", &rs), Some(1));
        assert_eq!(elegir_resultado("x", &[]), None);
    }

    #[tokio::test]
    async fn editar_grupos_preferidos() {
        let mut app = app();
        app.nyaa_recibido(
            0,
            Ok(vec![resultado(1, "[Erai-raws] Serie - 01 [1080p]", 1)]),
        );
        app.config_descargas.grupos_preferidos = vec!["SubsPlease".into()];
        pulsar(&mut app, KeyCode::Char('P'));
        assert!(matches!(app.modo, Modo::Grupos(_)));
        // «a» propone el grupo del torrent seleccionado.
        pulsar(&mut app, KeyCode::Char('a'));
        pulsar(&mut app, KeyCode::Enter);
        // Otro escrito a mano, luego subirlo al principio y quitar SubsPlease.
        pulsar(&mut app, KeyCode::Char('a'));
        escribir(&mut app, "ASW");
        pulsar(&mut app, KeyCode::Enter);
        app.evento(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        app.evento(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        let Modo::Grupos(ed) = &app.modo else {
            panic!()
        };
        assert_eq!(ed.grupos, ["ASW", "SubsPlease", "Erai-raws"]);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Char('d'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert_eq!(app.config_descargas.grupos_preferidos, ["ASW", "Erai-raws"]);
    }

    #[tokio::test]
    async fn buscar_para_un_anime_o_corregir() {
        let mut app = app();
        app.torrents.consulta = Campo::new("sayonara lara");
        app.torrents.consulta_objetivo = "sayonara lara".into();
        app.torrents.buscado = "sayonara lara".into();
        app.torrents.objetivo = Some(Objetivo {
            media_id: 1,
            titulo: "Sayonara Lara".into(),
            episodio: Some(3),
        });

        // «/» y escribir es otra búsqueda, ya no la de ese anime; Esc lo deja como estaba.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "q");
        assert_eq!(app.torrents.consulta, "q");
        assert!(app.torrents.objetivo.is_none());
        assert!(!app.saliendo());
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.buscando() && !app.torrents.buscando);
        assert_eq!(app.torrents.consulta, "sayonara lara");
        assert!(app.torrents.objetivo.is_some());

        // «e» corrige la que hay: sigue siendo la de ese anime.
        pulsar(&mut app, KeyCode::Char('e'));
        for _ in 0..4 {
            pulsar(&mut app, KeyCode::Left);
        }
        pulsar(&mut app, KeyCode::Backspace);
        assert_eq!(app.torrents.consulta, "sayonaralara");
        assert!(app.torrents.objetivo.is_some());
        // Se busca al aceptar, no con cada letra.
        assert!(!app.torrents.buscando);
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.torrents.buscando);
        assert_eq!(app.torrents.buscado, "sayonaralara");

        // Esc deja de buscar para el anime y, otra vez, vuelve a lo último publicado.
        app.torrents.buscando = false;
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.torrents.objetivo.is_none() && !app.torrents.buscando);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.torrents.lo_ultimo() && app.torrents.buscando);
    }

    #[tokio::test]
    async fn ctrl_j_k_mueven_mientras_se_escribe() {
        let mut app = app();
        app.torrents.resultados = rss();
        app.torrents.tabla.select(Some(0));
        pulsar(&mut app, KeyCode::Char('/'));
        pulsar_ctrl(&mut app, 'j');
        pulsar_ctrl(&mut app, 'j');
        pulsar_ctrl(&mut app, 'k');
        assert!(app.buscando());
        assert_eq!(app.torrents.tabla.selected(), Some(1));
        // No se ha escrito nada.
        assert!(app.torrents.consulta.is_empty());
    }
}

/// Con tu configuración, tu lista en caché y lo último de nyaa (solo lee):
/// `AW_VER=1 cargo test -p aw lo_ultimo_real -- --ignored --nocapture`
#[cfg(test)]
mod real {
    use super::super::pruebas::{pantalla, sesion};
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn lo_ultimo_real() {
        let config = Config::cargar().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(sesion(), config, tx, Picker::halfblocks()).con_datos_guardados();
        assert!(!app.mi_lista.entradas.is_empty(), "sin caché de la lista");
        app.seccion = Seccion::Torrents;
        app.tick_torrents(Instant::now());
        let fin = Instant::now() + Duration::from_secs(20);
        while app.torrents.resultados.is_empty() && Instant::now() < fin {
            if let Ok(Some(m)) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                app.recibir(m);
            }
        }
        println!(
            "{} resultados, {} de lo que estás viendo",
            app.torrents.resultados.len(),
            app.torrents.de_mi_lista.len()
        );
        for r in app.torrents.resultados.iter().take(12) {
            let marca = app
                .anime_de_torrent(r)
                .map(|e| format!("★ {} (vas por {})", e.media.titulo.preferido, e.progreso))
                .unwrap_or_default();
            println!(
                "{:<90} {marca}",
                r.titulo.chars().take(88).collect::<String>()
            );
        }
        println!("{}", pantalla(&mut app, 140, 30));
    }
}

/// Prueba contra un aw-servidor real (nyaa de verdad; solo lee las descargas de qBittorrent).
/// `AW_PRUEBA_URL=… AW_PRUEBA_TOKEN=… cargo test -p aw torrents -- --ignored --nocapture`
#[cfg(test)]
mod integracion {
    use super::super::pruebas::{pantalla, sesion};
    use super::*;
    use crate::config::ConfigServidor;

    #[tokio::test]
    #[ignore]
    async fn buscar_y_comprobar() {
        let url = std::env::var("AW_PRUEBA_URL").expect("falta AW_PRUEBA_URL");
        let token = std::env::var("AW_PRUEBA_TOKEN").expect("falta AW_PRUEBA_TOKEN");
        let config = Config {
            servidor: Some(ConfigServidor { url, token }),
            descargas: ConfigDescargas {
                grupos_preferidos: vec!["Erai-raws".into()],
                resolucion: Some("1080p".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(sesion(), config, tx, Picker::halfblocks());
        app.seccion = Seccion::Torrents;
        app.torrents.objetivo = Some(Objetivo {
            media_id: 177637,
            titulo: "Sayonara Lara".into(),
            episodio: Some(12),
        });
        app.torrents.consulta = Campo::new("sayonara lara");
        app.buscar_torrents();
        app.refrescar_descargas();
        // Recibir resultados, comprobaciones y descargas durante unos segundos.
        let fin = Instant::now() + Duration::from_secs(25);
        while Instant::now() < fin {
            let pendientes = app
                .torrents
                .comprobaciones
                .values()
                .any(|c| matches!(c, Carga::Cargando));
            if !app.torrents.resultados.is_empty()
                && !pendientes
                && !app.torrents.descargas.is_empty()
            {
                break;
            }
            if let Ok(Some(m)) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                app.recibir(m);
            }
        }
        assert!(
            !app.torrents.resultados.is_empty(),
            "{:?}",
            app.torrents.error
        );
        // El primero debe ser del episodio 12 y, con la página comprobada, en castellano.
        let primero = &app.torrents.resultados[0];
        println!(
            "primero: {} → {:?}",
            primero.titulo,
            app.torrents.comprobacion(primero)
        );
        assert!(app.torrents.tiene_episodio(primero));
        println!("{}", pantalla(&mut app, 140, 40));
    }
}
