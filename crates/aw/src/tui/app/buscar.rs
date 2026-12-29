//! Sección «Buscar»: explorar anime en AniList (texto y filtros), ver su ficha y añadirlo a
//! tu lista.

use aw_comun::anilist::{Catalogo, Filtros, OrdenBusqueda, PaginaBusqueda};

use super::*;

/// Resultados por página.
const POR_PAGINA: u32 = 30;
/// Filas antes del final a las que se pide la página siguiente.
const MARGEN_PAGINA: usize = 5;

#[derive(Default)]
pub struct VistaBuscar {
    pub consulta: Campo,
    /// Filtros elegidos y el orden (sin el texto, que está en `consulta`).
    pub filtros: Filtros,
    pub resultados: Vec<ResultadoBusqueda>,
    pub tabla: TableState,
    pub buscando: bool,
    pub error: Option<String>,
    pub hay_mas: bool,
    /// Géneros y etiquetas de AniList (se piden al abrir su selector).
    pub catalogo: Option<Carga<Catalogo>>,
    /// Última búsqueda lanzada y su última página pedida.
    buscado: Option<Filtros>,
    pagina: u32,
    peticion: u64,
    /// Se ha repetido con «r»: al llegar no se pierde la fila elegida.
    repetida: bool,
    /// Cuándo buscar lo que se está escribiendo.
    pub(super) buscar_en: Option<Instant>,
}

impl VistaBuscar {
    pub fn seleccionado(&self) -> Option<&ResultadoBusqueda> {
        self.resultados.get(self.tabla.selected()?)
    }

    /// ¿Se ve lo que está en tendencia, y no una búsqueda?
    pub fn tendencia(&self) -> bool {
        use OrdenBusqueda::{Relevancia, Tendencia};
        self.buscado
            .as_ref()
            .is_none_or(|f| f.texto.is_empty() && matches!(f.orden, Relevancia | Tendencia))
    }

    pub(super) fn foto(&self) -> FotoBuscar {
        FotoBuscar {
            resultados: self.resultados.clone(),
            hay_mas: self.hay_mas,
            error: self.error.clone(),
            buscado: self.buscado.clone(),
            pagina: self.pagina,
            buscando: self.buscando,
        }
    }
}

/// Los resultados que había antes de empezar a escribir otra búsqueda.
pub(super) struct FotoBuscar {
    resultados: Vec<ResultadoBusqueda>,
    hay_mas: bool,
    error: Option<String>,
    buscado: Option<Filtros>,
    pagina: u32,
    buscando: bool,
}

impl App {
    /// Al entrar en la sección sin haber buscado nada, se ve lo que está en tendencia.
    pub(super) fn entrar_en_buscar(&mut self) {
        let b = &mut self.buscar;
        if b.buscado.is_none() && b.buscar_en.is_none() {
            b.buscar_en = Some(Instant::now());
        }
    }

    /// Búsqueda completa: el texto escrito y los filtros.
    fn filtros_actuales(&self) -> Filtros {
        Filtros {
            texto: self.buscar.consulta.trim().to_string(),
            ..self.buscar.filtros.clone()
        }
    }

    /// Busca lo que hay escrito con los filtros puestos, si no es lo que ya se ve.
    pub(super) fn lanzar_busqueda(&mut self) {
        self.buscar.buscar_en = None;
        let f = self.filtros_actuales();
        let b = &self.buscar;
        if b.buscado.as_ref() == Some(&f) && (b.buscando || b.error.is_none()) {
            return;
        }
        self.pedir_pagina(f, 1);
    }

    /// Recupera los resultados de antes de escribir. Si no se llegó a buscar otra cosa, siguen
    /// ahí.
    pub(super) fn volver_a_los_resultados(&mut self, foto: FotoBuscar) {
        let b = &mut self.buscar;
        b.buscar_en = None;
        if b.buscado.is_some() && b.buscado == foto.buscado {
            return;
        }
        // Lo que llegue de la otra búsqueda ya no interesa.
        b.peticion = 0;
        b.buscando = false;
        b.resultados = foto.resultados;
        b.hay_mas = foto.hay_mas;
        b.error = foto.error;
        b.buscado = foto.buscado;
        b.pagina = foto.pagina;
        if foto.buscando || b.buscado.is_none() {
            b.buscado = None;
            self.lanzar_busqueda();
        }
    }

    /// Pide más resultados si la fila elegida está cerca del final.
    pub(super) fn cargar_si_falta_poco(&mut self, fila: usize) {
        if fila + MARGEN_PAGINA >= self.buscar.resultados.len() {
            self.cargar_mas();
        }
    }

    /// Pide la página siguiente de la búsqueda actual, si la hay.
    fn cargar_mas(&mut self) {
        let b = &self.buscar;
        if !b.hay_mas || b.buscando || b.error.is_some() {
            return;
        }
        if let Some(f) = b.buscado.clone() {
            self.pedir_pagina(f, b.pagina + 1);
        }
    }

    fn pedir_pagina(&mut self, f: Filtros, pagina: u32) {
        self.busquedas += 1;
        let n = self.busquedas;
        let b = &mut self.buscar;
        b.peticion = n;
        b.pagina = pagina;
        b.repetida = false;
        b.buscando = true;
        b.error = None;
        b.buscado = Some(f.clone());
        let cliente = self.cliente.clone();
        self.lanzar(async move {
            let r = cliente.explorar(&f, pagina, POR_PAGINA).await;
            Mensaje::Busqueda(n, pagina, r.map_err(|e| e.to_string()))
        });
    }

    pub(super) fn busqueda_recibida(
        &mut self,
        n: u64,
        pagina: u32,
        r: Result<PaginaBusqueda, String>,
    ) {
        // Solo la respuesta de la última petición.
        if n != self.buscar.peticion {
            return;
        }
        let s = Seccion::Buscar;
        let fila = self.fila_elegida(s).filter(|_| self.buscar.repetida);
        let b = &mut self.buscar;
        b.buscando = false;
        match r {
            Ok(p) if pagina <= 1 => {
                b.resultados = p.resultados;
                b.hay_mas = p.hay_mas;
                self.elegir_fila_o_primera(s, fila.as_ref());
            }
            Ok(p) => {
                // AniList puede repetir alguno entre páginas si cambia el orden entretanto.
                let ids: HashSet<u64> = b.resultados.iter().map(|r| r.id).collect();
                b.resultados
                    .extend(p.resultados.into_iter().filter(|r| !ids.contains(&r.id)));
                b.hay_mas = p.hay_mas;
            }
            Err(e) => {
                if pagina > 1 {
                    // Que «r» o moverse no la vuelva a pedir sin parar.
                    b.pagina -= 1;
                }
                b.error = Some(e);
            }
        }
    }

    /// Vuelve a pedir lo que se ve, sin perder la fila elegida.
    pub(super) fn repetir_busqueda(&mut self) {
        self.buscar.buscado = None;
        self.lanzar_busqueda();
        self.buscar.repetida = true;
    }

    pub(super) fn tick_buscar(&mut self, ahora: Instant) {
        if self.buscar.buscar_en.is_some_and(|t| t <= ahora) {
            self.lanzar_busqueda();
        }
    }

    pub(super) fn accion_buscar(&mut self, a: Accion) {
        match a {
            Accion::AbrirFicha => {
                if let Some(id) = self.buscar.seleccionado().map(|r| r.id) {
                    self.abrir_ficha(id);
                }
            }
            Accion::Filtros => self.abrir_filtros(),
            Accion::Temporada => self.alternar_temporada(),
            // «r» repite la búsqueda (como en Torrents) en vez de recargar tu lista.
            Accion::Recargar => self.repetir_busqueda(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, entrada, escribir, pantalla, pulsar};
    use super::*;
    use aw_comun::anilist::{Temporada, Titulo};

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

    fn pagina(rs: Vec<ResultadoBusqueda>, hay_mas: bool) -> PaginaBusqueda {
        PaginaBusqueda {
            resultados: rs,
            hay_mas,
        }
    }

    /// Recibe la respuesta a la última petición.
    fn responder(app: &mut App, p: PaginaBusqueda) {
        let (n, pag) = (app.buscar.peticion, app.buscar.pagina);
        app.recibir(Mensaje::Busqueda(n, pag, Ok(p)));
    }

    /// App en la sección Buscar con dos resultados (el segundo ya en tu lista).
    fn app() -> App {
        let mut app = app_con(Config::default());
        app.mi_lista.entradas = vec![entrada(2, "Dos")];
        pulsar(&mut app, KeyCode::F(4));
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "algo");
        pulsar(&mut app, KeyCode::Enter);
        responder(
            &mut app,
            pagina(vec![resultado(1, "Uno"), resultado(2, "Dos")], false),
        );
        app
    }

    #[tokio::test]
    async fn buscar_y_ver_resultados() {
        let mut app = app();
        assert!(app.seccion == Seccion::Buscar);
        assert!(!app.buscando());
        assert_eq!(app.buscar.consulta, "algo");
        assert_eq!(app.buscar.tabla.selected(), Some(0));
        let p = pantalla(&mut app, 120, 30);
        for texto in ["Resultados · 2", "Uno", "Dos", "8.3", "Viendo", "Uno (EN)"] {
            assert!(p.contains(texto), "falta «{texto}»:\n{p}");
        }
        // Una respuesta antigua no pisa la última.
        app.recibir(Mensaje::Busqueda(0, 1, Ok(pagina(vec![], false))));
        assert_eq!(app.buscar.resultados.len(), 2);
    }

    #[tokio::test]
    async fn al_entrar_se_ve_la_tendencia() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        // Las teclas siguen siendo atajos hasta pulsar «/».
        assert!(!app.buscando());
        app.tick();
        assert!(app.buscar.buscando);
        assert_eq!(app.buscar.buscado, Some(Filtros::default()));
        // Volver a entrar no repite la búsqueda.
        responder(&mut app, pagina(vec![resultado(1, "Uno")], false));
        assert!(pantalla(&mut app, 120, 30).contains("En tendencia · 1"));
        let n = app.buscar.peticion;
        pulsar(&mut app, KeyCode::F(1));
        pulsar(&mut app, KeyCode::F(4));
        app.tick();
        assert_eq!(app.buscar.peticion, n);
    }

    #[tokio::test]
    async fn mas_resultados_al_llegar_al_final() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        app.tick();
        let primeros: Vec<_> = (1..=10).map(|i| resultado(i, "x")).collect();
        responder(&mut app, pagina(primeros, true));
        pulsar(&mut app, KeyCode::Char('j'));
        assert!(!app.buscar.buscando, "aún lejos del final");
        pulsar(&mut app, KeyCode::Char('G'));
        assert!(app.buscar.buscando);
        assert_eq!(app.buscar.pagina, 2);
        // Llega la página 2 (con un repetido) y se añade.
        let segundos: Vec<_> = (10..=15).map(|i| resultado(i, "x")).collect();
        responder(&mut app, pagina(segundos, false));
        assert_eq!(app.buscar.resultados.len(), 15);
        assert_eq!(app.buscar.tabla.selected(), Some(9));
        // No hay más: no se pide nada.
        let n = app.buscar.peticion;
        pulsar(&mut app, KeyCode::Char('G'));
        assert_eq!(app.buscar.peticion, n);
    }

    #[tokio::test]
    async fn repetir_la_busqueda_no_pierde_la_fila() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Down);
        let elegido = |app: &App| app.buscar.seleccionado().map(|r| r.id);
        assert_eq!(elegido(&app), Some(2));
        pulsar(&mut app, KeyCode::Char('r'));
        let rs = [3, 1, 2].map(|id| resultado(id, "x")).to_vec();
        responder(&mut app, pagina(rs.clone(), false));
        assert_eq!(elegido(&app), Some(2));
        // Si es otra búsqueda, a la primera.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "otra");
        pulsar(&mut app, KeyCode::Enter);
        responder(&mut app, pagina(rs, false));
        assert_eq!(elegido(&app), Some(3));
    }

    #[tokio::test]
    async fn panel_de_filtros() {
        let mut app = app();
        // El orden se elige con «o», como en las demás; lo ordena AniList.
        pulsar(&mut app, KeyCode::Char('o'));
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("lo que más se está viendo ahora"), "{p}");
        pulsar(&mut app, KeyCode::Char('2'));
        assert_eq!(app.buscar.filtros.orden, OrdenBusqueda::Tendencia);
        assert!(app.buscar.buscando);
        // Temporada: → abre; bajar de «cualquiera» a invierno y elegir (pone el año en curso).
        pulsar(&mut app, KeyCode::Char('f'));
        assert!(matches!(app.modo, Modo::Filtros(_)));
        pulsar(&mut app, KeyCode::Right);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        // Año: se escribe para filtrar.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        escribir(&mut app, "2019");
        pulsar(&mut app, KeyCode::Enter);
        // Formato: 8 = música. Esc en un submenú vuelve al panel sin cambiar nada.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('8'));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Filtros") && p.contains("Invierno"), "{p}");
        // Aún no se ha aplicado.
        assert!(!app.con_filtros());

        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        let f = &app.buscar.filtros;
        assert_eq!(f.orden, OrdenBusqueda::Tendencia);
        assert_eq!(f.temporada, Some(Temporada::Winter));
        assert_eq!(f.año, Some(2019));
        assert_eq!(f.formato.as_deref(), Some("MUSIC"));
        assert_eq!(f.emision, None);
        // Se busca otra vez, con el texto y los filtros.
        assert!(app.buscar.buscando);
        let buscado = app.buscar.buscado.as_ref().unwrap();
        assert_eq!(buscado.texto, "algo");
        assert_eq!(buscado.formato.as_deref(), Some("MUSIC"));
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("filtros: Invierno 2019 · Música"), "{p}");
        assert!(p.contains("orden: tendencia"), "{p}");

        // Al volver a abrir un submenú, sale seleccionado lo elegido; «cualquiera» lo quita.
        pulsar(&mut app, KeyCode::Char('f'));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        assert_eq!(ed.selector.as_ref().unwrap().lista.selected(), Some(7));
        pulsar(&mut app, KeyCode::Char('1'));
        // «x» quita la fila elegida y «X», todos; el orden no es un filtro.
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Char('x'));
        let Modo::Filtros(ed) = &app.modo else {
            panic!()
        };
        assert_eq!(ed.filtros.año, None);
        assert_eq!(ed.filtros.temporada, Some(Temporada::Winter));
        pulsar(&mut app, KeyCode::Char('X'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.con_filtros());
        assert_eq!(app.buscar.filtros.orden, OrdenBusqueda::Tendencia);
    }

    #[tokio::test]
    async fn añadir_a_tu_lista() {
        let mut app = app();
        // «e» sobre un anime que no está en tu lista: menú con «Pendiente» elegido.
        pulsar(&mut app, KeyCode::Char('e'));
        let Modo::Estado(menu) = &app.modo else {
            panic!("debería abrir el menú de estado")
        };
        assert_eq!(Estado::TODOS[menu.selected().unwrap()], Estado::Planning);
        let p = pantalla(&mut app, 120, 30);
        assert!(p.contains("Uno · añadir a tu lista"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.sin_guardar(1));
        assert!(app.entrada(1).is_none());

        // Cuando AniList confirma, aparece en la lista.
        let mut nueva = entrada(1, "Uno");
        nueva.estado = Estado::Planning;
        let mas_tarde = Instant::now() + Duration::from_secs(60);
        let (id, cambios) = app.mi_lista.por_enviar(mas_tarde, false).remove(0);
        assert_eq!(cambios.estado, Some(Estado::Planning));
        app.recibir(Mensaje::Guardado(id, cambios, Box::new(Ok(nueva))));
        assert_eq!(app.entrada(1).map(|e| e.estado), Some(Estado::Planning));
    }

    #[tokio::test]
    async fn ficha_desde_buscar() {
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

    #[tokio::test]
    async fn escribir_no_activa_atajos() {
        let mut app = app_con(Config::default());
        pulsar(&mut app, KeyCode::F(4));
        // Sin «/», «j» mueve por los resultados en vez de escribir.
        pulsar(&mut app, KeyCode::Char('j'));
        assert!(app.buscar.consulta.is_empty());
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(app.buscando());
        pulsar(&mut app, KeyCode::Char('q'));
        pulsar(&mut app, KeyCode::Char('f'));
        assert_eq!(app.buscar.consulta, "qf");
        assert!(!app.saliendo() && app.buscando());
    }
}
