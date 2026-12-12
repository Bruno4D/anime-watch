//! Sección «Opciones»: lo que antes había que cambiar en config.toml. Cada cambio se aplica
//! y se guarda al momento (solo lo distinto del valor por defecto; el resto del archivo no se
//! toca). Dónde está la biblioteca solo se muestra: eso se cambia con `aw configurar`.

use std::borrow::Cow;

use crate::config::{ConfigInterfaz, ConfigReproductor};
use crate::idioma::Idioma;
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
    IntervaloBiblioteca,
    IntervaloDescargas,
    Umbral,
    Retroceso,
    Olvidar,
    Mpv,
    Subs,
    Resolucion,
    Grupos,
}

/// Apartados en que se agrupan las opciones.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Apartado {
    Interfaz,
    Reproduccion,
    Descargas,
}

impl Apartado {
    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Apartado::Interfaz => t!("Interfaz"),
            Apartado::Reproduccion => t!("Reproducción"),
            Apartado::Descargas => t!("Descargas"),
        }
    }
}

impl Opcion {
    pub const TODAS: [Opcion; 14] = [
        Opcion::Idioma,
        Opcion::Titulos,
        Opcion::Seccion,
        Opcion::Lista,
        Opcion::Orden,
        Opcion::IntervaloBiblioteca,
        Opcion::IntervaloDescargas,
        Opcion::Umbral,
        Opcion::Retroceso,
        Opcion::Olvidar,
        Opcion::Mpv,
        Opcion::Subs,
        Opcion::Resolucion,
        Opcion::Grupos,
    ];

    pub fn apartado(self) -> Apartado {
        match self {
            Opcion::Idioma
            | Opcion::Titulos
            | Opcion::Seccion
            | Opcion::Lista
            | Opcion::Orden
            | Opcion::IntervaloBiblioteca
            | Opcion::IntervaloDescargas => Apartado::Interfaz,
            Opcion::Umbral | Opcion::Retroceso | Opcion::Olvidar | Opcion::Mpv => {
                Apartado::Reproduccion
            }
            Opcion::Subs | Opcion::Resolucion | Opcion::Grupos => Apartado::Descargas,
        }
    }

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Opcion::Idioma => t!("Idioma"),
            Opcion::Titulos => t!("Títulos"),
            Opcion::Seccion => t!("Sección al abrir aw"),
            Opcion::Lista => t!("Pestaña de la Lista al abrir"),
            Opcion::Orden => t!("Orden de la Lista al abrir"),
            Opcion::IntervaloBiblioteca => t!("Actualizar la biblioteca cada"),
            Opcion::IntervaloDescargas => t!("Actualizar las descargas cada"),
            Opcion::Umbral => t!("Cuenta como visto al llegar al"),
            Opcion::Retroceso => t!("Al seguir un episodio, retroceder"),
            Opcion::Olvidar => t!("Olvidar por dónde ibas tras"),
            Opcion::Mpv => t!("Programa mpv"),
            Opcion::Subs => t!("Subtítulos exigidos"),
            Opcion::Resolucion => t!("Resolución preferida"),
            Opcion::Grupos => t!("Grupos preferidos"),
        }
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
            Opcion::IntervaloBiblioteca => {
                t!("Cada cuánto se pregunta al servidor qué hay en la biblioteca.")
            }
            Opcion::IntervaloDescargas => {
                t!("Cada cuánto se actualizan las descargas de qBittorrent en Torrents.")
            }
            Opcion::Umbral => {
                t!("Al cerrar mpv pasado este punto del episodio, se apunta como visto en AniList.")
            }
            Opcion::Retroceso => {
                t!("Al volver a un episodio a medias, empieza un poco antes de donde lo dejaste.")
            }
            Opcion::Olvidar => {
                t!("Lo que lleva más de esto sin tocarse empieza desde el principio (al abrir aw).")
            }
            Opcion::Mpv => t!("Nombre o ruta del ejecutable de mpv."),
            Opcion::Subs => t!(
                "Las descargas automáticas solo bajan episodios con estos subtítulos confirmados \
                 (las que actives o cambies desde ahora). También ordena Torrents y avisa de lo \
                 que llega sin ellos."
            ),
            Opcion::Resolucion => t!("Los torrents de esta resolución salen antes en Torrents."),
            Opcion::Grupos => {
                t!("Sus torrents salen antes en Torrents, en este orden.")
            }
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
    /// Texto que se está editando (mpv).
    pub editando: Option<Campo>,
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
            Opcion::IntervaloBiblioteca => segundos(i.intervalo_biblioteca),
            Opcion::IntervaloDescargas => segundos(i.intervalo_descargas),
            Opcion::Umbral => format!("{:.0} %", r.umbral_visto * 100.0),
            Opcion::Retroceso => t!("%{n} s", n = r.retroceso).into(),
            Opcion::Olvidar => t!("%{n} días", n = r.olvidar_dias).into(),
            Opcion::Mpv => r.mpv.clone(),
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
            Opcion::IntervaloBiblioteca => i.intervalo_biblioteca == di.intervalo_biblioteca,
            Opcion::IntervaloDescargas => i.intervalo_descargas == di.intervalo_descargas,
            Opcion::Umbral => r.umbral_visto == dr.umbral_visto,
            Opcion::Retroceso => r.retroceso == dr.retroceso,
            Opcion::Olvidar => r.olvidar_dias == dr.olvidar_dias,
            Opcion::Mpv => r.mpv == dr.mpv,
            Opcion::Subs => self.config_descargas.subs == Exigencia::default(),
            Opcion::Resolucion => self.config_descargas.resolucion.is_none(),
            Opcion::Grupos => self.config_descargas.grupos_preferidos.is_empty(),
        }
    }

    pub(super) fn tecla_opciones(&mut self, t: KeyEvent) {
        if let Some(mut campo) = self.opciones.editando.take() {
            let teclado = self.teclado.clone();
            if t.code == KeyCode::Esc {
                return;
            }
            if teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) {
                let texto = campo.trim().to_string();
                if !texto.is_empty() {
                    self.config_reproductor.mpv = texto;
                    self.opcion_cambiada(Opcion::Mpv);
                }
                return;
            }
            campo.tecla(&t, &teclado);
            self.opciones.editando = Some(campo);
            return;
        }
        if let Some(d) = self.teclado.desplazamiento(&t) {
            let n = Opcion::TODAS.len() as isize;
            self.opciones.sel = (self.opciones.sel as isize + d).clamp(0, n - 1) as usize;
            return;
        }
        let o = self.opciones.seleccionada();
        match self.teclado.accion(Contexto::Opciones, &t) {
            Some(Accion::Salir) => self.salir(),
            Some(Accion::Anterior) => self.cambiar_opcion(o, -1),
            Some(Accion::Siguiente) => self.cambiar_opcion(o, 1),
            Some(Accion::Elegir) => match o {
                Opcion::Mpv => {
                    self.opciones.editando = Some(Campo::new(self.config_reproductor.mpv.clone()))
                }
                Opcion::Grupos => self.abrir_grupos(),
                _ => self.cambiar_opcion(o, 1),
            },
            Some(Accion::Quitar) => self.opcion_a_defecto(o),
            _ => {}
        }
    }

    fn cambiar_opcion(&mut self, o: Opcion, d: isize) {
        let i = &mut self.config_interfaz;
        let r = &mut self.config_reproductor;
        match o {
            Opcion::Idioma => i.idioma = ciclo(&IDIOMAS, i.idioma, d),
            Opcion::Titulos => i.titulos = ciclo(&EstiloTitulo::TODOS, i.titulos, d),
            Opcion::Seccion => i.seccion = ciclo(&Seccion::TODAS, i.seccion, d),
            Opcion::Lista => i.lista = ciclo(&Grupo::TODOS, i.lista, d),
            Opcion::Orden => i.orden = ciclo(&Orden::TODOS, i.orden, d),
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
            // Se editan aparte (Intro).
            Opcion::Mpv | Opcion::Grupos => return,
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
            Opcion::IntervaloBiblioteca => i.intervalo_biblioteca = di.intervalo_biblioteca,
            Opcion::IntervaloDescargas => i.intervalo_descargas = di.intervalo_descargas,
            Opcion::Umbral => r.umbral_visto = dr.umbral_visto,
            Opcion::Retroceso => r.retroceso = dr.retroceso,
            Opcion::Olvidar => r.olvidar_dias = dr.olvidar_dias,
            Opcion::Mpv => r.mpv = dr.mpv,
            Opcion::Subs => self.config_descargas.subs = Exigencia::default(),
            Opcion::Resolucion => self.config_descargas.resolucion = None,
            Opcion::Grupos => return self.guardar_grupos(Vec::new()),
        }
        self.opcion_cambiada(o);
    }

    /// Aplica lo que haga falta al momento y lo guarda en config.toml.
    fn opcion_cambiada(&mut self, o: Opcion) {
        match o {
            Opcion::Idioma => crate::idioma::aplicar(self.config_interfaz.idioma),
            Opcion::Titulos => {
                aw_comun::anilist::fijar_estilo_titulo(self.config_interfaz.titulos);
                // El orden por título depende de cuál se muestra.
                self.ajustar_seleccion();
            }
            Opcion::Retroceso => self.posiciones.retroceso = self.config_reproductor.retroceso,
            Opcion::Mpv => {
                self.reproductor = reproductor::desde_config(&self.config_reproductor);
            }
            Opcion::Resolucion | Opcion::Subs => {
                let prefs = self.config_descargas.clone();
                self.torrents.ordenar(&prefs, true);
            }
            _ => {}
        }
        if cfg!(test) {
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
            Opcion::Mpv => ("reproductor", "mpv", r.mpv.as_str().into()),
            Opcion::Subs => ("descargas", "subs", en_toml(&self.config_descargas.subs)),
            Opcion::Resolucion => (
                "descargas",
                "resolucion",
                self.config_descargas
                    .resolucion
                    .as_deref()
                    .unwrap_or_default()
                    .into(),
            ),
            Opcion::Grupos => return,
        };
        if let Err(e) = config::guardar_opcion(tabla, clave, (!defecto).then_some(valor)) {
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
        // mpv se edita como texto; Esc no cambia nada.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.opciones.seleccionada(), Opcion::Mpv);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('2'));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.config_reproductor.mpv, "mpv");
        pulsar(&mut app, KeyCode::Enter);
        // Mientras se escribe, ni «?» abre la ayuda ni q sale.
        pulsar(&mut app, KeyCode::Char('?'));
        pulsar(&mut app, KeyCode::Char('q'));
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.config_reproductor.mpv, "mpv?q");
        assert!(!app.saliendo());
        let p = pantalla(&mut app, 100, 30);
        assert!(p.contains("mpv?q"), "{p}");
        assert!(p.contains("Reproducción"), "{p}");
    }
}
