//! Sección «Lista»: tu lista de AniList por pestañas (según el estado).

use aw_comun::anilist::Filtros;

use super::busqueda::Vuelta;
use super::filtros::cumple;
use super::*;
use crate::entradas::Buscado;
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

    /// Como se llama el estado en el resto de la interfaz.
    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Grupo::Viendo => Estado::Current.nombre(),
            Grupo::Pendiente => Estado::Planning.nombre(),
            Grupo::EnPausa => Estado::Paused.nombre(),
            Grupo::Completado => Estado::Completed.nombre(),
            Grupo::Abandonado => Estado::Dropped.nombre(),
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

/// Estado de la sección «Lista».
#[derive(Default)]
pub struct VistaLista {
    pub grupo: Grupo,
    /// Dónde volver al quitar la búsqueda, que pasa a «Todos».
    pub(super) vuelta: Option<Vuelta<Grupo>>,
    pub tabla: TableState,
    /// Búsqueda por título.
    pub consulta: Campo,
    /// Los mismos filtros que en «Buscar».
    pub filtros: Filtros,
    pub orden: Orden,
}

impl App {
    /// ¿Coincide la entrada con la búsqueda y los filtros?
    fn se_ve_en_la_lista(&self, buscado: &Buscado, e: &Entrada) -> bool {
        buscado.en_entrada(e) && cumple(&e.media, &self.lista.filtros)
    }

    /// Entradas de cada pestaña (las que coinciden con la búsqueda y los filtros, si los hay).
    pub fn cuentas(&self) -> [usize; Grupo::TODOS.len()] {
        let buscado = Buscado::new(&self.lista.consulta);
        let mut n = [0; Grupo::TODOS.len()];
        for e in &self.mi_lista.entradas {
            if self.se_ve_en_la_lista(&buscado, e) {
                for (i, g) in Grupo::TODOS.iter().enumerate() {
                    n[i] += usize::from(g.contiene(e.estado));
                }
            }
        }
        n
    }

    /// Índices (en `entradas`) de lo que se ve en la pestaña actual, filtrado y ordenado.
    pub fn visibles(&self) -> Vec<usize> {
        let buscado = Buscado::new(&self.lista.consulta);
        let mut v: Vec<usize> = self
            .mi_lista
            .entradas
            .iter()
            .enumerate()
            .filter(|(_, e)| self.lista.grupo.contiene(e.estado))
            .filter(|(_, e)| self.se_ve_en_la_lista(&buscado, e))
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

    pub(super) fn accion_lista(&mut self, a: Accion) {
        match a {
            Accion::Siguiente => self.pasar_de_pestaña(1),
            Accion::Anterior => self.pasar_de_pestaña(-1),
            Accion::AbrirFicha => {
                if let Some(id) = self.seleccionada().map(|e| e.media.id) {
                    self.abrir_ficha(id);
                }
            }
            Accion::Filtros => self.abrir_filtros(),
            Accion::Temporada => self.alternar_temporada(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{self, app_con, escribir, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::{Media, ProximoEpisodio};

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
    /// ¿Sale en la tabla con ese estado?
    fn sale_con_estado(p: &str, titulo: &str, estado: &str) -> bool {
        let fila = p.lines().find(|l| l.contains(titulo));
        fila.is_some_and(|l| l.contains(estado))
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
    fn se_busca_en_todas_las_pestañas() {
        let mut app = app();
        app.mi_lista.entradas[0].estado = Estado::Completed;
        assert_eq!(titulos(&app), ["Alfa", "Beta", "Gamma"]);
        app.lista.tabla.select(Some(1));
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "zeta");
        // «Zeta» está en Completado y se encuentra desde Viendo.
        assert_eq!(titulos(&app), ["Zeta"]);
        assert_eq!(app.cuentas(), [0, 0, 0, 1, 0, 1]);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Todos 1") && sale_con_estado(&p, "Zeta", "Completado"),
            "{p}"
        );
        // Esc quita la búsqueda (y no sale de aw): se vuelve a donde se estaba.
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.lista.grupo == Grupo::Viendo);
        assert_eq!(app.seleccionada().map(|e| e.media.id), Some(2));
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.saliendo());
    }

    #[test]
    fn filtros_como_en_buscar() {
        use aw_comun::anilist::{Etiqueta, Tramo};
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

        // «f» abre el mismo panel que en Buscar, sin «ocultar los de tu lista».
        pulsar(&mut app, KeyCode::Char('f'));
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains(" Filtros ") && p.contains("Etiquetas") && !p.contains("Ocultar"),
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
        assert_eq!(app.cuentas()[0], 1);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("filtros: nota 7.5 o más"), "{p}");
        // Los años y los episodios, también por tramos. Si no se sabe, no sale.
        for (i, año, episodios) in [(1, 2015, 12), (2, 2019, 24), (3, 2024, 26)] {
            m(&mut app, i).año = Some(año);
            m(&mut app, i).episodios = Some(episodios);
        }
        let desde = Some(2016);
        app.lista.filtros = Filtros {
            años: Tramo { desde, hasta: None },
            ..Default::default()
        };
        assert_eq!(titulos(&app), ["Alfa", "Gamma"]);
        app.lista.filtros.episodios.hasta = Some(24);
        assert_eq!(titulos(&app), ["Alfa"]);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("filtros: desde 2016 · hasta 24 eps"), "{p}");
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
        assert_eq!(app.cuentas(), [2, 0, 0, 1, 1, 4]);
        let p = pantalla(&mut app, 120, 30);
        assert!(
            p.contains("Todos 4")
                && sale_con_estado(&p, "Beta", "Abandonado")
                && sale_con_estado(&p, "Zeta", "Completado"),
            "{p}"
        );
        // Buscar no cambia de pestaña, y → da la vuelta hasta «Viendo».
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "eta");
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
        app.descargados = crate::servidor::agrupar(
            &[a(1, 2), a(1, 3), a(4, 3), a(4, 4), a(4, 5), a(2, 1)],
            Default::default(),
        );
        app.lista.orden = Orden::Descargados;
        assert_eq!(titulos(&app), ["Zeta", "Beta", "Gamma", "Alfa"]);
    }
}
