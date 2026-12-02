//! Sección «Biblioteca»: archivos del servidor y diálogo para vincularlos a un anime.

use aw_comun::api::{Alcance, Vincular};

use super::*;

/// Retraso entre la última tecla y la búsqueda en AniList.
const ESPERA_BUSQUEDA: Duration = Duration::from_millis(500);
/// Retraso antes de cargar la vista previa del candidato seleccionado.
const ESPERA_FICHA: Duration = Duration::from_millis(250);
/// Cada cuánto se recarga la biblioteca.
const INTERVALO_BIBLIOTECA: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VistaBiblioteca {
    SinIdentificar,
    Todos,
}

impl VistaBiblioteca {
    pub const TODAS: [VistaBiblioteca; 2] =
        [VistaBiblioteca::SinIdentificar, VistaBiblioteca::Todos];

    pub fn nombre(self) -> &'static str {
        match self {
            VistaBiblioteca::SinIdentificar => "Sin identificar",
            VistaBiblioteca::Todos => "Todos",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasoVinculo {
    /// Buscar y elegir el anime.
    Buscar,
    /// Elegir a qué archivos se aplica y el episodio.
    Alcance,
}

pub struct Candidato {
    /// None = ignorar el archivo.
    pub media_id: Option<u64>,
    pub titulo: String,
    pub detalle: String,
    pub en_lista: bool,
}

pub struct Vinculo {
    pub archivo: Archivo,
    pub paso: PasoVinculo,
    pub consulta: Campo,
    pub candidatos: Vec<Candidato>,
    pub lista: ListState,
    pub buscando: bool,
    pub error: Option<String>,
    pub alcance: ListState,
    /// Episodio de AniList que corresponde a este archivo (editable).
    pub episodio: String,
    remotos: Vec<ResultadoBusqueda>,
    peticion: u64,
    buscar_en: Option<Instant>,
    /// Ficha (portada, sinopsis…) que hay que pedir para la vista previa del candidato
    /// seleccionado; se espera un momento para no pedir todas al moverse rápido.
    ficha_en: Option<(u64, Instant)>,
}

impl Vinculo {
    pub fn elegido(&self) -> Option<&Candidato> {
        self.candidatos.get(self.lista.selected()?)
    }

    /// ¿Tiene sentido pedir el episodio? (hay episodio en el nombre y no se va a ignorar)
    pub fn pide_episodio(&self) -> bool {
        self.archivo.analisis.episodio.is_some()
            && self.elegido().is_some_and(|c| c.media_id.is_some())
    }
}

impl App {
    pub fn tiene_servidor(&self) -> bool {
        self.servidor.is_some()
    }

    /// Índices (en `archivos`) de la vista actual de la biblioteca.
    pub fn archivos_visibles(&self) -> Vec<usize> {
        let filtro = self.filtro_biblioteca.trim().to_lowercase();
        let filtro_norm = aw_comun::nombre::normalizar(&filtro);
        self.archivos
            .iter()
            .enumerate()
            .filter(|(_, a)| match self.vista_biblioteca {
                VistaBiblioteca::SinIdentificar => a.sin_identificar(),
                VistaBiblioteca::Todos => true,
            })
            .filter(|(_, a)| filtro.is_empty() || self.archivo_coincide(a, &filtro, &filtro_norm))
            .map(|(i, _)| i)
            .collect()
    }

    /// ¿Coincide el archivo con el filtro? Busca en la ruta, el título detectado, el anime
    /// vinculado y sus otros títulos (si está en tu lista). Tolera la puntuación
    /// («re zero» encuentra «ReːZero»).
    fn archivo_coincide(&self, a: &Archivo, filtro: &str, filtro_norm: &str) -> bool {
        let textos = [
            Some(a.ruta.as_str()),
            Some(a.analisis.titulo.as_str()),
            a.titulo_anime.as_deref(),
        ];
        let directo = textos.into_iter().flatten().any(|t| {
            let t = t.to_lowercase();
            t.contains(filtro)
                || (!filtro_norm.is_empty()
                    && aw_comun::nombre::normalizar(&t).contains(filtro_norm))
        });
        directo
            || a.media_id
                .and_then(|id| self.entrada(id))
                .is_some_and(|e| lista::coincide(e, filtro))
    }

    pub fn cuenta_biblioteca(&self, v: VistaBiblioteca) -> usize {
        match v {
            VistaBiblioteca::SinIdentificar => {
                self.archivos.iter().filter(|a| a.sin_identificar()).count()
            }
            VistaBiblioteca::Todos => self.archivos.len(),
        }
    }

    pub(super) fn archivo_seleccionado(&self) -> Option<&Archivo> {
        let i = *self
            .archivos_visibles()
            .get(self.tabla_biblioteca.selected()?)?;
        self.archivos.get(i)
    }

    pub(super) fn ajustar_seleccion_biblioteca(&mut self) {
        let n = self.archivos_visibles().len();
        match (n, self.tabla_biblioteca.selected()) {
            (0, _) => self.tabla_biblioteca.select(None),
            (_, None) => self.tabla_biblioteca.select(Some(0)),
            (_, Some(s)) if s >= n => self.tabla_biblioteca.select(Some(n - 1)),
            _ => {}
        }
    }

    // ---------- red ----------

    pub fn refrescar_biblioteca(&mut self) {
        let Some(servidor) = self.servidor.clone() else {
            self.proxima_biblioteca = Instant::now() + Duration::from_secs(3600 * 24 * 365);
            return;
        };
        if self.cargando_biblioteca {
            return;
        }
        self.cargando_biblioteca = true;
        self.proxima_biblioteca = Instant::now() + INTERVALO_BIBLIOTECA;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = servidor.biblioteca().await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Biblioteca(r));
        });
    }

    pub(super) fn biblioteca_recibida(&mut self, r: Result<Biblioteca, String>) {
        self.cargando_biblioteca = false;
        match r {
            Ok(b) => {
                let ruta_sel = self.archivo_seleccionado().map(|a| a.ruta.clone());
                self.descargados = servidor::agrupar(&b.archivos);
                self.archivos = b.archivos;
                self.emparejando = b.emparejando;
                self.ffprobe = b.ffprobe;
                self.seguimientos = b.seguimientos;
                self.estado_servidor = EstadoServidor::Conectado;
                self.avisar_sin_castellano();
                // Mientras el servidor busca en AniList, recargar más a menudo.
                if b.emparejando > 0 {
                    self.proxima_biblioteca = Instant::now() + Duration::from_secs(5);
                }
                let pos = ruta_sel.and_then(|r| {
                    self.archivos_visibles()
                        .iter()
                        .position(|&i| self.archivos[i].ruta == r)
                });
                if pos.is_some() {
                    self.tabla_biblioteca.select(pos);
                }
                self.ajustar_seleccion_biblioteca();
            }
            Err(e) => {
                self.estado_servidor = EstadoServidor::SinConexion(e);
                self.proxima_biblioteca = Instant::now() + Duration::from_secs(30);
            }
        }
    }

    /// Avisa si un episodio recién descargado ha resultado no tener castellano (según sus
    /// pistas reales). Solo de lo que se analiza mientras aw está abierto y es reciente.
    fn avisar_sin_castellano(&mut self) {
        use aw_comun::nyaa::Subs;
        let con_subs = self
            .archivos
            .iter()
            .filter(|a| a.subs.is_some())
            .map(|a| a.ruta.clone());
        let Some(mut vistos) = self.subs_vistos.take() else {
            // Primera carga: solo recordar lo que ya estaba analizado.
            self.subs_vistos = Some(con_subs.collect());
            return;
        };
        let hace_dos_dias = crate::lista::ahora() - 2 * 86400;
        let mut sin: Vec<String> = Vec::new();
        for a in &self.archivos {
            let Some(c) = &a.subs else { continue };
            if !vistos.insert(a.ruta.clone()) {
                continue;
            }
            if matches!(c.subs, Subs::No | Subs::Latino) && a.modificado > hace_dos_dias {
                let titulo = a
                    .media_id
                    .and_then(|id| self.entrada(id))
                    .map(|e| e.media.titulo.preferido.clone())
                    .or(a.titulo_anime.clone())
                    .unwrap_or_else(|| a.analisis.titulo.clone());
                let ep = a.episodio.map(|e| format!(" ep {e}")).unwrap_or_default();
                let que = if c.subs == Subs::Latino {
                    "solo latino"
                } else {
                    "sin español"
                };
                sin.push(format!("«{titulo}»{ep} ({que})"));
            }
        }
        self.subs_vistos = Some(vistos);
        match sin.as_slice() {
            [] => {}
            [uno] => self.avisar_error(format!("Ha llegado sin castellano: {uno}")),
            varios => self.avisar_error(format!(
                "Han llegado {} episodios sin castellano: {}…",
                varios.len(),
                varios[0]
            )),
        }
    }

    pub(super) fn vinculado(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.avisar("Vinculado".into());
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(format!("No se pudo vincular: {e}")),
        }
    }

    fn buscar_en_anilist(&mut self, v: &mut Vinculo) {
        v.buscar_en = None;
        let texto = v.consulta.trim().to_string();
        if texto.is_empty() {
            v.remotos.clear();
            v.buscando = false;
            return;
        }
        self.busquedas += 1;
        v.peticion = self.busquedas;
        v.buscando = true;
        // Búsqueda anónima: no necesita sesión y funciona aunque el token haya caducado.
        let (n, cliente, tx) = (v.peticion, Cliente::new(None), self.tx.clone());
        tokio::spawn(async move {
            let r = cliente.buscar(&texto, 10).await.map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Resultados(n, r));
        });
    }

    pub(super) fn resultados_recibidos(
        &mut self,
        n: u64,
        r: Result<Vec<ResultadoBusqueda>, String>,
    ) {
        let Modo::Vincular(v) = &mut self.modo else {
            return;
        };
        if v.peticion != n {
            return; // respuesta de una búsqueda anterior
        }
        v.buscando = false;
        match r {
            Ok(rs) => {
                v.remotos = rs;
                v.error = None;
            }
            Err(e) => v.error = Some(e),
        }
        let Modo::Vincular(mut v) = std::mem::replace(&mut self.modo, Modo::Normal) else {
            unreachable!()
        };
        self.reconstruir_candidatos(&mut v);
        self.modo = Modo::Vincular(v);
    }

    pub(super) fn tick_vincular(&mut self, ahora: Instant) {
        let lista =
            matches!(&self.modo, Modo::Vincular(v) if v.buscar_en.is_some_and(|t| t <= ahora));
        if lista {
            let Modo::Vincular(mut v) = std::mem::replace(&mut self.modo, Modo::Normal) else {
                unreachable!()
            };
            self.buscar_en_anilist(&mut v);
            self.modo = Modo::Vincular(v);
        }
        let ficha = match &mut self.modo {
            Modo::Vincular(v) => match v.ficha_en {
                Some((id, t)) if t <= ahora => {
                    v.ficha_en = None;
                    Some(id)
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(id) = ficha {
            self.pedir_ficha(id);
        }
    }

    /// Programa la carga de la vista previa del candidato seleccionado.
    fn previsualizar_candidato(v: &mut Vinculo) {
        v.ficha_en = v
            .elegido()
            .and_then(|c| c.media_id)
            .map(|id| (id, Instant::now() + ESPERA_FICHA));
    }

    /// Abre el archivo en mpv para ver de qué anime es (sin marcar nada como visto).
    fn ver_archivo(&mut self, archivo: &Archivo) {
        self.reproducir(archivo, 0, 0, archivo.nombre());
    }

    fn abrir_en_anilist(media_id: u64) {
        let _ = std::process::Command::new("xdg-open")
            .arg(format!("https://anilist.co/anime/{media_id}"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }

    /// Candidatos: coincidencias en tu lista, luego resultados de AniList y por último «ignorar».
    fn reconstruir_candidatos(&self, v: &mut Vinculo) {
        // Conservar la selección solo si era un anime (no «Ignorar», que siempre está).
        let elegido = v.elegido().and_then(|c| c.media_id);
        let mut c: Vec<Candidato> = Vec::new();
        let consulta = v.consulta.trim();
        if !consulta.is_empty() {
            for e in lista::buscar(&self.entradas, consulta).into_iter().take(6) {
                c.push(Candidato {
                    media_id: Some(e.media.id),
                    titulo: e.media.titulo.preferido.clone(),
                    detalle: format!(
                        "{} · {}",
                        crate::textos::formato(e.media.formato.as_deref().unwrap_or("")),
                        e.estado.nombre()
                    ),
                    en_lista: true,
                });
            }
        }
        for r in &v.remotos {
            if c.iter().any(|x| x.media_id == Some(r.id)) {
                continue;
            }
            let mut detalle =
                vec![crate::textos::formato(r.format.as_deref().unwrap_or("")).to_string()];
            if let Some(a) = r.season_year {
                detalle.push(a.to_string());
            }
            if let Some(n) = r.episodes {
                detalle.push(format!("{n} eps"));
            }
            c.push(Candidato {
                media_id: Some(r.id),
                titulo: r.titulo.preferido.clone(),
                detalle: detalle.join(" · "),
                en_lista: self.entrada(r.id).is_some(),
            });
        }
        c.push(Candidato {
            media_id: None,
            titulo: "Ignorar (no es un episodio: opening, extra…)".into(),
            detalle: String::new(),
            en_lista: false,
        });
        let pos = elegido
            .and_then(|id| c.iter().position(|x| x.media_id == Some(id)))
            .unwrap_or(0);
        v.candidatos = c;
        v.lista.select(Some(pos));
        Self::previsualizar_candidato(v);
    }

    fn abrir_vincular(&mut self) {
        if self.servidor.is_none() {
            return self.avisar_error("No hay servidor configurado".into());
        }
        let Some(archivo) = self.archivo_seleccionado().cloned() else {
            return;
        };
        let consulta = archivo.analisis.busqueda();
        let episodio = archivo
            .episodio
            .or(archivo.analisis.episodio)
            .map(|e| e.to_string())
            .unwrap_or_default();
        let mut v = Box::new(Vinculo {
            archivo,
            paso: PasoVinculo::Buscar,
            consulta: Campo::new(consulta),
            candidatos: Vec::new(),
            lista: ListState::default(),
            buscando: false,
            error: None,
            alcance: ListState::default().with_selected(Some(0)),
            episodio,
            remotos: Vec::new(),
            peticion: 0,
            buscar_en: None,
            ficha_en: None,
        });
        self.reconstruir_candidatos(&mut v);
        self.buscar_en_anilist(&mut v);
        self.modo = Modo::Vincular(v);
    }

    fn confirmar_vincular(&mut self, v: &Vinculo) {
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        let Some(c) = v.elegido() else { return };
        let alcance = Alcance::TODOS[v.alcance.selected().unwrap_or(0)];
        let desfase = match (
            v.pide_episodio(),
            v.archivo.analisis.episodio,
            v.episodio.parse::<i64>(),
        ) {
            (true, Some(en_nombre), Ok(destino)) if destino > 0 => {
                (destino - i64::from(en_nombre)) as i32
            }
            _ => 0,
        };
        let peticion = Vincular {
            ruta: v.archivo.ruta.clone(),
            alcance,
            media_id: c.media_id,
            titulo_anime: c.media_id.map(|_| c.titulo.clone()),
            desfase,
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = servidor
                .vincular(&peticion)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Vinculado(r));
        });
    }

    // ---------- teclado ----------

    pub(super) fn tecla_biblioteca(&mut self, t: KeyEvent) {
        let n = self.archivos_visibles().len();
        let sel = self.tabla_biblioteca.selected().unwrap_or(0);
        let mover = |d: isize| {
            if n == 0 {
                None
            } else {
                Some((sel as isize + d).clamp(0, n as isize - 1) as usize)
            }
        };
        match t.code {
            KeyCode::Esc if !self.filtro_biblioteca.is_empty() => {
                self.filtro_biblioteca.clear();
                self.ajustar_seleccion_biblioteca();
            }
            KeyCode::Char('q') | KeyCode::Esc => self.salir(),
            KeyCode::Char('/') => self.modo = Modo::Filtro,
            KeyCode::Char(' ') => self.alternar_marca(),
            KeyCode::Char('*') => self.alternar_marca_todos(),
            KeyCode::Char('d') | KeyCode::Delete => self.borrar_seleccion_biblioteca(),
            KeyCode::Char('D') => self.borrar_anime_de_archivo(),
            KeyCode::Char('o') => self.pedir_plan_organizar(),
            KeyCode::Right | KeyCode::Left | KeyCode::Char('l') | KeyCode::Char('h') => {
                self.vista_biblioteca = match self.vista_biblioteca {
                    VistaBiblioteca::SinIdentificar => VistaBiblioteca::Todos,
                    VistaBiblioteca::Todos => VistaBiblioteca::SinIdentificar,
                };
                self.tabla_biblioteca.select(None);
                *self.tabla_biblioteca.offset_mut() = 0;
                self.ajustar_seleccion_biblioteca();
            }
            KeyCode::Down | KeyCode::Char('j') => self.tabla_biblioteca.select(mover(1)),
            KeyCode::Up | KeyCode::Char('k') => self.tabla_biblioteca.select(mover(-1)),
            KeyCode::PageDown => self.tabla_biblioteca.select(mover(10)),
            KeyCode::PageUp => self.tabla_biblioteca.select(mover(-10)),
            KeyCode::Home | KeyCode::Char('g') => {
                self.tabla_biblioteca.select(mover(-(n as isize)))
            }
            KeyCode::End | KeyCode::Char('G') => self.tabla_biblioteca.select(mover(n as isize)),
            KeyCode::Enter | KeyCode::Char('v') => self.abrir_vincular(),
            KeyCode::Char('r') => self.refrescar_biblioteca(),
            KeyCode::Char('p') => {
                if let Some(a) = self.archivo_seleccionado().cloned() {
                    match (a.media_id, a.episodio) {
                        (Some(id), Some(ep)) => {
                            let titulo = self
                                .entrada(id)
                                .map(|e| e.media.titulo.preferido.clone())
                                .or(a.titulo_anime.clone())
                                .unwrap_or_else(|| a.nombre().to_string());
                            self.reproducir(&a, id, ep, &titulo);
                        }
                        _ => self.avisar_error("Vincula el archivo antes de reproducirlo".into()),
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn tecla_vincular(&mut self, t: KeyEvent, mut v: Box<Vinculo>) {
        // En los dos pasos: Ctrl+A abre el candidato en AniList, Ctrl+P abre el archivo en mpv.
        // El resto de combinaciones con Ctrl (Ctrl+W, Ctrl+U…) editan la búsqueda.
        if t.modifiers.contains(KeyModifiers::CONTROL) {
            match t.code {
                KeyCode::Char('a') => {
                    if let Some(id) = v.elegido().and_then(|c| c.media_id) {
                        Self::abrir_en_anilist(id);
                    }
                    self.modo = Modo::Vincular(v);
                    return;
                }
                KeyCode::Char('p') => {
                    let archivo = v.archivo.clone();
                    self.ver_archivo(&archivo);
                    self.modo = Modo::Vincular(v);
                    return;
                }
                _ => {}
            }
        }
        match v.paso {
            PasoVinculo::Buscar => match t.code {
                KeyCode::Esc => return,
                KeyCode::Enter => {
                    if v.elegido().is_some() {
                        v.paso = PasoVinculo::Alcance;
                    }
                }
                KeyCode::Down => {
                    let n = v.candidatos.len();
                    let i = v
                        .lista
                        .selected()
                        .map_or(0, |i| (i + 1).min(n.saturating_sub(1)));
                    v.lista.select(Some(i));
                    Self::previsualizar_candidato(&mut v);
                }
                KeyCode::Up => {
                    let i = v.lista.selected().unwrap_or(0).saturating_sub(1);
                    v.lista.select(Some(i));
                    Self::previsualizar_candidato(&mut v);
                }
                _ => {
                    if v.consulta.tecla(&t) == Edicion::Cambiado {
                        v.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                        self.reconstruir_candidatos(&mut v);
                    }
                }
            },
            PasoVinculo::Alcance => match t.code {
                KeyCode::Esc => v.paso = PasoVinculo::Buscar,
                KeyCode::Enter => {
                    self.confirmar_vincular(&v);
                    return;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let i = (v.alcance.selected().unwrap_or(0) + 1).min(Alcance::TODOS.len() - 1);
                    v.alcance.select(Some(i));
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    let i = v.alcance.selected().unwrap_or(0).saturating_sub(1);
                    v.alcance.select(Some(i));
                }
                KeyCode::Backspace => {
                    v.episodio.pop();
                }
                KeyCode::Char(c) if c.is_ascii_digit() && v.episodio.len() < 4 => {
                    v.episodio.push(c)
                }
                _ => {}
            },
        }
        self.modo = Modo::Vincular(v);
    }
}

/// Prueba de extremo a extremo contra un aw-servidor real y mpv (sin ventana).
/// `AW_PRUEBA_URL=http://127.0.0.1:18081 AW_PRUEBA_TOKEN=… cargo test -p aw -- --ignored`
#[cfg(test)]
mod integracion {
    use super::*;
    use crate::config::ConfigServidor;
    use aw_comun::anilist::{Media, Titulo};
    use crossterm::event::Event;
    use tokio::sync::mpsc::UnboundedReceiver;

    async fn siguiente(rx: &mut UnboundedReceiver<Mensaje>) -> Mensaje {
        tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("tiempo agotado esperando un mensaje")
            .unwrap()
    }

    fn pulsar(app: &mut App, codigo: KeyCode) {
        app.evento(Event::Key(codigo.into()));
    }

    #[tokio::test]
    #[ignore]
    async fn flujo_completo() {
        let url = std::env::var("AW_PRUEBA_URL").expect("falta AW_PRUEBA_URL");
        let token = std::env::var("AW_PRUEBA_TOKEN").expect("falta AW_PRUEBA_TOKEN");
        let mut config = Config {
            servidor: Some(ConfigServidor { url, token }),
            ..Default::default()
        };
        config.reproductor.argumentos = vec!["--vo=null".into(), "--ao=null".into()];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sesion = Sesion {
            token: "x".into(),
            usuario_id: 1,
            usuario: "prueba".into(),
        };
        let mut app = App::new(sesion, config, tx, Picker::halfblocks());
        app.entradas = vec![Entrada {
            id: 1,
            estado: Estado::Current,
            progreso: 2,
            puntuacion: 0.0,
            actualizado: 0,
            media: Media {
                id: 154587,
                titulo: Titulo {
                    preferido: "Sousou no Frieren".into(),
                    romaji: None,
                    english: None,
                    native: None,
                },
                episodios: Some(28),
                formato: Some("TV".into()),
                emision: Some("FINISHED".into()),
                proximo: None,
                url: String::new(),
                synonyms: vec![],
            },
        }];
        app.tabla.select(Some(0));

        // 1. Biblioteca
        app.refrescar_biblioteca();
        let m = siguiente(&mut rx).await;
        app.recibir(m);
        assert!(matches!(app.estado_servidor, EstadoServidor::Conectado));
        assert_eq!(app.texto_descargados(154587).as_deref(), Some("1-3"));
        assert!(app.siguiente_descargado(&app.entradas[0].clone()));

        // 2. Reproducir el ep 3 con mpv: al pasar el 85 % se marca como visto.
        app.reproducir_siguiente();
        assert_eq!(app.reproduciendo, Some((154587, 3)));
        loop {
            match siguiente(&mut rx).await {
                m @ Mensaje::Reproductor {
                    evento: reproductor::Evento::Cerrado,
                    ..
                } => {
                    app.recibir(m);
                    break;
                }
                Mensaje::Reproductor {
                    evento: reproductor::Evento::Error(e),
                    ..
                } => panic!("{e}"),
                m => app.recibir(m),
            }
        }
        assert_eq!(app.entradas[0].progreso, 3);
        assert_eq!(app.reproduciendo, None);
        assert!(
            app.sin_guardar(154587),
            "el cambio debe quedar pendiente de enviar"
        );

        // 3. Vincular un archivo sin identificar marcándolo como ignorado.
        app.seccion = Seccion::Biblioteca;
        let antes = app.cuenta_biblioteca(VistaBiblioteca::SinIdentificar);
        assert!(antes > 0, "debe haber algo sin identificar");
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Vincular(_)));
        let m = siguiente(&mut rx).await; // resultados de AniList
        app.recibir(m);
        if let Modo::Vincular(v) = &app.modo {
            assert!(v.candidatos.last().unwrap().media_id.is_none());
        }
        let dibujar = |app: &mut App| {
            let mut t =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
            t.draw(|f| crate::tui::vista::dibujar(f, app)).unwrap();
            println!("{}", t.backend());
        };
        // Corregir la búsqueda a mano, como haría el usuario.
        for _ in 0..40 {
            pulsar(&mut app, KeyCode::Backspace);
        }
        for c in "dandadan".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        tokio::time::sleep(ESPERA_BUSQUEDA + Duration::from_millis(100)).await;
        app.tick();
        // Puede llegar antes la respuesta (ya obsoleta) de la primera búsqueda: esperar a que
        // no quede ninguna búsqueda en curso.
        while matches!(&app.modo, Modo::Vincular(v) if v.buscando) {
            let m = siguiente(&mut rx).await;
            app.recibir(m);
        }
        if let Modo::Vincular(v) = &app.modo {
            assert!(
                v.candidatos.len() > 1,
                "debería haber resultados de AniList"
            );
        }
        dibujar(&mut app);
        // Bajar hasta «Ignorar», que siempre es la última opción.
        for _ in 0..20 {
            pulsar(&mut app, KeyCode::Down);
        }
        pulsar(&mut app, KeyCode::Enter); // → alcance
        dibujar(&mut app);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down); // «Solo este archivo»
        pulsar(&mut app, KeyCode::Enter); // vincular
        assert!(matches!(app.modo, Modo::Normal));
        let m = siguiente(&mut rx).await; // Vinculado
        app.recibir(m);
        let m = siguiente(&mut rx).await; // Biblioteca recargada
        app.recibir(m);
        assert_eq!(
            app.cuenta_biblioteca(VistaBiblioteca::SinIdentificar),
            antes - 1
        );

        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 24)).unwrap();
        app.vista_biblioteca = VistaBiblioteca::Todos;
        t.draw(|f| crate::tui::vista::dibujar(f, &mut app)).unwrap();
        println!("{}", t.backend());
    }
}
