//! Sección «Torrents»: búsqueda en nyaa con comprobación de subtítulos en español,
//! descarga en qBittorrent (a una carpeta por serie) y descargas en curso.

use aw_comun::api::{Descarga, PeticionDescarga, Seguimiento};
use aw_comun::nyaa::{Comprobacion, Resultado, Subs};

use super::*;
use crate::config::ConfigDescargas;
use crate::tui::campo::Campo;

/// Cuántos de los primeros resultados se comprueban automáticamente.
const COMPROBAR_AUTOMATICOS: usize = 8;
/// Espera antes de comprobar el resultado seleccionado al moverse por la lista.
const ESPERA_COMPROBAR: Duration = Duration::from_millis(300);
/// Cada cuánto se refrescan las descargas mientras se ve la sección.
const INTERVALO_DESCARGAS: Duration = Duration::from_secs(3);

/// Anime para el que se buscan torrents (al llegar desde la Lista o la ficha).
#[derive(Clone)]
pub struct Objetivo {
    pub media_id: u64,
    pub titulo: String,
    /// Episodio que se busca (el siguiente por ver).
    pub episodio: Option<u32>,
}

pub struct ConfirmarDescarga {
    pub resultado: Resultado,
    pub comprobacion: Comprobacion,
    pub carpeta: String,
    pub objetivo: Option<Objetivo>,
}

/// Orden de los resultados de nyaa (`o`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrdenTorrents {
    #[default]
    Fecha,
    Recomendado,
    Semillas,
    Tamaño,
}

impl OrdenTorrents {
    pub const TODOS: [OrdenTorrents; 4] = [
        OrdenTorrents::Fecha,
        OrdenTorrents::Recomendado,
        OrdenTorrents::Semillas,
        OrdenTorrents::Tamaño,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            OrdenTorrents::Fecha => "fecha",
            OrdenTorrents::Recomendado => "recomendado",
            OrdenTorrents::Semillas => "semillas",
            OrdenTorrents::Tamaño => "tamaño",
        }
    }

    pub fn descripcion(self) -> &'static str {
        match self {
            OrdenTorrents::Fecha => "lo más nuevo primero",
            OrdenTorrents::Recomendado => "tu episodio, castellano, tus grupos y resolución",
            OrdenTorrents::Semillas => "más semillas primero",
            OrdenTorrents::Tamaño => "más pequeño primero",
        }
    }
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
}

#[derive(Default)]
pub struct VistaTorrents {
    pub consulta: Campo,
    pub editando: bool,
    /// Búsqueda y objetivo de antes de empezar a escribir, para recuperarlos con Esc.
    anterior: Option<(Campo, Option<Objetivo>)>,
    pub resultados: Vec<Resultado>,
    pub tabla: TableState,
    pub buscando: bool,
    pub error: Option<String>,
    /// Comprobaciones de la página de cada torrent (por id de nyaa).
    pub comprobaciones: HashMap<u64, Carga<Option<Comprobacion>>>,
    pub objetivo: Option<Objetivo>,
    pub orden: OrdenTorrents,
    pub descargas: Vec<Descarga>,
    pub error_descargas: Option<String>,
    peticion: u64,
    comprobar_en: Option<(u64, Instant)>,
    proximas_descargas: Option<Instant>,
}

impl VistaTorrents {
    pub fn seleccionado(&self) -> Option<&Resultado> {
        self.resultados.get(self.tabla.selected()?)
    }

    /// Comprobación vigente de un resultado: la de su página si ya se hizo y dijo algo, y si
    /// no, la estimación por el título.
    pub fn comprobacion(&self, r: &Resultado) -> Comprobacion {
        match self.comprobaciones.get(&r.id) {
            Some(Carga::Lista(Some(c))) => c.clone(),
            _ => r.comprobacion.clone(),
        }
    }

    pub fn comprobando(&self, id: u64) -> bool {
        matches!(self.comprobaciones.get(&id), Some(Carga::Cargando))
    }

    /// ¿Contiene el resultado el episodio buscado (suelto o dentro de un lote)?
    pub fn tiene_episodio(&self, r: &Resultado) -> bool {
        let Some(ep) = self.objetivo.as_ref().and_then(|o| o.episodio) else {
            return false;
        };
        match (r.analisis.episodio, r.analisis.episodio_fin) {
            (Some(i), Some(f)) => (i..=f).contains(&ep),
            (Some(i), None) => i == ep,
            _ => false,
        }
    }

    /// Ordena al recibir los resultados: episodio buscado, subtítulos según el título
    /// (castellano primero), grupo y resolución preferidos, y semillas. Las comprobaciones
    /// que llegan después solo cambian la etiqueta, no la posición.
    /// Con `mantener`, sigue seleccionado el mismo torrent; si no, el primero.
    fn ordenar(&mut self, prefs: &ConfigDescargas, mantener: bool) {
        let sel = self.seleccionado().map(|r| r.id).filter(|_| mantener);
        let grupo = |r: &Resultado| {
            let g = r.analisis.grupo.as_deref().unwrap_or("").to_lowercase();
            prefs
                .grupos_preferidos
                .iter()
                .position(|p| p.to_lowercase() == g)
                .map_or(usize::MAX, |i| i)
        };
        let resolucion = |r: &Resultado| match (&prefs.resolucion, &r.analisis.resolucion) {
            (Some(p), Some(x)) => p.eq_ignore_ascii_case(x),
            _ => false,
        };
        use std::cmp::Reverse;
        let mut v = std::mem::take(&mut self.resultados);
        match self.orden {
            OrdenTorrents::Fecha => v.sort_by_key(|r| (Reverse(r.fecha), Reverse(r.seeders))),
            OrdenTorrents::Semillas => v.sort_by_key(|r| (Reverse(r.seeders), Reverse(r.fecha))),
            OrdenTorrents::Tamaño => v.sort_by_key(|r| (r.tamaño, Reverse(r.seeders))),
            OrdenTorrents::Recomendado => v.sort_by_cached_key(|r| {
                let c = &r.comprobacion;
                (
                    Reverse(self.tiene_episodio(r)),
                    Reverse(c.subs.puntos()),
                    Reverse(c.confirmado),
                    grupo(r),
                    Reverse(resolucion(r)),
                    Reverse(r.seeders),
                )
            }),
        }
        self.resultados = v;
        let pos = sel
            .and_then(|id| self.resultados.iter().position(|r| r.id == id))
            .or((!self.resultados.is_empty()).then_some(0));
        self.tabla.select(pos);
        if !mantener {
            *self.tabla.offset_mut() = 0;
        }
    }

    /// Empieza a escribir: con la búsqueda en blanco (y sin anime objetivo, porque se busca
    /// otra cosa) o editando la actual.
    pub fn empezar_a_escribir(&mut self, en_blanco: bool) {
        self.anterior = Some((self.consulta.clone(), self.objetivo.clone()));
        if en_blanco {
            self.consulta.clear();
            self.objetivo = None;
        }
        self.editando = true;
    }
}

impl App {
    /// Desde la Lista o la ficha: buscar torrents del siguiente episodio del anime.
    pub(super) fn buscar_torrents_de(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error("Este anime no está en tu lista".into());
        };
        let e = &self.entradas[i];
        // En nyaa casi todo usa el título en romaji.
        let consulta = e
            .media
            .titulo
            .romaji
            .clone()
            .unwrap_or_else(|| e.media.titulo.preferido.clone());
        let episodio = match e.media.episodios {
            Some(total) if e.progreso >= total => None,
            _ => Some(e.progreso + 1),
        };
        self.torrents.objetivo = Some(Objetivo {
            media_id: e.media.id,
            titulo: e.media.titulo.preferido.clone(),
            episodio,
        });
        self.torrents.consulta = Campo::new(consulta);
        self.torrents.editando = false;
        self.torrents.anterior = None;
        self.seccion = Seccion::Torrents;
        self.buscar_torrents();
    }

    pub(super) fn buscar_torrents(&mut self) {
        let Some(servidor) = self.servidor.clone() else {
            return self.avisar_error("No hay servidor configurado".into());
        };
        let consulta = self.torrents.consulta.trim().to_string();
        if consulta.is_empty() {
            return;
        }
        self.busquedas += 1;
        let n = self.busquedas;
        self.torrents.peticion = n;
        self.torrents.buscando = true;
        self.torrents.error = None;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = servidor
                .nyaa_buscar(&consulta)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Nyaa(n, r));
        });
    }

    pub(super) fn nyaa_recibido(&mut self, n: u64, r: Result<Vec<Resultado>, String>) {
        if n != self.torrents.peticion {
            return;
        }
        self.torrents.buscando = false;
        match r {
            Ok(rs) => {
                self.torrents.resultados = rs;
                let prefs = self.config_descargas.clone();
                self.torrents.ordenar(&prefs, false);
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

    pub(super) fn comprobar_torrent(&mut self, id: u64) {
        if self.torrents.comprobaciones.contains_key(&id) {
            return;
        }
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        self.torrents.comprobaciones.insert(id, Carga::Cargando);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = servidor
                .nyaa_comprobar(id)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Comprobado(id, r));
        });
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
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        self.torrents.proximas_descargas = Some(Instant::now() + INTERVALO_DESCARGAS);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = servidor.descargas().await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Descargas(r));
        });
    }

    pub(super) fn descargas_recibidas(&mut self, r: Result<Vec<Descarga>, String>) {
        match r {
            Ok(d) => {
                self.torrents.descargas = d;
                self.torrents.error_descargas = None;
            }
            Err(e) => self.torrents.error_descargas = Some(e),
        }
    }

    pub(super) fn tick_torrents(&mut self, ahora: Instant) {
        if let Some((id, t)) = self.torrents.comprobar_en
            && t <= ahora
        {
            self.torrents.comprobar_en = None;
            self.comprobar_torrent(id);
        }
        // Las descargas solo se refrescan mientras se ve la sección.
        if self.seccion == Seccion::Torrents
            && self.torrents.proximas_descargas.is_none_or(|t| t <= ahora)
        {
            self.refrescar_descargas();
        }
    }

    fn mover_torrents(&mut self, delta: isize) {
        let n = self.torrents.resultados.len();
        if n == 0 {
            return;
        }
        let actual = self.torrents.tabla.selected().unwrap_or(0) as isize;
        let nuevo = (actual + delta).clamp(0, n as isize - 1) as usize;
        self.torrents.tabla.select(Some(nuevo));
        let id = self.torrents.resultados[nuevo].id;
        self.torrents.comprobar_en = Some((id, Instant::now() + ESPERA_COMPROBAR));
    }

    fn preparar_descarga(&mut self) {
        let Some(r) = self.torrents.seleccionado().cloned() else {
            return;
        };
        // Si aún no se ha mirado su página, comprobarlo ya (el diálogo se actualiza al llegar).
        self.torrents.comprobar_en = None;
        self.comprobar_torrent(r.id);
        let comprobacion = self.torrents.comprobacion(&r);
        let objetivo = self.torrents.objetivo.clone();
        // Carpeta de la serie: el título del anime en AniList, o el del torrent.
        let carpeta = objetivo
            .as_ref()
            .map(|o| o.titulo.clone())
            .unwrap_or_else(|| r.analisis.titulo.clone());
        self.modo = Modo::Descargar(Box::new(ConfirmarDescarga {
            resultado: r,
            comprobacion,
            carpeta,
            objetivo,
        }));
    }

    /// `s`: activar, cambiar o quitar la descarga automática del anime buscado, con el grupo
    /// y la resolución del torrent seleccionado.
    fn preparar_seguir(&mut self) {
        let Some(o) = self.torrents.objetivo.clone() else {
            return self.avisar_error(
                "Para la descarga automática, busca el anime desde la Lista o la ficha (b)".into(),
            );
        };
        let actual = self.seguimiento(o.media_id).cloned();
        let r = self.torrents.seleccionado().cloned();
        if let Some(r) = &r {
            self.comprobar_torrent(r.id);
        }
        let comprobacion = r.as_ref().map(|r| self.torrents.comprobacion(r));
        let (nuevo, motivo) = match &r {
            None => (
                None,
                Some("No hay ningún torrent seleccionado.".to_string()),
            ),
            Some(r) => match nuevo_seguimiento(&o, r, self.torrents.consulta.trim()) {
                Ok(s) => (Some(s), None),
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
        }));
    }

    pub(super) fn tecla_seguir(&mut self, t: KeyEvent, c: ConfirmarSeguir) {
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        let tx = self.tx.clone();
        match (t.code, c.nuevo, c.actual) {
            (KeyCode::Enter, Some(s), _) => {
                let aviso = format!(
                    "Descarga automática de «{}» ({}) desde el ep {}",
                    s.titulo_anime, s.grupo, s.desde_episodio
                );
                // Se ve ya; el estado real llega con la siguiente recarga de la biblioteca.
                self.seguimientos.retain(|x| x.media_id != s.media_id);
                self.seguimientos.push(s.clone());
                tokio::spawn(async move {
                    let r = servidor.seguir(&s).await.map(|_| aviso);
                    let _ = tx.send(Mensaje::Seguido(r.map_err(|e| format!("{e:#}"))));
                });
            }
            (KeyCode::Char('d'), _, Some(s)) => {
                self.seguimientos.retain(|x| x.media_id != s.media_id);
                let aviso = format!("Descarga automática de «{}» desactivada", s.titulo_anime);
                tokio::spawn(async move {
                    let r = servidor.dejar_de_seguir(s.media_id).await.map(|_| aviso);
                    let _ = tx.send(Mensaje::Seguido(r.map_err(|e| format!("{e:#}"))));
                });
            }
            _ => {}
        }
    }

    pub(super) fn seguido_recibido(&mut self, r: Result<String, String>) {
        match r {
            Ok(aviso) => self.avisar(aviso),
            Err(e) => self.avisar_error(format!("No se pudo cambiar la descarga automática: {e}")),
        }
        self.refrescar_biblioteca();
    }

    pub(super) fn tecla_orden_torrents(&mut self, t: KeyEvent, mut lista: ListState) {
        match tecla_menu(t, &mut lista, OrdenTorrents::TODOS.len()) {
            Menu::Abierto => self.modo = Modo::OrdenTorrents(lista),
            Menu::Elegido(i) => {
                self.torrents.orden = OrdenTorrents::TODOS[i];
                let prefs = self.config_descargas.clone();
                self.torrents.ordenar(&prefs, true);
            }
            Menu::Cancelado => {}
        }
    }

    pub(super) fn tecla_descargar(&mut self, t: KeyEvent, c: ConfirmarDescarga) {
        if !matches!(
            t.code,
            KeyCode::Enter | KeyCode::Char('s') | KeyCode::Char('S')
        ) {
            return;
        }
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        let peticion = PeticionDescarga {
            url_torrent: c.resultado.url_torrent.clone(),
            carpeta: Some(c.carpeta.clone()),
            media_id: c.objetivo.as_ref().map(|o| o.media_id),
            titulo_anime: c.objetivo.as_ref().map(|o| o.titulo.clone()),
        };
        let tx = self.tx.clone();
        self.avisar("Enviando a qBittorrent…".into());
        tokio::spawn(async move {
            let r = servidor
                .descargar(&peticion)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Descargado(r));
        });
    }

    pub(super) fn descargado_recibido(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.avisar("Descarga añadida a qBittorrent".into());
                self.refrescar_descargas();
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(format!("No se pudo descargar: {e}")),
        }
    }

    pub(super) fn tecla_torrents(&mut self, t: KeyEvent) {
        if self.torrents.editando {
            match t.code {
                KeyCode::Enter => {
                    self.torrents.editando = false;
                    self.torrents.anterior = None;
                    self.buscar_torrents();
                }
                KeyCode::Esc => {
                    // Dejar la búsqueda como estaba.
                    self.torrents.editando = false;
                    if let Some((consulta, objetivo)) = self.torrents.anterior.take() {
                        self.torrents.consulta = consulta;
                        self.torrents.objetivo = objetivo;
                    }
                }
                _ => {
                    self.torrents.consulta.tecla(&t);
                }
            }
            return;
        }
        match t.code {
            KeyCode::Char('q') => self.salir(),
            KeyCode::Esc if self.torrents.objetivo.is_some() => self.torrents.objetivo = None,
            KeyCode::Esc => self.salir(),
            KeyCode::Char('/') => self.torrents.empezar_a_escribir(true),
            KeyCode::Char('e') | KeyCode::Char('i') => self.torrents.empezar_a_escribir(false),
            KeyCode::Down | KeyCode::Char('j') => self.mover_torrents(1),
            KeyCode::Up | KeyCode::Char('k') => self.mover_torrents(-1),
            KeyCode::PageDown => self.mover_torrents(10),
            KeyCode::PageUp => self.mover_torrents(-10),
            KeyCode::Home | KeyCode::Char('g') => self.mover_torrents(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => self.mover_torrents(isize::MAX / 2),
            KeyCode::Enter | KeyCode::Char('d') => self.preparar_descarga(),
            KeyCode::Char('c') => {
                if let Some(id) = self.torrents.seleccionado().map(|r| r.id) {
                    // Volver a comprobar (p. ej. si falló).
                    self.torrents.comprobaciones.remove(&id);
                    self.comprobar_torrent(id);
                }
            }
            KeyCode::Char('a') => {
                if let Some(url) = self.torrents.seleccionado().map(|r| r.url_vista()) {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(url)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
            }
            KeyCode::Char('r') => self.buscar_torrents(),
            KeyCode::Char('s') => self.preparar_seguir(),
            KeyCode::Char('o') => {
                let pos = OrdenTorrents::TODOS
                    .iter()
                    .position(|&o| o == self.torrents.orden);
                self.modo = Modo::OrdenTorrents(ListState::default().with_selected(pos));
            }
            _ => {}
        }
    }
}

/// Descarga automática con el grupo y la resolución del torrent `r`, desde su episodio (o el
/// siguiente al lote) y nunca antes del siguiente que te toca ver.
fn nuevo_seguimiento(o: &Objetivo, r: &Resultado, consulta: &str) -> Result<Seguimiento, String> {
    let a = &r.analisis;
    let grupo = a
        .grupo
        .clone()
        .ok_or("El torrent no indica el grupo que lo publica.")?;
    let ep = a
        .episodio
        .ok_or("No se sabe qué episodio es este torrent: elige uno de un episodio.")?;
    let desde = match a.episodio_fin {
        Some(fin) if fin > ep => fin + 1,
        _ => ep,
    };
    Ok(Seguimiento {
        media_id: o.media_id,
        titulo_anime: o.titulo.clone(),
        consulta: if consulta.is_empty() {
            a.titulo.clone()
        } else {
            consulta.to_string()
        },
        titulo_torrent: a.titulo.clone(),
        grupo,
        resolucion: a.resolucion.clone(),
        desde_episodio: desde.max(o.episodio.unwrap_or(0)),
        descargados: vec![],
        revisado: None,
        estado: None,
    })
}

/// Etiqueta corta de subtítulos para la tabla y su color.
pub fn etiqueta_subs(c: &Comprobacion) -> (&'static str, ratatui::style::Color) {
    use ratatui::style::Color;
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
    use super::*;

    fn app() -> App {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let mut app = App::new(sesion, Config::default(), tx, Picker::halfblocks());
        app.seccion = Seccion::Torrents;
        app
    }

    fn pulsar(app: &mut App, codigo: KeyCode) {
        app.evento(Event::Key(codigo.into()));
    }

    fn ids(app: &App) -> Vec<u64> {
        app.torrents.resultados.iter().map(|r| r.id).collect()
    }

    #[test]
    fn las_comprobaciones_no_mueven_los_resultados() {
        let mut app = app();
        let rs = aw_comun::nyaa::parsear_rss(include_str!(
            "../../../../aw-comun/tests/datos/nyaa_rss.xml"
        ));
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
            })),
        );
        assert_eq!(ids(&app), antes);
        assert_eq!(app.torrents.tabla.selected(), Some(1));
        let r = app.torrents.resultados.last().unwrap().clone();
        assert_eq!(app.torrents.comprobacion(&r).subs, Subs::Castellano);
    }

    #[test]
    fn desde_que_episodio_se_sigue() {
        let o = Objetivo {
            media_id: 7,
            titulo: "Sayonara Lara".into(),
            episodio: Some(4),
        };
        let r = |t: &str| {
            let mut v = aw_comun::nyaa::parsear_rss(include_str!(
                "../../../../aw-comun/tests/datos/nyaa_rss.xml"
            ));
            let mut r = v.remove(0);
            r.analisis = aw_comun::nombre::analizar(t);
            r
        };
        // Del torrent seleccionado (si va por delante de lo que te toca ver).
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
        // Nunca antes del siguiente que te toca: no volver a bajar lo ya visto y borrado.
        let s =
            nuevo_seguimiento(&o, &r("[Erai-raws] Sayonara Lara - 01 [1080p]"), "lara").unwrap();
        assert_eq!((s.desde_episodio, s.consulta.as_str()), (4, "lara"));
        // Un lote: desde el siguiente al último.
        let s =
            nuevo_seguimiento(&o, &r("[Erai-raws] Sayonara Lara - 01 ~ 08 [1080p]"), "").unwrap();
        assert_eq!(s.desde_episodio, 9);
        assert!(nuevo_seguimiento(&o, &r("Sayonara Lara - 05"), "").is_err());
    }

    #[test]
    fn dialogo_de_descarga_automatica() {
        let mut app = app();
        let rs = aw_comun::nyaa::parsear_rss(include_str!(
            "../../../../aw-comun/tests/datos/nyaa_rss.xml"
        ));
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
        // Sin servidor configurado, cualquier tecla lo cierra sin hacer nada.
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.seguimientos.is_empty());
    }

    #[tokio::test]
    async fn se_ve_el_panel_y_el_dialogo() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let config = Config {
            servidor: Some(crate::config::ConfigServidor {
                url: "http://127.0.0.1:1".into(),
                token: "x".into(),
            }),
            ..Default::default()
        };
        let mut app = App::new(sesion, config, tx, Picker::halfblocks());
        app.seccion = Seccion::Torrents;
        let rs = aw_comun::nyaa::parsear_rss(include_str!(
            "../../../../aw-comun/tests/datos/nyaa_rss.xml"
        ));
        app.nyaa_recibido(0, Ok(rs));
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
            grupo: "Erai-raws".into(),
            resolucion: Some("1080p".into()),
            desde_episodio: 11,
            descargados: vec![11, 12],
            revisado: Some(crate::lista::ahora() - 120),
            estado: Some("al día".into()),
        }];
        pulsar(&mut app, KeyCode::Char('s'));
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 40)).unwrap();
        t.draw(|f| crate::tui::vista::dibujar(f, &mut app)).unwrap();
        let pantalla = format!("{}", t.backend());
        if std::env::var("AW_VER").is_ok() {
            println!("{pantalla}");
        }
        assert!(pantalla.contains("Descargas automáticas"));
        assert!(pantalla.contains("bajados: 11-12"));
        assert!(pantalla.contains("auto: Erai-raws"));
        assert!(pantalla.contains("Ahora:"));
        assert!(pantalla.contains("Cambiar a:"));
        assert!(pantalla.contains("Intro cambiar · d desactivar"));
    }

    #[test]
    fn orden_por_fecha_y_menu() {
        let mut app = app();
        let rs = aw_comun::nyaa::parsear_rss(include_str!(
            "../../../../aw-comun/tests/datos/nyaa_rss.xml"
        ));
        app.nyaa_recibido(0, Ok(rs));
        // Por defecto, lo más nuevo primero.
        let fechas: Vec<i64> = app.torrents.resultados.iter().map(|r| r.fecha).collect();
        assert!(fechas.windows(2).all(|w| w[0] >= w[1]), "{fechas:?}");
        pulsar(&mut app, KeyCode::Down);
        let sel = app.torrents.seleccionado().unwrap().id;
        // «o» y elegir «semillas» (3): reordena y sigue seleccionado el mismo torrent.
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(matches!(app.modo, Modo::OrdenTorrents(_)));
        pulsar(&mut app, KeyCode::Char('3'));
        assert_eq!(app.torrents.orden, OrdenTorrents::Semillas);
        let semillas: Vec<u32> = app.torrents.resultados.iter().map(|r| r.seeders).collect();
        assert!(semillas.windows(2).all(|w| w[0] >= w[1]), "{semillas:?}");
        assert_eq!(app.torrents.seleccionado().unwrap().id, sel);
    }

    #[test]
    fn busqueda_nueva_y_editar() {
        let mut app = app();
        app.torrents.consulta = Campo::new("sayonara lara");
        app.torrents.objetivo = Some(Objetivo {
            media_id: 1,
            titulo: "Sayonara Lara".into(),
            episodio: Some(3),
        });

        // «/» empieza en blanco y sin objetivo; Esc lo deja todo como estaba.
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(app.torrents.editando);
        assert!(app.torrents.consulta.is_empty());
        assert!(app.torrents.objetivo.is_none());
        pulsar(&mut app, KeyCode::Char('q')); // es texto, no salir
        assert!(!app.saliendo());
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.torrents.editando);
        assert_eq!(app.torrents.consulta, "sayonara lara");
        assert!(app.torrents.objetivo.is_some());

        // «e» edita la búsqueda actual en cualquier posición.
        pulsar(&mut app, KeyCode::Char('e'));
        assert!(app.torrents.editando);
        for _ in 0..4 {
            pulsar(&mut app, KeyCode::Left);
        }
        pulsar(&mut app, KeyCode::Backspace);
        assert_eq!(app.torrents.consulta, "sayonaralara");
        assert!(app.torrents.objetivo.is_some());
    }
}

/// Prueba contra un aw-servidor real (nyaa de verdad; solo lee las descargas de qBittorrent).
/// `AW_PRUEBA_URL=… AW_PRUEBA_TOKEN=… cargo test -p aw torrents -- --ignored --nocapture`
#[cfg(test)]
mod integracion {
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
            },
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let mut app = App::new(sesion, config, tx, Picker::halfblocks());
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
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
        t.draw(|f| crate::tui::vista::dibujar(f, &mut app)).unwrap();
        println!("{}", t.backend());
    }
}
