//! Reproducir episodios del servidor en mpv y marcarlos como vistos en AniList.

use super::*;
use crate::reproductor::{Evento, Peticion};

impl App {
    /// Reproduce el siguiente episodio por ver del anime seleccionado (o de la ficha abierta).
    pub(super) fn reproducir_siguiente(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error("Este anime no está en tu lista".into());
        };
        let e = &self.entradas[i];
        let (id, titulo) = (e.media.id, e.media.titulo.preferido.clone());
        // Si ya está completado, «siguiente» es volver a empezar.
        let ep = if e.estado == Estado::Completed {
            1
        } else {
            e.progreso + 1
        };
        if self.servidor.is_none() {
            return self.avisar_error(
                "No hay servidor configurado: añade [servidor] a ~/.config/aw/config.toml".into(),
            );
        }
        let Some(archivo) = self.descargados.get(&id).and_then(|m| m.get(&ep)).cloned() else {
            return self.avisar_error(format!(
                "El episodio {ep} de «{titulo}» no está en el servidor"
            ));
        };
        self.reproducir(&archivo, id, ep, &titulo);
    }

    /// Reproduce un archivo concreto como episodio `ep` del anime `media_id`.
    pub(super) fn reproducir(&mut self, archivo: &Archivo, media_id: u64, ep: u32, titulo: &str) {
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        if self.reproduciendo.is_some() {
            return self.avisar_error("Ya hay un episodio abierto en mpv".into());
        }
        self.reproduciendo = Some((media_id, ep));
        let peticion = Peticion {
            url: servidor.url_ver(&archivo.ruta),
            token: servidor.token().to_string(),
            titulo: format!("{titulo} — {ep}"),
        };
        let (rep, umbral) = (self.reproductor.clone(), self.umbral_visto);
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
        self.avisar(format!("Reproduciendo «{titulo}», episodio {ep}"));
    }

    pub(super) fn evento_reproductor(&mut self, media_id: u64, episodio: u32, evento: Evento) {
        match evento {
            Evento::Visto => self.marcar_visto(media_id, episodio),
            Evento::Cerrado => self.reproduciendo = None,
            Evento::Error(e) => self.avisar_error(e),
        }
    }

    /// Pone el progreso en `episodio` si estaba por debajo (con los cambios de estado automáticos).
    fn marcar_visto(&mut self, media_id: u64, episodio: u32) {
        let Some(i) = self.entradas.iter().position(|e| e.media.id == media_id) else {
            return;
        };
        // Antes de cambiar nada: el cambio de estado puede sacarla de la pestaña.
        let id_sel = self.seleccionada().map(|e| e.media.id);
        let entrada = &mut self.entradas[i];
        let titulo = entrada.media.titulo.preferido.clone();
        // Al reempezar algo completado, el episodio 1 visto lo pasa a «Reviendo».
        let reviendo = entrada.estado == Estado::Completed && episodio == 1;
        if entrada.progreso >= episodio && !reviendo {
            return;
        }
        let cambios = if reviendo {
            entrada.estado = Estado::Repeating;
            entrada.progreso = 1;
            Some(Cambios {
                progreso: Some(1),
                estado: Some(Estado::Repeating),
                ..Default::default()
            })
        } else {
            lista::cambiar_progreso(entrada, i64::from(episodio))
        };
        let Some(cambios) = cambios else { return };
        let estado = entrada.estado;
        self.encolar(media_id, cambios);
        self.avisar(format!(
            "«{titulo}»: episodio {episodio} visto ({})",
            estado.nombre()
        ));
        self.reseleccionar(id_sel);
    }
}
