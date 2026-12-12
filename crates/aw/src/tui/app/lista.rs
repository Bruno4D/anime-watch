//! Sección «Lista»: tu lista de AniList por pestañas (según el estado), con filtro y orden.

use aw_comun::anilist::{Filtros, Media};

use super::*;
use std::borrow::Cow;

/// Pestañas dentro de «Lista». «Viendo» incluye lo que se está reviendo; «Todos», todo.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grupo {
    #[default]
    Viendo,
    Pendiente,
    EnPausa,
    Completado,
    Abandonado,
    Todos,
}

impl Grupo {
    pub const TODOS: [Grupo; 6] = [
        Grupo::Viendo,
        Grupo::Pendiente,
        Grupo::EnPausa,
        Grupo::Completado,
        Grupo::Abandonado,
        Grupo::Todos,
    ];

    /// Pestaña propia de un estado (nunca «Todos»).
    pub fn de(e: Estado) -> Grupo {
        Grupo::TODOS
            .into_iter()
            .find(|&g| g != Grupo::Todos && g.contiene(e))
            .unwrap_or(Grupo::Todos)
    }

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Grupo::Viendo => t!("Viendo"),
            Grupo::Pendiente => t!("Pendiente"),
            Grupo::EnPausa => t!("En pausa"),
            Grupo::Completado => t!("Completado"),
            Grupo::Abandonado => t!("Abandonado"),
            Grupo::Todos => t!("Todos"),
        }
    }

    pub fn contiene(self, e: Estado) -> bool {
        matches!(
            (self, e),
            (Grupo::Todos, _)
                | (Grupo::Viendo, Estado::Current | Estado::Repeating)
                | (Grupo::Pendiente, Estado::Planning)
                | (Grupo::EnPausa, Estado::Paused)
                | (Grupo::Completado, Estado::Completed)
                | (Grupo::Abandonado, Estado::Dropped)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orden {
    #[default]
    Titulo,
    Emision,
    Proximo,
    Actualizado,
    Puntuacion,
    Descargados,
}

impl Orden {
    pub const TODOS: [Orden; 6] = [
        Orden::Titulo,
        Orden::Emision,
        Orden::Proximo,
        Orden::Actualizado,
        Orden::Puntuacion,
        Orden::Descargados,
    ];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Orden::Titulo => t!("título"),
            Orden::Emision => t!("emisión"),
            Orden::Proximo => t!("próximo episodio"),
            Orden::Actualizado => t!("actualizado"),
            Orden::Puntuacion => t!("nota"),
            Orden::Descargados => t!("descargados"),
        }
    }

    /// Explicación corta para el menú.
    pub fn descripcion(self) -> Cow<'static, str> {
        match self {
            Orden::Titulo => t!("A → Z"),
            Orden::Emision => t!("en emisión → por estrenar → finalizado"),
            Orden::Proximo => t!("el que se emite antes, primero"),
            Orden::Actualizado => t!("cambiado más recientemente"),
            Orden::Puntuacion => t!("tu nota, de mayor a menor"),
            Orden::Descargados => t!("el siguiente por ver ya descargado, primero"),
        }
    }
}

/// Estado de la sección «Lista».
#[derive(Default)]
pub struct VistaLista {
    pub grupo: Grupo,
    pub tabla: TableState,
    /// Búsqueda por título (en todas las pestañas).
    pub filtro: Campo,
    /// Los mismos filtros que en «Buscar» (sin el orden), dentro de la pestaña.
    pub filtros: Filtros,
    pub orden: Orden,
    pub(super) ficha: Option<VistaFicha>,
}

impl App {
    /// Con texto en el filtro se busca en todas las pestañas, no solo en la elegida.
    pub fn filtrando(&self) -> bool {
        !self.lista.filtro.trim().is_empty()
    }

    /// ¿Se ven todas las entradas (pestaña «Todos» o filtrando)?
    pub fn viendo_todas(&self) -> bool {
        self.lista.grupo == Grupo::Todos || self.filtrando()
    }

    /// ¿Hay algún filtro (de los de «f») puesto?
    pub fn con_filtros(&self) -> bool {
        self.lista.filtros != Filtros::default()
    }

    /// Entradas de esa pestaña (que coinciden con la búsqueda y los filtros, si los hay).
    pub fn cuenta(&self, grupo: Grupo) -> usize {
        let filtro = self.lista.filtro.to_lowercase();
        self.mi_lista
            .entradas
            .iter()
            .filter(|e| grupo.contiene(e.estado))
            .filter(|e| filtro.is_empty() || entradas::coincide(e, &filtro))
            .filter(|e| cumple(&e.media, &self.lista.filtros))
            .count()
    }

    /// Índices (en `entradas`) de lo que se ve en la pestaña actual, filtrado y ordenado.
    pub fn visibles(&self) -> Vec<usize> {
        let filtro = self.lista.filtro.to_lowercase();
        let mut v: Vec<usize> = self
            .mi_lista
            .entradas
            .iter()
            .enumerate()
            .filter(|(_, e)| !filtro.is_empty() || self.lista.grupo.contiene(e.estado))
            .filter(|(_, e)| filtro.is_empty() || entradas::coincide(e, &filtro))
            .filter(|(_, e)| cumple(&e.media, &self.lista.filtros))
            .map(|(i, _)| i)
            .collect();
        let e = &self.mi_lista.entradas;
        // Siempre se ordena primero por título, y el criterio elegido se aplica encima
        // con un orden estable: así los empates quedan alfabéticos.
        v.sort_by_cached_key(|&i| e[i].media.titulo.visible().to_lowercase());
        match self.lista.orden {
            Orden::Titulo => {}
            Orden::Emision => v.sort_by_key(|&i| entradas::emision(&e[i])),
            Orden::Proximo => v.sort_by_key(|&i| {
                // Sin fecha de próximo episodio: al final.
                e[i].media.proximo.as_ref().map_or(i64::MAX, |p| p.emision)
            }),
            Orden::Actualizado => v.sort_by_key(|&i| std::cmp::Reverse(e[i].actualizado)),
            Orden::Puntuacion => v.sort_by(|&a, &b| e[b].puntuacion.total_cmp(&e[a].puntuacion)),
            Orden::Descargados => v.sort_by_cached_key(|&i| {
                // Primero los que tienen el siguiente episodio por ver en el servidor; luego,
                // más episodios sin ver descargados y, a igualdad, más descargados en total.
                let eps = self.descargados.get(&e[i].media.id);
                let siguiente = self.siguiente_descargado(&e[i]);
                let total = eps.map_or(0, |m| m.len());
                let sin_ver = eps.map_or(0, |m| m.range(e[i].progreso + 1..).count());
                std::cmp::Reverse((siguiente, sin_ver, total))
            }),
        }
        v
    }

    pub fn seleccionada(&self) -> Option<&Entrada> {
        let i = *self.visibles().get(self.lista.tabla.selected()?)?;
        self.mi_lista.entradas.get(i)
    }

    // ---------- selección ----------

    pub(super) fn ajustar_seleccion(&mut self) {
        let n = self.visibles().len();
        ajustar(&mut self.lista.tabla, n);
    }

    pub(super) fn reseleccionar(&mut self, media_id: Option<u64>) {
        if let Some(id) = media_id {
            let visibles = self.visibles();
            let pos = visibles
                .iter()
                .position(|&i| self.mi_lista.entradas[i].media.id == id);
            if pos.is_some() {
                self.lista.tabla.select(pos);
                return;
            }
        }
        self.ajustar_seleccion();
    }

    pub(super) fn mover(&mut self, delta: isize) {
        let n = self.visibles().len();
        mover(&mut self.lista.tabla, n, delta);
    }

    pub(super) fn cambiar_grupo(&mut self, i: usize) {
        self.lista.grupo = Grupo::TODOS[i % Grupo::TODOS.len()];
        *self.lista.tabla.offset_mut() = 0;
        self.lista.tabla.select(None);
        self.ajustar_seleccion();
    }

    pub(super) fn indice_grupo(&self) -> usize {
        Grupo::TODOS
            .iter()
            .position(|&g| g == self.lista.grupo)
            .unwrap_or(0)
    }

    pub(super) fn tecla_lista(&mut self, t: KeyEvent) {
        if self.tecla_entrada(t) {
            return;
        }
        match t.code {
            // Esc quita primero la búsqueda y luego los filtros.
            KeyCode::Esc if !self.lista.filtro.is_empty() => {
                self.lista.filtro.clear();
                self.ajustar_seleccion();
                return;
            }
            KeyCode::Esc if self.con_filtros() => {
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.lista.filtros = Filtros::default();
                self.reseleccionar(id_sel);
                return;
            }
            KeyCode::Char(c @ '1'..='6') => return self.cambiar_grupo(c as usize - '1' as usize),
            _ => {}
        }
        match self.teclado.accion(Contexto::Lista, &t) {
            Some(Accion::Salir) => self.salir(),
            Some(Accion::Filtros) => self.abrir_filtros_lista(),
            Some(Accion::Siguiente) => self.cambiar_grupo(self.indice_grupo() + 1),
            Some(Accion::Anterior) => {
                self.cambiar_grupo(self.indice_grupo() + Grupo::TODOS.len() - 1)
            }
            Some(Accion::AbrirFicha) => {
                if let Some(id) = self.seleccionada().map(|e| e.media.id) {
                    self.abrir_ficha(id);
                }
            }
            Some(Accion::Buscar) => self.modo = Modo::Filtro,
            Some(Accion::Orden) => {
                let pos = Orden::TODOS.iter().position(|&o| o == self.lista.orden);
                self.modo = Modo::Orden(ListState::default().with_selected(pos));
            }
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    self.mover(d);
                }
            }
        }
    }

    pub(super) fn tecla_orden(&mut self, t: KeyEvent, mut lista: ListState) {
        match tecla_menu(&self.teclado, t, &mut lista, Orden::TODOS.len()) {
            Menu::Abierto => self.modo = Modo::Orden(lista),
            Menu::Elegido(i) => {
                let id_sel = self.seleccionada().map(|e| e.media.id);
                self.lista.orden = Orden::TODOS[i];
                self.reseleccionar(id_sel);
            }
            Menu::Cancelado => {}
        }
    }
}

/// ¿Cumple el anime los filtros? (Lo mismo que pide «Buscar» a AniList, pero en local.)
/// Si falta el dato que se filtra, no cumple.
fn cumple(m: &Media, f: &Filtros) -> bool {
    let igual = |filtro: &Option<String>, dato: &Option<String>| {
        filtro.is_none() || filtro.as_deref() == dato.as_deref()
    };
    let tiene_etiqueta = |nombre: &String| m.etiquetas.iter().any(|t| &t.name == nombre);
    (f.temporada.is_none() || f.temporada == m.temporada)
        && (f.año.is_none() || f.año == m.año)
        && igual(&f.formato, &m.formato)
        && igual(&f.emision, &m.emision)
        && igual(&f.pais, &m.pais)
        && igual(&f.fuente, &m.fuente)
        && f.nota_minima
            .is_none_or(|n| m.nota_media.is_some_and(|x| x >= n))
        && f.episodios_min
            .is_none_or(|n| m.episodios.is_some_and(|x| x >= n))
        && f.episodios_max
            .is_none_or(|n| m.episodios.is_some_and(|x| x <= n))
        && f.generos.iter().all(|g| m.generos.contains(g))
        && !f.generos_excluidos.iter().any(|g| m.generos.contains(g))
        && f.etiquetas.iter().all(tiene_etiqueta)
        && !f.etiquetas_excluidas.iter().any(tiene_etiqueta)
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{self, app_con, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::ProximoEpisodio;

    fn entrada(id: u64, titulo: &str, emision: &str, proximo: Option<i64>) -> Entrada {
        let mut e = pruebas::entrada(id, titulo);
        e.media.emision = Some(emision.into());
        e.media.proximo = proximo.map(|t| ProximoEpisodio {
            episodio: 1,
            emision: t,
        });
        e
    }
    fn app() -> App {
        let mut app = app_con(Config::default());
        app.mi_lista.entradas = vec![
            entrada(1, "Zeta", "FINISHED", None),
            entrada(2, "Beta", "RELEASING", Some(500)),
            entrada(3, "Alfa", "NOT_YET_RELEASED", Some(100)),
            entrada(4, "Gamma", "RELEASING", Some(50)),
        ];
        app
    }
    fn titulos(app: &App) -> Vec<&str> {
        app.visibles()
            .iter()
            .map(|&i| app.mi_lista.entradas[i].media.titulo.preferido.as_str())
            .collect()
    }
    #[test]
    fn ordenes() {
        let mut app = app();
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma", "Zeta"]);
        app.lista.orden = Orden::Emision;
        // En emisión (empate → alfabético), por estrenar, finalizado.
        assert_eq!(titulos(&app), ["Beta", "Gamma", "Alfa", "Zeta"]);
        app.lista.orden = Orden::Proximo;
        assert_eq!(titulos(&app), ["Gamma", "Alfa", "Beta", "Zeta"]);
    }
    #[test]
    fn menu_de_orden() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(matches!(app.modo, Modo::Orden(_)));
        // Bajar una opción (Emisión) y elegir.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(app.lista.orden == Orden::Emision);
        // Elegir por número; Esc cancela sin cambiar.
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Char('3'));
        assert!(app.lista.orden == Orden::Proximo);
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.lista.orden == Orden::Proximo);
    }

    #[test]
    fn el_filtro_busca_en_todas_las_pestañas() {
        let mut app = app();
        app.mi_lista.entradas[0].estado = Estado::Completed;
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma"]);
        pulsar(&mut app, KeyCode::Char('/'));
        for c in "zeta".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        // «Zeta» está en Completado y se encuentra desde Viendo.
        assert_eq!(titulos(&app), ["Zeta"]);
        assert_eq!(app.cuenta(Grupo::Completado), 1);
        assert_eq!(app.cuenta(Grupo::Viendo), 0);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Todas las listas") && p.contains("Zeta  Completado"),
            "{p}"
        );
        // Esc quita el filtro (y no sale de aw).
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma"]);
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.saliendo());
    }

    #[test]
    fn filtros_como_en_buscar() {
        use aw_comun::anilist::Etiqueta;
        let mut app = app();
        fn m(app: &mut App, i: usize) -> &mut Media {
            &mut app.mi_lista.entradas[i].media
        }
        m(&mut app, 1).generos = vec!["Action".into(), "Comedy".into()]; // Beta
        m(&mut app, 2).generos = vec!["Action".into()]; // Alfa
        m(&mut app, 3).generos = vec!["Action".into()]; // Gamma
        m(&mut app, 3).etiquetas = vec![Etiqueta {
            name: "Isekai".into(),
            rank: Some(90),
            spoiler: false,
        }];
        m(&mut app, 1).nota_media = Some(80);
        m(&mut app, 3).nota_media = Some(70);

        // «f» abre el panel sin las filas de orden ni «ocultar los de tu lista».
        pulsar(&mut app, KeyCode::Char('f'));
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        assert!(ed.en_lista && ed.fila() == FilaFiltro::Temporada);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Filtrar tu lista") && !p.contains("Orden"),
            "{p}"
        );
        pulsar(&mut app, KeyCode::Esc);

        app.lista.filtros.generos = vec!["Action".into()];
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma"]);
        app.lista.filtros.generos_excluidos = vec!["Comedy".into()];
        assert_eq!(titulos(&app), ["Alfa", "Gamma"]);
        app.lista.filtros.etiquetas_excluidas = vec!["Isekai".into()];
        assert_eq!(titulos(&app), ["Alfa"]);
        app.lista.filtros = Filtros {
            nota_minima: Some(75),
            ..Default::default()
        };
        assert_eq!(titulos(&app), ["Beta"]);
        assert_eq!(app.cuenta(Grupo::Viendo), 1);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("filtros: nota 7.5 o más"), "{p}");
        // Esc los quita.
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.con_filtros());
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma", "Zeta"]);
    }

    #[test]
    fn pestaña_todos() {
        let mut app = app();
        app.mi_lista.entradas[0].estado = Estado::Completed;
        app.mi_lista.entradas[1].estado = Estado::Dropped;
        assert_eq!(titulos(&app), ["Alfa", "Gamma"]);
        pulsar(&mut app, KeyCode::Char('6'));
        assert!(app.lista.grupo == Grupo::Todos);
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma", "Zeta"]);
        assert_eq!(app.cuenta(Grupo::Todos), 4);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Todos 4")
                && p.contains("Beta  Abandonado")
                && p.contains("Zeta  Completado"),
            "{p}"
        );
        // El filtro de texto también funciona aquí, y → vuelve a «Viendo».
        pulsar(&mut app, KeyCode::Char('/'));
        for c in "eta".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(titulos(&app), ["Beta", "Zeta"]);
        pulsar(&mut app, KeyCode::Esc);
        pulsar(&mut app, KeyCode::Right);
        assert!(app.lista.grupo == Grupo::Viendo);
    }

    #[test]
    fn ordenar_por_descargados_sin_ver() {
        let mut app = app();
        app.mi_lista.entradas[0].progreso = 1; // Zeta: visto el 1
        app.mi_lista.entradas[3].progreso = 1; // Gamma: visto el 1
        let a = |id: u64, ep: u32| pruebas::archivo_de(&format!("{id}/{ep}.mkv"), id, ep);
        // Zeta: 2-3 (siguiente, el 2, descargado) · Gamma: 3-5 (falta el 2, el siguiente)
        // Beta: 1 (siguiente descargado, solo 1) · Alfa: nada
        app.descargados =
            crate::servidor::agrupar(&[a(1, 2), a(1, 3), a(4, 3), a(4, 4), a(4, 5), a(2, 1)]);
        app.lista.orden = Orden::Descargados;
        assert_eq!(titulos(&app), ["Zeta", "Beta", "Gamma", "Alfa"]);
    }
}
