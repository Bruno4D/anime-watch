//! Reproducir episodios del servidor en mpv y marcarlos como vistos en AniList.

use super::*;
use crate::posiciones;
use crate::reproductor::{Evento, Video};
use crate::textos::plural;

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
    /// Abre el menú con los episodios en el servidor del anime de la fila elegida (o de la
    /// ficha), esté o no en tu lista.
    pub(super) fn elegir_episodio(&mut self) {
        let Some(id) = self.media_o_aviso() else {
            return;
        };
        if !self.hay_servidor() {
            return;
        }
        let titulo = self.titulo_visible(id);
        let progreso = self.entrada(id).map_or(0, |e| e.progreso);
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
            Some(Accion::BorrarVistos) => self.borrar_desde(m, |app, _| app.borrar_vistos()),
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
                self.borrar_desde(m, |app, m| {
                    app.borrar_episodios(m.media_id, m.titulo.clone(), &eps);
                });
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    mover_lista(&mut m.lista, n, d);
                }
                self.modo = Modo::Episodios(m);
            }
        }
    }

    /// Reproduce el siguiente episodio por ver del anime de la fila elegida (o de la ficha).
    pub(super) fn reproducir_siguiente(&mut self) {
        let Some(i) = self.objetivo_o_aviso() else {
            return;
        };
        let e = &self.mi_lista.entradas[i];
        // Si ya está completado, «siguiente» es volver a empezar.
        let ep = if e.estado == Estado::Completed {
            1
        } else {
            e.progreso + 1
        };
        self.reproducir_episodio(e.media.id, ep, true);
    }

    /// Reproduce un episodio de ese anime, si está en el servidor.
    pub(super) fn reproducir_episodio(&mut self, media_id: u64, ep: u32, seguidos: bool) {
        if !self.hay_servidor() {
            return;
        }
        let titulo = self.titulo_visible(media_id);
        let eps = self.descargados.get(&media_id);
        let Some(archivo) = eps.and_then(|m| m.get(&ep)).cloned() else {
            return self.avisar_error(
                t!(
                    "El episodio %{ep} de «%{titulo}» no está en el servidor",
                    ep = ep,
                    titulo = titulo
                )
                .into(),
            );
        };
        self.reproducir_lista(&archivo, media_id, ep, &titulo, seguidos);
    }

    /// Reproduce un archivo concreto como episodio `ep` del anime `media_id` y, si aún no lo has
    /// visto, detrás los siguientes.
    pub(super) fn reproducir(&mut self, archivo: &Archivo, media_id: u64, ep: u32, titulo: &str) {
        let seguidos = media_id != 0 && self.sin_ver(media_id, ep);
        self.reproducir_lista(archivo, media_id, ep, titulo, seguidos);
    }

    pub fn nombre_reproductor(&self) -> &str {
        self.reproductor.nombre()
    }

    /// ¿Te falta por ver ese episodio?
    pub(super) fn sin_ver(&self, media_id: u64, ep: u32) -> bool {
        self.entrada(media_id).is_none_or(|e| ep > e.progreso)
    }

    /// Los episodios que se pasan al reproductor: `ep` y, si `seguidos`, los que haya detrás.
    fn lista_de_reproduccion(
        &self,
        archivo: &Archivo,
        media_id: u64,
        ep: u32,
        titulo: &str,
        seguidos: bool,
    ) -> (Vec<u32>, Vec<Video>) {
        let mut eps = vec![(ep, archivo)];
        // Sin saber por dónde va no se sabría cuáles has visto: solo uno.
        if seguidos
            && self.reproductor.sigue_la_posicion()
            && let Some(hay) = self.descargados.get(&media_id)
        {
            eps.extend(servidor::siguientes(hay, ep));
        }
        eps.into_iter()
            .map(|(ep, a)| {
                let video = Video {
                    url: a.ruta.clone(),
                    titulo: format!("{titulo} — {ep}"),
                    inicio: (media_id != 0)
                        .then(|| self.posiciones.inicio(media_id, ep))
                        .flatten(),
                };
                (ep, video)
            })
            .unzip()
    }

    fn reproducir_lista(
        &mut self,
        archivo: &Archivo,
        media_id: u64,
        ep: u32,
        titulo: &str,
        seguidos: bool,
    ) {
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        if self.reproduciendo.is_some() {
            return self.avisar_error(
                t!(
                    "Ya hay un episodio abierto en %{programa}",
                    programa = self.reproductor.nombre()
                )
                .into(),
            );
        }
        self.reproduciendo = Some((media_id, ep));
        let (eps, videos) = self.lista_de_reproduccion(archivo, media_id, ep, titulo, seguidos);
        let (inicio, ultimo) = (videos[0].inicio, eps[eps.len() - 1]);
        let (rep, umbral) = (
            self.reproductor.clone(),
            self.config_reproductor.umbral_visto,
        );
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let avisar = |video: usize, evento| {
                let _ = tx.send(Mensaje::Reproductor {
                    media_id,
                    episodio: eps[video],
                    evento,
                });
            };
            match reproductor::peticion(&*rep, &servidor, videos).await {
                Ok(peticion) => reproductor::reproducir(&*rep, umbral, peticion, avisar).await,
                Err(e) => {
                    avisar(0, Evento::Error(format!("{e:#}")));
                    avisar(0, Evento::Cerrado);
                }
            }
        });
        let mut desde = inicio.map_or(String::new(), |s| {
            t!(
                " (sigue en %{tiempo})",
                tiempo = posiciones::texto_tiempo(s)
            )
            .into()
        });
        if ultimo > ep {
            desde.push_str(&t!(" y detrás hasta el %{ultimo}", ultimo = ultimo));
        }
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
            Evento::Empieza => self.reproduciendo = Some((media_id, episodio)),
            Evento::Visto => {
                self.posiciones.olvidar(media_id, episodio);
                self.marcar_visto(media_id, episodio);
            }
            Evento::Posicion(s) => self.posiciones.apuntar(media_id, episodio, s),
            Evento::Cerrado => {
                self.reproduciendo = None;
                let sin_marcar = self.sin_marcar.take();
                if matches!(self.modo, Modo::SalirTrasVer) {
                    self.modo = Modo::Normal;
                    return self.salir();
                }
                if let Some(motivo) = sin_marcar {
                    self.avisar_error(motivo);
                }
                if !self.reproductor.sigue_la_posicion() && media_id != 0 {
                    self.avisar(
                        t!(
                            "%{programa} no dice hasta dónde has visto: si terminaste el episodio %{ep}, márcalo con +",
                            programa = self.reproductor.nombre(),
                            ep = episodio
                        )
                        .into(),
                    );
                }
            }
            Evento::Error(e) => {
                // El reproductor solo sabe que no ha podido abrir el vídeo. Si es porque el
                // servidor no responde, se dice eso (ya, o al comprobarlo).
                self.avisar_error(match &self.estado_servidor {
                    EstadoServidor::SinConexion(motivo) => crate::textos::primera_mayuscula(motivo),
                    _ => e,
                });
                self.refrescar_biblioteca();
            }
        }
    }

    /// Pone el progreso en `episodio` si estaba por debajo (con los cambios de estado automáticos).
    /// Si no se puede, el motivo se dice al cerrar el reproductor, que ahora tapa la ventana.
    fn marcar_visto(&mut self, media_id: u64, episodio: u32) {
        self.sin_marcar = self.por_que_no_se_marca(media_id, episodio);
        let antes = self.entrada(media_id).map(|e| e.estado);
        // El cambio de estado puede sacarla de la pestaña.
        let cambio = self.conservando_fila(Seccion::Lista, |app| {
            app.mi_lista.marcar_visto(media_id, episodio)
        });
        let Some(c) = cambio else { return };
        let titulo = self.titulo_visible(media_id);
        self.avisar(match c.estado {
            None => t!(
                "«%{titulo}»: episodio %{ep} visto",
                titulo = titulo,
                ep = episodio
            )
            .into(),
            Some(estado) => t!(
                "«%{titulo}»: episodio %{ep} visto, pasa a %{estado}",
                titulo = titulo,
                ep = episodio,
                estado = estado.nombre()
            )
            .into(),
        });
        self.ofrecer_nota(media_id, antes);
    }

    fn por_que_no_se_marca(&self, media_id: u64, episodio: u32) -> Option<String> {
        // Un archivo sin identificar se abre solo para verlo.
        if media_id == 0 {
            return None;
        }
        let titulo = self.titulo_visible(media_id);
        let Some(e) = self.entrada(media_id) else {
            return Some(
                t!(
                    "«%{titulo}» no está en tu lista: el episodio %{ep} no se ha marcado como visto",
                    titulo = titulo,
                    ep = episodio
                )
                .into(),
            );
        };
        let total = e
            .media
            .episodios
            .filter(|_| e.media.no_llega_al(episodio))?;
        Some(plural!(
            "«%{titulo}» solo tiene %{n} episodio(s): el %{ep} no se ha marcado como visto. ¿Está bien vinculado?",
            titulo = titulo,
            n = total,
            ep = episodio
        ))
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
        app.descargados = servidor::agrupar(&[a(1), a(2), a(3), a(5)], Default::default());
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

    /// Dandadan con 12 episodios, por el 11.
    fn casi_terminado() -> App {
        let mut app = app();
        let e = &mut app.mi_lista.entradas[0];
        e.media.episodios = Some(12);
        e.progreso = 11;
        app
    }

    #[test]
    fn al_terminar_pide_nota() {
        let mut app = casi_terminado();
        // Seleccionado otro: la nota va al que se ha terminado.
        app.lista.tabla.select(Some(1));
        app.marcar_visto(7, 12);
        let Modo::Puntuacion(p) = &app.modo else {
            panic!("debe abrirse la ventana de la nota");
        };
        assert!(p.terminado && p.media_id == 7 && p.nota.is_empty());
        let pant = pantalla(&mut app, 100, 30);
        assert!(pant.contains(" Dandadan · completado "), "{pant}");
        pulsar(&mut app, KeyCode::Char('8'));
        pulsar(&mut app, KeyCode::Char(','));
        pulsar(&mut app, KeyCode::Char('5'));
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Normal));
        assert_eq!(app.entrada(7).unwrap().puntuacion, 85.0);
        assert_eq!(app.entrada(8).unwrap().puntuacion, 0.0);
    }

    #[test]
    fn esc_o_intro_vacio_dejan_sin_nota() {
        for tecla in [KeyCode::Esc, KeyCode::Enter] {
            let mut app = casi_terminado();
            app.marcar_visto(7, 12);
            pulsar(&mut app, tecla);
            assert!(matches!(app.modo, Modo::Normal));
            assert_eq!(app.entrada(7).unwrap().puntuacion, 0.0);
            assert!(!app.aviso.as_ref().is_some_and(|a| a.error), "{tecla:?}");
        }
    }

    #[test]
    fn no_pide_nota_si_ya_tiene_o_esta_desactivado() {
        let mut app = casi_terminado();
        app.mi_lista.entradas[0].puntuacion = 70.0;
        app.marcar_visto(7, 12);
        assert!(matches!(app.modo, Modo::Normal));

        let mut app = casi_terminado();
        app.config_interfaz.nota_al_terminar = false;
        app.marcar_visto(7, 12);
        assert!(matches!(app.modo, Modo::Normal));

        // Un episodio que no es el último, tampoco.
        let mut app = casi_terminado();
        app.marcar_visto(7, 11);
        app.mi_lista.entradas[0].progreso = 10;
        app.marcar_visto(7, 11);
        assert!(matches!(app.modo, Modo::Normal));
    }

    #[test]
    fn con_mas_tambien_pide_nota() {
        let mut app = casi_terminado();
        pulsar(&mut app, KeyCode::Char('+'));
        assert!(matches!(&app.modo, Modo::Puntuacion(p) if p.terminado && p.media_id == 7));
    }

    #[test]
    fn lista_con_los_siguientes_sin_ver() {
        let mut app = app();
        let a = |ep: u32| pruebas::archivo_de(&format!("D/{ep}.mkv"), 7, ep);
        app.descargados =
            servidor::agrupar(&[a(1), a(2), a(3), a(4), a(5), a(7)], Default::default());
        let eps = |app: &App, ep: u32, seguidos: bool| {
            let (eps, videos) = app.lista_de_reproduccion(&a(ep), 7, ep, "D", seguidos);
            assert_eq!(videos.len(), eps.len());
            assert_eq!(videos[0].url, format!("D/{ep}.mkv"));
            assert_eq!(videos[0].titulo, format!("D — {ep}"));
            eps
        };
        // Hasta el hueco: ver el 7 daría por visto el 6.
        assert_eq!(eps(&app, 3, true), [3, 4, 5]);
        assert_eq!(eps(&app, 7, true), [7]);
        assert_eq!(eps(&app, 1, false), [1]);
        // Un reproductor que no dice por dónde va: de uno en uno.
        app.reproductor = reproductor::desde_config(&config::ConfigReproductor {
            programa: "celluloid".into(),
            ..Default::default()
        });
        assert_eq!(eps(&app, 3, true), [3]);
    }

    #[test]
    fn al_pasar_de_episodio_marca_cada_uno() {
        let mut app = app();
        app.reproduciendo = Some((7, 3));
        app.evento_reproductor(7, 3, Evento::Visto);
        app.evento_reproductor(7, 4, Evento::Empieza);
        assert_eq!(app.reproduciendo, Some((7, 4)));
        assert_eq!(app.entrada(7).unwrap().progreso, 3);
        app.evento_reproductor(7, 4, Evento::Visto);
        assert_eq!(app.entrada(7).unwrap().progreso, 4);
        app.evento_reproductor(7, 4, Evento::Cerrado);
        assert_eq!(app.reproduciendo, None);
    }

    #[test]
    fn al_cerrar_se_dice_por_que_no_se_ha_marcado() {
        let ver = |app: &mut App, media_id: u64, ep: u32| {
            app.evento_reproductor(media_id, ep, Evento::Visto);
            // Mientras el vídeo tapa la ventana no se vería.
            assert!(app.aviso.is_none());
            app.evento_reproductor(media_id, ep, Evento::Cerrado);
            app.aviso.take().map(|a| a.texto)
        };
        // Mal vinculado: el anime no llega a ese episodio, y no se da por terminado.
        let mut app = casi_terminado();
        let motivo = ver(&mut app, 7, 13).unwrap();
        assert!(
            motivo.starts_with("«Dandadan» solo tiene 12 episodios: el 13 no se ha marcado"),
            "{motivo}"
        );
        assert_eq!(app.entrada(7).unwrap().progreso, 11);
        let motivo = ver(&mut app, 99, 1).unwrap();
        assert!(motivo.contains("no está en tu lista"), "{motivo}");
        // Volver a ver uno, o un archivo sin identificar: nada que decir.
        assert_eq!(ver(&mut app, 7, 3), None);
        assert_eq!(ver(&mut app, 0, 0), None);
    }

    #[test]
    fn salir_con_un_episodio_abierto() {
        let mut app = app();
        app.reproduciendo = Some((7, 3));
        pulsar(&mut app, KeyCode::Char('q'));
        assert!(!app.saliendo());
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("«Dandadan», episodio 3") && p.contains("mpv"),
            "{p}"
        );
        // Cualquier tecla que no sea «sí», seguir en aw.
        pulsar(&mut app, KeyCode::Char('q'));
        assert!(matches!(app.modo, Modo::Normal) && !app.saliendo());
        // Al cerrarse el reproductor se sale, con lo que se haya visto apuntado.
        pulsar(&mut app, KeyCode::Char('q'));
        app.evento_reproductor(7, 3, Evento::Visto);
        assert!(!app.saliendo());
        app.evento_reproductor(7, 3, Evento::Cerrado);
        assert!(app.saliendo() && !app.terminado());
        assert_eq!(app.entrada(7).unwrap().progreso, 3);
    }

    #[test]
    fn salir_sin_esperar_al_reproductor() {
        let mut app_ = app();
        app_.reproduciendo = Some((7, 3));
        pulsar(&mut app_, KeyCode::Char('q'));
        pulsar(&mut app_, KeyCode::Char('s'));
        assert!(app_.terminado());
        // Un archivo sin anime, o un reproductor que no dice por dónde va: no se pierde nada.
        let mut app_ = app();
        app_.reproduciendo = Some((0, 0));
        pulsar(&mut app_, KeyCode::Char('q'));
        assert!(app_.terminado());
        let mut app_ = app();
        app_.reproduciendo = Some((7, 3));
        app_.reproductor = reproductor::desde_config(&config::ConfigReproductor {
            programa: "celluloid".into(),
            ..Default::default()
        });
        pulsar(&mut app_, KeyCode::Char('q'));
        assert!(app_.terminado());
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
        app.descargados = servidor::agrupar(&app.archivos, Default::default());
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
        assert!(pantalla(&mut app, 120, 20).contains("2 marcados"));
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
        app.descargados = servidor::agrupar(&app.archivos, Default::default());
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
        app.descargados = servidor::agrupar(&app.archivos, Default::default());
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
