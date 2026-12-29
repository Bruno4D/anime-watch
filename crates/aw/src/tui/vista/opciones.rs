//! Dibujo de la sección «Opciones» y del editor de teclas: en los dos hay una tabla de ajustes
//! con su valor, agrupados por apartados, y debajo lo que hace el elegido.

use super::*;
use crate::tui::app::{Conexion, Opcion};
use crate::tui::teclado::DEFS;
use ratatui::widgets::TableState;

/// Ajustes y sus valores, agrupados por apartados.
#[derive(Default)]
struct Ajustes {
    filas: Vec<Row<'static>>,
    /// Fila del elegido.
    elegida: usize,
    /// Ancho de la columna de los nombres.
    ancho: usize,
}

impl Ajustes {
    fn apartado(&mut self, nombre: Cow<'static, str>) {
        if !self.filas.is_empty() {
            self.filas.push(Row::default());
        }
        let nombre = Line::from(format!(" {nombre}")).fg(ACENTO).bold();
        self.ancho = self.ancho.max(nombre.width());
        self.filas.push(Row::new([nombre]));
    }

    fn ajuste(&mut self, nombre: Cow<'static, str>, valor: Line<'static>, elegido: bool) {
        if elegido {
            self.elegida = self.filas.len();
        }
        let apertura = if elegido { " › " } else { "   " };
        let nombre = Line::from(vec![Span::raw(apertura).fg(ACENTO), Span::raw(nombre)]);
        self.ancho = self.ancho.max(nombre.width());
        self.filas.push(Row::new([nombre, valor]));
    }

    /// `desde`: la primera fila que se ve. Al moverse solo cambia si hace falta.
    fn dibujar(self, f: &mut Frame, marco: Block, desde: &mut usize, area: Rect) {
        let alto = usize::from(marco.inner(area).height);
        // Que se vea también lo de encima, que puede ser el título del apartado, y lo que haya
        // debajo del último.
        let n = self.filas.len();
        *desde = (*desde).min(self.elegida.saturating_sub(1));
        if self.elegida + alto > n {
            *desde = (*desde).max(n.saturating_sub(alto));
        }
        let mut estado = TableState::new()
            .with_offset(*desde)
            .with_selected(Some(self.elegida));
        let ancho = self.ancho as u16;
        let tabla = Table::new(self.filas, [Constraint::Length(ancho), Constraint::Fill(1)])
            .column_spacing(2)
            .block(marco)
            .row_highlight_style(estilo_seleccion());
        f.render_stateful_widget(tabla, area, &mut estado);
        *desde = estado.offset();
    }
}

/// Marco de los ajustes. Lo que se ha cambiado va en color.
fn marco_ajustes(app: &App, titulo: Cow<'static, str>, ancho: u16) -> Block<'static> {
    let guardar = Line::from(t!(" se guarda al momento ")).right_aligned();
    let libre = ancho.saturating_sub(2 + guardar.width() as u16);
    bloque(titulo)
        .title_bottom(guardar)
        .title_bottom(leyenda(marcas(app), libre))
}

/// Estilo de un valor: en color si no es el de fábrica.
fn estilo_valor(de_fabrica: bool) -> Style {
    if de_fabrica {
        Style::new()
    } else {
        Style::new().fg(ACENTO)
    }
}

pub(super) fn dibujar_opciones(f: &mut Frame, app: &mut App, area: Rect) {
    if app.opciones.teclas.is_some() {
        return dibujar_editor_teclas(f, app, area);
    }
    let [arriba, detalle] = tabla_y_detalle(area);
    let elegida = app.opciones.seleccionada();
    let mut ajustes = Ajustes::default();
    let mut apartado = None;
    for o in Opcion::TODAS {
        if apartado != Some(o.apartado()) {
            apartado = Some(o.apartado());
            ajustes.apartado(o.apartado().nombre());
        }
        let sel = o == elegida;
        let valor = Span::styled(app.valor_opcion(o), estilo_valor(app.opcion_por_defecto(o)));
        let valor = match &app.opciones.editando {
            Some(campo) if sel => {
                Line::from(campo.spans(Style::new().bold(), Some(Style::new().fg(ACENTO))))
            }
            // Con ← y → se pasa de un valor a otro.
            _ if sel && !o.se_abre() => {
                let tenue = tenue(true);
                Line::from(vec![
                    Span::styled("‹ ", tenue),
                    valor,
                    Span::styled(" ›", tenue),
                ])
            }
            _ => valor.into(),
        };
        ajustes.ajuste(o.nombre(), valor, sel);
    }
    ajustes.apartado(t!("Conexión"));
    let conexion = match &app.conexion {
        Conexion::Servidor(url) => t!("en el servidor %{url}", url = url),
        Conexion::Local(ruta) => t!("en este PC, en %{ruta}", ruta = ruta),
        Conexion::Ninguna => t!("sin biblioteca: solo la lista de AniList"),
    };
    let conexion = Line::from(vec![
        Span::raw(conexion),
        Span::raw(t!("  se cambia con `aw configurar` o `aw vincular`")).dark_gray(),
    ]);
    ajustes.ajuste(t!("Biblioteca"), conexion, false);

    let marco = marco_ajustes(app, t!(" Opciones "), arriba.width);
    ajustes.dibujar(f, marco, &mut app.opciones.desde, arriba);
    dibujar_detalle(f, vec![elegida.ayuda().into()], detalle);
}

fn dibujar_editor_teclas(f: &mut Frame, app: &mut App, area: Rect) {
    let marco = marco_ajustes(app, t!(" Opciones · teclas "), area.width);
    let Some(ed) = &mut app.opciones.teclas else {
        return;
    };
    let [arriba, detalle] = tabla_y_detalle(area);
    let t = &app.teclado;
    let mut ajustes = Ajustes::default();
    let mut contexto = None;
    for (i, d) in DEFS.iter().enumerate() {
        if contexto != Some(d.contexto) {
            contexto = Some(d.contexto);
            ajustes.apartado(d.contexto.nombre());
        }
        let sel = i == ed.sel;
        let teclas = if sel && ed.capturando {
            Span::raw(t!("pulsa la tecla nueva…")).yellow()
        } else {
            let estilo = estilo_valor(t.de_fabrica(d));
            Span::styled(t.todas(d.contexto, d.accion), estilo)
        };
        ajustes.ajuste(d.accion.descripcion(), teclas.into(), sel);
    }
    let texto = match &ed.aviso {
        _ if ed.capturando => {
            Line::from(t!("Pulsa la tecla (con Ctrl, Alt o Mayús si quieres).")).yellow()
        }
        Some((texto, error)) if !texto.is_empty() => {
            let color = if *error { Color::Red } else { Color::Green };
            Line::from(texto.clone()).fg(color)
        }
        _ => Line::from(t!(
            "Las flechas siempre mueven aquí. Esc (cancelar o volver), Ctrl+C (salir) y los \
             números (pestañas y menús) no se pueden cambiar."
        )),
    };
    ajustes.dibujar(f, marco, &mut ed.desde, arriba);
    dibujar_detalle(f, vec![texto], detalle);
}
