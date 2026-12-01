//! Estado de la interfaz y manejo de teclas.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aw_comun::anilist::{self, Cambios, Cliente, Entrada, Estado};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::{ListState, TableState};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{self, Sesion};
use crate::lista;

/// Tiempo de espera antes de enviar un cambio, para agrupar pulsaciones seguidas de `+`.
const ESPERA_ENVIO: Duration = Duration::from_millis(1200);
/// Tiempo antes de reintentar un envío fallido.
const ESPERA_REINTENTO: Duration = Duration::from_secs(20);
/// Tiempo máximo esperando a que terminen los envíos al salir.
const ESPERA_SALIDA: Duration = Duration::from_secs(8);

pub enum Mensaje {
    Lista(Result<Vec<Entrada>, anilist::Error>),
    Guardado(u64, Cambios, Box<Result<Entrada, anilist::Error>>),
}

pub enum Modo {
    Normal,
    Filtro,
    Estado(ListState),
    Puntuacion(String),
    Ayuda,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Orden {
    Titulo,
    Actualizado,
    Puntuacion,
}

impl Orden {
    pub fn nombre(self) -> &'static str {
        match self {
            Orden::Titulo => "título",
            Orden::Actualizado => "actualizado",
            Orden::Puntuacion => "nota",
        }
    }
}

struct Pendiente {
    cambios: Cambios,
    enviar_en: Instant,
}

pub struct Aviso {
    pub texto: String,
    pub error: bool,
    hasta: Instant,
}

pub struct App {
    pub sesion: Sesion,
    cliente: Cliente,
    tx: UnboundedSender<Mensaje>,

    pub entradas: Vec<Entrada>,
    pub pestaña: usize,
    pub tabla: TableState,
    pub filtro: String,
    pub orden: Orden,
    pub modo: Modo,

    pendientes: HashMap<u64, Pendiente>,
    pub enviando: usize,
    pub cargando: bool,
    pub aviso: Option<Aviso>,

    saliendo: Option<Instant>,
    forzar_salida: bool,
}

impl App {
    pub fn new(sesion: Sesion, tx: UnboundedSender<Mensaje>) -> Self {
        let cliente = Cliente::new(Some(sesion.token.clone()));
        let entradas = config::cargar_cache_lista().unwrap_or_default();
        // Cambios que quedaron sin enviar en la sesión anterior: se envían enseguida.
        let pendientes = config::cargar_pendientes()
            .into_iter()
            .map(|(id, cambios)| {
                (
                    id,
                    Pendiente {
                        cambios,
                        enviar_en: Instant::now(),
                    },
                )
            })
            .collect();
        let mut app = Self {
            sesion,
            cliente,
            tx,
            entradas,
            pestaña: 0,
            tabla: TableState::default(),
            filtro: String::new(),
            orden: Orden::Titulo,
            modo: Modo::Normal,
            pendientes,
            enviando: 0,
            cargando: false,
            aviso: None,
            saliendo: None,
            forzar_salida: false,
        };
        app.aplicar_pendientes_locales();
        app.ajustar_seleccion();
        app
    }

    // ---------- consultas para la vista ----------

    pub fn estado_actual(&self) -> Estado {
        Estado::TODOS[self.pestaña]
    }

    pub fn cuenta(&self, estado: Estado) -> usize {
        self.entradas.iter().filter(|e| e.estado == estado).count()
    }

    /// Índices (en `entradas`) de lo que se ve en la pestaña actual, filtrado y ordenado.
    pub fn visibles(&self) -> Vec<usize> {
        let estado = self.estado_actual();
        let filtro = self.filtro.to_lowercase();
        let mut v: Vec<usize> = self
            .entradas
            .iter()
            .enumerate()
            .filter(|(_, e)| e.estado == estado)
            .filter(|(_, e)| filtro.is_empty() || lista::coincide(e, &filtro))
            .map(|(i, _)| i)
            .collect();
        let e = &self.entradas;
        match self.orden {
            Orden::Titulo => v.sort_by_cached_key(|&i| e[i].media.titulo.preferido.to_lowercase()),
            Orden::Actualizado => v.sort_by_key(|&i| std::cmp::Reverse(e[i].actualizado)),
            Orden::Puntuacion => v.sort_by(|&a, &b| {
                e[b].puntuacion.total_cmp(&e[a].puntuacion).then_with(|| {
                    e[a].media
                        .titulo
                        .preferido
                        .cmp(&e[b].media.titulo.preferido)
                })
            }),
        }
        v
    }

    pub fn seleccionada(&self) -> Option<&Entrada> {
        let i = *self.visibles().get(self.tabla.selected()?)?;
        self.entradas.get(i)
    }

    pub fn sin_guardar(&self, media_id: u64) -> bool {
        self.pendientes.contains_key(&media_id)
    }

    pub fn num_pendientes(&self) -> usize {
        self.pendientes.len()
    }

    pub fn saliendo(&self) -> bool {
        self.saliendo.is_some()
    }

    pub fn terminado(&self) -> bool {
        match self.saliendo {
            None => false,
            Some(desde) => {
                self.forzar_salida
                    || (self.pendientes.is_empty() && self.enviando == 0)
                    || desde.elapsed() > ESPERA_SALIDA
            }
        }
    }

    /// Guarda en disco lo que no se haya podido enviar. Devuelve cuántos cambios quedan.
    pub fn cerrar(&self) -> usize {
        let pendientes: HashMap<u64, Cambios> = self
            .pendientes
            .iter()
            .map(|(id, p)| (*id, p.cambios.clone()))
            .collect();
        if let Err(e) = config::guardar_pendientes(&pendientes) {
            eprintln!("No se pudieron guardar los cambios pendientes: {e:#}");
        }
        let _ = config::guardar_cache_lista(&self.entradas);
        pendientes.len()
    }

    // ---------- red ----------

    pub fn refrescar(&mut self) {
        if self.cargando {
            return;
        }
        self.cargando = true;
        let cliente = self.cliente.clone();
        let usuario = self.sesion.usuario_id;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(Mensaje::Lista(cliente.lista(usuario).await));
        });
    }

    fn enviar(&mut self, media_id: u64, cambios: Cambios) {
        self.enviando += 1;
        let cliente = self.cliente.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = cliente.guardar(media_id, &cambios).await;
            let _ = tx.send(Mensaje::Guardado(media_id, cambios, Box::new(r)));
        });
    }

    pub fn tick(&mut self) {
        let ahora = Instant::now();
        let listos: Vec<u64> = self
            .pendientes
            .iter()
            .filter(|(_, p)| self.saliendo.is_some() || p.enviar_en <= ahora)
            .map(|(id, _)| *id)
            .collect();
        for id in listos {
            if let Some(p) = self.pendientes.remove(&id) {
                self.enviar(id, p.cambios);
            }
        }
        if self.aviso.as_ref().is_some_and(|a| a.hasta <= ahora) {
            self.aviso = None;
        }
    }

    pub fn recibir(&mut self, msg: Mensaje) {
        match msg {
            Mensaje::Lista(Ok(entradas)) => {
                self.cargando = false;
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.entradas = entradas;
                self.aplicar_pendientes_locales();
                let _ = config::guardar_cache_lista(&self.entradas);
                self.reseleccionar(id_sel);
            }
            Mensaje::Lista(Err(e)) => {
                self.cargando = false;
                self.avisar_error(format!("No se pudo cargar la lista: {e}"));
            }
            Mensaje::Guardado(id, cambios, r) => match *r {
                Ok(entrada) => {
                    self.enviando -= 1;
                    // Si mientras tanto hubo más cambios locales, conservar la versión local.
                    if !self.pendientes.contains_key(&id) {
                        let id_sel = self.seleccionada().map(|e| e.media.id);
                        if let Some(e) = self.entradas.iter_mut().find(|e| e.media.id == id) {
                            *e = entrada;
                        }
                        self.reseleccionar(id_sel);
                    }
                }
                Err(e) => {
                    self.enviando -= 1;
                    let reintentable =
                        !matches!(e, anilist::Error::NoAutorizado | anilist::Error::Api(_));
                    if reintentable {
                        let espera = match e {
                            anilist::Error::Limite(s) => Duration::from_secs(s),
                            _ => ESPERA_REINTENTO,
                        };
                        let previos = self
                            .pendientes
                            .remove(&id)
                            .map(|p| p.cambios)
                            .unwrap_or_default();
                        self.pendientes.insert(
                            id,
                            Pendiente {
                                cambios: lista::combinar(cambios, previos),
                                enviar_en: Instant::now() + espera,
                            },
                        );
                        if self.saliendo.is_some() {
                            // No esperar al reintento: se guardará en disco.
                            self.forzar_salida = self.enviando == 0;
                        }
                        self.avisar_error(format!("No se pudo guardar ({e}); se reintentará"));
                    } else {
                        self.avisar_error(format!("AniList rechazó el cambio: {e}"));
                        self.refrescar();
                    }
                }
            },
        }
    }

    // ---------- cambios ----------

    /// Vuelve a aplicar los cambios no enviados sobre la lista recién descargada.
    fn aplicar_pendientes_locales(&mut self) {
        for e in &mut self.entradas {
            if let Some(p) = self.pendientes.get(&e.media.id) {
                if let Some(v) = p.cambios.progreso {
                    e.progreso = v;
                }
                if let Some(v) = p.cambios.estado {
                    e.estado = v;
                }
                if let Some(v) = p.cambios.puntuacion {
                    e.puntuacion = f64::from(v);
                }
            }
        }
    }

    fn encolar(&mut self, media_id: u64, cambios: Cambios) {
        let previos = self
            .pendientes
            .remove(&media_id)
            .map(|p| p.cambios)
            .unwrap_or_default();
        self.pendientes.insert(
            media_id,
            Pendiente {
                cambios: lista::combinar(previos, cambios),
                enviar_en: Instant::now() + ESPERA_ENVIO,
            },
        );
    }

    fn indice_seleccionado(&self) -> Option<usize> {
        self.visibles().get(self.tabla.selected()?).copied()
    }

    fn sumar_progreso(&mut self, delta: i64) {
        let Some(i) = self.indice_seleccionado() else {
            return;
        };
        let estado_antes = self.entradas[i].estado;
        let entrada = &mut self.entradas[i];
        let nuevo = i64::from(entrada.progreso) + delta;
        let Some(cambios) = lista::cambiar_progreso(entrada, nuevo) else {
            return;
        };
        let (id, titulo, estado) = (
            entrada.media.id,
            entrada.media.titulo.preferido.clone(),
            entrada.estado,
        );
        self.encolar(id, cambios);
        if estado != estado_antes {
            self.avisar(format!("«{titulo}» pasa a {}", estado.nombre()));
            self.ajustar_seleccion();
        }
    }

    fn cambiar_estado(&mut self, estado: Estado) {
        let Some(i) = self.indice_seleccionado() else {
            return;
        };
        let entrada = &mut self.entradas[i];
        if entrada.estado == estado {
            return;
        }
        entrada.estado = estado;
        let mut cambios = Cambios {
            estado: Some(estado),
            ..Default::default()
        };
        // Igual que en la web de AniList: completar pone el progreso al total.
        if estado == Estado::Completed
            && let Some(total) = entrada.media.episodios
        {
            entrada.progreso = total;
            cambios.progreso = Some(total);
        }
        let (id, titulo) = (entrada.media.id, entrada.media.titulo.preferido.clone());
        self.encolar(id, cambios);
        self.avisar(format!("«{titulo}» pasa a {}", estado.nombre()));
        self.ajustar_seleccion();
    }

    fn cambiar_puntuacion(&mut self, texto: &str) {
        let texto = texto.trim().replace(',', ".");
        let valor = match texto.parse::<f64>() {
            Ok(v) if (0.0..=10.0).contains(&v) => (v * 10.0).round() as u32,
            _ => {
                self.avisar_error("La nota debe ser un número entre 0 y 10".into());
                return;
            }
        };
        let Some(i) = self.indice_seleccionado() else {
            return;
        };
        let entrada = &mut self.entradas[i];
        entrada.puntuacion = f64::from(valor);
        let id = entrada.media.id;
        self.encolar(
            id,
            Cambios {
                puntuacion: Some(valor),
                ..Default::default()
            },
        );
    }

    // ---------- selección ----------

    fn ajustar_seleccion(&mut self) {
        let n = self.visibles().len();
        match (n, self.tabla.selected()) {
            (0, _) => self.tabla.select(None),
            (_, None) => self.tabla.select(Some(0)),
            (_, Some(s)) if s >= n => self.tabla.select(Some(n - 1)),
            _ => {}
        }
    }

    fn reseleccionar(&mut self, media_id: Option<u64>) {
        if let Some(id) = media_id {
            let pos = self
                .visibles()
                .iter()
                .position(|&i| self.entradas[i].media.id == id);
            if pos.is_some() {
                self.tabla.select(pos);
                return;
            }
        }
        self.ajustar_seleccion();
    }

    fn mover(&mut self, delta: isize) {
        let n = self.visibles().len();
        if n == 0 {
            return;
        }
        let actual = self.tabla.selected().unwrap_or(0) as isize;
        self.tabla
            .select(Some((actual + delta).clamp(0, n as isize - 1) as usize));
    }

    fn cambiar_pestaña(&mut self, p: usize) {
        self.pestaña = p % Estado::TODOS.len();
        *self.tabla.offset_mut() = 0;
        self.tabla.select(None);
        self.ajustar_seleccion();
    }

    // ---------- avisos ----------

    fn avisar(&mut self, texto: String) {
        self.aviso = Some(Aviso {
            texto,
            error: false,
            hasta: Instant::now() + Duration::from_secs(4),
        });
    }

    fn avisar_error(&mut self, texto: String) {
        self.aviso = Some(Aviso {
            texto,
            error: true,
            hasta: Instant::now() + Duration::from_secs(8),
        });
    }

    // ---------- teclado ----------

    pub fn evento(&mut self, ev: Event) {
        let Event::Key(tecla) = ev else { return };
        if tecla.kind != KeyEventKind::Press {
            return;
        }
        if tecla.code == KeyCode::Char('c') && tecla.modifiers.contains(KeyModifiers::CONTROL) {
            self.salir();
            if self
                .saliendo
                .is_some_and(|d| d.elapsed() > Duration::from_millis(300))
            {
                self.forzar_salida = true;
            }
            return;
        }
        match std::mem::replace(&mut self.modo, Modo::Normal) {
            Modo::Normal => self.tecla_normal(tecla),
            Modo::Ayuda => {} // cualquier tecla cierra la ayuda
            Modo::Filtro => self.tecla_filtro(tecla),
            Modo::Estado(estado) => self.tecla_estado(tecla, estado),
            Modo::Puntuacion(texto) => self.tecla_puntuacion(tecla, texto),
        }
    }

    fn salir(&mut self) {
        if self.saliendo.is_none() {
            self.saliendo = Some(Instant::now());
            if !self.pendientes.is_empty() || self.enviando > 0 {
                self.avisar("Guardando cambios en AniList…".into());
            }
        }
    }

    fn tecla_normal(&mut self, t: KeyEvent) {
        match t.code {
            KeyCode::Char('q') => self.salir(),
            KeyCode::Esc if !self.filtro.is_empty() => {
                self.filtro.clear();
                self.ajustar_seleccion();
            }
            KeyCode::Esc => self.salir(),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                self.cambiar_pestaña(self.pestaña + 1)
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => {
                self.cambiar_pestaña(self.pestaña + Estado::TODOS.len() - 1)
            }
            KeyCode::Char(c @ '1'..='6') => self.cambiar_pestaña(c as usize - '1' as usize),
            KeyCode::Down | KeyCode::Char('j') => self.mover(1),
            KeyCode::Up | KeyCode::Char('k') => self.mover(-1),
            KeyCode::PageDown => self.mover(10),
            KeyCode::PageUp => self.mover(-10),
            KeyCode::Home | KeyCode::Char('g') => self.mover(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => self.mover(isize::MAX / 2),
            KeyCode::Char('+') | KeyCode::Char('=') => self.sumar_progreso(1),
            KeyCode::Char('-') => self.sumar_progreso(-1),
            KeyCode::Char('e') => {
                if let Some(e) = self.seleccionada() {
                    let pos = Estado::TODOS.iter().position(|&s| s == e.estado);
                    self.modo = Modo::Estado(ListState::default().with_selected(pos));
                }
            }
            KeyCode::Char('s') => {
                if let Some(e) = self.seleccionada() {
                    let actual = lista::texto_puntuacion(e);
                    self.modo =
                        Modo::Puntuacion(if actual == "-" { String::new() } else { actual });
                }
            }
            KeyCode::Char('/') => self.modo = Modo::Filtro,
            KeyCode::Char('o') => {
                self.orden = match self.orden {
                    Orden::Titulo => Orden::Actualizado,
                    Orden::Actualizado => Orden::Puntuacion,
                    Orden::Puntuacion => Orden::Titulo,
                };
                self.avisar(format!("Ordenado por {}", self.orden.nombre()));
            }
            KeyCode::Char('r') => self.refrescar(),
            KeyCode::Char('a') => {
                if let Some(e) = self.seleccionada() {
                    let _ = std::process::Command::new("xdg-open")
                        .arg(&e.media.url)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                }
            }
            KeyCode::Char('?') => self.modo = Modo::Ayuda,
            _ => {}
        }
    }

    fn tecla_filtro(&mut self, t: KeyEvent) {
        match t.code {
            KeyCode::Enter => {}
            KeyCode::Esc => self.filtro.clear(),
            KeyCode::Backspace => {
                self.filtro.pop();
                self.modo = Modo::Filtro;
            }
            KeyCode::Char(c) => {
                self.filtro.push(c);
                self.modo = Modo::Filtro;
            }
            _ => self.modo = Modo::Filtro,
        }
        self.tabla.select(None);
        self.ajustar_seleccion();
    }

    fn tecla_estado(&mut self, t: KeyEvent, mut lista: ListState) {
        match t.code {
            KeyCode::Esc | KeyCode::Char('q') => {}
            KeyCode::Enter => {
                if let Some(i) = lista.selected() {
                    self.cambiar_estado(Estado::TODOS[i]);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                lista.select(Some(
                    (lista.selected().unwrap_or(0) + 1).min(Estado::TODOS.len() - 1),
                ));
                self.modo = Modo::Estado(lista);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                lista.select(Some(lista.selected().unwrap_or(0).saturating_sub(1)));
                self.modo = Modo::Estado(lista);
            }
            _ => self.modo = Modo::Estado(lista),
        }
    }

    fn tecla_puntuacion(&mut self, t: KeyEvent, mut texto: String) {
        match t.code {
            KeyCode::Esc => {}
            KeyCode::Enter => self.cambiar_puntuacion(&texto),
            KeyCode::Backspace => {
                texto.pop();
                self.modo = Modo::Puntuacion(texto);
            }
            KeyCode::Char(c) if (c.is_ascii_digit() || c == '.' || c == ',') && texto.len() < 4 => {
                texto.push(c);
                self.modo = Modo::Puntuacion(texto);
            }
            _ => self.modo = Modo::Puntuacion(texto),
        }
    }
}
