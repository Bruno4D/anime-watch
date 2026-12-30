//! Sección «Opciones»: lo que antes había que cambiar en config.toml. Cada cambio se aplica
//! y se guarda al momento (solo lo distinto del valor por defecto; el resto del archivo no se
//! toca). Dónde está la biblioteca solo se muestra: eso se cambia con `aw configurar`.

use std::borrow::Cow;

use crate::config::{ConfigInterfaz, ConfigReproductor};
use crate::idioma::Idioma;
use crate::textos::plural;
use crate::tui::teclado::{Combo, DEFS, Def, de_fabrica, prohibida};
use aw_comun::anilist::EstiloTitulo;
use aw_comun::subs::Exigencia;

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opcion {
    Idioma,
    Titulos,
    Seccion,
    Lista,
    Orden,
    NotaAlTerminar,
    IntervaloBiblioteca,
    IntervaloDescargas,
    Umbral,
    Retroceso,
    Olvidar,
    Reproductor,
    Subs,
    Resolucion,
    Grupos,
    BuscarEn,
    AvisoEspacio,
    Teclas,
}

/// Apartados en que se agrupan las opciones.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Apartado {
    Interfaz,
    Reproduccion,
    Descargas,
    Teclado,
}

impl Apartado {
    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Apartado::Interfaz => t!("Interfaz"),
            Apartado::Reproduccion => t!("Reproducción"),
            Apartado::Descargas => t!("Descargas"),
            Apartado::Teclado => t!("Teclado"),
        }
    }
}

impl Opcion {
    pub const TODAS: [Opcion; 18] = [
        Opcion::Idioma,
        Opcion::Titulos,
        Opcion::Seccion,
        Opcion::Lista,
        Opcion::Orden,
        Opcion::NotaAlTerminar,
        Opcion::IntervaloBiblioteca,
        Opcion::IntervaloDescargas,
        Opcion::Umbral,
        Opcion::Retroceso,
        Opcion::Olvidar,
        Opcion::Reproductor,
        Opcion::Subs,
        Opcion::Resolucion,
        Opcion::Grupos,
        Opcion::BuscarEn,
        Opcion::AvisoEspacio,
        Opcion::Teclas,
    ];

    pub fn apartado(self) -> Apartado {
        match self {
            Opcion::Idioma
            | Opcion::Titulos
            | Opcion::Seccion
            | Opcion::Lista
            | Opcion::Orden
            | Opcion::NotaAlTerminar
            | Opcion::IntervaloBiblioteca
            | Opcion::IntervaloDescargas => Apartado::Interfaz,
            Opcion::Umbral | Opcion::Retroceso | Opcion::Olvidar | Opcion::Reproductor => {
                Apartado::Reproduccion
            }
            Opcion::Subs
            | Opcion::Resolucion
            | Opcion::Grupos
            | Opcion::BuscarEn
            | Opcion::AvisoEspacio => Apartado::Descargas,
            Opcion::Teclas => Apartado::Teclado,
        }
    }

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Opcion::Idioma => t!("Idioma"),
            Opcion::Titulos => t!("Títulos"),
            Opcion::Seccion => t!("Sección al abrir aw"),
            Opcion::Lista => t!("Pestaña de la Lista al abrir"),
            Opcion::Orden => t!("Orden de la Lista al abrir"),
            Opcion::NotaAlTerminar => t!("Pedir nota al terminar un anime"),
            Opcion::IntervaloBiblioteca => t!("Actualizar la biblioteca cada"),
            Opcion::IntervaloDescargas => t!("Actualizar las descargas cada"),
            Opcion::Umbral => t!("Cuenta como visto al llegar al"),
            Opcion::Retroceso => t!("Al seguir un episodio, retroceder"),
            Opcion::Olvidar => t!("Olvidar por dónde ibas tras"),
            Opcion::Reproductor => t!("Reproductor"),
            Opcion::Subs => t!("Subtítulos exigidos"),
            Opcion::Resolucion => t!("Resolución preferida"),
            Opcion::Grupos => t!("Grupos preferidos"),
            Opcion::BuscarEn => t!("Buscar torrents en"),
            Opcion::AvisoEspacio => t!("Avisar si quedan libres menos de"),
            Opcion::Teclas => t!("Teclas"),
        }
    }

    /// ¿Se edita aparte (Intro), en vez de pasar de un valor a otro?
    pub fn se_abre(self) -> bool {
        matches!(self, Opcion::Reproductor | Opcion::Grupos | Opcion::Teclas)
    }

    /// Explicación que se ve debajo al elegirla.
    pub fn ayuda(self) -> Cow<'static, str> {
        match self {
            Opcion::Idioma => t!("Automático: el del sistema (LANG). Se aplica al momento."),
            Opcion::Titulos => t!(
                "Cómo se muestran los títulos. Si un anime no lo tiene en ese idioma, sale el de tu \
                 cuenta. Las carpetas y las búsquedas usan siempre el de tu cuenta."
            ),
            Opcion::Seccion => t!("La sección que se ve al abrir aw."),
            Opcion::Lista => t!("La pestaña de la Lista que se ve al abrir aw."),
            Opcion::Orden => {
                t!("Cómo se ordena la Lista al abrir aw.")
            }
            Opcion::NotaAlTerminar => t!(
                "Al pasar a Completado un anime sin nota, se abre una ventana para ponérsela \
                 (Esc la cierra sin nota)."
            ),
            Opcion::IntervaloBiblioteca => {
                t!("Cada cuánto se pregunta al servidor qué hay en la biblioteca.")
            }
            Opcion::IntervaloDescargas => {
                t!("Cada cuánto se actualizan las descargas de qBittorrent en Torrents.")
            }
            Opcion::Umbral => {
                t!("Al pasar este punto del episodio, se apunta como visto en AniList.")
            }
            Opcion::Retroceso => {
                t!("Al volver a un episodio a medias, empieza un poco antes de donde lo dejaste.")
            }
            Opcion::Olvidar => {
                t!("Lo que lleva más de esto sin tocarse empieza desde el principio (al abrir aw).")
            }
            Opcion::Reproductor => t!(
                "Nombre o ruta del ejecutable. mpv (recomendado) y VLC siguen por dónde vas y \
                 marcan lo visto solos; con otro, márcalo con +."
            ),
            Opcion::Subs => t!(
                "Las descargas automáticas solo bajan episodios con estos subtítulos confirmados \
                 (las que actives o cambies desde ahora). También ordena Torrents y avisa de lo \
                 que llega sin ellos."
            ),
            Opcion::Resolucion => t!("Los torrents de esta resolución salen antes en Torrents."),
            Opcion::Grupos => t!("Sus torrents salen antes en Torrents, en este orden."),
            Opcion::BuscarEn => t!(
                "Dónde busca la sección Torrents. Las descargas automáticas miran siempre en las dos."
            ),
            Opcion::AvisoEspacio => t!(
                "Espacio libre en el disco de la biblioteca (se ve arriba a la derecha en la \
                 Biblioteca). Con descargas automáticas se puede llenar sin que te enteres."
            ),
            Opcion::Teclas => t!(
                "Cambia cualquier tecla salvo Esc (siempre cancela o vuelve), Ctrl+C (salir) y los \
                 números. Por defecto vuelve todas a las de fábrica."
            ),
        }
    }
}

/// Dónde está la biblioteca (solo se muestra).
pub enum Conexion {
    Servidor(String),
    Local(String),
    Ninguna,
}

#[derive(Default)]
pub struct VistaOpciones {
    /// Posición en `Opcion::TODAS`.
    pub sel: usize,
    /// Primera fila que se ve de la tabla.
    pub desde: usize,
    /// Texto que se está editando (mpv).
    pub editando: Option<Campo>,
    /// Editor de teclas abierto.
    pub teclas: Option<EditorTeclas>,
}

/// Editor de teclas: una fila por acción de la tabla de teclas.
#[derive(Default)]
pub struct EditorTeclas {
    /// Posición en `DEFS`.
    pub sel: usize,
    /// Primera fila que se ve de la tabla.
    pub desde: usize,
    /// Esperando la tecla nueva.
    pub capturando: bool,
    /// Resultado del último cambio (texto, ¿es un error?).
    pub aviso: Option<(String, bool)>,
}

impl VistaOpciones {
    pub fn seleccionada(&self) -> Opcion {
        Opcion::TODAS[self.sel.min(Opcion::TODAS.len() - 1)]
    }
}

const UMBRALES: [f64; 9] = [0.5, 0.6, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95, 1.0];
const RETROCESOS: [f64; 6] = [0.0, 3.0, 5.0, 10.0, 15.0, 30.0];
const OLVIDAR: [u64; 5] = [30, 90, 180, 365, 730];
const RESOLUCIONES: [Option<&str>; 5] = [
    None,
    Some("2160p"),
    Some("1080p"),
    Some("720p"),
    Some("480p"),
];
const INTERVALOS_BIBLIOTECA: [u64; 6] = [15, 30, 60, 120, 300, 600];
const INTERVALOS_DESCARGAS: [u64; 5] = [1, 2, 3, 5, 10];
const AVISOS_ESPACIO: [u64; 7] = [0, 5, 10, 20, 50, 100, 200];
const IDIOMAS: [Idioma; 3] = [Idioma::Auto, Idioma::Es, Idioma::En];

/// Valor siguiente o anterior de una escala, sin pasarse de los extremos. Si el actual no
/// está en ella (puesto a mano en config.toml), el primer paso va al más cercano.
fn escala<T: PartialOrd + Copy>(valores: &[T], actual: T, delta: isize) -> T {
    let mayor = valores.iter().position(|&v| v >= actual);
    let i = match (mayor, delta > 0) {
        (Some(i), true) if valores[i] > actual => i as isize,
        (Some(i), _) => i as isize + delta,
        (None, true) => valores.len() as isize - 1,
        (None, false) => valores.len() as isize - 1,
    };
    valores[i.clamp(0, valores.len() as isize - 1) as usize]
}

/// Valor siguiente o anterior de una lista que da la vuelta.
fn ciclo<T: PartialEq + Copy>(valores: &[T], actual: T, delta: isize) -> T {
    let i = valores.iter().position(|&v| v == actual).unwrap_or(0) as isize;
    valores[(i + delta).rem_euclid(valores.len() as isize) as usize]
}

/// Como se escribe un valor de serde en config.toml («lista», «en_pausa»…).
fn en_toml<T: serde::Serialize>(v: &T) -> toml_edit::Value {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s.into(),
        _ => String::new().into(),
    }
}

fn si_no(v: bool) -> String {
    if v { t!("sí") } else { t!("no") }.into()
}

fn segundos(n: u64) -> String {
    if n >= 60 && n.is_multiple_of(60) {
        t!("%{n} min", n = n / 60).into()
    } else {
        t!("%{n} s", n = n).into()
    }
}

impl App {
    /// Valor de una opción, para mostrarlo.
    pub fn valor_opcion(&self, o: Opcion) -> String {
        let i = &self.config_interfaz;
        let r = &self.config_reproductor;
        match o {
            Opcion::Idioma => match i.idioma {
                Idioma::Auto => {
                    let actual = if Idioma::Auto.codigo() == "en" {
                        "English"
                    } else {
                        "español"
                    };
                    t!("automático (%{idioma})", idioma = actual).into()
                }
                Idioma::Es => "español".into(),
                Idioma::En => "English".into(),
            },
            Opcion::Titulos => match i.titulos {
                EstiloTitulo::Preferido => t!("el de tu cuenta de AniList").into(),
                EstiloTitulo::Romaji => t!("romaji").into(),
                EstiloTitulo::Ingles => t!("inglés").into(),
                EstiloTitulo::Nativo => t!("japonés (nativo)").into(),
            },
            Opcion::Seccion => i.seccion.nombre().into(),
            Opcion::Lista => i.lista.nombre().into(),
            Opcion::Orden => i.orden.nombre().into(),
            Opcion::NotaAlTerminar => si_no(i.nota_al_terminar),
            Opcion::IntervaloBiblioteca => segundos(i.intervalo_biblioteca),
            Opcion::IntervaloDescargas => segundos(i.intervalo_descargas),
            Opcion::Umbral => format!("{:.0} %", r.umbral_visto * 100.0),
            Opcion::Retroceso => t!("%{n} s", n = r.retroceso).into(),
            Opcion::Olvidar => t!("%{n} días", n = r.olvidar_dias).into(),
            Opcion::Reproductor => r.programa.clone(),
            Opcion::Subs => crate::textos::exigencia(self.config_descargas.subs).into(),
            Opcion::Resolucion => self
                .config_descargas
                .resolucion
                .clone()
                .unwrap_or_else(|| t!("cualquiera").into()),
            Opcion::Grupos => {
                let g = &self.config_descargas.grupos_preferidos;
                if g.is_empty() {
                    t!("ninguno").into()
                } else {
                    g.join(", ")
                }
            }
            Opcion::BuscarEn if self.config_descargas.solo_nekobt => t!("solo nekoBT").into(),
            Opcion::BuscarEn => t!("nekoBT y nyaa").into(),
            Opcion::AvisoEspacio => match self.config_descargas.aviso_espacio_gb {
                0 => t!("nunca avisar").into(),
                n => format!("{n} GB"),
            },
            Opcion::Teclas => match self.teclas_cambiadas() {
                0 => t!("las de fábrica").into(),
                n => plural!("%{n} tecla(s) cambiada(s)", n = n),
            },
        }
    }

    /// ¿Tiene una opción su valor por defecto?
    pub fn opcion_por_defecto(&self, o: Opcion) -> bool {
        let (i, di) = (&self.config_interfaz, ConfigInterfaz::default());
        let (r, dr) = (&self.config_reproductor, ConfigReproductor::default());
        match o {
            Opcion::Idioma => i.idioma == di.idioma,
            Opcion::Titulos => i.titulos == di.titulos,
            Opcion::Seccion => i.seccion == di.seccion,
            Opcion::Lista => i.lista == di.lista,
            Opcion::Orden => i.orden == di.orden,
            Opcion::NotaAlTerminar => i.nota_al_terminar == di.nota_al_terminar,
            Opcion::IntervaloBiblioteca => i.intervalo_biblioteca == di.intervalo_biblioteca,
            Opcion::IntervaloDescargas => i.intervalo_descargas == di.intervalo_descargas,
            Opcion::Umbral => r.umbral_visto == dr.umbral_visto,
            Opcion::Retroceso => r.retroceso == dr.retroceso,
            Opcion::Olvidar => r.olvidar_dias == dr.olvidar_dias,
            Opcion::Reproductor => r.programa == dr.programa,
            Opcion::Subs => self.config_descargas.subs == Exigencia::default(),
            Opcion::Resolucion => self.config_descargas.resolucion.is_none(),
            Opcion::Grupos => self.config_descargas.grupos_preferidos.is_empty(),
            Opcion::BuscarEn => !self.config_descargas.solo_nekobt,
            Opcion::AvisoEspacio => {
                self.config_descargas.aviso_espacio_gb
                    == crate::config::ConfigDescargas::default().aviso_espacio_gb
            }
            Opcion::Teclas => self.teclas_cambiadas() == 0,
        }
    }

    /// Acciones con teclas distintas de las de fábrica.
    pub fn teclas_cambiadas(&self) -> usize {
        DEFS.iter().filter(|d| !self.teclado.de_fabrica(d)).count()
    }

    pub(super) fn tecla_opciones(&mut self, t: KeyEvent) {
        if self.opciones.teclas.is_some() {
            return self.tecla_editor_teclas(t);
        }
        if let Some(mut campo) = self.opciones.editando.take() {
            let teclado = self.teclado.clone();
            if t.code == KeyCode::Esc {
                return;
            }
            if teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) {
                let texto = campo.trim().to_string();
                if !texto.is_empty() {
                    self.config_reproductor.programa = texto;
                    self.opcion_cambiada(Opcion::Reproductor);
                }
                return;
            }
            campo.tecla(&t, &teclado);
            self.opciones.editando = Some(campo);
            return;
        }
        if let Some(d) = self.teclado.desplazamiento(&t) {
            let sel = self.opciones.sel.saturating_add_signed(d);
            self.opciones.sel = sel.min(Opcion::TODAS.len() - 1);
            return;
        }
        let o = self.opciones.seleccionada();
        match self.teclado.accion(Contexto::Opciones, &t) {
            Some(Accion::Salir) => self.pedir_salir(),
            Some(Accion::Anterior) => self.cambiar_opcion(o, -1),
            Some(Accion::Siguiente) => self.cambiar_opcion(o, 1),
            Some(Accion::Elegir) => match o {
                Opcion::Reproductor => {
                    self.opciones.editando =
                        Some(Campo::con_valor(self.config_reproductor.programa.clone()))
                }
                Opcion::Grupos => self.abrir_grupos(),
                Opcion::Teclas => self.opciones.teclas = Some(EditorTeclas::default()),
                _ => self.cambiar_opcion(o, 1),
            },
            Some(Accion::PorDefecto) => self.opcion_a_defecto(o),
            _ => {}
        }
    }

    pub(super) fn cambiar_opcion(&mut self, o: Opcion, d: isize) {
        let i = &mut self.config_interfaz;
        let r = &mut self.config_reproductor;
        match o {
            Opcion::Idioma => i.idioma = ciclo(&IDIOMAS, i.idioma, d),
            Opcion::Titulos => i.titulos = ciclo(&EstiloTitulo::TODOS, i.titulos, d),
            Opcion::Seccion => i.seccion = ciclo(&Seccion::TODAS, i.seccion, d),
            Opcion::Lista => i.lista = ciclo(&Grupo::TODOS, i.lista, d),
            Opcion::Orden => i.orden = ciclo(&Orden::TODOS, i.orden, d),
            Opcion::NotaAlTerminar => i.nota_al_terminar = !i.nota_al_terminar,
            Opcion::IntervaloBiblioteca => {
                i.intervalo_biblioteca = escala(&INTERVALOS_BIBLIOTECA, i.intervalo_biblioteca, d)
            }
            Opcion::IntervaloDescargas => {
                i.intervalo_descargas = escala(&INTERVALOS_DESCARGAS, i.intervalo_descargas, d)
            }
            Opcion::Umbral => r.umbral_visto = escala(&UMBRALES, r.umbral_visto, d),
            Opcion::Retroceso => r.retroceso = escala(&RETROCESOS, r.retroceso, d),
            Opcion::Olvidar => r.olvidar_dias = escala(&OLVIDAR, r.olvidar_dias, d),
            Opcion::Subs => {
                self.config_descargas.subs = ciclo(&Exigencia::TODAS, self.config_descargas.subs, d)
            }
            Opcion::Resolucion => {
                let actual = self.config_descargas.resolucion.as_deref();
                let actual = RESOLUCIONES
                    .into_iter()
                    .find(|x| x.is_some_and(|x| Some(x) == actual))
                    .flatten();
                self.config_descargas.resolucion =
                    ciclo(&RESOLUCIONES, actual, d).map(String::from);
            }
            Opcion::BuscarEn => {
                self.config_descargas.solo_nekobt = !self.config_descargas.solo_nekobt
            }
            Opcion::AvisoEspacio => {
                let d_ = &mut self.config_descargas.aviso_espacio_gb;
                *d_ = escala(&AVISOS_ESPACIO, *d_, d);
            }
            // Se editan aparte (Intro).
            Opcion::Reproductor | Opcion::Grupos | Opcion::Teclas => return,
        }
        self.opcion_cambiada(o);
    }

    fn opcion_a_defecto(&mut self, o: Opcion) {
        let (di, dr) = (ConfigInterfaz::default(), ConfigReproductor::default());
        let (i, r) = (&mut self.config_interfaz, &mut self.config_reproductor);
        match o {
            Opcion::Idioma => i.idioma = di.idioma,
            Opcion::Titulos => i.titulos = di.titulos,
            Opcion::Seccion => i.seccion = di.seccion,
            Opcion::Lista => i.lista = di.lista,
            Opcion::Orden => i.orden = di.orden,
            Opcion::NotaAlTerminar => i.nota_al_terminar = di.nota_al_terminar,
            Opcion::IntervaloBiblioteca => i.intervalo_biblioteca = di.intervalo_biblioteca,
            Opcion::IntervaloDescargas => i.intervalo_descargas = di.intervalo_descargas,
            Opcion::Umbral => r.umbral_visto = dr.umbral_visto,
            Opcion::Retroceso => r.retroceso = dr.retroceso,
            Opcion::Olvidar => r.olvidar_dias = dr.olvidar_dias,
            Opcion::Reproductor => r.programa = dr.programa,
            Opcion::Subs => self.config_descargas.subs = Exigencia::default(),
            Opcion::BuscarEn => self.config_descargas.solo_nekobt = false,
            Opcion::AvisoEspacio => {
                self.config_descargas.aviso_espacio_gb =
                    crate::config::ConfigDescargas::default().aviso_espacio_gb
            }
            Opcion::Resolucion => self.config_descargas.resolucion = None,
            Opcion::Grupos => return self.guardar_grupos(Vec::new()),
            Opcion::Teclas => {
                self.teclado = std::sync::Arc::new(Teclado::default());
                if self.guardar_config
                    && let Err(e) = config::guardar_teclas("", "", None)
                {
                    self.avisar_error(
                        t!("No se pudo guardar la opción: %{e}", e = e : {:#}).to_string(),
                    );
                }
                return;
            }
        }
        self.opcion_cambiada(o);
    }

    /// Aplica lo que haga falta al momento y lo guarda en config.toml.
    fn opcion_cambiada(&mut self, o: Opcion) {
        match o {
            Opcion::Idioma => crate::idioma::aplicar(self.config_interfaz.idioma),
            // El orden por título depende de cuál se muestra.
            Opcion::Titulos => self.conservando_fila(Seccion::Lista, |app| {
                aw_comun::anilist::fijar_estilo_titulo(app.config_interfaz.titulos);
            }),
            Opcion::Retroceso => self.posiciones.retroceso = self.config_reproductor.retroceso,
            Opcion::Reproductor => {
                self.reproductor = reproductor::desde_config(&self.config_reproductor);
            }
            Opcion::Resolucion => {
                self.conservando_fila(Seccion::Torrents, Self::ordenar_torrents);
            }
            Opcion::Subs => {
                self.conservando_fila(Seccion::Torrents, Self::ordenar_torrents);
                // De lo que haya repetido, la copia que se reproduce.
                self.descargados = servidor::agrupar(&self.archivos, self.config_descargas.subs);
            }
            // Se vuelve a buscar al ir a Torrents.
            Opcion::BuscarEn => self.torrents.por_buscar(),
            Opcion::AvisoEspacio => {
                self.espacio_avisado = false;
                self.revisar_espacio();
            }
            _ => {}
        }
        if !self.guardar_config {
            return;
        }
        let defecto = self.opcion_por_defecto(o);
        let (i, r) = (&self.config_interfaz, &self.config_reproductor);
        let (tabla, clave, valor): (&str, &str, toml_edit::Value) = match o {
            Opcion::Idioma => ("interfaz", "idioma", en_toml(&i.idioma)),
            Opcion::Titulos => ("interfaz", "titulos", en_toml(&i.titulos)),
            Opcion::Seccion => ("interfaz", "seccion", en_toml(&i.seccion)),
            Opcion::Lista => ("interfaz", "lista", en_toml(&i.lista)),
            Opcion::Orden => ("interfaz", "orden", en_toml(&i.orden)),
            Opcion::NotaAlTerminar => ("interfaz", "nota_al_terminar", i.nota_al_terminar.into()),
            Opcion::IntervaloBiblioteca => (
                "interfaz",
                "intervalo_biblioteca",
                (i.intervalo_biblioteca as i64).into(),
            ),
            Opcion::IntervaloDescargas => (
                "interfaz",
                "intervalo_descargas",
                (i.intervalo_descargas as i64).into(),
            ),
            Opcion::Umbral => ("reproductor", "umbral_visto", r.umbral_visto.into()),
            Opcion::Retroceso => ("reproductor", "retroceso", r.retroceso.into()),
            Opcion::Olvidar => (
                "reproductor",
                "olvidar_dias",
                (r.olvidar_dias as i64).into(),
            ),
            Opcion::Reproductor => {
                // Antes se llamaba `mpv`: quitarla para que no estén las dos.
                let _ = config::guardar_opcion("reproductor", "mpv", None);
                ("reproductor", "programa", r.programa.as_str().into())
            }
            Opcion::Subs => ("descargas", "subs", en_toml(&self.config_descargas.subs)),
            Opcion::BuscarEn => (
                "descargas",
                "solo_nekobt",
                self.config_descargas.solo_nekobt.into(),
            ),
            Opcion::AvisoEspacio => (
                "descargas",
                "aviso_espacio_gb",
                (self.config_descargas.aviso_espacio_gb as i64).into(),
            ),
            Opcion::Resolucion => (
                "descargas",
                "resolucion",
                self.config_descargas
                    .resolucion
                    .as_deref()
                    .unwrap_or_default()
                    .into(),
            ),
            Opcion::Grupos | Opcion::Teclas => return,
        };
        if let Err(e) = config::guardar_opcion(tabla, clave, (!defecto).then_some(valor)) {
            self.avisar_error(t!("No se pudo guardar la opción: %{e}", e = e : {:#}).to_string());
        }
    }
}

impl App {
    fn tecla_editor_teclas(&mut self, t: KeyEvent) {
        let Some(mut ed) = self.opciones.teclas.take() else {
            return;
        };
        let def = &DEFS[ed.sel.min(DEFS.len() - 1)];
        if ed.capturando {
            ed.capturando = false;
            if t.code != KeyCode::Esc {
                ed.aviso = Some(self.asignar_tecla(def, Combo::de(&t)));
            }
            self.opciones.teclas = Some(ed);
            return;
        }
        if t.code == KeyCode::Esc {
            return;
        }
        // Las flechas siempre mueven aquí, aunque se hayan quitado de «moverse».
        let d = match t.code {
            KeyCode::Down => Some(1),
            KeyCode::Up => Some(-1),
            _ => self.teclado.desplazamiento(&t),
        };
        if let Some(d) = d {
            ed.sel = ed.sel.saturating_add_signed(d).min(DEFS.len() - 1);
            ed.aviso = None;
            self.opciones.teclas = Some(ed);
            return;
        }
        match self.teclado.accion(Contexto::Teclas, &t) {
            Some(Accion::Cerrar) => return,
            Some(Accion::Añadir) => {
                ed.capturando = true;
                ed.aviso = None;
            }
            Some(Accion::Quitar) => {
                self.cambiar_teclas(def, Vec::new());
                ed.aviso = None;
            }
            Some(Accion::PorDefecto) => {
                self.cambiar_teclas(def, de_fabrica(def));
                ed.aviso = None;
            }
            _ => {}
        }
        self.opciones.teclas = Some(ed);
    }

    /// Añade una tecla a una acción, si se puede. Devuelve el aviso (texto, ¿error?).
    fn asignar_tecla(&mut self, def: &Def, c: Combo) -> (String, bool) {
        if let Some(motivo) = prohibida(def.contexto, &c) {
            return (motivo.into(), true);
        }
        let mut teclas = self.teclado.teclas(def.contexto, def.accion).to_vec();
        if teclas.contains(&c) {
            return (String::new(), false);
        }
        let choques = self.teclado.choques(def.contexto, def.accion, c);
        if let Some((_, a)) = choques.iter().find(|(ctx, _)| *ctx == def.contexto) {
            return (
                t!(
                    "%{tecla} ya es «%{accion}» aquí: quítasela primero",
                    tecla = c.texto(),
                    accion = a.descripcion()
                )
                .into(),
                true,
            );
        }
        teclas.push(c);
        self.cambiar_teclas(def, teclas);
        match choques.first() {
            Some((ctx, a)) => {
                let mut texto: String = t!(
                    "Ojo: %{tecla} también es «%{accion}» en «%{contexto}»",
                    tecla = c.texto(),
                    accion = a.descripcion(),
                    contexto = ctx.nombre()
                )
                .into();
                if choques.len() > 1 {
                    texto.push_str(&t!(" (y %{n} más)", n = choques.len() - 1));
                }
                (texto, true)
            }
            None => (String::new(), false),
        }
    }

    /// Cambia las teclas de una acción, al momento y en config.toml.
    fn cambiar_teclas(&mut self, def: &Def, nuevas: Vec<Combo>) {
        let de_fabrica = nuevas == de_fabrica(def);
        let texto: Vec<String> = nuevas.iter().map(Combo::escribir).collect();
        self.teclado =
            std::sync::Arc::new(self.teclado.con_teclas(def.contexto, def.accion, nuevas));
        if !self.guardar_config {
            return;
        }
        let valor = (!de_fabrica).then_some(texto.as_slice());
        if let Err(e) = config::guardar_teclas(def.contexto.clave(), def.clave, valor) {
            self.avisar_error(t!("No se pudo guardar la opción: %{e}", e = e : {:#}).to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::app::pruebas::*;

    #[test]
    fn escalas() {
        assert_eq!(escala(&[1, 2, 3], 2, 1), 3);
        assert_eq!(escala(&[1, 2, 3], 3, 1), 3);
        assert_eq!(escala(&[1, 2, 3], 1, -1), 1);
        // Un valor puesto a mano: el primer paso va al de la escala más cercano.
        assert_eq!(escala(&[10, 20, 30], 15, 1), 20);
        assert_eq!(escala(&[10, 20, 30], 15, -1), 10);
        assert_eq!(escala(&[10, 20, 30], 99, -1), 30);
        assert_eq!(ciclo(&[1, 2, 3], 3, 1), 1);
        assert_eq!(ciclo(&[1, 2, 3], 1, -1), 3);
    }

    #[test]
    fn cambiar_opciones() {
        let mut app = app_con_servidor();
        pulsar(&mut app, KeyCode::F(6));
        assert!(app.seccion == Seccion::Opciones);
        // Sección al abrir: Lista → Biblioteca, y vuelta al valor por defecto con d.
        while app.opciones.seleccionada() != Opcion::Seccion {
            pulsar(&mut app, KeyCode::Down);
        }
        pulsar(&mut app, KeyCode::Right);
        assert_eq!(app.config_interfaz.seccion, Seccion::Biblioteca);
        assert!(!app.opcion_por_defecto(Opcion::Seccion));
        pulsar(&mut app, KeyCode::Char('d'));
        assert!(app.opcion_por_defecto(Opcion::Seccion));
        // El retroceso se aplica al momento a las posiciones.
        while app.opciones.seleccionada() != Opcion::Retroceso {
            pulsar(&mut app, KeyCode::Down);
        }
        pulsar(&mut app, KeyCode::Right);
        assert_eq!(app.posiciones.retroceso, 10.0);
        // El reproductor se escribe; Esc no cambia nada.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.opciones.seleccionada(), Opcion::Reproductor);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('2'));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.config_reproductor.programa, "mpv");
        pulsar(&mut app, KeyCode::Enter);
        // Lo que hay sale seleccionado, así que se sustituye al escribir. Mientras se escribe,
        // ni «?» abre la ayuda ni «q» sale.
        escribir(&mut app, "?q");
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.config_reproductor.programa, "?q");
        assert!(!app.saliendo());
        let p = pantalla(&mut app, 100, 30);
        assert!(p.contains("?q") && p.contains("Reproducción"), "{p}");
    }

    #[test]
    fn dice_si_el_servidor_es_de_antes() {
        let mut app = app_con_servidor();
        pulsar(&mut app, KeyCode::F(6));
        let mut llega = |compilacion| {
            app.recibir(Mensaje::Biblioteca(Ok(Biblioteca {
                compilacion,
                ..biblioteca(vec![])
            })));
            pantalla(&mut app, 120, 50)
        };
        let nuestra = aw_servidor::compilacion();
        let otra = |fecha| aw_comun::api::Compilacion {
            huella: "otra".into(),
            fecha,
        };
        let p = llega(Some(nuestra.clone()));
        assert!(!p.contains("Versión"), "{p}");
        for vieja in [None, Some(otra(nuestra.fecha - 1))] {
            let p = llega(vieja);
            assert!(p.contains("el servidor es de antes que este aw"), "{p}");
        }
        let p = llega(Some(otra(nuestra.fecha + 1)));
        assert!(p.contains("este aw es de antes que el servidor"), "{p}");
        // Al actualizarlo, con `aw` abierto, deja de decirlo.
        let p = llega(Some(nuestra.clone()));
        assert!(!p.contains("Versión"), "{p}");
    }

    #[test]
    fn editor_de_teclas() {
        use crate::tui::teclado::{Accion as A, Contexto as C};
        let mut app = app_con_servidor();
        pulsar(&mut app, KeyCode::F(6));
        while app.opciones.seleccionada() != Opcion::Teclas {
            pulsar(&mut app, KeyCode::Down);
        }
        assert_eq!(app.valor_opcion(Opcion::Teclas), "las de fábrica");
        pulsar(&mut app, KeyCode::Enter);
        let i = DEFS
            .iter()
            .position(|d| d.contexto == C::Lista && d.accion == A::Salir)
            .unwrap();
        app.opciones.teclas.as_mut().unwrap().sel = i;
        // Añadir w a «salir» de la Lista.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('w'));
        assert_eq!(app.teclado.todas(C::Lista, A::Salir), "q  w");
        // Esc mientras se espera la tecla no cambia nada; y no cierra el editor.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.opciones.teclas.is_some());
        assert_eq!(app.teclado.todas(C::Lista, A::Salir), "q  w");
        // Números y teclas de otra acción del mismo sitio, no.
        for k in [KeyCode::Char('5'), KeyCode::Char('h')] {
            pulsar(&mut app, KeyCode::Enter);
            pulsar(&mut app, k);
            let ed = app.opciones.teclas.as_ref().unwrap();
            assert!(ed.aviso.as_ref().is_some_and(|(_, error)| *error));
        }
        assert_eq!(app.teclado.todas(C::Lista, A::Salir), "q  w");
        // Quitar todas y volver a las de fábrica.
        pulsar(&mut app, KeyCode::Char('x'));
        assert_eq!(app.teclado.teclas(C::Lista, A::Salir), &[]);
        assert_eq!(app.teclas_cambiadas(), 1);
        pulsar(&mut app, KeyCode::Char('d'));
        assert_eq!(app.teclado.todas(C::Lista, A::Salir), "q");
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.opciones.teclas.is_none());
        assert!(app.seccion == Seccion::Opciones);
    }

    #[test]
    fn en_un_campo_de_texto_no_vale_una_letra() {
        use crate::tui::teclado::{Combo, Contexto as C};
        let letra = Combo::leer("a").unwrap();
        assert!(prohibida(C::Campo, &letra).is_some());
        assert!(prohibida(C::Lista, &letra).is_none());
        assert!(prohibida(C::Campo, &Combo::leer("ctrl+a").unwrap()).is_none());
        assert!(prohibida(C::Lista, &Combo::leer("ctrl+c").unwrap()).is_some());
    }
}
