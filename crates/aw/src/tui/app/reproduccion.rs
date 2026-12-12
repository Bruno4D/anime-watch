//! Reproducir episodios del servidor en mpv y marcarlos como vistos en AniList.

use super::*;
use crate::posiciones;
use crate::reproductor::{Evento, Peticion};

/// Menú para gestionar los episodios descargados: verlos o borrarlos.
pub struct ElegirEpisodio {
    pub media_id: u64,
    pub titulo: String,
    pub opciones: Vec<OpcionEpisodio>,
    pub lista: ListState,
    /// Episodios marcados para borrar.
    pub marcados: std::collections::BTreeSet<u32>,
}

pub struct OpcionEpisodio {
    pub episodio: u32,
    pub archivo: Archivo,
    pub visto: bool,
    /// Por dónde ibas, si lo dejaste a medias.
    pub posicion: Option<f64>,
}

impl App {
    /// Abre el menú con los episodios en el servidor del anime seleccionado (o de la ficha).
    pub(super) fn elegir_episodio(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error(t!("Este anime no está en tu lista").into());
        };
        if self.servidor.is_none() {
            return self.avisar_error(
                t!("No hay servidor configurado: añade [servidor] a ~/.config/aw/config.toml")
                    .into(),
            );
        }
        let e = &self.mi_lista.entradas[i];
        let (id, titulo, progreso) = (e.media.id, e.media.titulo.visible().to_string(), e.progreso);
        let Some(eps) = self.descargados.get(&id).filter(|m| !m.is_empty()) else {
            return self.avisar_error(
                t!(
                    "No hay episodios de «%{titulo}» en el servidor",
                    titulo = titulo
                )
                .into(),
            );
        };
        let opciones: Vec<OpcionEpisodio> = eps
            .iter()
            .map(|(&ep, archivo)| OpcionEpisodio {
                episodio: ep,
                archivo: archivo.clone(),
                visto: ep <= progreso,
                posicion: self.posiciones.inicio(id, ep),
            })
            .collect();
        // Empieza en el siguiente por ver (o el primero sin ver, o el último).
        let pos = opciones
            .iter()
            .position(|o| o.episodio > progreso)
            .unwrap_or(opciones.len() - 1);
        self.modo = Modo::Episodios(Box::new(ElegirEpisodio {
            media_id: id,
            titulo,
            opciones,
            lista: ListState::default().with_selected(Some(pos)),
            marcados: Default::default(),
        }));
    }

    pub(super) fn tecla_episodios(&mut self, t: KeyEvent, mut m: Box<ElegirEpisodio>) {
        let n = m.opciones.len();
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Cancelar)
        } else {
            self.teclado.accion(Contexto::Episodios, &t)
        };
        match accion {
            Some(Accion::Cancelar) => {}
            Some(Accion::Reproducir) => {
                let Some(o) = m.lista.selected().and_then(|i| m.opciones.get(i)) else {
                    return;
                };
                self.reproducir(&o.archivo, m.media_id, o.episodio, &m.titulo);
            }
            // Marcar o desmarcar para borrar (sin moverse).
            Some(Accion::Marcar) => {
                let actual = m.lista.selected().unwrap_or(0);
                if let Some(o) = m.opciones.get(actual)
                    && !m.marcados.remove(&o.episodio)
                {
                    m.marcados.insert(o.episodio);
                }
                self.modo = Modo::Episodios(m);
            }
            Some(Accion::MarcarTodos) => {
                if m.marcados.len() == n {
                    m.marcados.clear();
                } else {
                    m.marcados = m.opciones.iter().map(|o| o.episodio).collect();
                }
                self.modo = Modo::Episodios(m);
            }
            // Borrar los episodios ya vistos (como «x» en la Lista).
            Some(Accion::BorrarVistos) => self.borrar_vistos(),
            // Borrar los marcados o, si no hay ninguno, el seleccionado.
            Some(Accion::Borrar) => {
                let eps: Vec<u32> = if m.marcados.is_empty() {
                    m.lista
                        .selected()
                        .and_then(|i| m.opciones.get(i))
                        .map(|o| vec![o.episodio])
                        .unwrap_or_default()
                } else {
                    m.marcados.iter().copied().collect()
                };
                self.borrar_episodios(m.media_id, m.titulo.clone(), &eps);
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    let actual = m.lista.selected().unwrap_or(0);
                    m.lista
                        .select(Some(actual.saturating_add_signed(d).min(n - 1)));
                }
                self.modo = Modo::Episodios(m);
            }
        }
    }

    /// Reproduce el siguiente episodio por ver del anime seleccionado (o de la ficha abierta).
    pub(super) fn reproducir_siguiente(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error(t!("Este anime no está en tu lista").into());
        };
        let e = &self.mi_lista.entradas[i];
        let (id, titulo) = (e.media.id, e.media.titulo.visible().to_string());
        // Si ya está completado, «siguiente» es volver a empezar.
        let ep = if e.estado == Estado::Completed {
            1
        } else {
            e.progreso + 1
        };
        if self.servidor.is_none() {
            return self.avisar_error(
                t!("No hay servidor configurado: añade [servidor] a ~/.config/aw/config.toml")
                    .into(),
            );
        }
        let Some(archivo) = self.descargados.get(&id).and_then(|m| m.get(&ep)).cloned() else {
            return self.avisar_error(
                t!(
                    "El episodio %{ep} de «%{titulo}» no está en el servidor",
                    ep = ep,
                    titulo = titulo
                )
                .into(),
            );
        };
        self.reproducir(&archivo, id, ep, &titulo);
    }

    /// Reproduce un archivo concreto como episodio `ep` del anime `media_id`.
    pub(super) fn reproducir(&mut self, archivo: &Archivo, media_id: u64, ep: u32, titulo: &str) {
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        if self.reproduciendo.is_some() {
            return self.avisar_error(t!("Ya hay un episodio abierto en mpv").into());
        }
        self.reproduciendo = Some((media_id, ep));
        let inicio = (media_id != 0)
            .then(|| self.posiciones.inicio(media_id, ep))
            .flatten();
        let peticion = Peticion {
            url: servidor.url_ver(&archivo.ruta),
            token: servidor.token().to_string(),
            titulo: format!("{titulo} — {ep}"),
            inicio,
        };
        let (rep, umbral) = (
            self.reproductor.clone(),
            self.config_reproductor.umbral_visto,
        );
        let tx = self.tx.clone();
        tokio::spawn(async move {
            reproductor::reproducir(&*rep, umbral, peticion, |evento| {
                let _ = tx.send(Mensaje::Reproductor {
                    media_id,
                    episodio: ep,
                    evento,
                });
            })
            .await;
        });
        let desde = inicio.map_or(String::new(), |s| {
            t!(
                " (sigue en %{tiempo})",
                tiempo = posiciones::texto_tiempo(s)
            )
            .into()
        });
        if media_id == 0 {
            self.avisar(t!("Reproduciendo «%{titulo}»", titulo = titulo).into());
        } else {
            self.avisar(
                t!(
                    "Reproduciendo «%{titulo}», episodio %{ep}%{desde}",
                    titulo = titulo,
                    ep = ep,
                    desde = desde
                )
                .into(),
            );
        }
    }

    pub(super) fn evento_reproductor(&mut self, media_id: u64, episodio: u32, evento: Evento) {
        match evento {
            Evento::Visto => {
                self.posiciones.olvidar(media_id, episodio);
                self.marcar_visto(media_id, episodio);
            }
            Evento::Posicion(s) => self.posiciones.apuntar(media_id, episodio, s),
            Evento::Cerrado => self.reproduciendo = None,
            Evento::Error(e) => self.avisar_error(e),
        }
    }

    /// Pone el progreso en `episodio` si estaba por debajo (con los cambios de estado automáticos).
    fn marcar_visto(&mut self, media_id: u64, episodio: u32) {
        // Antes de cambiar nada: el cambio de estado puede sacarla de la pestaña.
        let id_sel = self.seleccionada().map(|e| e.media.id);
        let Some(c) = self.mi_lista.marcar_visto(media_id, episodio) else {
            return;
        };
        let estado = c.estado.map_or("".into(), |e| e.nombre());
        self.avisar(
            t!(
                "«%{titulo}»: episodio %{ep} visto (%{estado})",
                titulo = c.titulo,
                ep = episodio,
                estado = estado
            )
            .into(),
        );
        self.reseleccionar(id_sel);
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{self, app_con, archivo, config_con_servidor, pantalla, pulsar};
    use super::*;

    fn app() -> App {
        let mut app = app_con(config_con_servidor());
        let mut e = pruebas::entrada(7, "Dandadan");
        e.progreso = 2;
        app.mi_lista.entradas = vec![e, pruebas::entrada(8, "Sin nada")];
        app.lista.tabla.select(Some(0));
        let a = |ep: u32| Archivo {
            media_id: Some(7),
            episodio: Some(ep),
            ..archivo(&format!("Dandadan/Dandadan - {ep:02}.mkv"))
        };
        app.descargados = servidor::agrupar(&[a(1), a(2), a(3), a(5)]);
        app
    }

    #[test]
    fn elegir_episodio_descargado() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('v'));
        let Modo::Episodios(m) = &app.modo else {
            panic!("debe abrirse el menú de episodios");
        };
        let eps: Vec<u32> = m.opciones.iter().map(|o| o.episodio).collect();
        assert_eq!(eps, [1, 2, 3, 5]);
        // Empieza en el siguiente por ver (el 3).
        assert_eq!(m.lista.selected(), Some(2));
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Dandadan - 05.mkv") && p.contains("visto"),
            "{p}"
        );
        pulsar(&mut app, KeyCode::Char('g'));
        let Modo::Episodios(m) = &app.modo else {
            panic!()
        };
        assert_eq!(m.lista.selected(), Some(0));
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
    }

    #[test]
    fn sin_episodios_avisa() {
        let mut app = app();
        app.lista.tabla.select(Some(1));
        pulsar(&mut app, KeyCode::Char('v'));
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.aviso.as_ref().is_some_and(|a| a.error));
    }

    #[test]
    fn borrar_episodios_elegidos() {
        let mut app = pruebas::app_con_servidor();
        app.descargados = servidor::agrupar(&app.archivos);
        // Una versión antigua del 3 también se borra.
        app.archivos
            .push(pruebas::archivo_de("Serie/03v0.mkv", 7, 3));
        pulsar(&mut app, KeyCode::Char('v'));
        // Empieza en el 3 (el siguiente por ver): marcar el 3 y el 1 (espacio no se mueve).
        pulsar(&mut app, KeyCode::Char(' '));
        pulsar(&mut app, KeyCode::Char('g'));
        pulsar(&mut app, KeyCode::Char(' '));
        let Modo::Episodios(m) = &app.modo else {
            panic!("debería seguir el menú")
        };
        assert_eq!(m.marcados.iter().copied().collect::<Vec<_>>(), [1, 3]);
        assert!(pantalla(&mut app, 120, 20).contains("2 marcado(s)"));
        pulsar(&mut app, KeyCode::Char('d'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/03.mkv", "Serie/03v0.mkv"]);
        assert!(c.lineas.iter().any(|l| l.contains("no has visto")));
    }

    #[test]
    fn borrar_el_episodio_seleccionado_sin_marcas() {
        let mut app = pruebas::app_con_servidor();
        app.descargados = servidor::agrupar(&app.archivos);
        pulsar(&mut app, KeyCode::Char('v'));
        pulsar(&mut app, KeyCode::Char('k'));
        pulsar(&mut app, KeyCode::Delete);
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(c.rutas, ["Serie/02.mkv"]);
        assert!(!c.lineas.iter().any(|l| l.contains("no has visto")));
    }

    #[test]
    fn x_en_el_menu_borra_los_vistos() {
        let mut app = pruebas::app_con_servidor();
        app.descargados = servidor::agrupar(&app.archivos);
        pulsar(&mut app, KeyCode::Char('v'));
        pulsar(&mut app, KeyCode::Char(' '));
        let Modo::Episodios(m) = &app.modo else {
            panic!("debería seguir el menú")
        };
        // Espacio marca sin moverse.
        assert_eq!(m.lista.selected(), Some(2));
        pulsar(&mut app, KeyCode::Char('x'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
    }
}
