//! Organizar la biblioteca en una carpeta por anime y borrar episodios del servidor: los
//! archivos marcados en la Biblioteca o, desde cualquier sitio, los episodios ya vistos de un
//! anime o el anime entero. Siempre con confirmación.

use aw_comun::api::{PeticionOrganizar, nombre_de};

use super::*;
use crate::textos::plural;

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
    /// El menú de episodios desde el que se pidió: se vuelve a él si no se borra.
    pub volver: Option<Box<ElegirEpisodio>>,
}

impl App {
    /// Biblioteca: marca o desmarca el archivo seleccionado (sin moverse).
    pub(super) fn alternar_marca(&mut self) {
        let Some(ruta) = self.archivo_seleccionado().map(|a| a.ruta.clone()) else {
            return;
        };
        if !self.biblioteca.marcados.remove(&ruta) {
            self.biblioteca.marcados.insert(ruta);
        }
    }

    /// Biblioteca: marca todos los archivos visibles (los que coinciden con la búsqueda), o los
    /// desmarca si ya estaban todos marcados.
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
            let elegido = self.archivo_seleccionado().map(|a| a.ruta.clone());
            elegido.into_iter().collect()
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

    /// Borrar del servidor el anime de la fila elegida (o de la ficha).
    pub(super) fn borrar_anime_elegido(&mut self) {
        if let Some(id) = self.media_o_aviso() {
            self.borrar_anime(id, self.titulo_visible(id));
        }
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
            return self.avisar_error(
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
            avisos.push(plural!(
                "Incluye %{n} extra(s) ignorado(s) de sus carpetas (openings, endings…).",
                n = extras.len()
            ));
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

    /// Borrar los episodios ya vistos del anime de la fila elegida (o de la ficha).
    pub(super) fn borrar_vistos(&mut self) {
        let Some(i) = self.objetivo_o_aviso() else {
            return;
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
            return self.avisar_error(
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
            return self.avisar_error(t!("No hay nada que borrar").into());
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
        if rutas.is_empty() || !self.hay_servidor() {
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
            QueBorrar::Vistos(t) => plural!(
                "¿Borrar %{n} episodio(s) visto(s) de «%{t}» (%{tamaño})?",
                n = n,
                t = t,
                tamaño = tamaño
            ),
            QueBorrar::Episodios(t) => plural!(
                "¿Borrar %{n} archivo(s) de «%{t}» (%{tamaño})?",
                n = n,
                t = t,
                tamaño = tamaño
            ),
            QueBorrar::Anime(t) => plural!(
                "¿Borrar TODO «%{t}»: %{n} archivo(s), %{tamaño}?",
                t = t,
                n = n,
                tamaño = tamaño
            ),
            QueBorrar::Archivos => plural!(
                "¿Borrar %{n} archivo(s) (%{tamaño})?",
                n = n,
                tamaño = tamaño
            ),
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
            volver: None,
        }));
    }

    /// Pide confirmación para borrar desde el menú de episodios: si no se borra (o no hay nada
    /// que borrar), sigue abierto.
    pub(super) fn borrar_desde(
        &mut self,
        menu: Box<ElegirEpisodio>,
        preparar: impl FnOnce(&mut Self, &ElegirEpisodio),
    ) {
        preparar(self, &menu);
        match &mut self.modo {
            Modo::Confirmar(c) => c.volver = Some(menu),
            modo => *modo = Modo::Episodios(menu),
        }
    }

    pub(super) fn tecla_confirmar(&mut self, t: KeyEvent, c: Confirmacion) {
        // Solo «sí» confirma; cualquier otra tecla cancela.
        if self.teclado.accion(Contexto::Confirmar, &t) != Some(Accion::Si) {
            if let Some(menu) = c.volver {
                self.modo = Modo::Episodios(menu);
            }
            return self.avisar(t!("Borrado cancelado").into());
        }
        let rutas = c.rutas;
        let aviso = plural!("Borrando %{n} archivo(s)…", n = rutas.len());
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
                    None => self.avisar(plural!(
                        "Borrado(s) %{n} archivo(s), %{valor} liberados",
                        n = r.borrados.len(),
                        valor = servidor::texto_tamaño(r.bytes_liberados)
                    )),
                    Some((ruta, motivo)) => self.avisar_error(plural!(
                        "%{n} borrado(s) y %{n2} con error: %{valor} (%{motivo})",
                        n = r.borrados.len(),
                        n2 = r.errores.len(),
                        valor = nombre_de(ruta),
                        motivo = motivo
                    )),
                }
                self.refrescar_biblioteca();
            }
            Err(e) => self.avisar_error(t!("No se pudo borrar: %{e}", e = e).to_string()),
        }
    }
}

impl App {
    /// Biblioteca: pedir al servidor qué movería para dejar una carpeta por anime.
    pub(super) fn pedir_plan_organizar(&mut self) {
        if !self.hay_servidor() {
            return;
        }
        if !self.qbit_interfaz_web {
            // Sin ver los torrents se moverían archivos a medio descargar.
            return self.avisar_error(super::torrents::sin_interfaz_web());
        }
        let peticion = self.peticion_organizar();
        self.al_servidor(
            move |s| async move { s.organizar_plan(&peticion).await },
            Mensaje::PlanOrganizar,
        );
        self.avisar(t!("Preparando la organización…").into());
    }

    /// Nombre de carpeta de cada anime: su título en tu cuenta, el mismo que usan las
    /// descargas, sea cual sea el que se muestra.
    fn peticion_organizar(&self) -> PeticionOrganizar {
        let mut titulos: HashMap<u64, String> = HashMap::new();
        for (id, f) in &self.fichas {
            if let Carga::Lista(f) = f {
                titulos.insert(*id, f.titulo.preferido.clone());
            }
        }
        for e in &self.mi_lista.entradas {
            titulos.insert(e.media.id, e.media.titulo.preferido.clone());
        }
        PeticionOrganizar { titulos }
    }

    pub(super) fn plan_organizar_recibido(&mut self, r: Result<PlanOrganizar, String>) {
        match r {
            Ok(p) if p.movimientos.is_empty() => {
                let extra = if p.omitidos.is_empty() {
                    String::new()
                } else {
                    plural!(
                        " (%{n} archivo(s) no se puede(n) mover)",
                        n = p.omitidos.len()
                    )
                };
                self.avisar(
                    t!("La biblioteca ya está organizada%{extra}", extra = extra).to_string(),
                );
            }
            // Si mientras tanto te has puesto con otra cosa, no se abre encima: se confirma con
            // una letra y podría ser una de las que estés escribiendo.
            Ok(_)
                if self.seccion != Seccion::Biblioteca
                    || self.ficha().is_some()
                    || !matches!(self.modo, Modo::Normal) =>
            {
                let tecla = self.teclado.texto(Contexto::Biblioteca, Accion::Organizar);
                self.avisar(
                    t!(
                        "Ya se sabe qué se movería: pulsa %{tecla} en la Biblioteca para verlo",
                        tecla = tecla
                    )
                    .into(),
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
            Ok(r) if r.errores.is_empty() => self.avisar(plural!(
                "Organizado: %{movidos} archivo(s) movido(s)",
                movidos = r.movidos
            )),
            Ok(r) => {
                let (ruta, motivo) = &r.errores[0];
                self.avisar_error(plural!(
                    "%{movidos} movido(s), %{n} con error (p. ej. %{valor}: %{motivo})",
                    movidos = r.movidos,
                    n = r.errores.len(),
                    valor = nombre_de(ruta),
                    motivo = motivo
                ))
            }
            Err(e) => self.avisar_error(t!("No se pudo organizar: %{e}", e = e).to_string()),
        }
        self.biblioteca.marcados.clear();
        self.refrescar_biblioteca();
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con_servidor, archivo_de, pantalla, pulsar};
    use super::*;

    /// Con el anime en este PC no hay más disco que el suyo: que quede claro qué se borra.
    #[test]
    fn dice_de_donde_se_borra() {
        let mut app = app_con_servidor();
        for (conexion, titulo) in [
            (Conexion::Servidor("http://x".into()), "Borrar del servidor"),
            (Conexion::Local("~/Anime".into()), "Borrar de este PC"),
        ] {
            let en_este_pc = matches!(conexion, Conexion::Local(_));
            app.conexion = conexion;
            pulsar(&mut app, KeyCode::Char('x'));
            let p = pantalla(&mut app, 100, 24);
            assert!(p.contains(titulo), "{p}");
            assert!(p.contains("¿Borrar 2 episodios vistos de «Serie»"), "{p}");
            pulsar(&mut app, KeyCode::Esc);
            // Lo mismo, con lo que hay que arreglar en su disco.
            app.espacio_avisado = false;
            app.aviso = None;
            app.noticias.clear();
            app.espacio = Some(aw_comun::api::Espacio {
                libre: 1 << 30,
                total: 100 << 30,
            });
            app.revisar_espacio();
            app.ffprobe = Some(false);
            app.ir_a(Seccion::Biblioteca);
            let p = pantalla(&mut app, 100, 24);
            assert!(p.contains("Queda poco espacio en el disco"), "{p}");
            assert_eq!(p.contains("instala ffmpeg para"), en_este_pc, "{p}");
            assert_eq!(p.contains("en el disco del servidor"), !en_este_pc, "{p}");
            app.ir_a(Seccion::Lista);
        }
    }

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
    fn cancelar_vuelve_al_menu_de_episodios() {
        let mut app = app_con_servidor();
        app.descargados = servidor::agrupar(&app.archivos, Default::default());
        for t in ['v', ' ', 'd'] {
            pulsar(&mut app, KeyCode::Char(t));
        }
        assert!(matches!(app.modo, Modo::Confirmar(_)));
        pulsar(&mut app, KeyCode::Esc);
        // Con lo marcado.
        let Modo::Episodios(m) = &app.modo else {
            panic!("debería seguir el menú")
        };
        assert!(m.marcados.iter().eq([&3]));
        assert_eq!(app.aviso.as_ref().unwrap().texto, "Borrado cancelado");
        // Si no hay nada que borrar, tampoco se cierra.
        app.mi_lista.entradas[0].progreso = 0;
        pulsar(&mut app, KeyCode::Char('x'));
        assert!(matches!(app.modo, Modo::Episodios(_)));
        assert!(app.aviso.as_ref().is_some_and(|a| a.error));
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
