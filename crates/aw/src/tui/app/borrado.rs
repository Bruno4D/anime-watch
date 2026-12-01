//! Borrar episodios del servidor: archivos marcados en la Biblioteca o los episodios ya
//! vistos de un anime desde la Lista o la ficha. Siempre con confirmación.

use aw_comun::api::ResultadoBorrar;

use super::*;

/// Diálogo de confirmación antes de borrar.
pub struct Confirmacion {
    pub titulo: String,
    pub lineas: Vec<String>,
    pub rutas: Vec<String>,
}

impl App {
    /// Biblioteca: marca o desmarca el archivo seleccionado y baja al siguiente.
    pub(super) fn alternar_marca(&mut self) {
        let visibles = self.archivos_visibles();
        let Some(pos) = self.tabla_biblioteca.selected() else {
            return;
        };
        let Some(&i) = visibles.get(pos) else { return };
        let ruta = self.archivos[i].ruta.clone();
        if !self.marcados.remove(&ruta) {
            self.marcados.insert(ruta);
        }
        if pos + 1 < visibles.len() {
            self.tabla_biblioteca.select(Some(pos + 1));
        }
    }

    /// Biblioteca: marca todos los archivos visibles (con el filtro aplicado), o los desmarca
    /// si ya estaban todos marcados.
    pub(super) fn alternar_marca_todos(&mut self) {
        let rutas: Vec<String> = self
            .archivos_visibles()
            .into_iter()
            .map(|i| self.archivos[i].ruta.clone())
            .collect();
        if rutas.iter().all(|r| self.marcados.contains(r)) {
            for r in &rutas {
                self.marcados.remove(r);
            }
        } else {
            self.marcados.extend(rutas);
        }
    }

    /// Biblioteca: borrar los marcados o, si no hay ninguno, el seleccionado.
    pub(super) fn borrar_seleccion_biblioteca(&mut self) {
        let rutas: Vec<String> = if self.marcados.is_empty() {
            let visibles = self.archivos_visibles();
            self.tabla_biblioteca
                .selected()
                .and_then(|p| visibles.get(p))
                .map(|&i| vec![self.archivos[i].ruta.clone()])
                .unwrap_or_default()
        } else {
            // En el orden de la biblioteca, que es más fácil de revisar.
            self.archivos
                .iter()
                .filter(|a| self.marcados.contains(&a.ruta))
                .map(|a| a.ruta.clone())
                .collect()
        };
        self.preparar_borrado(None, rutas);
    }

    /// Lista o ficha: borrar los episodios ya vistos del anime.
    pub(super) fn borrar_vistos(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error("Este anime no está en tu lista".into());
        };
        let e = &self.entradas[i];
        let (id, progreso, titulo) = (e.media.id, e.progreso, e.media.titulo.preferido.clone());
        let rutas: Vec<String> = self
            .archivos
            .iter()
            .filter(|a| a.media_id == Some(id))
            // Los lotes (un archivo con varios episodios) no se tocan desde aquí.
            .filter(|a| a.analisis.episodio_fin.is_none())
            .filter(|a| a.episodio.is_some_and(|ep| ep <= progreso))
            .map(|a| a.ruta.clone())
            .collect();
        if rutas.is_empty() {
            return self.avisar(format!(
                "No hay episodios vistos de «{titulo}» en el servidor"
            ));
        }
        self.preparar_borrado(Some(titulo), rutas);
    }

    fn preparar_borrado(&mut self, anime: Option<String>, rutas: Vec<String>) {
        if self.servidor.is_none() {
            return self.avisar_error("No hay servidor configurado".into());
        }
        if rutas.is_empty() {
            return;
        }
        let bytes: u64 = self
            .archivos
            .iter()
            .filter(|a| rutas.contains(&a.ruta))
            .map(|a| a.tamaño)
            .sum();
        let n = rutas.len();
        let titulo = match &anime {
            Some(t) => format!(
                "¿Borrar del servidor {n} episodio(s) visto(s) de «{t}» ({})?",
                servidor::texto_tamaño(bytes)
            ),
            None => format!(
                "¿Borrar {n} archivo(s) del servidor ({})?",
                servidor::texto_tamaño(bytes)
            ),
        };
        const MOSTRAR: usize = 10;
        let mut lineas: Vec<String> = rutas
            .iter()
            .take(MOSTRAR)
            .map(|r| r.rsplit('/').next().unwrap_or(r).to_string())
            .collect();
        if n > MOSTRAR {
            lineas.push(format!("…y {} más", n - MOSTRAR));
        }
        self.modo = Modo::Confirmar(Box::new(Confirmacion {
            titulo,
            lineas,
            rutas,
        }));
    }

    pub(super) fn tecla_confirmar(&mut self, t: KeyEvent, c: Confirmacion) {
        // Solo «s» confirma; cualquier otra tecla cancela.
        if !matches!(t.code, KeyCode::Char('s') | KeyCode::Char('S')) {
            return self.avisar("Borrado cancelado".into());
        }
        let Some(servidor) = self.servidor.clone() else {
            return;
        };
        let tx = self.tx.clone();
        let rutas = c.rutas;
        self.avisar(format!("Borrando {} archivo(s)…", rutas.len()));
        tokio::spawn(async move {
            let r = servidor.borrar(rutas).await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(Mensaje::Borrado(r));
        });
    }

    pub(super) fn borrado_recibido(&mut self, r: Result<ResultadoBorrar, String>) {
        match r {
            Ok(r) => {
                for ruta in &r.borrados {
                    self.marcados.remove(ruta);
                }
                match r.errores.first() {
                    None => self.avisar(format!(
                        "Borrados {} archivo(s), {} liberados",
                        r.borrados.len(),
                        servidor::texto_tamaño(r.bytes_liberados)
                    )),
                    Some((ruta, motivo)) => self.avisar_error(format!(
                        "Borrados {}, fallaron {}: {} ({motivo})",
                        r.borrados.len(),
                        r.errores.len(),
                        ruta.rsplit('/').next().unwrap_or(ruta)
                    )),
                }
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(format!("No se pudo borrar: {e}")),
        }
    }
}
