//! Buscar, igual en todas las secciones. La tecla de buscar («/») pone el cursor en la línea de
//! búsqueda con lo último que se buscó seleccionado: escribir empieza una búsqueda nueva y
//! mover el cursor corrige la que hay. Mientras se escribe, las flechas mueven la lista; Intro
//! acepta y Esc lo deja todo como estaba. Después, Esc va quitando lo que haya puesto (la
//! búsqueda, los filtros…), de una cosa en una.

use super::buscar::FotoBuscar;
use super::filas::Fila;
use super::torrents::Objetivo;
use super::*;

/// Desde la última pulsación hasta buscar en AniList: se busca mientras se escribe, pero no en
/// cada letra.
pub(super) const ESPERA_BUSQUEDA: Duration = Duration::from_millis(400);

/// Lo que había antes de empezar a escribir, para recuperarlo con Esc.
pub struct Antes {
    consulta: Campo,
    tabla: TableState,
    fila: Option<Fila>,
    resto: Resto,
}

/// Lo que cambia al buscar y es propio de cada sección.
enum Resto {
    Nada,
    Lista(Grupo, Option<Vuelta<Grupo>>),
    Biblioteca(PestañaBiblioteca, Option<Vuelta<PestañaBiblioteca>>),
    Torrents(Option<Objetivo>),
    Buscar(Box<FotoBuscar>),
}

/// Pestaña y fila en las que se estaba al empezar a buscar: se busca en todas y, al quitar la
/// búsqueda, se vuelve ahí. Si mientras tanto se cambia de pestaña a mano, ya no.
#[derive(Clone)]
pub(super) struct Vuelta<P> {
    pestaña: P,
    fila: Option<Fila>,
}

/// Lo que hay puesto en una sección y quita Esc.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Capa {
    Busqueda,
    Filtros,
    /// Archivos marcados en la Biblioteca.
    Marcas,
    /// El anime para el que se buscan torrents.
    Objetivo,
    /// En el Calendario, otra semana.
    Semana,
}

impl App {
    /// Lo que se busca en la sección que se ve (None si ahí no se busca).
    pub fn consulta(&self) -> Option<&Campo> {
        Some(match self.seccion {
            Seccion::Lista => &self.lista.consulta,
            Seccion::Biblioteca => &self.biblioteca.consulta,
            Seccion::Torrents => &self.torrents.consulta,
            Seccion::Buscar => &self.buscar.consulta,
            Seccion::Calendario => &self.calendario.consulta,
            Seccion::Opciones => return None,
        })
    }

    fn consulta_mut(&mut self) -> Option<&mut Campo> {
        Some(match self.seccion {
            Seccion::Lista => &mut self.lista.consulta,
            Seccion::Biblioteca => &mut self.biblioteca.consulta,
            Seccion::Torrents => &mut self.torrents.consulta,
            Seccion::Buscar => &mut self.buscar.consulta,
            Seccion::Calendario => &mut self.calendario.consulta,
            Seccion::Opciones => return None,
        })
    }

    /// ¿Hay algo buscado en la sección que se ve?
    pub fn hay_busqueda(&self) -> bool {
        self.consulta().is_some_and(|c| !c.trim().is_empty())
    }

    pub fn buscando(&self) -> bool {
        matches!(self.modo, Modo::Buscando(_))
    }

    /// Empieza a escribir con lo último buscado seleccionado: lo que se escriba lo sustituye.
    pub(super) fn empezar_busqueda(&mut self) {
        self.escribir_busqueda(Campo::seleccionar);
    }

    /// Empieza a escribir sobre lo que hay, para corregirlo.
    pub(super) fn corregir_busqueda(&mut self) {
        self.escribir_busqueda(Campo::soltar);
    }

    fn escribir_busqueda(&mut self, preparar: impl FnOnce(&mut Campo)) {
        let s = self.seccion;
        let (Some(consulta), Some(tabla)) = (self.consulta().cloned(), self.tabla(s).cloned())
        else {
            return;
        };
        if matches!(s, Seccion::Biblioteca | Seccion::Torrents) && !self.hay_servidor() {
            return;
        }
        let resto = match s {
            Seccion::Lista => Resto::Lista(self.lista.grupo, self.lista.vuelta.clone()),
            Seccion::Biblioteca => {
                Resto::Biblioteca(self.biblioteca.pestaña, self.biblioteca.vuelta.clone())
            }
            Seccion::Torrents => Resto::Torrents(self.torrents.objetivo.clone()),
            Seccion::Buscar => Resto::Buscar(Box::new(self.buscar.foto())),
            Seccion::Calendario | Seccion::Opciones => Resto::Nada,
        };
        let antes = Antes {
            consulta,
            tabla,
            fila: self.fila_elegida(s),
            resto,
        };
        if let Some(c) = self.consulta_mut() {
            preparar(c);
        }
        self.modo = Modo::Buscando(Box::new(antes));
    }

    pub(super) fn tecla_buscando(&mut self, t: KeyEvent, antes: Box<Antes>) {
        let teclado = self.teclado.clone();
        if t.code == KeyCode::Esc {
            return self.cancelar_busqueda(*antes);
        }
        if teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar) {
            return self.aceptar_busqueda(&antes);
        }
        // Cambiar de sección (Tab, F1…) también acepta lo escrito.
        if let Some(a) = teclado.accion(Contexto::Global, &t)
            && a.cambia_de_seccion()
            && !Combo::de(&t).escribe()
            && teclado.accion(Contexto::Campo, &t).is_none()
        {
            self.aceptar_busqueda(&antes);
            return self.accion_global(a);
        }
        if let Some(d) = teclado.desplazamiento_escribiendo(&t) {
            self.mover_seleccion(d);
        } else if let Some(c) = self.consulta_mut() {
            // Lo que se escribe sin nada delante, o encima de lo seleccionado, es otra búsqueda.
            let nueva = c.seleccionado() || c.trim().is_empty();
            if c.tecla(&t, &teclado) == Edicion::Cambiado {
                self.consulta_cambiada(nueva, &antes);
            }
        }
        self.modo = Modo::Buscando(antes);
    }

    /// Ha cambiado el texto. Se busca al momento salvo en Torrents, que espera a Intro: nyaa
    /// solo encuentra palabras enteras y a medio escribir no saldría nada.
    fn consulta_cambiada(&mut self, nueva: bool, antes: &Antes) {
        let s = self.seccion;
        match s {
            Seccion::Buscar => {
                self.buscar.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                return;
            }
            Seccion::Torrents => {
                if nueva {
                    self.torrents.objetivo = None;
                }
                return;
            }
            _ if !self.hay_busqueda() => return self.volver_a_la_pestaña(None),
            // Se busca en todas las pestañas; después se puede ir a una para acotar.
            Seccion::Lista if nueva => {
                let l = &mut self.lista;
                l.vuelta.get_or_insert_with(|| Vuelta {
                    pestaña: l.grupo,
                    fila: antes.fila.clone(),
                });
                l.grupo = Grupo::Todos;
            }
            Seccion::Biblioteca if nueva => {
                let b = &mut self.biblioteca;
                b.vuelta.get_or_insert_with(|| Vuelta {
                    pestaña: b.pestaña,
                    fila: antes.fila.clone(),
                });
                b.pestaña = PestañaBiblioteca::Todos;
            }
            _ => {}
        }
        self.primera_fila(s);
    }

    /// Sin búsqueda: a la pestaña en la que se empezó a buscar, a `fila` si está ahí o, si no,
    /// a la que estaba elegida entonces.
    fn volver_a_la_pestaña(&mut self, fila: Option<&Fila>) {
        let s = self.seccion;
        let entonces = match s {
            Seccion::Lista => self.lista.vuelta.take().and_then(|v| {
                self.lista.grupo = v.pestaña;
                v.fila
            }),
            Seccion::Biblioteca => self.biblioteca.vuelta.take().and_then(|v| {
                self.biblioteca.pestaña = v.pestaña;
                v.fila
            }),
            _ => None,
        };
        if !self.elegir_fila(s, fila) {
            self.elegir_fila(s, entonces.as_ref());
        }
    }

    fn aceptar_busqueda(&mut self, antes: &Antes) {
        let Some(c) = self.consulta_mut() else { return };
        c.soltar();
        if c.trim().is_empty() {
            c.clear();
        }
        let otra = c.trim() != antes.consulta.trim();
        match self.seccion {
            // Sin esperar a que se deje de escribir.
            Seccion::Buscar => self.lanzar_busqueda(),
            Seccion::Torrents => {
                let sin_objetivo = matches!(&antes.resto, Resto::Torrents(Some(_)))
                    && self.torrents.objetivo.is_none();
                if otra || sin_objetivo || self.torrents.falta_buscar() {
                    self.buscar_torrents();
                }
            }
            _ => {}
        }
    }

    /// Lo deja todo como estaba antes de empezar a escribir.
    fn cancelar_busqueda(&mut self, antes: Antes) {
        let s = self.seccion;
        if let Some(c) = self.consulta_mut() {
            *c = antes.consulta;
            c.soltar();
        }
        match antes.resto {
            Resto::Nada => {}
            Resto::Lista(grupo, vuelta) => {
                self.lista.grupo = grupo;
                self.lista.vuelta = vuelta;
            }
            Resto::Biblioteca(pestaña, vuelta) => {
                self.biblioteca.pestaña = pestaña;
                self.biblioteca.vuelta = vuelta;
            }
            Resto::Torrents(objetivo) => self.torrents.objetivo = objetivo,
            Resto::Buscar(foto) => self.volver_a_los_resultados(*foto),
        }
        if let Some(t) = self.tabla_mut(s) {
            *t = antes.tabla;
        }
        self.elegir_fila(s, antes.fila.as_ref());
    }

    // ---------- Esc ----------

    /// Lo que quita Esc ahora en la sección que se ve.
    pub fn capa(&self) -> Option<Capa> {
        let hay = [
            (
                Capa::Objetivo,
                self.seccion == Seccion::Torrents && self.torrents.objetivo.is_some(),
            ),
            (Capa::Busqueda, self.hay_busqueda()),
            (Capa::Filtros, self.con_filtros()),
            (
                Capa::Marcas,
                self.seccion == Seccion::Biblioteca && !self.biblioteca.marcados.is_empty(),
            ),
            (
                Capa::Semana,
                self.seccion == Seccion::Calendario && self.calendario.semana != 0,
            ),
        ];
        hay.into_iter().find(|(_, h)| *h).map(|(c, _)| c)
    }

    pub(super) fn quitar_capa(&mut self) {
        let s = self.seccion;
        match self.capa() {
            None => {}
            Some(Capa::Busqueda) => {
                let fila = self.fila_elegida(s);
                if let Some(c) = self.consulta_mut() {
                    c.clear();
                }
                match s {
                    Seccion::Torrents => self.buscar_torrents(),
                    Seccion::Buscar => self.lanzar_busqueda(),
                    _ => self.volver_a_la_pestaña(fila.as_ref()),
                }
            }
            Some(Capa::Filtros) => self.quitar_filtros(),
            Some(Capa::Marcas) => self.biblioteca.marcados.clear(),
            Some(Capa::Objetivo) => self.torrents.objetivo = None,
            Some(Capa::Semana) => self.cambiar_semana(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{
        app_con, app_con_servidor, entrada, escribir, pantalla, pulsar, pulsar_ctrl, rss,
    };
    use super::*;

    /// App con algo en todas las tablas y sin nada pendiente de pedir.
    fn app() -> App {
        let mut app = app_con_servidor();
        app.mi_lista.entradas.push(entrada(8, "Otra"));
        let mut acabada = entrada(9, "Serie Acabada");
        acabada.estado = Estado::Completed;
        app.mi_lista.entradas.push(acabada);
        app.torrents.resultados = rss();
        app.torrents.tabla.select(Some(0));
        app
    }

    const CON_TABLA: [Seccion; 5] = [
        Seccion::Lista,
        Seccion::Biblioteca,
        Seccion::Torrents,
        Seccion::Buscar,
        Seccion::Calendario,
    ];

    fn texto(app: &App) -> &str {
        app.consulta().unwrap()
    }

    #[tokio::test]
    async fn en_todas_las_secciones_igual() {
        for s in CON_TABLA {
            let mut app = app();
            app.seccion = s;
            // «/» escribe en la línea de búsqueda, y las letras no son atajos.
            pulsar(&mut app, KeyCode::Char('/'));
            escribir(&mut app, "uno q?");
            assert!(app.buscando() && !app.saliendo(), "{s:?}");
            assert_eq!(texto(&app), "uno q?", "{s:?}");
            pulsar(&mut app, KeyCode::Enter);
            assert!(!app.buscando() && app.hay_busqueda(), "{s:?}");
            // Otra vez «/»: escribir empieza otra; Esc recupera la de antes.
            pulsar(&mut app, KeyCode::Char('/'));
            assert_eq!(texto(&app), "uno q?", "{s:?}");
            escribir(&mut app, "dos");
            assert_eq!(texto(&app), "dos", "{s:?}");
            pulsar(&mut app, KeyCode::Esc);
            assert_eq!(texto(&app), "uno q?", "{s:?}");
            // Mover el cursor la corrige.
            pulsar(&mut app, KeyCode::Char('/'));
            pulsar(&mut app, KeyCode::Left);
            pulsar(&mut app, KeyCode::Backspace);
            assert_eq!(texto(&app), "uno ?", "{s:?}");
            // Cambiar de sección acepta lo escrito.
            pulsar(&mut app, KeyCode::F(6));
            assert!(app.seccion == Seccion::Opciones && !app.buscando());
            app.seccion = s;
            assert_eq!(texto(&app), "uno ?", "{s:?}");
            // Esc la quita, y no sale de aw.
            assert_eq!(app.capa(), Some(Capa::Busqueda), "{s:?}");
            pulsar(&mut app, KeyCode::Esc);
            assert!(!app.hay_busqueda(), "{s:?}");
            pulsar(&mut app, KeyCode::Esc);
            assert!(!app.saliendo(), "{s:?}");
        }
    }

    #[tokio::test]
    async fn borrarlo_todo_y_aceptar_es_no_buscar() {
        for s in CON_TABLA {
            let mut app = app();
            app.seccion = s;
            pulsar(&mut app, KeyCode::Char('/'));
            escribir(&mut app, "x");
            pulsar(&mut app, KeyCode::Enter);
            pulsar(&mut app, KeyCode::Char('/'));
            pulsar(&mut app, KeyCode::Backspace);
            pulsar(&mut app, KeyCode::Char(' '));
            pulsar(&mut app, KeyCode::Enter);
            assert_eq!(texto(&app), "", "{s:?}");
            assert_eq!(app.capa(), None, "{s:?}");
        }
    }

    #[test]
    fn se_busca_en_todas_las_pestañas_y_se_vuelve() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Down);
        let elegida = app.fila_elegida(Seccion::Lista);
        assert_eq!(elegida, Some(Fila::Anime(7)));
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "serie");
        assert!(app.lista.grupo == Grupo::Todos);
        assert_eq!(app.visibles().len(), 2);
        // Las flechas (y Ctrl+J/K) mueven la tabla sin dejar de escribir.
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.fila_elegida(Seccion::Lista), Some(Fila::Anime(9)));
        pulsar_ctrl(&mut app, 'k');
        assert_eq!(app.fila_elegida(Seccion::Lista), Some(Fila::Anime(7)));
        pulsar(&mut app, KeyCode::Down);
        // Esc: a la pestaña y a la fila de antes.
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.lista.grupo == Grupo::Viendo);
        assert_eq!(app.fila_elegida(Seccion::Lista), elegida);

        // Aceptada, se puede acotar yendo a una pestaña: al quitarla, ya no se vuelve.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "serie");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('4'));
        assert_eq!(app.visibles().len(), 1);
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.lista.grupo == Grupo::Completado);
        assert_eq!(app.fila_elegida(Seccion::Lista), Some(Fila::Anime(9)));
    }

    #[tokio::test]
    async fn buscar_recupera_los_resultados_al_cancelar() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        let uno = |id| ResultadoBusqueda {
            id,
            ..serde_json::from_str(r#"{"id": 0, "title": {"userPreferred": "x"}}"#).unwrap()
        };
        app.buscar.resultados = vec![uno(1), uno(2)];
        app.buscar.tabla.select(Some(1));
        app.lanzar_busqueda();
        // Se busca mientras se escribe, cuando se para un momento.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "algo");
        assert!(app.buscar.buscar_en.is_some());
        app.tick_buscar(Instant::now() + ESPERA_BUSQUEDA);
        assert!(app.buscar.buscar_en.is_none() && app.buscar.buscando);
        app.buscar.resultados = vec![uno(3)];
        app.buscar.tabla.select(Some(0));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.buscar.resultados.len(), 2);
        assert_eq!(app.fila_elegida(Seccion::Buscar), Some(Fila::Anime(2)));
    }

    #[test]
    fn esc_quita_de_una_cosa_en_una() {
        let mut app = app();
        app.seccion = Seccion::Biblioteca;
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "serie");
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char(' '));
        assert_eq!(app.capa(), Some(Capa::Busqueda));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.capa(), Some(Capa::Marcas));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.capa(), None);

        app.seccion = Seccion::Lista;
        app.lista.filtros.formato = Some("TV".into());
        app.lista.consulta = Campo::new("serie");
        assert_eq!(app.capa(), Some(Capa::Busqueda));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.capa(), Some(Capa::Filtros));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.capa(), None);
    }

    #[tokio::test]
    async fn la_linea_de_busqueda_esta_en_todas() {
        for s in CON_TABLA {
            let mut app = app();
            app.seccion = s;
            app.buscar.buscar_en = None;
            let p = pantalla(&mut app, 120, 30);
            let linea = p.lines().nth(2).unwrap();
            assert!(linea.contains("/  buscar"), "{s:?}: {linea}");
            pulsar(&mut app, KeyCode::Char('/'));
            escribir(&mut app, "hola");
            let p = pantalla(&mut app, 120, 30);
            let linea = p.lines().nth(2).unwrap();
            assert!(linea.contains("/  hola"), "{s:?}: {linea}");
            assert!(p.contains("Esc cancelar"), "{s:?}: {p}");
        }
    }
}
