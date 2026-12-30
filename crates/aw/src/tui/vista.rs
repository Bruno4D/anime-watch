//! Dibujo de la interfaz. Aquí, lo que es igual en todas partes: la navegación, la línea de
//! búsqueda, las pestañas, el marco de las tablas, los menús, las ventanas y la barra de abajo.
//! Cada sección dibuja lo suyo en su archivo.

use aw_comun::anilist::{Entrada, Estado, Ficha};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Margin, Rect, Size},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Clear, List, ListItem, ListState, Padding, Paragraph, Row, Table,
        TableState, Wrap,
    },
};
use std::borrow::Cow;
use std::collections::HashMap;

use ratatui_image::picker::Picker;
use ratatui_image::{FilterType, Image, Resize};

use super::app::{
    App, Aviso, Carga, Confirmacion, ElegirEpisodio, EstadoServidor, Grupo, Modo, Portada,
    Puntuando, Seccion,
};
use super::campo::Campo;
use super::teclado::{Accion as A, Contexto as C, Teclado};
use aw_comun::api::PlanOrganizar;

mod biblioteca;
mod buscar;
mod calendario;
mod ficha;
mod filtros;
mod lista;
mod opciones;
mod teclas;
mod torrents;
use crate::entradas::{self, Emision};
use crate::sincro::Fallo;
use crate::textos::{self, plural, primera_mayuscula};
use teclas::Pistas;

const ACENTO: Color = Color::Cyan;
/// El siguiente episodio ya está descargado.
const COLOR_DESCARGADO: Color = Color::Green;
/// Hay episodios emitidos sin ver.
const COLOR_DISPONIBLE: Color = Color::Yellow;
/// Se está reviendo.
const COLOR_REVIENDO: Color = Color::Magenta;
const MARCA_REVIENDO: &str = "↻";

/// Fondo de la fila seleccionada: lo bastante claro para distinguirla y lo bastante
/// oscuro para que se lean todos los colores encima.
const FONDO_SELECCION: Color = Color::Rgb(50, 58, 82);

pub fn dibujar(f: &mut Frame, app: &mut App) {
    let [nav, cuerpo, barra] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(f.area());
    dibujar_nav(f, app, nav);
    dibujar_seccion(f, app, cuerpo);
    dibujar_barra(f, app, barra);
    // La ventana se saca de la app mientras se dibuja, para poder consultar lo demás.
    let mut modo = std::mem::replace(&mut app.modo, Modo::Normal);
    dibujar_ventana(f, app, &mut modo);
    app.modo = modo;
}

/// La sección que se ve. Todas las que tienen una tabla empiezan igual: la línea de búsqueda y,
/// si las hay, las pestañas.
fn dibujar_seccion(f: &mut Frame, app: &mut App, area: Rect) {
    if app.ficha().is_some() {
        return ficha::dibujar_ficha(f, app, area);
    }
    if app.falta_servidor() {
        return dibujar_sin_servidor(f, app.seccion, area);
    }
    let pestañas = u16::from(!app.pestañas().0.is_empty());
    let [busqueda, pestañas, resto] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(pestañas),
        Constraint::Min(5),
    ])
    .areas(area);
    let dibujar_resto = match app.seccion {
        Seccion::Opciones => return opciones::dibujar_opciones(f, app, area),
        Seccion::Lista => lista::dibujar_lista,
        Seccion::Biblioteca => biblioteca::dibujar_biblioteca,
        Seccion::Torrents => torrents::dibujar_torrents,
        Seccion::Buscar => buscar::dibujar_buscar,
        Seccion::Calendario => calendario::dibujar_calendario,
    };
    dibujar_busqueda(f, app, busqueda);
    dibujar_pestañas(f, app, pestañas);
    dibujar_resto(f, app, resto);
}

/// Lo que esté abierto encima: un menú, una pregunta, la ayuda…
fn dibujar_ventana(f: &mut Frame, app: &mut App, modo: &mut Modo) {
    match modo {
        Modo::Normal | Modo::Buscando(_) => {}
        Modo::Estado(lista) => {
            let actual = app.entrada_objetivo().map(|e| e.estado);
            let que = if actual.is_some() {
                t!("cambiar estado")
            } else {
                t!("añadir a tu lista")
            };
            let opciones = Estado::TODOS.map(|e| OpcionMenu {
                nombre: e.nombre(),
                detalle: "".into(),
                marca: Marca::de_una(actual == Some(e)),
            });
            let titulo = titulo_de(&app.titulo_objetivo(), &que);
            dibujar_menu(f, &app.teclado, titulo, &opciones, lista);
        }
        Modo::Orden(lista) => {
            let ordenes = app.ordenes();
            let opciones: Vec<OpcionMenu> = ordenes
                .opciones
                .into_iter()
                .enumerate()
                .map(|(i, (nombre, detalle))| OpcionMenu {
                    nombre: primera_mayuscula(&nombre).into(),
                    detalle,
                    marca: Marca::de_una(i == ordenes.actual),
                })
                .collect();
            let titulo = t!(" Ordenar por ").into();
            dibujar_menu(f, &app.teclado, titulo, &opciones, lista);
        }
        Modo::Puntuacion(p) => dibujar_nota(f, app, p),
        Modo::Vincular(v) => biblioteca::dibujar_vincular(f, app, v),
        Modo::Confirmar(c) => dibujar_confirmacion(f, app, c),
        Modo::Organizar(p) => dibujar_plan_organizar(f, &app.teclado, p),
        Modo::Grupos(ed) => torrents::dibujar_editor_grupos(f, &app.teclado, ed),
        Modo::Seguir(c) => torrents::dibujar_confirmar_seguir(f, app, c),
        Modo::Descargar(c) => torrents::dibujar_confirmar_descarga(f, app, c),
        Modo::Automaticas(g) => torrents::dibujar_gestor(f, app, g),
        Modo::Filtros(ed) => filtros::dibujar_filtros(f, app, ed),
        Modo::FiltrosTorrents(ed) => filtros::dibujar_filtros_torrents(f, &app.teclado, ed),
        Modo::Episodios(m) => dibujar_episodios(f, &app.teclado, m),
        Modo::Ayuda(scroll) => teclas::dibujar_ayuda(f, app, scroll),
        Modo::SalirTrasVer => dibujar_salir_tras_ver(f, app),
    }
}

// ---------- barra de navegación ----------

fn dibujar_nav(f: &mut Frame, app: &App, area: Rect) {
    let [fila, linea] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let secciones = secciones(app.seccion, fila.width.into());
    let (texto, color) = match &app.estado_servidor {
        EstadoServidor::NoConfigurado => (t!("sin servidor"), Color::DarkGray),
        EstadoServidor::Conectando => (t!("● servidor"), Color::Yellow),
        EstadoServidor::Conectado => (t!("● servidor"), Color::Green),
        EstadoServidor::SinConexion(_) => (t!("● servidor sin conexión"), Color::Red),
    };
    let servidor = |texto: Cow<'static, str>| Span::raw(texto).fg(color);
    let usuario = Span::raw(format!("  {} ", app.sesion.usuario)).dark_gray();
    let punto = match app.estado_servidor {
        EstadoServidor::NoConfigurado => Line::default(),
        _ => Line::from(vec![servidor("●".into()), Span::raw(" ")]),
    };
    // De lo de la derecha, lo que quepa.
    let libre = usize::from(fila.width).saturating_sub(secciones.width());
    let derecha = [
        Line::from(vec![servidor(texto.clone()), Span::raw(" "), usuario]),
        Line::from(vec![servidor(texto), Span::raw(" ")]),
        punto,
    ]
    .into_iter()
    .find(|l| l.width() <= libre)
    .unwrap_or_default();
    f.render_widget(secciones, fila);
    f.render_widget(derecha.right_aligned(), fila);

    let separador = "─".repeat(linea.width as usize);
    f.render_widget(Paragraph::new(separador).dark_gray(), linea);
}

/// Las secciones, con la que se ve subrayada. Si no hay sitio, primero más juntas y, si ni así,
/// las que quepan.
fn secciones(actual: Seccion, ancho: usize) -> Line<'static> {
    let nombre = |s: Seccion, margen: &str| {
        let estilo = if s == actual {
            Style::new().fg(ACENTO).bold().underlined()
        } else {
            Style::new().dark_gray()
        };
        Span::styled(format!("{margen}{}{margen}", s.nombre()), estilo)
    };
    let logo = Style::new().fg(Color::Black).bg(ACENTO).bold();
    let mut linea = Line::from(vec![Span::styled(" aw ", logo), Span::raw("  ")]);
    let nombres = Seccion::TODAS.map(|s| nombre(s, " "));
    linea.extend(nombres.into_iter().flat_map(|n| [n, Span::raw(" ")]));
    if linea.width() <= ancho {
        return linea;
    }
    let nombres = Seccion::TODAS.map(|s| nombre(s, ""));
    let elegida = Seccion::TODAS.iter().position(|&s| s == actual);
    linea_de_pestañas(nombres.into(), Span::raw(" "), elegida.unwrap_or(0), ancho)
}

/// Unas pestañas en una línea. Si no caben todas, las que quepan junto a la elegida, con «…»
/// donde sigue habiendo.
fn linea_de_pestañas(
    pestañas: Vec<Span<'static>>,
    separador: Span<'static>,
    elegida: usize,
    ancho: usize,
) -> Line<'static> {
    let ocupan = |desde: usize, hasta: usize| {
        let nombres: usize = pestañas[desde..hasta].iter().map(Span::width).sum();
        nombres + separador.width() * (hasta - desde).saturating_sub(1)
    };
    let n = pestañas.len();
    let (mut desde, mut hasta) = (0, n);
    if ocupan(0, n) > ancho {
        let libre = ancho.saturating_sub(2);
        hasta = elegida + 1;
        while desde < elegida && ocupan(desde, hasta) > libre {
            desde += 1;
        }
        while hasta < n && ocupan(desde, hasta + 1) <= libre {
            hasta += 1;
        }
    }
    let mas = || Span::raw("…").dark_gray();
    let mut linea = Line::default();
    if desde > 0 {
        linea.push_span(mas());
    }
    let quedan = pestañas.into_iter().take(hasta).skip(desde);
    for (i, nombre) in quedan.enumerate() {
        if i > 0 {
            linea.push_span(separador.clone());
        }
        linea.push_span(nombre);
    }
    if hasta < n {
        linea.push_span(mas());
    }
    linea
}

/// La Biblioteca y Torrents, si no hay servidor: cómo ponerlo.
fn dibujar_sin_servidor(f: &mut Frame, seccion: Seccion, area: Rect) {
    f.render_widget(bloque(format!(" {} ", seccion.nombre())), area);
    let lineas = vec![
        Line::from(t!("No hay servidor configurado")).bold(),
        Line::default(),
        Line::from(t!(
            "Cierra aw y ejecuta una de estas, luego vuelve a abrirlo:"
        ))
        .dark_gray(),
        Line::default(),
        Line::from(t!("  aw configurar   el anime está en este PC")),
        Line::from(t!("  aw vincular     el anime está en tu servidor")),
    ];
    let area = centrado(area, 60, lineas.len() as u16);
    f.render_widget(Paragraph::new(lineas), area);
}

// ---------- línea de búsqueda y pestañas ----------

/// Lo que se busca en la sección que se ve.
fn que_se_busca(app: &App) -> Cow<'static, str> {
    match app.seccion {
        Seccion::Lista => t!("buscar en toda tu lista"),
        Seccion::Biblioteca => t!("buscar en toda la biblioteca"),
        Seccion::Torrents if app.solo_nekobt() => t!("buscar torrents en nekoBT"),
        Seccion::Torrents => t!("buscar torrents en nekoBT y nyaa"),
        Seccion::Buscar => t!("buscar anime en AniList"),
        Seccion::Calendario => t!("buscar en la semana que se ve"),
        Seccion::Opciones => "".into(),
    }
}

/// La línea de búsqueda: la tecla que la abre, lo buscado y, a la derecha, cómo va. Mientras se
/// escribe, la tecla va resaltada: el teclado es de la búsqueda.
fn dibujar_busqueda(f: &mut Frame, app: &App, area: Rect) {
    let Some(consulta) = app.consulta() else {
        return;
    };
    let escribiendo = app.buscando();
    let tecla = app.teclado.texto(app.seccion.contexto(), A::Buscar);
    let acento = Style::new().fg(ACENTO);
    let tecla = Span::styled(
        format!(" {tecla} "),
        if escribiendo {
            Style::new().fg(Color::Black).bg(ACENTO).bold()
        } else {
            acento.bold()
        },
    );
    let mut linea = Line::from(vec![tecla, Span::raw(" ")]);
    let antes = linea.width();
    let derecha = estado_busqueda(app);
    let [izq, der] = campo_y_aviso(area, antes + ancho_de(consulta) + 1, &derecha);
    let libre = usize::from(izq.width).saturating_sub(antes);
    linea.extend(consulta.spans(Style::new().bold(), escribiendo.then_some(acento), libre));
    if consulta.is_empty() {
        linea.push_span(Span::raw(que_se_busca(app)).dark_gray());
    }
    f.render_widget(linea, izq);
    f.render_widget(linea_recortada(derecha, der.width.into()), der);
}

/// Reparte una línea entre un campo de texto y el aviso que lleva a la derecha. Si no caben
/// enteros se corta el aviso, mientras el campo no tenga 30 columnas.
fn campo_y_aviso(area: Rect, campo: usize, aviso: &Line) -> [Rect; 2] {
    let anchos = [
        Constraint::Min(campo.min(30) as u16),
        Constraint::Length(aviso.width() as u16),
    ];
    let separacion = if aviso.width() > 0 { 2 } else { 0 };
    Layout::horizontal(anchos).spacing(separacion).areas(area)
}

/// Cómo va la búsqueda, donde no es inmediata, y para qué anime es la de Torrents.
fn estado_busqueda(app: &App) -> Line<'static> {
    let (buscando, error, hay) = match app.seccion {
        Seccion::Torrents => {
            let t = &app.torrents;
            (t.buscando, &t.error, !t.resultados.is_empty())
        }
        Seccion::Buscar => {
            let b = &app.buscar;
            (b.buscando, &b.error, !b.resultados.is_empty())
        }
        _ => return Line::default(),
    };
    // Con un error se siguen viendo los resultados de antes; sin ellos, sale en la tabla.
    let error = error.as_deref().filter(|_| hay);
    let mut spans = Vec::from_iter(aviso_busqueda(buscando, error));
    if app.seccion == Seccion::Torrents
        && let Some(o) = &app.torrents.objetivo
    {
        if !spans.is_empty() {
            spans.push(Span::raw("   "));
        }
        let titulo = app.titulo_visible_o(o.media_id, &o.titulo);
        let titulo = recortado(&titulo, 50);
        spans.push(Span::raw(t!("para «%{titulo}»", titulo = titulo)).fg(ACENTO));
        if let Some(ep) = o.episodio {
            spans.push(Span::raw(t!(" · ep %{ep}", ep = ep)).fg(ACENTO));
        }
        if let Some(s) = app.seguimiento(o.media_id) {
            spans.push(Span::raw(t!(" · auto: %{grupo}", grupo = s.grupo)).fg(ACENTO));
        }
    }
    if !spans.is_empty() {
        spans.push(Span::raw(" "));
    }
    Line::from(spans)
}

/// Si se está buscando, o por qué no se ha podido.
fn aviso_busqueda(buscando: bool, error: Option<&str>) -> Option<Span<'static>> {
    if buscando {
        return Some(Span::raw(t!("buscando…")).dark_gray());
    }
    error.map(|e| Span::raw(t!("No se pudo buscar: %{e}", e = e)).red())
}

/// Las pestañas de la sección, con cuántas filas tiene cada una.
fn dibujar_pestañas(f: &mut Frame, app: &App, area: Rect) {
    let (pestañas, actual) = app.pestañas();
    let titulos: Vec<Span> = pestañas
        .into_iter()
        .enumerate()
        .map(|(i, (nombre, n))| {
            let estilo = if i == actual {
                Style::new().fg(ACENTO).bold()
            } else {
                Style::new()
            };
            Span::styled(format!(" {nombre} {n} "), estilo)
        })
        .collect();
    let ancho: usize = titulos.iter().map(|t| t.width() + 1).sum();
    let estado = match app.seccion {
        Seccion::Biblioteca => biblioteca::estado(app),
        _ => Line::default(),
    };
    let [izq, der] = Layout::horizontal([
        Constraint::Min(ancho as u16),
        Constraint::Length(estado.width() as u16),
    ])
    .areas(area);
    let separador = Span::raw("·").dark_gray();
    let pestañas = linea_de_pestañas(titulos, separador, actual, izq.width.into());
    f.render_widget(pestañas, izq);
    f.render_widget(estado, der);
}

// ---------- tablas ----------

/// La tabla de una sección y, debajo, el detalle de la fila elegida. En una terminal tan baja
/// que no se leería, solo la tabla.
fn tabla_y_detalle(area: Rect) -> [Rect; 2] {
    let alto = if area.height < 5 + 3 { 0 } else { 5 };
    Layout::vertical([Constraint::Min(5), Constraint::Length(alto)]).areas(area)
}

/// Marco de la tabla de una sección: qué se ve y los filtros puestos, arriba; abajo, qué
/// significan las marcas y en qué orden está.
fn marco_tabla(app: &App, que: &str, ancho: u16) -> Block<'static> {
    let mut titulo = format!(" {que} ");
    if app.con_filtros() {
        let r = filtros::puestos(app).join(" · ");
        titulo.push_str(&t!("· filtros: %{r} ", r = r));
    }
    let mut marco = bloque(titulo);
    let mut libre = ancho.saturating_sub(2);
    if let Some(nombre) = app.ordenes().nombre() {
        let orden = Line::from(t!(" orden: %{nombre} ", nombre = nombre).into_owned());
        libre = libre.saturating_sub(orden.width() as u16);
        marco = marco.title_bottom(orden.right_aligned());
    }
    marco.title_bottom(leyenda(marcas(app), libre))
}

/// Los colores y marcas de la tabla de cada sección, con lo que significan: en el marco, los
/// que quepan; en la ayuda, todos.
fn marcas(app: &App) -> Vec<(Span<'static>, Cow<'static, str>)> {
    let cuadro = |color| Span::styled("■", Style::new().fg(color));
    let emisiones = || {
        [
            (Emision::Emitiendo, t!("en emisión")),
            (Emision::Finalizado, t!("finalizado")),
            (Emision::PorEstrenar, t!("sin estrenar")),
            (Emision::Cancelado, t!("cancelado")),
        ]
        .map(|(e, texto)| (Span::styled("●", estilo_emision(e)), texto))
    };
    match app.seccion {
        Seccion::Lista => {
            let mut v = vec![
                (cuadro(COLOR_DESCARGADO), t!("descargado")),
                (cuadro(COLOR_DISPONIBLE), t!("emitido sin ver")),
                (Span::raw(MARCA_REVIENDO).fg(COLOR_REVIENDO), t!("reviendo")),
            ];
            v.extend(emisiones());
            v.push((Span::raw("*").yellow().bold(), t!("sin guardar")));
            v
        }
        Seccion::Buscar => emisiones().into(),
        Seccion::Calendario => vec![
            (cuadro(COLOR_DESCARGADO), t!("descargado")),
            (cuadro(COLOR_DISPONIBLE), t!("emitido sin descargar")),
        ],
        Seccion::Biblioteca => vec![
            (Span::raw("✓").green(), t!("vinculado")),
            (Span::raw("?").yellow(), t!("sin identificar")),
            (Span::raw("·").dark_gray(), t!("ignorado")),
            (Span::raw("◆").red(), t!("marcado")),
        ],
        Seccion::Torrents => torrents::marcas(app.config_descargas().subs),
        Seccion::Opciones => vec![(cuadro(ACENTO), t!("cambiado"))],
    }
}

/// Las marcas en una línea, hasta donde quepan en `ancho`.
fn leyenda(marcas: Vec<(Span<'static>, Cow<'static, str>)>, ancho: u16) -> Line<'static> {
    let mut linea = Line::default();
    for (marca, texto) in marcas {
        let hueco = if linea.spans.is_empty() { " " } else { "  " };
        let n = hueco.len() + marca.width() + 1 + ancho_de(&texto);
        if linea.width() + n + 1 > ancho.into() {
            break;
        }
        linea.push_span(Span::raw(hueco));
        linea.push_span(marca);
        linea.push_span(Span::raw(format!(" {texto}")).dark_gray());
    }
    if !linea.spans.is_empty() {
        linea.push_span(Span::raw(" "));
    }
    linea
}

/// Una columna de la tabla de una sección.
struct Columna {
    titulo: Line<'static>,
    ancho: Constraint,
    /// Si no caben todas, cuándo se quita: antes, las de número más bajo (None: nunca).
    sobra: Option<u8>,
    sale: bool,
}

/// Sitio que se deja, como poco, a cada columna elástica: antes que recortar más el título, se
/// quitan otras.
const MINIMO_ELASTICA: u16 = 28;
/// Espacio entre columnas.
const ESPACIO: u16 = 2;
/// Con menos ancho, lo que tiene un texto corto o puede ir sin algo, va así.
const ESTRECHO: u16 = 80;

impl Columna {
    fn fija(titulo: impl Into<Line<'static>>, ancho: u16) -> Self {
        Columna {
            titulo: titulo.into(),
            ancho: Constraint::Length(ancho),
            sobra: None,
            sale: true,
        }
    }

    /// La que se queda con el sitio que dejan las demás; si hay varias, según sus partes.
    fn elastica(titulo: impl Into<Line<'static>>, partes: u16) -> Self {
        Columna {
            ancho: Constraint::Fill(partes),
            ..Self::fija(titulo, 0)
        }
    }

    /// Se puede quitar si no hay sitio.
    fn sobra(mut self, orden: u8) -> Self {
        self.sobra = Some(orden);
        self
    }

    /// Solo sale si hace falta.
    fn si(mut self, hace_falta: bool) -> Self {
        self.sale = hace_falta;
        self
    }

    fn minimo(&self) -> u16 {
        match self.ancho {
            Constraint::Length(n) => n,
            _ => MINIMO_ELASTICA,
        }
    }
}

/// Qué columnas salen en ese ancho.
fn columnas_que_caben(columnas: &[Columna], ancho: u16) -> Vec<bool> {
    let mut salen: Vec<bool> = columnas.iter().map(|c| c.sale).collect();
    loop {
        let que_salen = || columnas.iter().enumerate().filter(|(i, _)| salen[*i]);
        let hace_falta: u16 = que_salen().map(|(_, c)| c.minimo() + ESPACIO).sum();
        let quitar = que_salen()
            .filter(|(_, c)| c.sobra.is_some())
            .min_by_key(|(_, c)| c.sobra)
            .map(|(i, _)| i);
        match quitar {
            Some(i) if hace_falta + ancho_de(CIERRE) as u16 > ancho => salen[i] = false,
            _ => return salen,
        }
    }
}

/// De todas las columnas (o de las celdas de una fila), las que salen.
fn las_que_salen<T>(todas: impl IntoIterator<Item = T>, salen: &[bool]) -> Vec<T> {
    let todas = todas.into_iter().zip(salen);
    todas.filter(|(_, sale)| **sale).map(|(x, _)| x).collect()
}

/// La fila elegida va entre «›» y «‹». Las demás, pegadas a la izquierda.
const APERTURA: &str = " › ";
const CIERRE: &str = "‹ ";

/// La tabla de una sección. Todas igual: la fila elegida, lo que no cabe acaba en «…» y, si
/// falta sitio, se quitan las columnas menos importantes.
fn dibujar_tabla<const N: usize>(
    f: &mut Frame,
    area: Rect,
    marco: Block,
    columnas: [Columna; N],
    filas: Vec<[Line; N]>,
    estado: &mut TableState,
) {
    let ancho = marco.inner(area).width;
    let salen = columnas_que_caben(&columnas, ancho);
    let columnas = las_que_salen(columnas, &salen);
    let mut medidas: Vec<Constraint> = columnas.iter().map(|c| c.ancho).collect();
    medidas.push(Constraint::Length(ancho_de(CIERRE) as u16));
    let mut titulos: Vec<Line> = columnas.into_iter().map(|c| c.titulo).collect();
    titulos[0].spans.insert(0, Span::raw(" "));
    let acento = Style::new().fg(ACENTO);
    let elegida = estado.selected();
    let filas = filas.into_iter().enumerate().map(|(pos, celdas)| {
        let (apertura, cierre) = match elegida == Some(pos) {
            true => (APERTURA, CIERRE),
            false => (" ", ""),
        };
        let mut celdas = las_que_salen(celdas, &salen);
        celdas[0].spans.insert(0, Span::styled(apertura, acento));
        celdas.push(Span::styled(cierre, acento).into());
        celdas
    });
    let tabla = tabla_a_medida(filas, &medidas, ancho)
        .header(Row::new(titulos).style(acento.bold()))
        .block(marco)
        .row_highlight_style(estilo_seleccion());
    f.render_stateful_widget(tabla, area, estado);
}

/// Tabla de `ancho` columnas en la que lo que no cabe en su celda acaba en «…».
fn tabla_a_medida<'a>(
    filas: impl IntoIterator<Item = Vec<Line<'a>>>,
    medidas: &[Constraint],
    ancho: u16,
) -> Table<'a> {
    let anchos: Vec<u16> = Layout::horizontal(medidas)
        .spacing(ESPACIO)
        .split(Rect::new(0, 0, ancho, 1))
        .iter()
        .map(|celda| celda.width)
        .collect();
    let filas = filas.into_iter().map(|celdas| {
        let celdas = celdas.into_iter().zip(&anchos);
        Row::new(celdas.map(|(celda, &n)| linea_recortada(celda, n.into())))
    });
    Table::new(filas, anchos.iter().copied()).column_spacing(ESPACIO)
}

/// Título de la columna que empieza por un círculo o un icono: encima del texto, no de él.
fn titulo_con_indicador(titulo: Cow<'static, str>) -> String {
    format!("  {titulo}")
}

fn a_la_derecha<'a>(texto: impl Into<Line<'a>>) -> Line<'a> {
    texto.into().right_aligned()
}

/// Texto secundario de una fila: en la elegida, más claro, para que se lea sobre su fondo.
fn tenue(elegida: bool) -> Style {
    if elegida {
        Style::new().fg(Color::Gray)
    } else {
        Style::new().dark_gray()
    }
}

/// Estilo de la fila seleccionada en las tablas, los menús y las listas.
fn estilo_seleccion() -> Style {
    Style::new()
        .bg(FONDO_SELECCION)
        .add_modifier(Modifier::BOLD)
}

fn estilo_emision(emision: Emision) -> Style {
    Style::new().fg(match emision {
        Emision::Emitiendo => Color::Rgb(90, 210, 110), // verde
        Emision::PorEstrenar => Color::Rgb(250, 165, 60), // naranja
        Emision::Finalizado => Color::Rgb(80, 150, 250), // azul
        Emision::Cancelado => Color::Rgb(235, 80, 80),  // rojo
        Emision::Desconocida => return Style::new(),
    })
}

/// Indicador a la izquierda del título según la emisión del anime.
fn indicador(emision: Emision) -> Span<'static> {
    let punto = if emision == Emision::Desconocida {
        "  "
    } else {
        "● "
    };
    Span::styled(punto, estilo_emision(emision))
}

/// Recuadro discreto del panel de detalle bajo las tablas.
fn bloque_detalle() -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().dark_gray())
        .padding(Padding::horizontal(1))
}

/// El detalle de la fila elegida: su nombre, en negrita, y lo que se sabe de ella.
fn dibujar_detalle(f: &mut Frame, lineas: Vec<Line>, area: Rect) {
    f.render_widget(
        Paragraph::new(lineas)
            .block(bloque_detalle())
            .wrap(Wrap { trim: true }),
        area,
    );
}

/// Lo que se sabe de un anime, para ese panel: su título, los datos y, si los tiene, cómo se
/// llama además.
fn detalle_anime(titulo: &str, datos: &[String], otros: &[&str]) -> Vec<Line<'static>> {
    vec![
        Line::from(titulo.to_string()).bold(),
        Line::from(datos.join(" · ")),
        Line::from(otros.join(" · ")).dark_gray(),
    ]
}

/// Mensaje gris centrado en `area` (tabla vacía, cargando…).
fn mensaje_centrado<'a>(f: &mut Frame, area: Rect, texto: impl Into<Cow<'a, str>>) {
    let texto = texto.into();
    let ancho = texto.lines().map(ancho_de).max().unwrap_or(0) as u16;
    let ancho = ancho.min(area.width.saturating_sub(4));
    let texto = Paragraph::new(texto.into_owned())
        .dark_gray()
        .wrap(Wrap { trim: true });
    // Una línea se ve un poco más arriba del centro.
    let alto = texto.line_count(ancho).max(2) as u16;
    f.render_widget(texto, centrado(area, ancho, alto));
}

/// Lo que se ve donde iba la tabla o la ficha si no se han podido cargar, con la tecla que lo
/// vuelve a intentar.
fn no_se_pudo(app: &App, que: &str) -> String {
    let luego = t!(
        "Pulsa %{tecla} para volver a intentarlo.",
        tecla = tecla_recargar(app)
    );
    format!("{}.\n{luego}", que.trim_end_matches('.'))
}

/// Lo mismo, donde se vuelve a intentar solo.
fn no_se_pudo_aun(app: &App, que: &str) -> String {
    let luego = t!(
        "Se volverá a intentar solo. Con %{tecla}, ahora mismo.",
        tecla = tecla_recargar(app)
    );
    format!("{}.\n{luego}", que.trim_end_matches('.'))
}

fn tecla_recargar(app: &App) -> String {
    let contexto = match app.seccion {
        _ if app.ficha().is_some() => C::Anime,
        Seccion::Lista => C::Anime,
        s => s.contexto(),
    };
    app.teclado.texto(contexto, A::Recargar)
}

/// Por qué está vacía la tabla, si es por lo que se busca o se filtra.
fn nada_coincide(app: &App) -> Option<Cow<'static, str>> {
    Some(match (app.hay_busqueda(), app.con_filtros()) {
        (true, true) => t!("Nada coincide con la búsqueda y los filtros."),
        (true, false) => t!("Nada coincide con la búsqueda."),
        (false, true) => t!("Nada coincide con los filtros."),
        (false, false) => return None,
    })
}

fn texto_episodios(n: Option<u32>) -> String {
    match n {
        Some(n) => plural!("%{n} episodio(s)", n = n),
        None => t!("episodios: ?").into(),
    }
}

// ---------- menús y ventanas ----------

/// Una opción de un menú.
struct OpcionMenu<'a> {
    nombre: Cow<'a, str>,
    detalle: Cow<'a, str>,
    marca: Marca,
}

/// Marca de una opción: «●» la puesta y «○» las demás; donde se pueden elegir varias, «[✓]»
/// (con ella), «[✗]» (sin ella) o nada.
#[derive(Clone, Copy)]
enum Marca {
    Puesta,
    Libre,
    Con,
    Sin,
    Nada,
}

impl Marca {
    /// La de una opción donde solo se elige una.
    fn de_una(puesta: bool) -> Self {
        if puesta { Marca::Puesta } else { Marca::Libre }
    }

    fn color(self) -> Option<Color> {
        match self {
            Marca::Puesta | Marca::Con => Some(Color::Green),
            Marca::Sin => Some(Color::Red),
            Marca::Libre | Marca::Nada => None,
        }
    }

    fn texto(self) -> &'static str {
        match self {
            Marca::Puesta => "● ",
            Marca::Libre => "○ ",
            Marca::Con => "[✓] ",
            Marca::Sin => "[✗] ",
            Marca::Nada => "[ ] ",
        }
    }
}

/// Una línea de un menú: su número (si se elige con él; de la 10 en adelante, solo con las
/// flechas), la marca, el nombre y una explicación.
fn linea_menu(
    numero: Option<usize>,
    marca: Marca,
    nombre: String,
    detalle: &str,
    elegida: bool,
) -> Line<'static> {
    let tenue = tenue(elegida);
    let mut linea = Line::default();
    match numero {
        Some(n @ 1..=9) => linea.push_span(Span::styled(format!("{n} "), tenue)),
        Some(_) => linea.push_span(Span::raw("  ")),
        None => {}
    }
    let (estilo_marca, estilo) = match marca.color() {
        Some(c) => (Style::new().fg(c), Style::new().fg(c).bold()),
        None => (tenue, Style::new()),
    };
    linea.push_span(Span::styled(marca.texto(), estilo_marca));
    linea.push_span(Span::styled(nombre, estilo));
    if !detalle.is_empty() {
        linea.push_span(Span::styled(format!("  {detalle}"), tenue));
    }
    linea
}

/// Las líneas de un menú, con las explicaciones alineadas: los nombres ocupan `ancho_nombre`.
fn lineas_de_menu(
    opciones: &[OpcionMenu],
    con_numero: bool,
    ancho_nombre: usize,
    elegida: Option<usize>,
) -> Vec<Line<'static>> {
    let lineas = opciones.iter().enumerate().map(|(i, o)| {
        let hueco = match o.detalle.is_empty() {
            true => 0,
            false => ancho_nombre.saturating_sub(ancho_de(&o.nombre)),
        };
        linea_menu(
            con_numero.then_some(i + 1),
            o.marca,
            format!("{}{}", o.nombre, " ".repeat(hueco)),
            &o.detalle,
            elegida == Some(i),
        )
    });
    lineas.collect()
}

/// Lo que ocupa el nombre más largo de un menú.
fn ancho_de_nombres(opciones: &[OpcionMenu]) -> usize {
    let nombres = opciones.iter().map(|o| ancho_de(&o.nombre));
    nombres.max().unwrap_or(0)
}

/// Una lista con la fila elegida resaltada como en las tablas.
fn lista_con_seleccion<'a, T: Into<ListItem<'a>>>(filas: impl IntoIterator<Item = T>) -> List<'a> {
    List::new(filas)
        .highlight_style(estilo_seleccion())
        .highlight_symbol(Span::styled("› ", Style::new().fg(ACENTO)))
}

/// Menú para elegir una opción: con las flechas e Intro o pulsando su número.
fn dibujar_menu(
    f: &mut Frame,
    t: &Teclado,
    titulo: String,
    opciones: &[OpcionMenu],
    lista: &mut ListState,
) {
    let pistas = Pistas::new(t)
        .una(C::Menu, A::Elegir, t!("elegir"))
        .esc(t!("cancelar"));
    dibujar_opciones(f, pistas, titulo, opciones, lista);
}

/// El menú, con sus teclas en `pistas`.
fn dibujar_opciones(
    f: &mut Frame,
    pistas: Pistas,
    titulo: String,
    opciones: &[OpcionMenu],
    lista: &mut ListState,
) {
    let lineas = lineas_de_menu(opciones, true, ancho_de_nombres(opciones), lista.selected());
    // Lo que pida lo más ancho, con el símbolo de la elegida, un espacio al final y el marco.
    let ancho = lineas.iter().map(|l| l.width() + 3).max().unwrap_or(0);
    let ancho = ancho.max(ancho_de(&titulo)).max(pistas.ancho()) as u16 + 2;
    let area = centrado(f.area(), ancho, lineas.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        lista_con_seleccion(lineas).block(ventana(titulo, pistas, area.width)),
        area,
        lista,
    );
}

fn bloque<'a>(titulo: impl Into<Line<'a>>) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACENTO))
        .title(titulo)
}

/// Marco de una ventana: su título y, abajo a la derecha, sus teclas.
fn ventana<'a>(titulo: impl Into<Line<'a>>, pistas: Pistas, ancho: u16) -> Block<'a> {
    bloque(titulo).title_bottom(pistas.linea(ancho.saturating_sub(2)).right_aligned())
}

/// Ancho de una ventana en la que caben todas sus teclas (si caben en la pantalla).
fn ancho_ventana(pistas: &Pistas, minimo: u16) -> u16 {
    minimo.max(pistas.ancho() as u16 + 2)
}

/// Título de una ventana sobre un anime («Dandadan · puntuar»). Si no cabe, se acorta el del
/// anime: siempre se tiene que ver qué se va a hacer.
fn titulo_de(anime: &str, que: &str) -> String {
    format!(" {} · {que} ", recortado(anime, 60))
}

/// Ancho de las ventanas con texto.
fn ancho_dialogo(f: &Frame) -> u16 {
    f.area().width.saturating_sub(4).min(100)
}

/// Ventana con texto, tan alta como haga falta. El marco, de [`ventana`].
fn dibujar_dialogo(f: &mut Frame, marco: Block, lineas: Vec<Line>, ancho: u16) {
    let marco = marco.padding(Padding::uniform(1));
    let texto = Paragraph::new(lineas).wrap(Wrap { trim: false });
    let alto = texto.line_count(ancho.saturating_sub(4)) as u16 + 4;
    let area = centrado(f.area(), ancho, alto);
    f.render_widget(Clear, area);
    f.render_widget(texto.block(marco), area);
}

/// Un dato con su nombre delante («Tamaño: 1.4 GB»).
fn dato<'a>(nombre: impl std::fmt::Display, valor: impl Into<Span<'a>>) -> Line<'a> {
    Line::from(vec![
        Span::raw(format!("{nombre}: ")).fg(ACENTO),
        valor.into(),
    ])
}

/// Un campo que se está escribiendo, con su nombre delante, en `ancho` columnas.
fn linea_campo(nombre: impl std::fmt::Display, campo: &Campo, ancho: u16) -> Line<'static> {
    let mut linea = dato(nombre, "");
    let libre = usize::from(ancho).saturating_sub(linea.width());
    linea.extend(campo.spans(Style::new().bold(), Some(Style::new().fg(ACENTO)), libre));
    linea
}

/// Columnas que ocupa un texto (los títulos en japonés, dos por letra).
fn ancho_de(texto: &str) -> usize {
    Span::raw(texto).width()
}

/// El texto en líneas de hasta `ancho` columnas, partido por los espacios.
fn en_lineas(texto: &str, ancho: usize) -> Vec<String> {
    let mut lineas = Vec::new();
    let mut linea = String::new();
    for palabra in texto.split(' ') {
        if !linea.is_empty() && ancho_de(&linea) + 1 + ancho_de(palabra) > ancho {
            lineas.push(std::mem::take(&mut linea));
        }
        if !linea.is_empty() {
            linea.push(' ');
        }
        linea.push_str(palabra);
    }
    lineas.push(linea);
    lineas
}

/// El texto o, si ocupa más de `maximo` columnas, su principio y «…».
fn recortado(texto: &str, maximo: usize) -> Cow<'_, str> {
    if ancho_de(texto) <= maximo {
        texto.into()
    } else {
        cortado(texto, maximo).into()
    }
}

/// Lo que quepa del texto en `maximo` columnas, terminado en «…».
fn cortado(texto: &str, maximo: usize) -> String {
    let mut corto = String::new();
    let mut n = 0;
    for c in texto.chars() {
        n += ancho_de(c.encode_utf8(&mut [0; 4]));
        if n >= maximo {
            break;
        }
        corto.push(c);
    }
    format!("{}…", corto.trim_end())
}

/// La línea o, si ocupa más de `maximo` columnas, su principio y «…».
fn linea_recortada(mut linea: Line<'_>, maximo: usize) -> Line<'_> {
    if linea.width() <= maximo {
        return linea;
    }
    let mut libre = maximo;
    let caben = linea.spans.iter().take_while(|s| {
        let cabe = s.width() < libre;
        libre -= if cabe { s.width() } else { 0 };
        cabe
    });
    let n = caben.count();
    linea.spans.truncate(n + 1);
    if let Some(ultimo) = linea.spans.last_mut() {
        ultimo.content = cortado(&ultimo.content, libre).into();
    }
    linea
}

fn centrado(area: Rect, ancho: u16, alto: u16) -> Rect {
    let ancho = ancho.min(area.width);
    let alto = alto.min(area.height);
    Rect {
        x: area.x + (area.width - ancho) / 2,
        y: area.y + (area.height - alto) / 2,
        width: ancho,
        height: alto,
    }
}

/// Ventana para ponerle nota a un anime.
fn dibujar_nota(f: &mut Frame, app: &App, p: &Puntuando) {
    let (que, sin) = if p.terminado {
        (t!("completado"), t!("sin nota"))
    } else {
        (t!("puntuar"), t!("cancelar"))
    };
    let titulo = titulo_de(&app.titulo_visible(p.media_id), &que);
    let pistas = Pistas::new(&app.teclado)
        .una(C::Escribiendo, A::Confirmar, t!("guardar"))
        .esc(sin);
    let ancho = (ancho_de(&titulo) as u16 + 2).max(56).min(ancho_dialogo(f));
    let mut lineas = vec![
        linea_campo(t!("Nota (0–10)"), &p.nota, ancho),
        Line::default(),
    ];
    lineas.push(if p.no_vale {
        Line::from(t!("Tiene que ser un número entre 0 y 10, como 8 o 7,5.")).red()
    } else if p.terminado {
        Line::from(t!("En Opciones se puede quitar esta ventana.")).dark_gray()
    } else {
        Line::from(t!("Vacío o 0: sin nota.")).dark_gray()
    });
    dibujar_dialogo(f, ventana(titulo, pistas, ancho), lineas, ancho);
}

/// Menú para gestionar los episodios descargados.
fn dibujar_episodios(f: &mut Frame, t: &Teclado, m: &mut ElegirEpisodio) {
    let ancho = f.area().width.saturating_sub(4).min(110);
    let alto = m.opciones.len() as u16 + 2;
    let area = centrado(f.area(), ancho, alto.min(f.area().height.saturating_sub(4)));
    let elegida = m.lista.selected();
    let filas: Vec<Line> = m
        .opciones
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let tenue = tenue(elegida == Some(i));
            let marcado = m.marcados.contains(&o.episodio);
            let (texto, estilo) = if let Some(s) = o.posicion {
                let tiempo = crate::posiciones::texto_tiempo(s);
                let texto = t!("sigue en %{valor}", valor = tiempo);
                (texto, Style::new().fg(COLOR_DISPONIBLE))
            } else if o.visto {
                (t!("visto"), tenue)
            } else {
                (t!("sin ver"), Style::new().fg(COLOR_DESCARGADO))
            };
            let rojo = Style::new().fg(Color::Red);
            let linea = Line::from(vec![
                Span::styled(if marcado { "◆ " } else { "  " }, rojo),
                Span::raw(t!("ep %{ep}", ep = o.episodio : {:>3})).bold(),
                Span::styled(
                    format!("  {texto:<17}"),
                    if marcado { rojo } else { estilo },
                ),
                Span::styled(o.archivo.nombre().to_string(), tenue),
            ]);
            // Dentro del marco y detrás de la marca de la elegida.
            linea_recortada(linea, area.width.saturating_sub(4).into())
        })
        .collect();
    let mut titulo = titulo_de(&m.titulo, &t!("gestionar episodios"));
    if !m.marcados.is_empty() {
        titulo.push_str(&plural!("· ◆ %{n} marcado(s) ", n = m.marcados.len()));
    }
    let pistas = Pistas::new(t)
        .una(C::Episodios, A::Reproducir, t!("ver"))
        .juntas(
            C::Episodios,
            &[A::Marcar, A::MarcarTodos],
            t!("marcar uno / todos"),
        )
        .una(C::Episodios, A::Borrar, t!("borrar"))
        .una(C::Episodios, A::BorrarVistos, t!("borrar los vistos"))
        .esc(t!("cerrar"));
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        lista_con_seleccion(filas).block(ventana(titulo, pistas, area.width)),
        area,
        &mut m.lista,
    );
}

fn dibujar_plan_organizar(f: &mut Frame, t: &Teclado, p: &PlanOrganizar) {
    // Cuántos archivos van a cada carpeta.
    let mut carpetas: Vec<(String, usize)> = Vec::new();
    for m in &p.movimientos {
        let c = aw_comun::api::carpeta_de(&m.hasta).to_string();
        match carpetas.iter_mut().find(|(x, _)| *x == c) {
            Some((_, n)) => *n += 1,
            None => carpetas.push((c, 1)),
        }
    }
    carpetas.sort();
    let mut lineas = vec![
        Line::from(plural!(
            "Se moverá(n) %{n} archivo(s) a %{n2} carpeta(s), una por anime:",
            n = p.movimientos.len(),
            n2 = carpetas.len()
        ))
        .bold(),
        Line::default(),
    ];
    let max = (f.area().height as usize).saturating_sub(18).clamp(3, 14);
    for (c, n) in carpetas.iter().take(max) {
        lineas.push(Line::from(vec![
            Span::raw(format!("  {c}/")).fg(ACENTO),
            Span::raw(format!("  ({n})")).dark_gray(),
        ]));
    }
    if carpetas.len() > max {
        lineas.push(
            Line::from(plural!(
                "  …y %{n} carpeta(s) más",
                n = carpetas.len() - max
            ))
            .dark_gray(),
        );
    }
    lineas.push(Line::default());
    lineas.push(
        Line::from(t!(
            "Cada archivo se queda identificado igual (anime y episodio) y se mueve con sus \
         subtítulos externos. Las carpetas que queden vacías se borran. Lo que no está \
         identificado no se toca."
        ))
        .gray(),
    );
    if p.torrents > 0 {
        lineas.push(
            Line::from(plural!(
                "%{torrents} torrent(s) ya terminado(s) se quitará(n) de la lista de qBittorrent \
                 (sin borrar archivos), para que no se quede(n) sin encontrar sus archivos.",
                torrents = p.torrents
            ))
            .yellow(),
        );
    }
    if let Some((ruta, motivo)) = p.omitidos.first() {
        lineas.push(
            Line::from(plural!(
                "No se moverá(n) %{n} archivo(s) (p. ej. %{valor}: %{motivo}).",
                n = p.omitidos.len(),
                valor = aw_comun::api::nombre_de(ruta),
                motivo = motivo
            ))
            .gray(),
        );
    }
    let pistas = Pistas::new(t)
        .una(C::Confirmar, A::Si, t!("mover"))
        .otra_tecla(t!("cancelar"));
    let ancho = ancho_dialogo(f);
    let marco = ventana(t!(" Organizar la biblioteca "), pistas, ancho);
    dibujar_dialogo(f, marco, lineas, ancho);
}

fn dibujar_confirmacion(f: &mut Frame, app: &App, c: &Confirmacion) {
    let t = &app.teclado;
    let mut lineas = vec![Line::from(c.titulo.as_str()).bold(), Line::default()];
    lineas.extend(c.lineas.iter().map(|l| Line::from(format!("  {l}")).gray()));
    lineas.push(Line::default());
    lineas.push(
        Line::from(if app.qbit_interfaz_web {
            t!(
                "Se borra del disco, con los subtítulos externos, y los torrents que se queden \
                 sin vídeos se quitan de qBittorrent. No se puede deshacer."
            )
        } else {
            t!("Se borra del disco, con los subtítulos externos. No se puede deshacer.")
        })
        .red(),
    );
    let pistas = Pistas::new(t)
        .peligrosa(C::Confirmar, A::Si, t!("borrar"))
        .otra_tecla(t!("cancelar"));
    let ancho = ancho_dialogo(f);
    let titulo = if app.en_este_pc() {
        t!(" Borrar de este PC ")
    } else {
        t!(" Borrar del servidor ")
    };
    let marco = ventana(titulo, pistas, ancho).border_style(Style::new().fg(Color::Red));
    dibujar_dialogo(f, marco, lineas, ancho);
}

/// Al salir con un episodio abierto.
fn dibujar_salir_tras_ver(f: &mut Frame, app: &App) {
    let Some((media_id, ep)) = app.reproduciendo else {
        return;
    };
    let programa = app.nombre_reproductor();
    let lineas = vec![
        Line::from(t!(
            "«%{titulo}», episodio %{ep}, sigue abierto en %{programa}.",
            titulo = app.titulo_visible(media_id),
            ep = ep,
            programa = programa
        ))
        .bold(),
        Line::default(),
        Line::from(t!(
            "aw se cerrará cuando cierres %{programa}, para apuntar hasta dónde lo has visto.",
            programa = programa
        ))
        .gray(),
    ];
    let pistas = Pistas::new(&app.teclado)
        .una(C::Confirmar, A::Si, t!("salir ya"))
        .otra_tecla(t!("cancelar"));
    let ancho = ancho_dialogo(f);
    dibujar_dialogo(f, ventana(t!(" Salir "), pistas, ancho), lineas, ancho);
}

// ---------- barra inferior ----------

/// Abajo: el último aviso o, si no hay, lo que se puede hacer ahora; y cómo va la
/// sincronización.
fn dibujar_barra(f: &mut Frame, app: &App, area: Rect) {
    let derecha = estado_sincronizacion(app, area.width);
    // Siempre el mismo sitio para lo de la izquierda, diga lo que diga lo de la derecha.
    let ancho = derecha.width().max(18) as u16;
    let [izq, der] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(ancho)]).areas(area);
    if let Some(a) = &app.aviso {
        if ancho_de(&a.texto) + 2 > izq.width.into() {
            return dibujar_aviso_largo(f, a, area);
        }
        let texto = Line::from(format!(" {}", a.texto));
        f.render_widget(texto.fg(color_aviso(a)), izq);
    } else {
        f.render_widget(teclas::barra(app, izq.width), izq);
    }
    f.render_widget(derecha.right_aligned(), der);
}

fn color_aviso(a: &Aviso) -> Color {
    if a.error { Color::Red } else { Color::Green }
}

/// Un aviso que no cabe en su sitio: toda la barra para él y, si hace falta, también las líneas
/// de encima.
fn dibujar_aviso_largo(f: &mut Frame, a: &Aviso, barra: Rect) {
    let texto = Paragraph::new(a.texto.as_str())
        .fg(color_aviso(a))
        .wrap(Wrap { trim: true });
    let ancho = barra.width.saturating_sub(2);
    let maximo = (f.area().height / 2).max(1);
    let alto = (texto.line_count(ancho) as u16).clamp(1, maximo);
    let area = Rect {
        y: barra.bottom().saturating_sub(alto),
        height: alto,
        ..barra
    };
    f.render_widget(Clear, area);
    f.render_widget(texto, area.inner(Margin::new(1, 0)));
}

/// Abajo a la derecha: lo que se está reproduciendo o cómo va tu lista con AniList.
fn estado_sincronizacion(app: &App, ancho: u16) -> Line<'static> {
    let estado = if app.saliendo() {
        Span::raw(t!("guardando… ")).yellow()
    } else if let Some((_, ep)) = app.reproduciendo {
        let texto = if ep == 0 {
            t!("▶ vista previa ")
        } else {
            t!("▶ reproduciendo ep %{ep} ", ep = ep)
        };
        Span::raw(texto).fg(ACENTO)
    } else if app.mi_lista.cargando || app.mi_lista.enviando() {
        Span::raw(t!("⟳ sincronizando ")).fg(ACENTO)
    } else if let Some(c) = app.mi_lista.caida() {
        let que = match c.fallo {
            Fallo::NoResponde => t!("AniList no responde"),
            Fallo::PideEsperar => t!("AniList pide esperar"),
            Fallo::SesionCaducada => t!("sesión caducada"),
            Fallo::Otro => t!("error de AniList"),
        };
        let solo = format!("⚠ {que} ");
        let texto = match app.num_pendientes() {
            0 => solo,
            n => {
                let con = format!("{solo}· {}", t!("%{n} sin guardar ", n = n));
                // Que no se coma lo de la izquierda.
                if ancho_de(&con) * 2 <= ancho.into() {
                    con
                } else {
                    solo
                }
            }
        };
        Span::raw(texto).red()
    } else if app.num_pendientes() > 0 {
        let n = app.num_pendientes();
        Span::raw(format!("* {}", t!("%{n} sin guardar ", n = n))).yellow()
    } else {
        Span::raw(t!("✓ sincronizado ")).green()
    };
    Line::from(estado)
}

#[cfg(test)]
mod tests {
    use super::super::app::Portada;
    use super::super::app::pruebas::{self, app_con, archivo, config_con_servidor};
    use super::*;
    use aw_comun::anilist::ProximoEpisodio;
    use crossterm::event::{Event, KeyCode};
    use ratatui::{Terminal, backend::TestBackend};

    fn entrada(id: u64, titulo: &str, estado: Estado, progreso: u32) -> Entrada {
        let mut e = pruebas::entrada(id, titulo);
        e.estado = estado;
        e.progreso = progreso;
        e.puntuacion = 85.0;
        let m = &mut e.media;
        m.titulo.romaji = Some(titulo.into());
        m.titulo.english = Some(format!("{titulo} (EN)"));
        m.episodios = Some(12);
        m.formato = Some("TV".into());
        m.emision = Some("RELEASING".into());
        m.proximo = Some(ProximoEpisodio {
            episodio: 8,
            emision: aw_comun::ahora() + 2 * 86400,
        });
        e
    }

    fn app() -> App {
        let mut app = app_con(crate::config::Config::default());
        app.mi_lista.entradas = vec![
            entrada(1, "Sousou no Frieren", Estado::Current, 5),
            entrada(2, "Dandadan", Estado::Current, 7),
            entrada(3, "Kusuriya no Hitorigoto", Estado::Planning, 0),
            entrada(4, "Cowboy Bebop", Estado::Repeating, 3),
        ];
        app.lista.tabla.select(Some(0));
        // Episodios en el servidor: Cowboy Bebop (progreso 3) tiene el 4 → verde;
        // Dandadan (progreso 7) tiene episodios sueltos pero no el 8.
        let archivo = |media_id: u64, ep: u32| aw_comun::api::Archivo {
            analisis: Default::default(),
            media_id: Some(media_id),
            episodio: Some(ep),
            ..archivo(&format!("{media_id}-{ep}.mkv"))
        };
        app.descargados = crate::servidor::agrupar(
            &[
                archivo(4, 4),
                archivo(4, 5),
                archivo(2, 1),
                archivo(2, 2),
                archivo(2, 3),
                archivo(2, 10),
            ],
            Default::default(),
        );
        app
    }

    #[test]
    fn la_seccion_y_la_pestaña_elegidas_se_ven_siempre() {
        use super::super::app::pruebas::{pantalla, pulsar};
        for ancho in [160, 80, 60, 40, 30] {
            let mut app = app();
            for n in 1..=9 {
                pulsar(&mut app, KeyCode::Char(char::from_digit(n, 10).unwrap()));
                let (pestañas, actual) = app.pestañas();
                let (nombre, n) = &pestañas[actual];
                let p = pantalla(&mut app, ancho, 20);
                assert!(p.contains(&format!("{nombre} {n}")), "{ancho}:\n{p}");
            }
            for seccion in Seccion::TODAS {
                app.seccion = seccion;
                let p = pantalla(&mut app, ancho, 20);
                let nav = p.lines().next().unwrap();
                assert!(nav.contains(&*seccion.nombre()), "{ancho}: {nav}");
            }
        }
    }

    #[test]
    fn columna_servidor() {
        let mut app = app();
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let s = texto(&t);
        assert!(s.contains("Servidor"));
        assert!(s.contains("4-5"), "Cowboy Bebop: eps 4-5");
        assert!(s.contains("1-3,10"), "Dandadan: eps 1-3 y 10");
    }

    fn texto(t: &Terminal<TestBackend>) -> String {
        t.backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn dibuja_lista_sin_paniquear() {
        let mut app = app();
        for (ancho, alto) in [(120, 30), (60, 15), (20, 6)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let s = texto(&t);
                // «Viendo» incluye lo que se está reviendo.
                assert!(s.contains("Viendo 3"));
                assert!(s.contains("Cowboy Bebop"));
                println!("{}", t.backend());
            }
        }
    }

    #[test]
    fn fila_seleccionada_legible() {
        let mut app = app();
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let buf = t.backend().buffer();
        let fila: Vec<_> = (0..120u16)
            .map(|x| &buf[(x, 6)])
            .filter(|c| c.bg == FONDO_SELECCION)
            .collect();
        assert!(!fila.is_empty(), "la fila 6 debería ser la seleccionada");
        let texto: String = fila.iter().map(|c| c.symbol()).collect();
        assert!(
            texto.contains("ep 7 · 8 en"),
            "falta el emitido y el próximo episodio: {texto}"
        );
        assert!(
            texto.contains('●'),
            "falta el indicador de emisión: {texto}"
        );
        for c in fila.iter().filter(|c| c.symbol().trim() != "") {
            assert_ne!(
                c.fg,
                Color::DarkGray,
                "«{}» ilegible sobre la selección",
                c.symbol()
            );
        }
    }

    #[tokio::test]
    async fn dibuja_vincular_con_vista_previa() {
        let mut app = app_con(config_con_servidor());
        let ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        let mut frieren = entrada(1, "Sousou no Frieren", Estado::Current, 5);
        frieren.media.id = ficha.id;
        app.mi_lista.entradas = vec![frieren];
        app.archivos = vec![aw_comun::api::Archivo {
            episodio: None,
            ..archivo("Carpeta de prueba/[Grupo] Sousou no Frieren - 06 [1080p].mkv")
        }];
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.tabla.select(Some(0));
        app.fichas.insert(ficha.id, Carga::Lista(ficha));
        app.portadas.insert(
            154587,
            Carga::Lista(Portada {
                imagen: image::DynamicImage::new_rgb8(460, 650),
                protocolo: None,
            }),
        );
        app.evento(Event::Key(KeyCode::Enter.into()));
        assert!(matches!(app.modo, Modo::Vincular(_)));
        for (ancho, alto) in [(140, 40), (70, 20), (20, 8)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 140 {
                let s = texto(&t);
                assert!(s.contains("Vista previa"));
                assert!(
                    s.contains("Frieren: Beyond Journey"),
                    "falta el título inglés"
                );
                assert!(s.contains("Carpeta de prueba/"), "falta la ruta completa");
                println!("{}", t.backend());
            }
        }
    }

    #[test]
    fn dibuja_menu_de_orden() {
        let mut app = app();
        app.evento(Event::Key(KeyCode::Char('o').into()));
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| dibujar(f, &mut app)).unwrap();
        let s = texto(&t);
        assert!(s.contains("Ordenar por"));
        assert!(s.contains("Emisión"));
        println!("{}", t.backend());
    }

    #[tokio::test]
    async fn dibuja_ficha_sin_paniquear() {
        let mut app = app();
        let mut ficha: Ficha =
            serde_json::from_str(include_str!("../../tests/ficha_frieren.json")).unwrap();
        ficha.enlaces = serde_json::from_str(
            r#"[{"site": "Crunchyroll", "type": "STREAMING", "language": null, "url": ""},
                {"site": "Twitter", "type": "SOCIAL", "language": "Japanese", "url": ""},
                {"site": "Netflix", "type": "STREAMING", "language": "Spanish", "url": ""}]"#,
        )
        .unwrap();
        let id = ficha.id;
        app.fichas.insert(id, Carga::Lista(ficha));
        let imagen = image::DynamicImage::new_rgb8(460, 650);
        app.portadas.insert(
            id,
            Carga::Lista(Portada {
                imagen,
                protocolo: None,
            }),
        );
        // La primera fila (por título) es Cowboy Bebop: hacer que sea Frieren.
        app.mi_lista.entradas[3].media.id = id;
        app.evento(Event::Key(KeyCode::Enter.into()));
        assert!(app.ficha().is_some());
        for (ancho, alto) in [(120, 50), (50, 12), (10, 4)] {
            let mut t = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
            t.draw(|f| dibujar(f, &mut app)).unwrap();
            if ancho == 120 {
                let s = texto(&t);
                assert!(s.contains("Sinopsis"));
                assert!(s.contains("En tu lista"));
                assert!(s.contains("Emitido en") && s.contains("Netflix (español)"));
                assert!(!s.contains("Twitter"));
                println!("{}", t.backend());
            }
        }
    }
}
