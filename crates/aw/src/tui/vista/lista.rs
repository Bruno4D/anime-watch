//! Dibujo de la sección «Lista».

use super::*;

const ANCHO_SERVIDOR: u16 = 12;
/// «ep 1149 · 1150 en 6d 23h».
const ANCHO_EMISION: u16 = 24;

pub(super) fn dibujar_lista(f: &mut Frame, app: &mut App, area: Rect) {
    let [tabla, detalle] = tabla_y_detalle(area);
    dibujar_entradas(f, app, tabla);
    dibujar_detalle(f, detalle_de(app, app.seleccionada()), detalle);
}

/// Estilo del título según el estado de sus episodios.
fn estilo_titulo(app: &App, e: &Entrada) -> Style {
    let grupo = Grupo::de(e.estado);
    let estilo = Style::new();
    if grupo != Grupo::Completado && app.siguiente_descargado(e) {
        estilo.fg(COLOR_DESCARGADO)
    } else if grupo == Grupo::Viendo && entradas::episodios_disponibles(e).is_some_and(|n| n > 0) {
        estilo.fg(COLOR_DISPONIBLE)
    } else if e.estado == Estado::Repeating {
        estilo.fg(COLOR_REVIENDO)
    } else {
        estilo
    }
}

fn dibujar_entradas(f: &mut Frame, app: &mut App, area: Rect) {
    let grupo = app.lista.grupo;
    let seleccion = app.lista.tabla.selected();
    let filas: Vec<_> = app
        .visibles()
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let e = &app.mi_lista.entradas[i];
            let mut titulo = vec![indicador(entradas::emision(e))];
            if e.estado == Estado::Repeating {
                titulo.push(Span::raw(format!("{MARCA_REVIENDO} ")).fg(COLOR_REVIENDO));
            }
            titulo.push(Span::styled(
                e.media.titulo.visible().to_string(),
                estilo_titulo(app, e),
            ));
            // Cambio aún no enviado a AniList.
            if app.sin_guardar(e.media.id) {
                titulo.push(Span::raw(" *").yellow().bold());
            }
            let formato = textos::formato(e.media.formato.as_deref().unwrap_or(""));
            [
                titulo.into(),
                e.estado.nombre().into(),
                a_la_derecha(entradas::texto_progreso(e)),
                texto_emision(e, tenue(seleccion == Some(pos))),
                texto_servidor(app, e).into(),
                a_la_derecha(entradas::texto_puntuacion(e)),
                formato.into_owned().into(),
            ]
        })
        .collect();
    let vacio = filas.is_empty();
    let columnas = [
        Columna::elastica(titulo_con_indicador(t!("Título")), 1),
        // De qué pestaña es cada una.
        Columna::fija(t!("Estado"), 10).si(grupo == Grupo::Todos),
        Columna::fija(a_la_derecha(t!("Progreso")), 9),
        Columna::fija(t!("Emitido · próximo"), ANCHO_EMISION).sobra(3),
        Columna::fija(t!("Servidor"), ANCHO_SERVIDOR).sobra(2),
        Columna::fija(a_la_derecha(t!("Nota")), 5).sobra(4),
        Columna::fija(t!("Formato"), 9).sobra(1),
    ];
    let marco = marco_tabla(app, &grupo.nombre(), area.width);
    dibujar_tabla(f, area, marco, columnas, filas, &mut app.lista.tabla);

    if vacio {
        mensaje_centrado(f, area, por_que_vacia(app));
    }
}

fn por_que_vacia(app: &App) -> Cow<'static, str> {
    let l = &app.mi_lista;
    if !l.entradas.is_empty() {
        return nada_coincide(app).unwrap_or_else(|| t!("No hay nada aquí."));
    }
    if l.cargando {
        return t!("Cargando lista de AniList…");
    }
    let Some(c) = l.caida() else {
        return t!(
            "Tu lista está vacía. En Buscar (%{buscar}) se añade anime con %{estado}.",
            buscar = app.teclado.texto(C::Global, A::IrBuscar),
            estado = app.teclado.texto(C::Anime, A::CambiarEstado)
        );
    };
    let que = t!("No se pudo cargar la lista: %{e}", e = c.motivo);
    match c.fallo {
        Fallo::SesionCaducada => no_se_pudo(app, &que).into(),
        _ => no_se_pudo_aun(app, &que).into(),
    }
}

/// Lo que está en emisión: el último episodio emitido (en amarillo si no lo has visto) y
/// cuándo sale el siguiente: «ep 5 · 6 en 2d 3h». Antes del estreno, «ep 1 en 3d 4h».
fn texto_emision(e: &Entrada, tenue: Style) -> Line<'static> {
    let mut partes = Vec::new();
    if let Some(n) = entradas::ultimo_emitido(e.media.proximo.as_ref()) {
        let estilo = if n > e.progreso {
            Style::new().fg(COLOR_DISPONIBLE)
        } else {
            tenue
        };
        partes.push(Span::styled(t!("ep %{ep}", ep = n), estilo));
    }
    if let Some((ep, cuando)) = entradas::proximo(e.media.proximo.as_ref()) {
        let texto = if partes.is_empty() {
            t!("ep %{ep} en %{cuando}", ep = ep, cuando = cuando)
        } else {
            t!(" · %{ep} en %{cuando}", ep = ep, cuando = cuando)
        };
        partes.push(Span::styled(texto, tenue));
    }
    Line::from(partes)
}

/// Episodios que hay en el servidor («1-5, 7» o «12 eps» si no cabe). En verde si está el
/// siguiente por ver; vacío si no hay ninguno.
fn texto_servidor<'a>(app: &App, e: &Entrada) -> Span<'a> {
    let Some(eps) = app.descargados.get(&e.media.id).filter(|m| !m.is_empty()) else {
        return Span::raw("");
    };
    let mut texto = crate::servidor::rangos(eps.keys().copied()).replace(", ", ",");
    if texto.chars().count() > ANCHO_SERVIDOR as usize {
        texto = plural!("%{n} ep(s)", n = eps.len());
    }
    let color = if app.siguiente_descargado(e) {
        COLOR_DESCARGADO
    } else {
        Color::Gray
    };
    Span::styled(texto, Style::new().fg(color))
}

/// Lo que se sabe de un anime de tu lista, para el panel de debajo de la tabla.
pub(super) fn detalle_de(app: &App, e: Option<&Entrada>) -> Vec<Line<'static>> {
    let Some(e) = e else { return vec![] };
    let t = &e.media.titulo;
    let mut info = vec![
        textos::formato(e.media.formato.as_deref().unwrap_or("")).to_string(),
        texto_episodios(e.media.episodios),
        textos::emision(e.media.emision.as_deref().unwrap_or("")).to_string(),
    ];
    if let Some(n) = entradas::ultimo_emitido(e.media.proximo.as_ref()) {
        info.push(t!("emitido hasta el ep %{n}", n = n).into());
    }
    info.extend(entradas::texto_proximo(e.media.proximo.as_ref()));
    if let Some(n) = entradas::episodios_disponibles(e).filter(|&n| n > 0) {
        info.push(t!("%{n} sin ver", n = n).into());
    }
    if let Some(d) = app.texto_descargados(e.media.id) {
        info.push(t!("en el servidor: ep %{d}", d = d).into());
    }
    if let Some(s) = app.seguimiento(e.media.id) {
        info.push(t!("descarga automática: %{grupo}", grupo = s.grupo).into());
    }
    detalle_anime(t.visible(), &info, &t.alternativos())
}
