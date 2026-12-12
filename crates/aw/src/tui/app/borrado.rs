//! Organizar la biblioteca en una carpeta por anime y borrar episodios del servidor: archivos marcados en la Biblioteca o los episodios ya
//! vistos de un anime desde la Lista o la ficha. Siempre con confirmación.

use aw_comun::api::{PeticionOrganizar, nombre_de};

use super::*;

/// Qué se va a borrar (para el texto de la confirmación).
enum QueBorrar {
    Archivos,
    Vistos(String),
    Episodios(String),
    Anime(String),
}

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
        let Some(pos) = self.biblioteca.tabla.selected() else {
            return;
        };
        let Some(&i) = visibles.get(pos) else { return };
        let ruta = self.archivos[i].ruta.clone();
        if !self.biblioteca.marcados.remove(&ruta) {
            self.biblioteca.marcados.insert(ruta);
        }
        if pos + 1 < visibles.len() {
            self.biblioteca.tabla.select(Some(pos + 1));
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
        if rutas.iter().all(|r| self.biblioteca.marcados.contains(r)) {
            for r in &rutas {
                self.biblioteca.marcados.remove(r);
            }
        } else {
            self.biblioteca.marcados.extend(rutas);
        }
    }

    /// Biblioteca: borrar los marcados o, si no hay ninguno, el seleccionado.
    pub(super) fn borrar_seleccion_biblioteca(&mut self) {
        let rutas: Vec<String> = if self.biblioteca.marcados.is_empty() {
            let visibles = self.archivos_visibles();
            self.biblioteca
                .tabla
                .selected()
                .and_then(|p| visibles.get(p))
                .map(|&i| vec![self.archivos[i].ruta.clone()])
                .unwrap_or_default()
        } else {
            // En el orden de la biblioteca, que es más fácil de revisar.
            self.archivos
                .iter()
                .filter(|a| self.biblioteca.marcados.contains(&a.ruta))
                .map(|a| a.ruta.clone())
                .collect()
        };
        self.preparar_borrado(QueBorrar::Archivos, rutas, Vec::new());
    }

    /// Biblioteca: borrar entero el anime del archivo seleccionado.
    pub(super) fn borrar_anime_de_archivo(&mut self) {
        let Some(a) = self.archivo_seleccionado() else {
            return;
        };
        match (a.media_id, a.titulo_anime.clone()) {
            (Some(id), Some(t)) => self.borrar_anime(id, t),
            _ => self.avisar_error(t!("Este archivo no está vinculado a ningún anime").into()),
        }
    }

    /// Lista o ficha: borrar del servidor todos los episodios del anime.
    pub(super) fn borrar_anime_seleccionado(&mut self) {
        let (id, titulo) = match (self.objetivo(), self.ficha().map(|f| f.media_id)) {
            (Some(i), _) => (
                self.mi_lista.entradas[i].media.id,
                self.mi_lista.entradas[i].media.titulo.visible().to_string(),
            ),
            // Ficha de un anime que no está en tu lista (p. ej. desde Torrents).
            (None, Some(id)) => {
                let titulo = match self.fichas.get(&id) {
                    Some(Carga::Lista(f)) => f.titulo.visible().to_string(),
                    _ => t!("anime %{id}", id = id).to_string(),
                };
                (id, titulo)
            }
            (None, None) => return,
        };
        self.borrar_anime(id, titulo);
    }

    /// Todos los archivos del anime y, en sus carpetas, los extras ignorados (openings,
    /// endings…) si no hay nada de otro anime, para que las carpetas queden vacías.
    fn borrar_anime(&mut self, id: u64, titulo: String) {
        let del_anime: Vec<&Archivo> = self
            .archivos
            .iter()
            .filter(|a| a.media_id == Some(id))
            .collect();
        if del_anime.is_empty() {
            return self.avisar(
                t!("No hay nada de «%{titulo}» en el servidor", titulo = titulo).to_string(),
            );
        }
        // Carpetas en las que todo es de este anime o está ignorado (la raíz nunca).
        let limpias: HashSet<&str> = del_anime
            .iter()
            .map(|a| a.carpeta())
            .filter(|c| !c.is_empty())
            .filter(|c| {
                self.archivos
                    .iter()
                    .filter(|a| a.carpeta() == *c)
                    .all(|a| a.media_id == Some(id) || a.ignorado)
            })
            .collect();
        let mut rutas: Vec<String> = del_anime.iter().map(|a| a.ruta.clone()).collect();
        let extras: Vec<String> = self
            .archivos
            .iter()
            .filter(|a| a.ignorado && a.media_id != Some(id))
            .filter(|a| limpias.contains(a.carpeta()))
            .map(|a| a.ruta.clone())
            .collect();
        rutas.extend_from_slice(&extras);
        let mut avisos = Vec::new();
        if !extras.is_empty() {
            avisos.push(
                t!(
                    "Incluye %{n} extra(s) ignorado(s) de sus carpetas (openings, endings…).",
                    n = extras.len()
                )
                .to_string(),
            );
        }
        if self.seguimiento(id).is_some() {
            avisos.push(
                t!(
                    "⚠ Tiene la descarga automática activa: seguirá bajando episodios nuevos \
                 (desactívala con %{tecla} en Torrents).",
                    tecla = self.teclado.texto(Contexto::Torrents, Accion::Seguir)
                )
                .into(),
            );
        }
        self.preparar_borrado(QueBorrar::Anime(titulo), rutas, avisos);
    }

    /// Lista o ficha: borrar los episodios ya vistos del anime.
    pub(super) fn borrar_vistos(&mut self) {
        let Some(i) = self.objetivo() else {
            return self.avisar_error(t!("Este anime no está en tu lista").into());
        };
        let e = &self.mi_lista.entradas[i];
        let (id, progreso, titulo) = (e.media.id, e.progreso, e.media.titulo.visible().to_string());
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
            return self.avisar(
                t!(
                    "No hay episodios vistos de «%{titulo}» en el servidor",
                    titulo = titulo
                )
                .to_string(),
            );
        }
        self.preparar_borrado(QueBorrar::Vistos(titulo), rutas, Vec::new());
    }

    /// Menú de episodios (`v`): borrar del servidor esos episodios del anime (todas las
    /// versiones que haya de cada uno; los lotes con varios episodios no se tocan).
    pub(super) fn borrar_episodios(&mut self, media_id: u64, titulo: String, eps: &[u32]) {
        let rutas: Vec<String> = self
            .archivos
            .iter()
            .filter(|a| a.media_id == Some(media_id))
            .filter(|a| a.analisis.episodio_fin.is_none())
            .filter(|a| a.episodio.is_some_and(|ep| eps.contains(&ep)))
            .map(|a| a.ruta.clone())
            .collect();
        if rutas.is_empty() {
            return self.avisar(t!("No hay nada que borrar").into());
        }
        let mut avisos = Vec::new();
        if let Some(e) = self.entrada(media_id)
            && eps.iter().any(|&ep| ep > e.progreso)
        {
            avisos.push(t!("⚠ Incluye episodios que aún no has visto.").into());
        }
        self.preparar_borrado(QueBorrar::Episodios(titulo), rutas, avisos);
    }

    fn preparar_borrado(&mut self, que: QueBorrar, rutas: Vec<String>, avisos: Vec<String>) {
        if self.servidor.is_none() {
            return self.avisar_error(t!("No hay servidor configurado").into());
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
        let tamaño = servidor::texto_tamaño(bytes);
        let titulo = match &que {
            QueBorrar::Vistos(t) => t!(
                "¿Borrar del servidor %{n} episodio(s) visto(s) de «%{t}» (%{tamaño})?",
                n = n,
                t = t,
                tamaño = tamaño
            )
            .to_string(),
            QueBorrar::Episodios(t) => t!(
                "¿Borrar del servidor %{n} archivo(s) de «%{t}» (%{tamaño})?",
                n = n,
                t = t,
                tamaño = tamaño
            )
            .to_string(),
            QueBorrar::Anime(t) => t!(
                "¿Borrar del servidor TODO «%{t}»: %{n} archivo(s), %{tamaño}?",
                t = t,
                n = n,
                tamaño = tamaño
            )
            .to_string(),
            QueBorrar::Archivos => t!(
                "¿Borrar %{n} archivo(s) del servidor (%{tamaño})?",
                n = n,
                tamaño = tamaño
            )
            .to_string(),
        };
        const MOSTRAR: usize = 10;
        let mut lineas: Vec<String> = avisos;
        lineas.extend(rutas.iter().take(MOSTRAR).map(|r| nombre_de(r).to_string()));
        if n > MOSTRAR {
            lineas.push(t!("…y %{n} más", n = n - MOSTRAR).to_string());
        }
        self.modo = Modo::Confirmar(Box::new(Confirmacion {
            titulo,
            lineas,
            rutas,
        }));
    }

    pub(super) fn tecla_confirmar(&mut self, t: KeyEvent, c: Confirmacion) {
        // Solo «sí» confirma; cualquier otra tecla cancela.
        if self.teclado.accion(Contexto::Confirmar, &t) != Some(Accion::Si) {
            return self.avisar(t!("Borrado cancelado").into());
        }
        let rutas = c.rutas;
        let aviso = t!("Borrando %{n} archivo(s)…", n = rutas.len()).to_string();
        if self.al_servidor(
            move |s| async move { s.borrar(rutas).await },
            Mensaje::Borrado,
        ) {
            self.avisar(aviso);
        }
    }

    pub(super) fn borrado_recibido(&mut self, r: Result<ResultadoBorrar, String>) {
        match r {
            Ok(r) => {
                for ruta in &r.borrados {
                    self.biblioteca.marcados.remove(ruta);
                }
                match r.errores.first() {
                    None => self.avisar(
                        t!(
                            "Borrados %{n} archivo(s), %{valor} liberados",
                            n = r.borrados.len(),
                            valor = servidor::texto_tamaño(r.bytes_liberados)
                        )
                        .to_string(),
                    ),
                    Some((ruta, motivo)) => self.avisar_error(
                        t!(
                            "Borrados %{n}, fallaron %{n2}: %{valor} (%{motivo})",
                            n = r.borrados.len(),
                            n2 = r.errores.len(),
                            valor = nombre_de(ruta),
                            motivo = motivo
                        )
                        .to_string(),
                    ),
                }
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(t!("No se pudo borrar: %{e}", e = e).to_string()),
        }
    }
}

impl App {
    /// Biblioteca, `o`: pedir al servidor qué movería para dejar una carpeta por anime.
    pub(super) fn pedir_plan_organizar(&mut self) {
        if !self.qbit_interfaz_web {
            // Sin ver los torrents se moverían archivos a medio descargar.
            return self.avisar_error(super::torrents::sin_interfaz_web());
        }
        let peticion = self.peticion_organizar();
        if self.al_servidor(
            move |s| async move { s.organizar_plan(&peticion).await },
            Mensaje::PlanOrganizar,
        ) {
            self.avisar(t!("Preparando la organización…").into());
        } else {
            self.avisar_error(t!("No hay servidor configurado").into());
        }
    }

    /// Nombre de carpeta de cada anime: el título que ves (el mismo que usan las descargas).
    fn peticion_organizar(&self) -> PeticionOrganizar {
        let mut titulos: HashMap<u64, String> = HashMap::new();
        for (id, f) in &self.fichas {
            if let Carga::Lista(f) = f {
                titulos.insert(*id, f.titulo.visible().to_string());
            }
        }
        for e in &self.mi_lista.entradas {
            titulos.insert(e.media.id, e.media.titulo.visible().to_string());
        }
        PeticionOrganizar { titulos }
    }

    pub(super) fn plan_organizar_recibido(&mut self, r: Result<PlanOrganizar, String>) {
        match r {
            Ok(p) if p.movimientos.is_empty() => {
                let extra = if p.omitidos.is_empty() {
                    String::new()
                } else {
                    t!(
                        " (%{n} archivo(s) no se pueden mover)",
                        n = p.omitidos.len()
                    )
                    .to_string()
                };
                self.avisar(
                    t!("La biblioteca ya está organizada%{extra}", extra = extra).to_string(),
                );
            }
            Ok(p) => {
                self.aviso = None;
                self.modo = Modo::Organizar(Box::new(p));
            }
            Err(e) => self.avisar_error(t!("No se pudo preparar: %{e}", e = e).to_string()),
        }
    }

    pub(super) fn tecla_organizar(&mut self, t: KeyEvent, _plan: PlanOrganizar) {
        if self.teclado.accion(Contexto::Confirmar, &t) != Some(Accion::Si) {
            return self.avisar(t!("No se ha movido nada").into());
        }
        // El servidor rehace el plan con los datos del momento (no se fía de rutas del cliente).
        let peticion = self.peticion_organizar();
        if self.al_servidor(
            move |s| async move { s.organizar(&peticion).await },
            Mensaje::Organizado,
        ) {
            self.avisar(t!("Organizando la biblioteca…").into());
        }
    }

    pub(super) fn organizado_recibido(&mut self, r: Result<ResultadoOrganizar, String>) {
        match r {
            Ok(r) if r.errores.is_empty() => self.avisar(
                t!(
                    "Organizado: %{movidos} archivo(s) movido(s)",
                    movidos = r.movidos
                )
                .to_string(),
            ),
            Ok(r) => {
                let (ruta, motivo) = &r.errores[0];
                self.avisar_error(
                    t!(
                        "%{movidos} movido(s), %{n} con error (p. ej. %{valor}: %{motivo})",
                        movidos = r.movidos,
                        n = r.errores.len(),
                        valor = nombre_de(ruta),
                        motivo = motivo
                    )
                    .to_string(),
                )
            }
            Err(e) => self.avisar_error(t!("No se pudo organizar: %{e}", e = e).to_string()),
        }
        self.biblioteca.marcados.clear();
        self.refrescar_biblioteca();
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con_servidor, archivo_de, pulsar};
    use super::*;

    #[test]
    fn borrar_vistos_pide_confirmacion_y_se_puede_cancelar() {
        let mut app = app_con_servidor();
        pulsar(&mut app, KeyCode::Char('x'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        // Solo los episodios ya vistos (progreso 2) de ese anime.
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
        assert!(c.titulo.contains("2.0 GB"), "{}", c.titulo);
        // Cualquier tecla que no sea «s» cancela.
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Normal));
    }
    #[test]
    fn borrar_el_anime_entero() {
        let mut app = app_con_servidor();
        let ignorado = |ruta: &str| Archivo {
            media_id: None,
            episodio: None,
            ignorado: true,
            ..archivo_de(ruta, 0, 0)
        };
        app.archivos.extend([
            ignorado("Serie/NCOP.mkv"),
            // Carpeta compartida con otro anime: su extra no se toca.
            archivo_de("Mezcla/Serie 04.mkv", 7, 4),
            archivo_de("Mezcla/Otra 02.mkv", 8, 2),
            ignorado("Mezcla/NCED.mkv"),
            // En la raíz de la biblioteca: tampoco.
            ignorado("Trailer.mkv"),
            Archivo {
                titulo_anime: Some("Serie".into()),
                ..archivo_de("Serie 05.mkv", 7, 5)
            },
        ]);
        pulsar(&mut app, KeyCode::Char('X'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(
            c.rutas,
            [
                "Serie/01.mkv",
                "Serie/02.mkv",
                "Serie/03.mkv",
                "Mezcla/Serie 04.mkv",
                "Serie 05.mkv",
                "Serie/NCOP.mkv"
            ]
        );
        assert!(c.titulo.contains("TODO «Serie»"), "{}", c.titulo);
        assert!(c.lineas[0].contains("1 extra"), "{:?}", c.lineas);
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));

        // Desde la Biblioteca, con «D» sobre un archivo del anime.
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        let pos = app
            .archivos_visibles()
            .iter()
            .position(|&i| app.archivos[i].ruta == "Serie 05.mkv")
            .unwrap();
        app.biblioteca.tabla.select(Some(pos));
        pulsar(&mut app, KeyCode::Char('D'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!("debería pedir confirmación")
        };
        assert_eq!(c.rutas.len(), 6);
    }
}
