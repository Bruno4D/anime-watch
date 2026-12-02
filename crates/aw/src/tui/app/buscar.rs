//! Sección «Buscar»: buscar anime en AniList, ver su ficha y añadirlo a tu lista.

use super::*;

/// Espera desde la última pulsación antes de buscar (búsqueda mientras se escribe).
const ESPERA_BUSQUEDA: Duration = Duration::from_millis(400);
/// Resultados que se piden a AniList.
const NUM_RESULTADOS: u32 = 30;

#[derive(Default)]
pub struct VistaBuscar {
    pub consulta: Campo,
    pub editando: bool,
    pub resultados: Vec<ResultadoBusqueda>,
    pub tabla: TableState,
    pub buscando: bool,
    pub error: Option<String>,
    /// Texto de la última búsqueda lanzada (para no repetirla).
    buscado: String,
    peticion: u64,
    buscar_en: Option<Instant>,
}

impl VistaBuscar {
    pub fn seleccionado(&self) -> Option<&ResultadoBusqueda> {
        self.resultados.get(self.tabla.selected()?)
    }
}

/// Lo que se sabe de un anime, esté o no en tu lista.
pub(super) struct DatosAnime {
    pub titulo: String,
    pub romaji: Option<String>,
    pub episodios: Option<u32>,
}

impl App {
    /// Al entrar en la sección sin haber buscado nada, se empieza a escribir directamente.
    pub(super) fn entrar_en_buscar(&mut self) {
        let b = &mut self.buscar;
        if b.consulta.is_empty() && b.resultados.is_empty() && self.ficha_buscar.is_none() {
            b.editando = true;
        }
    }

    fn lanzar_busqueda(&mut self) {
        let b = &mut self.buscar;
        b.buscar_en = None;
        let texto = b.consulta.trim().to_string();
        if texto == b.buscado && (b.buscando || b.error.is_none()) {
            return;
        }
        b.buscado = texto.clone();
        if texto.is_empty() {
            b.resultados.clear();
            b.tabla.select(None);
            b.buscando = false;
            b.error = None;
            return;
        }
        self.busquedas += 1;
        let n = self.busquedas;
        let b = &mut self.buscar;
        b.peticion = n;
        b.buscando = true;
        let (cliente, tx) = (self.cliente.clone(), self.tx.clone());
        tokio::spawn(async move {
            let r = cliente
                .buscar(&texto, NUM_RESULTADOS)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Busqueda(n, r));
        });
    }

    pub(super) fn busqueda_recibida(&mut self, n: u64, r: Result<Vec<ResultadoBusqueda>, String>) {
        let b = &mut self.buscar;
        // Solo la respuesta de la última búsqueda.
        if n != b.peticion {
            return;
        }
        b.buscando = false;
        match r {
            Ok(rs) => {
                b.resultados = rs;
                b.error = None;
                b.tabla.select((!b.resultados.is_empty()).then_some(0));
                *b.tabla.offset_mut() = 0;
            }
            Err(e) => b.error = Some(e),
        }
    }

    pub(super) fn tick_buscar(&mut self, ahora: Instant) {
        if self.buscar.buscar_en.is_some_and(|t| t <= ahora) {
            self.lanzar_busqueda();
        }
    }

    /// Título, romaji y episodios de un anime: de tu lista, de su ficha o de los resultados.
    pub(super) fn datos_anime(&self, media_id: u64) -> Option<DatosAnime> {
        if let Some(e) = self.entrada(media_id) {
            let t = &e.media.titulo;
            return Some(DatosAnime {
                titulo: t.preferido.clone(),
                romaji: t.romaji.clone(),
                episodios: e.media.episodios,
            });
        }
        if let Some(Carga::Lista(f)) = self.fichas.get(&media_id) {
            return Some(DatosAnime {
                titulo: f.titulo.preferido.clone(),
                romaji: f.titulo.romaji.clone(),
                episodios: f.episodes,
            });
        }
        let r = self.buscar.resultados.iter().find(|r| r.id == media_id)?;
        Some(DatosAnime {
            titulo: r.titulo.preferido.clone(),
            romaji: r.titulo.romaji.clone(),
            episodios: r.episodes,
        })
    }

    /// Añade a tu lista el anime de la ficha o el resultado seleccionado, con ese estado.
    pub(super) fn añadir_a_lista(&mut self, estado: Estado) {
        let Some(id) = self.media_objetivo() else {
            return;
        };
        let datos = self.datos_anime(id);
        let mut cambios = Cambios {
            estado: Some(estado),
            ..Default::default()
        };
        // Igual que en la web de AniList: completar pone el progreso al total.
        if estado == Estado::Completed
            && let Some(total) = datos.as_ref().and_then(|d| d.episodios)
        {
            cambios.progreso = Some(total);
        }
        // La entrada aparece en la lista cuando AniList confirma el cambio (ver `guardado_ok`).
        self.encolar(id, cambios);
        let titulo = datos.map_or_else(|| format!("anime {id}"), |d| d.titulo);
        self.avisar(format!(
            "«{titulo}» se añade a tu lista: {}",
            estado.nombre()
        ));
    }

    fn mover_buscar(&mut self, delta: isize) {
        let n = self.buscar.resultados.len();
        mover(&mut self.buscar.tabla, n, delta);
    }

    pub(super) fn tecla_buscar(&mut self, t: KeyEvent) {
        if self.buscar.editando {
            match t.code {
                KeyCode::Enter => {
                    self.buscar.editando = false;
                    self.lanzar_busqueda();
                }
                KeyCode::Esc => self.buscar.editando = false,
                // Moverse por los resultados sin dejar de escribir.
                KeyCode::Down | KeyCode::Up | KeyCode::PageDown | KeyCode::PageUp => {
                    if let Some(d) = desplazamiento(&t) {
                        self.mover_buscar(d);
                    }
                }
                _ => {
                    if self.buscar.consulta.tecla(&t) == Edicion::Cambiado {
                        self.buscar.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                    }
                }
            }
            return;
        }
        if self.tecla_entrada(t) {
            return;
        }
        match t.code {
            KeyCode::Char('q') | KeyCode::Esc => self.salir(),
            KeyCode::Char('/') => self.buscar.editando = true,
            _ if let Some(d) = desplazamiento(&t) => self.mover_buscar(d),
            KeyCode::Enter | KeyCode::Char('i') => {
                if let Some(id) = self.buscar.seleccionado().map(|r| r.id) {
                    self.abrir_ficha(id);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, entrada, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::Titulo;

    fn resultado(id: u64, titulo: &str) -> ResultadoBusqueda {
        ResultadoBusqueda {
            id,
            titulo: Titulo {
                preferido: titulo.into(),
                romaji: Some(titulo.into()),
                english: Some(format!("{titulo} (EN)")),
                native: None,
            },
            synonyms: vec![],
            format: Some("TV".into()),
            episodes: Some(12),
            season_year: Some(2025),
            status: Some("FINISHED".into()),
            nota_media: Some(83),
        }
    }

    /// App en la sección Buscar con dos resultados (el segundo ya en tu lista).
    fn app() -> App {
        let mut app = app_con(Config::default());
        app.entradas = vec![entrada(2, "Dos")];
        pulsar(&mut app, KeyCode::F(4));
        for c in "algo".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        // Como si se hubiera lanzado la búsqueda (sin pedir nada a AniList de verdad).
        pulsar(&mut app, KeyCode::Esc);
        app.buscar.buscar_en = None;
        app.buscar.peticion = 5;
        app.buscar.buscando = true;
        app.recibir(Mensaje::Busqueda(
            5,
            Ok(vec![resultado(1, "Uno"), resultado(2, "Dos")]),
        ));
        app
    }

    #[test]
    fn buscar_y_ver_resultados() {
        let mut app = app();
        assert!(app.seccion == Seccion::Buscar);
        assert!(!app.buscar.editando);
        assert_eq!(app.buscar.consulta, "algo");
        assert_eq!(app.buscar.tabla.selected(), Some(0));
        let p = pantalla(&mut app, 120, 30);
        for texto in ["AniList:", "Uno", "Dos", "83%", "Viendo", "Uno (EN)"] {
            assert!(p.contains(texto), "falta «{texto}»:\n{p}");
        }
        // Una respuesta antigua no pisa la última.
        app.recibir(Mensaje::Busqueda(0, Ok(vec![])));
        assert_eq!(app.buscar.resultados.len(), 2);
    }

    #[test]
    fn añadir_a_tu_lista() {
        let mut app = app();
        // «e» sobre un anime que no está en tu lista: menú con «Pendiente» elegido.
        pulsar(&mut app, KeyCode::Char('e'));
        let Modo::Estado(menu) = &app.modo else {
            panic!("debería abrir el menú de estado")
        };
        assert_eq!(Estado::TODOS[menu.selected().unwrap()], Estado::Planning);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Añadir a tu lista"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.sin_guardar(1));
        assert!(app.entrada(1).is_none());

        // Cuando AniList confirma, aparece en la lista.
        let mut nueva = entrada(1, "Uno");
        nueva.estado = Estado::Planning;
        app.enviando += 1;
        app.pendientes.clear();
        app.recibir(Mensaje::Guardado(
            1,
            Cambios::default(),
            Box::new(Ok(nueva)),
        ));
        assert_eq!(app.entrada(1).map(|e| e.estado), Some(Estado::Planning));
    }

    #[test]
    fn ficha_desde_buscar() {
        let mut app = app();
        // Ya «cargando»: no se pide a AniList.
        app.fichas.insert(2, Carga::Cargando);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.ficha().map(|f| f.media_id), Some(2));
        // Cada sección tiene su ficha.
        app.seccion = Seccion::Lista;
        assert!(app.ficha().is_none());
        app.seccion = Seccion::Buscar;
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.ficha().is_none());
        assert!(!app.saliendo());
    }

    #[test]
    fn escribir_no_activa_atajos() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        assert!(app.buscar.editando);
        pulsar(&mut app, KeyCode::Char('q'));
        pulsar(&mut app, KeyCode::Char('e'));
        assert_eq!(app.buscar.consulta, "qe");
        assert!(!app.saliendo());
        assert!(app.buscar.buscar_en.is_some());
        // Esc deja de escribir; «/» vuelve a la búsqueda.
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.buscar.editando);
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(app.buscar.editando);
    }
}
