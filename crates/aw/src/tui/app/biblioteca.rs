//! Sección «Biblioteca»: archivos del servidor y diálogo para vincularlos a un anime.

use aw_comun::api::{Alcance, Vincular};

use super::*;
use std::borrow::Cow;

/// Retraso entre la última tecla y la búsqueda en AniList.
const ESPERA_BUSQUEDA: Duration = Duration::from_millis(500);
/// Retraso antes de cargar la vista previa del candidato seleccionado.
const ESPERA_FICHA: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PestañaBiblioteca {
    #[default]
    SinIdentificar,
    Todos,
}

impl PestañaBiblioteca {
    pub const TODAS: [PestañaBiblioteca; 2] =
        [PestañaBiblioteca::SinIdentificar, PestañaBiblioteca::Todos];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            PestañaBiblioteca::SinIdentificar => t!("Sin identificar"),
            PestañaBiblioteca::Todos => t!("Todos"),
        }
    }
}

/// Estado de la sección «Biblioteca».
#[derive(Default)]
pub struct VistaBiblioteca {
    pub pestaña: PestañaBiblioteca,
    pub tabla: TableState,
    pub filtro: Campo,
    /// Archivos marcados (para borrar varios a la vez).
    pub marcados: HashSet<String>,
    /// Ordenar por fecha (lo último descargado primero) en vez de por ruta.
    pub recientes: bool,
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
        let filtro = self.biblioteca.filtro.trim().to_lowercase();
        let filtro_norm = aw_comun::nombre::normalizar(&filtro);
        let mut v = self
            .archivos
            .iter()
            .enumerate()
            .filter(|(_, a)| match self.biblioteca.pestaña {
                PestañaBiblioteca::SinIdentificar => a.sin_identificar(),
                PestañaBiblioteca::Todos => true,
            })
            .filter(|(_, a)| filtro.is_empty() || self.archivo_coincide(a, &filtro, &filtro_norm))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if self.biblioteca.recientes {
            // Estable: a igual fecha, en el orden de la biblioteca.
            v.sort_by_key(|&i| std::cmp::Reverse(self.archivos[i].modificado));
        }
        v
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
                .is_some_and(|e| entradas::coincide(e, filtro))
    }

    pub fn cuenta_biblioteca(&self, v: PestañaBiblioteca) -> usize {
        match v {
            PestañaBiblioteca::SinIdentificar => {
                self.archivos.iter().filter(|a| a.sin_identificar()).count()
            }
            PestañaBiblioteca::Todos => self.archivos.len(),
        }
    }

    pub(super) fn archivo_seleccionado(&self) -> Option<&Archivo> {
        let i = *self
            .archivos_visibles()
            .get(self.biblioteca.tabla.selected()?)?;
        self.archivos.get(i)
    }

    pub(super) fn ajustar_seleccion_biblioteca(&mut self) {
        let n = self.archivos_visibles().len();
        ajustar(&mut self.biblioteca.tabla, n);
    }

    // ---------- red ----------

    pub fn refrescar_biblioteca(&mut self) {
        if self.servidor.is_none() {
            self.proxima_biblioteca = Instant::now() + Duration::from_secs(3600 * 24 * 365);
            return;
        }
        if self.cargando_biblioteca {
            return;
        }
        self.cargando_biblioteca = true;
        self.proxima_biblioteca =
            Instant::now() + Duration::from_secs(self.config_interfaz.intervalo_biblioteca.max(5));
        self.al_servidor(|s| async move { s.biblioteca().await }, Mensaje::Biblioteca);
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
                self.seguimientos_recibidos(b.seguimientos, b.terminados);
                self.qbit_interfaz_web = b.qbit_interfaz_web;
                self.espacio = b.espacio;
                self.estado_servidor = EstadoServidor::Conectado;
                self.avisar_sin_castellano();
                self.revisar_espacio();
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
                    self.biblioteca.tabla.select(pos);
                }
                self.ajustar_seleccion_biblioteca();
            }
            Err(e) => {
                self.estado_servidor = EstadoServidor::SinConexion(e);
                self.proxima_biblioteca = Instant::now() + Duration::from_secs(30);
            }
        }
    }

    /// ¿Queda menos espacio libre que el umbral de las opciones?
    pub fn espacio_bajo(&self) -> bool {
        let umbral = self.config_descargas.aviso_espacio_gb;
        self.espacio
            .is_some_and(|e| umbral > 0 && e.libre < umbral.saturating_mul(1 << 30))
    }

    /// Avisa (una vez) si el disco del servidor se está quedando sin espacio.
    pub(super) fn revisar_espacio(&mut self) {
        if !self.espacio_bajo() {
            self.espacio_avisado = false;
            return;
        }
        if self.espacio_avisado {
            return;
        }
        self.espacio_avisado = true;
        if let Some(e) = self.espacio {
            self.avisar_error(
                t!(
                    "Queda poco espacio en el disco del servidor: %{libre} libres de %{total}",
                    libre = servidor::texto_tamaño(e.libre),
                    total = servidor::texto_tamaño(e.total)
                )
                .into(),
            );
        }
    }

    /// Avisa si un episodio recién descargado ha resultado no tener castellano (según sus
    /// pistas reales). Solo de lo que se analiza mientras aw está abierto y es reciente.
    fn avisar_sin_castellano(&mut self) {
        use aw_comun::subs::Subs;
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
        let hace_dos_dias = aw_comun::ahora() - 2 * 86400;
        let mut sin: Vec<String> = Vec::new();
        for a in &self.archivos {
            let Some(c) = &a.subs else { continue };
            if !vistos.insert(a.ruta.clone()) {
                continue;
            }
            if self.config_descargas.subs.descarta(c) && a.modificado > hace_dos_dias {
                let titulo = a
                    .media_id
                    .and_then(|id| self.entrada(id))
                    .map(|e| e.media.titulo.visible().to_string())
                    .or(a.titulo_anime.clone())
                    .unwrap_or_else(|| a.analisis.titulo.clone());
                let ep = a
                    .episodio
                    .map(|e| t!(" ep %{ep}", ep = e).into_owned())
                    .unwrap_or_default();
                let que = if self.config_descargas.subs == aw_comun::subs::Exigencia::Ingles {
                    t!("sin inglés")
                } else if c.subs == Subs::Latino {
                    t!("solo latino")
                } else {
                    t!("sin español")
                };
                sin.push(format!("«{titulo}»{ep} ({que})"));
            }
        }
        self.subs_vistos = Some(vistos);
        match sin.as_slice() {
            [] => {}
            [uno] => self.avisar_error(
                t!(
                    "Ha llegado sin %{subs}: %{uno}",
                    subs = crate::textos::subs_exigidos(self.config_descargas.subs),
                    uno = uno
                )
                .into(),
            ),
            varios => self.avisar_error(
                t!(
                    "Han llegado %{n} episodios sin %{subs}: %{primero}…",
                    subs = crate::textos::subs_exigidos(self.config_descargas.subs),
                    n = varios.len(),
                    primero = varios[0]
                )
                .into(),
            ),
        }
    }

    pub(super) fn vinculado(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                self.avisar(t!("Vinculado").into());
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(t!("No se pudo vincular: %{e}", e = e).into()),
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
        // Solo si el diálogo sigue abierto y es la respuesta de la última búsqueda.
        if !matches!(&self.modo, Modo::Vincular(v) if v.peticion == n) {
            return;
        }
        self.con_vinculo(|app, v| {
            v.buscando = false;
            match r {
                Ok(rs) => {
                    v.remotos = rs;
                    v.error = None;
                }
                Err(e) => v.error = Some(e),
            }
            app.reconstruir_candidatos(v);
        });
    }

    /// Ejecuta `f` con el diálogo de vincular abierto (sacándolo de `modo` mientras tanto).
    fn con_vinculo(&mut self, f: impl FnOnce(&mut Self, &mut Vinculo)) {
        let Modo::Vincular(mut v) = std::mem::replace(&mut self.modo, Modo::Normal) else {
            return;
        };
        f(self, &mut v);
        self.modo = Modo::Vincular(v);
    }

    pub(super) fn tick_vincular(&mut self, ahora: Instant) {
        if matches!(&self.modo, Modo::Vincular(v) if v.buscar_en.is_some_and(|t| t <= ahora)) {
            self.con_vinculo(Self::buscar_en_anilist);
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

    /// Candidatos: coincidencias en tu lista, luego resultados de AniList y por último «ignorar».
    fn reconstruir_candidatos(&self, v: &mut Vinculo) {
        // Conservar la selección solo si era un anime (no «Ignorar», que siempre está).
        let elegido = v.elegido().and_then(|c| c.media_id);
        let mut c: Vec<Candidato> = Vec::new();
        let consulta = v.consulta.trim();
        if !consulta.is_empty() {
            for e in entradas::buscar(&self.mi_lista.entradas, consulta)
                .into_iter()
                .take(6)
            {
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
                detalle.push(t!("%{n} eps", n = n).into());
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
            titulo: t!("Ignorar (no es un episodio: opening, extra…)").into(),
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
            return self.avisar_error(t!("No hay servidor configurado").into());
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
        self.al_servidor(
            move |s| async move { s.vincular(&peticion).await },
            Mensaje::Vinculado,
        );
    }

    // ---------- teclado ----------

    pub(super) fn tecla_biblioteca(&mut self, t: KeyEvent) {
        if t.code == KeyCode::Esc {
            if !self.biblioteca.filtro.is_empty() {
                self.biblioteca.filtro.clear();
                self.ajustar_seleccion_biblioteca();
            }
            return;
        }
        let Some(accion) = self.teclado.accion(Contexto::Biblioteca, &t) else {
            if let Some(d) = self.teclado.desplazamiento(&t) {
                let n = self.archivos_visibles().len();
                mover(&mut self.biblioteca.tabla, n, d);
            }
            return;
        };
        match accion {
            Accion::Salir => self.salir(),
            Accion::Buscar => self.modo = Modo::Filtro,
            Accion::Marcar => self.alternar_marca(),
            Accion::MarcarTodos => self.alternar_marca_todos(),
            Accion::Borrar => self.borrar_seleccion_biblioteca(),
            Accion::BorrarAnime => self.borrar_anime_de_archivo(),
            Accion::Organizar => self.pedir_plan_organizar(),
            Accion::OrdenFecha => {
                let ruta = self.archivo_seleccionado().map(|a| a.ruta.clone());
                self.biblioteca.recientes = !self.biblioteca.recientes;
                let pos = ruta.and_then(|r| {
                    self.archivos_visibles()
                        .iter()
                        .position(|&i| self.archivos[i].ruta == r)
                });
                self.biblioteca.tabla.select(pos);
                self.ajustar_seleccion_biblioteca();
                self.avisar(if self.biblioteca.recientes {
                    t!("Biblioteca: lo último descargado primero").into()
                } else {
                    t!("Biblioteca: por carpeta y nombre").into()
                });
            }
            Accion::CambiarVista => {
                self.biblioteca.pestaña = match self.biblioteca.pestaña {
                    PestañaBiblioteca::SinIdentificar => PestañaBiblioteca::Todos,
                    PestañaBiblioteca::Todos => PestañaBiblioteca::SinIdentificar,
                };
                self.biblioteca.tabla.select(None);
                *self.biblioteca.tabla.offset_mut() = 0;
                self.ajustar_seleccion_biblioteca();
            }
            Accion::Vincular => self.abrir_vincular(),
            Accion::Recargar => self.refrescar_biblioteca(),
            Accion::Reproducir => {
                if let Some(a) = self.archivo_seleccionado().cloned() {
                    match (a.media_id, a.episodio) {
                        (Some(id), Some(ep)) => {
                            let titulo = self
                                .entrada(id)
                                .map(|e| e.media.titulo.visible().to_string())
                                .or(a.titulo_anime.clone())
                                .unwrap_or_else(|| a.nombre().to_string());
                            self.reproducir(&a, id, ep, &titulo);
                        }
                        _ => {
                            self.avisar_error(t!("Vincula el archivo antes de reproducirlo").into())
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn tecla_vincular(&mut self, t: KeyEvent, mut v: Box<Vinculo>) {
        // En los dos pasos: abrir el candidato en AniList (Ctrl+A) y el archivo en el reproductor (Ctrl+P).
        // El resto de combinaciones con Ctrl (Ctrl+W, Ctrl+U…) editan la búsqueda.
        match self.teclado.accion(Contexto::Vincular, &t) {
            Some(Accion::AbrirAnilist) => {
                if let Some(id) = v.elegido().and_then(|c| c.media_id) {
                    crate::abrir_url(&format!("https://anilist.co/anime/{id}"));
                }
                self.modo = Modo::Vincular(v);
                return;
            }
            Some(Accion::VerArchivo) => {
                let archivo = v.archivo.clone();
                self.ver_archivo(&archivo);
                self.modo = Modo::Vincular(v);
                return;
            }
            _ => {}
        }
        let confirmar = self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar);
        match v.paso {
            PasoVinculo::Buscar => match t.code {
                KeyCode::Esc => return,
                _ if confirmar => {
                    if v.elegido().is_some() {
                        v.paso = PasoVinculo::Alcance;
                    }
                }
                _ if let Some(d) = self.teclado.desplazamiento_escribiendo(&t) => {
                    let n = v.candidatos.len();
                    let i = v
                        .lista
                        .selected()
                        .map_or(0, |i| i.saturating_add_signed(d).min(n.saturating_sub(1)));
                    v.lista.select(Some(i));
                    Self::previsualizar_candidato(&mut v);
                }
                _ => {
                    if v.consulta.tecla(&t, &self.teclado) == Edicion::Cambiado {
                        v.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                        self.reconstruir_candidatos(&mut v);
                    }
                }
            },
            PasoVinculo::Alcance => match t.code {
                KeyCode::Esc => v.paso = PasoVinculo::Buscar,
                _ if confirmar => {
                    self.confirmar_vincular(&v);
                    return;
                }
                _ if let Some(d) = self.teclado.arriba_abajo(&t) => {
                    let i = v.alcance.selected().unwrap_or(0).saturating_add_signed(d);
                    v.alcance.select(Some(i.min(Alcance::TODOS.len() - 1)));
                }
                _ if self.teclado.accion(Contexto::Campo, &t) == Some(Accion::BorrarAtras) => {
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
    use super::super::pruebas::{entrada, pantalla, pulsar, sesion};
    use super::*;
    use crate::config::ConfigServidor;
    use tokio::sync::mpsc::UnboundedReceiver;

    async fn siguiente(rx: &mut UnboundedReceiver<Mensaje>) -> Mensaje {
        tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("tiempo agotado esperando un mensaje")
            .unwrap()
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
        let mut app = App::new(sesion(), config, tx, Picker::halfblocks());
        let mut frieren = entrada(154587, "Sousou no Frieren");
        frieren.progreso = 2;
        frieren.media.episodios = Some(28);
        frieren.media.formato = Some("TV".into());
        frieren.media.emision = Some("FINISHED".into());
        app.mi_lista.entradas = vec![frieren];
        app.lista.tabla.select(Some(0));

        // 1. Biblioteca
        app.refrescar_biblioteca();
        let m = siguiente(&mut rx).await;
        app.recibir(m);
        assert!(matches!(app.estado_servidor, EstadoServidor::Conectado));
        assert_eq!(app.texto_descargados(154587).as_deref(), Some("1-3"));
        assert!(app.siguiente_descargado(&app.mi_lista.entradas[0].clone()));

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
        assert_eq!(app.mi_lista.entradas[0].progreso, 3);
        assert_eq!(app.reproduciendo, None);
        assert!(
            app.sin_guardar(154587),
            "el cambio debe quedar pendiente de enviar"
        );

        // 3. Vincular un archivo sin identificar marcándolo como ignorado.
        app.seccion = Seccion::Biblioteca;
        let antes = app.cuenta_biblioteca(PestañaBiblioteca::SinIdentificar);
        assert!(antes > 0, "debe haber algo sin identificar");
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Vincular(_)));
        let m = siguiente(&mut rx).await; // resultados de AniList
        app.recibir(m);
        if let Modo::Vincular(v) = &app.modo {
            assert!(v.candidatos.last().unwrap().media_id.is_none());
        }
        let dibujar = |app: &mut App| println!("{}", pantalla(app, 120, 30));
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
            app.cuenta_biblioteca(PestañaBiblioteca::SinIdentificar),
            antes - 1
        );

        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        println!("{}", pantalla(&mut app, 120, 24));
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{
        app_con, app_con_servidor, archivo, archivo_de, config_con_servidor, pantalla, pulsar,
    };
    use super::*;

    #[test]
    fn avisa_una_vez_si_queda_poco_espacio() {
        use aw_comun::api::Espacio;
        let gb = 1u64 << 30;
        let mut app = app_con_servidor();
        let con = |libre: u64| Biblioteca {
            archivos: vec![archivo_de("Serie/04.mkv", 7, 4)],
            emparejando: 0,
            ffprobe: Some(true),
            seguimientos: vec![],
            terminados: vec![],
            qbit_interfaz_web: true,
            espacio: Some(Espacio {
                libre,
                total: 1000 * gb,
            }),
        };
        app.recibir(Mensaje::Biblioteca(Ok(con(100 * gb))));
        assert!(app.aviso.is_none());
        assert!(!app.espacio_bajo());
        app.recibir(Mensaje::Biblioteca(Ok(con(5 * gb))));
        let aviso = app.aviso.take().expect("sin aviso");
        assert!(
            aviso.error && aviso.texto.contains("5.0 GB"),
            "{}",
            aviso.texto
        );
        // No se repite en cada recarga…
        app.recibir(Mensaje::Biblioteca(Ok(con(4 * gb))));
        assert!(app.aviso.is_none());
        // …y se ve en la Biblioteca.
        app.seccion = Seccion::Biblioteca;
        let p = pantalla(&mut app, 120, 20);
        assert!(p.contains("4.0 GB libres de 1000.0 GB"), "{p}");
        // Si se libera espacio y vuelve a bajar, se avisa otra vez.
        app.recibir(Mensaje::Biblioteca(Ok(con(50 * gb))));
        app.recibir(Mensaje::Biblioteca(Ok(con(3 * gb))));
        assert!(app.aviso.is_some());
    }

    #[test]
    fn avisa_si_llega_un_episodio_sin_castellano() {
        use aw_comun::subs::{Comprobacion, Subs};
        let mut app = app_con_servidor();
        let biblioteca = |subs: Option<Subs>| Biblioteca {
            archivos: vec![Archivo {
                modificado: aw_comun::ahora(),
                subs: subs.map(|s| Comprobacion {
                    subs: s,
                    confirmado: true,
                    detalle: vec![],
                    cabecera: false,
                    ingles: Default::default(),
                }),
                ..archivo_de("Serie/04.mkv", 7, 4)
            }],
            emparejando: 0,
            ffprobe: Some(true),
            seguimientos: vec![],
            terminados: vec![],
            qbit_interfaz_web: true,
            espacio: None,
        };
        // Primera carga: aún sin analizar.
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(None))));
        assert!(app.aviso.is_none());
        // El servidor termina de analizarlo: solo tiene latino → aviso.
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(Some(Subs::Latino)))));
        let aviso = app.aviso.as_ref().expect("debería avisar");
        assert!(
            aviso.error && aviso.texto.contains("solo latino"),
            "{}",
            aviso.texto
        );
        // No se repite en la siguiente recarga.
        app.aviso = None;
        app.recibir(Mensaje::Biblioteca(Ok(biblioteca(Some(Subs::Latino)))));
        assert!(app.aviso.is_none());
    }
    #[test]
    fn dialogo_de_organizar() {
        use aw_comun::api::{Movimiento, PlanOrganizar};
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        let mov = |d: &str, h: &str| Movimiento {
            desde: d.into(),
            hasta: h.into(),
        };
        app.recibir(Mensaje::PlanOrganizar(Ok(PlanOrganizar {
            movimientos: vec![
                mov("a/01.mkv", "Sousou no Frieren/01.mkv"),
                mov("b/02.mkv", "Sousou no Frieren/02.mkv"),
                mov("03.mkv", "Dandadan/03.mkv"),
            ],
            omitidos: vec![("c/04.mkv".into(), aw_comun::api::Motivo::Descargando)],
            torrents: 1,
        })));
        let pantalla = pantalla(&mut app, 110, 34);
        for texto in [
            "Se moverán 3 archivo(s) a 2 carpeta(s)",
            "Sousou no Frieren/  (2)",
            "Dandadan/  (1)",
            "qBittorrent",
            "04.mkv: se está descargando",
        ] {
            assert!(pantalla.contains(texto), "falta «{texto}»:\n{pantalla}");
        }
        // Cualquier tecla que no sea «s» cancela sin pedir nada al servidor.
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(
            app.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("No se ha movido"))
        );
    }
    #[test]
    fn marcar_y_borrar_en_la_biblioteca() {
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        app.biblioteca.tabla.select(Some(0));
        // Sin marcas, «d» borra el seleccionado.
        pulsar(&mut app, KeyCode::Char('d'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv"]);
        pulsar(&mut app, KeyCode::Esc);

        // Espacio marca y baja; «d» borra los marcados.
        pulsar(&mut app, KeyCode::Char(' '));
        pulsar(&mut app, KeyCode::Char(' '));
        assert_eq!(app.biblioteca.marcados.len(), 2);
        pulsar(&mut app, KeyCode::Delete);
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
        pulsar(&mut app, KeyCode::Char('n'));

        // «*» con filtro marca todos los visibles; otra vez, los desmarca.
        app.biblioteca.marcados.clear();
        app.biblioteca.filtro = "otra".into();
        pulsar(&mut app, KeyCode::Char('*'));
        assert_eq!(app.biblioteca.marcados.len(), 1);
        pulsar(&mut app, KeyCode::Char('*'));
        assert!(app.biblioteca.marcados.is_empty());
    }
    #[test]
    fn filtro_de_la_biblioteca() {
        let mut app = app_con(Config::default());
        let archivo = |ruta: &str, media_id: Option<u64>| Archivo {
            media_id,
            titulo_anime: media_id.map(|_| "Beta (anime)".into()),
            ..archivo(ruta)
        };
        app.archivos = vec![
            archivo(
                "Re/[A] ReːZero kara Hajimeru Isekai Seikatsu - 01.mkv",
                None,
            ),
            archivo("Otra/[A] Algo Distinto - 01.mkv", None),
            archivo("[B] Nombre Raro - 03.mkv", Some(2)),
        ];
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        assert_eq!(app.archivos_visibles().len(), 3);

        // «/» y escribir: filtra solo la biblioteca, no la lista.
        pulsar(&mut app, KeyCode::Char('/'));
        for c in "re zero".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.biblioteca.filtro, "re zero");
        assert!(app.lista.filtro.is_empty());
        // Tolera la puntuación: «re zero» encuentra «ReːZero».
        assert_eq!(app.archivos_visibles(), [0]);
        pulsar(&mut app, KeyCode::Enter);

        // Por el título del anime vinculado (no aparece en el nombre del archivo).
        app.biblioteca.filtro = "beta".into();
        assert_eq!(app.archivos_visibles(), [2]);
        // Por la carpeta.
        app.biblioteca.filtro = "otra/".into();
        assert_eq!(app.archivos_visibles(), [1]);

        // Esc borra el filtro antes de salir.
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.biblioteca.filtro.is_empty());
        assert!(!app.saliendo());
    }

    #[test]
    fn ordenar_por_fecha() {
        let mut app = app_con(config_con_servidor());
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        let a = |ruta: &str, t: i64| Archivo {
            modificado: t,
            ..archivo(ruta)
        };
        app.archivos = vec![a("a.mkv", 300), a("b.mkv", 100), a("c.mkv", 200)];
        app.biblioteca.tabla.select(Some(1));
        let rutas = |app: &App| -> Vec<String> {
            app.archivos_visibles()
                .iter()
                .map(|&i| app.archivos[i].ruta.clone())
                .collect()
        };
        pulsar(&mut app, KeyCode::Char('f'));
        assert_eq!(rutas(&app), ["a.mkv", "c.mkv", "b.mkv"]);
        // La selección sigue en el mismo archivo.
        assert_eq!(app.archivo_seleccionado().unwrap().ruta, "b.mkv");
        assert!(pantalla(&mut app, 140, 20).contains("Añadido ▼"));
        pulsar(&mut app, KeyCode::Char('f'));
        assert_eq!(rutas(&app), ["a.mkv", "b.mkv", "c.mkv"]);
    }
}
