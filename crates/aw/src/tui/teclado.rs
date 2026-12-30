//! Teclas de la interfaz: qué acción hace cada tecla en cada contexto.
//!
//! Todas salen de [`DEFS`] (las de fábrica). Esc no está aquí: siempre cancela o vuelve y no se
//! puede cambiar. Tampoco los números que eligen una opción o se escriben (nota, episodio).

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Dónde se está cuando se pulsa la tecla. Una misma tecla puede hacer cosas distintas en
/// contextos distintos; dentro de uno, cada tecla hace una sola cosa.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Contexto {
    /// En todas las secciones (sin estar escribiendo).
    Global,
    /// Moverse por tablas y listas.
    Movimiento,
    /// Mientras se escribe en un campo: confirmar y moverse por la lista de debajo.
    Escribiendo,
    /// Editar el texto de un campo.
    Campo,
    /// Menús emergentes (estado, orden…).
    Menu,
    /// Lo que se hace con un anime: en la ficha y en todas las tablas de anime.
    Anime,
    Lista,
    Ficha,
    Biblioteca,
    Torrents,
    Buscar,
    Calendario,
    Opciones,
    /// Editor de teclas (en Opciones).
    Teclas,
    /// Ventana de episodios descargados (`v`).
    Episodios,
    /// Editor de grupos preferidos.
    Grupos,
    /// Panel de filtros.
    Filtros,
    /// Submenú de una fila de los filtros.
    Selector,
    /// Vincular un archivo a un anime.
    Vincular,
    /// Confirmar un borrado, organizar la biblioteca o salir con un episodio abierto.
    Confirmar,
    /// Confirmar una descarga.
    Descargar,
    /// Confirmar la descarga automática.
    Seguir,
    /// Gestionar las descargas automáticas.
    Automaticas,
}

impl Contexto {
    /// Nombre en la configuración (`[teclas.<clave>]`).
    pub fn clave(self) -> &'static str {
        match self {
            Contexto::Global => "global",
            Contexto::Movimiento => "movimiento",
            Contexto::Escribiendo => "escribiendo",
            Contexto::Campo => "campo",
            Contexto::Menu => "menu",
            Contexto::Anime => "anime",
            Contexto::Lista => "lista",
            Contexto::Ficha => "ficha",
            Contexto::Biblioteca => "biblioteca",
            Contexto::Torrents => "torrents",
            Contexto::Buscar => "buscar",
            Contexto::Calendario => "calendario",
            Contexto::Opciones => "opciones",
            Contexto::Teclas => "teclas",
            Contexto::Episodios => "episodios",
            Contexto::Grupos => "grupos",
            Contexto::Filtros => "filtros",
            Contexto::Selector => "selector",
            Contexto::Vincular => "vincular",
            Contexto::Confirmar => "confirmar",
            Contexto::Descargar => "descargar",
            Contexto::Seguir => "seguir",
            Contexto::Automaticas => "automaticas",
        }
    }

    /// Nombre para enseñarlo (en el editor de teclas).
    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            Contexto::Global => t!("En todas las secciones"),
            Contexto::Movimiento => t!("Moverse por listas y tablas"),
            Contexto::Escribiendo => t!("Al escribir con una lista debajo"),
            Contexto::Campo => t!("Al escribir texto"),
            Contexto::Menu => t!("Menús"),
            Contexto::Anime => t!("Un anime (en las tablas y en su ficha)"),
            Contexto::Lista => t!("Lista"),
            Contexto::Ficha => t!("Ficha"),
            Contexto::Biblioteca => t!("Biblioteca"),
            Contexto::Torrents => t!("Torrents"),
            Contexto::Buscar => t!("Buscar"),
            Contexto::Calendario => t!("Calendario"),
            Contexto::Opciones => t!("Opciones"),
            Contexto::Teclas => t!("Editor de teclas"),
            Contexto::Episodios => t!("Episodios descargados"),
            Contexto::Grupos => t!("Grupos preferidos"),
            Contexto::Filtros => t!("Panel de filtros"),
            Contexto::Selector => t!("Opciones de un filtro"),
            Contexto::Vincular => t!("Vincular un archivo"),
            Contexto::Confirmar => t!("Confirmar borrar, organizar o salir"),
            Contexto::Descargar => t!("Confirmar una descarga"),
            Contexto::Seguir => t!("Confirmar la descarga automática"),
            Contexto::Automaticas => t!("Descargas automáticas"),
        }
    }

    /// ¿Hay alguna tecla para esa acción en este contexto?
    pub fn tiene(self, a: Accion) -> bool {
        DEFS.iter().any(|d| d.contexto == self && d.accion == a)
    }

    /// ¿Se escribe texto mientras valen estas teclas? Ahí no sirven las que escriben.
    pub fn se_escribe(self) -> bool {
        matches!(
            self,
            Contexto::Escribiendo | Contexto::Campo | Contexto::Vincular
        )
    }
}

/// Contextos cuyas teclas se miran a la vez, así que una misma tecla con dos acciones
/// distintas choca. Escribiendo y Campo no cuentan: lo de Escribiendo (Ctrl+K sube en la
/// lista) manda sobre Campo a propósito.
fn se_miran_juntos(a: Contexto, b: Contexto) -> bool {
    use Contexto::*;
    if a == b {
        return true;
    }
    let comunes = [Global, Movimiento, Anime];
    let secciones = [
        Lista, Ficha, Biblioteca, Torrents, Buscar, Calendario, Opciones,
    ];
    let dialogos = [
        Menu,
        Episodios,
        Grupos,
        Filtros,
        Selector,
        Confirmar,
        Descargar,
        Seguir,
        Teclas,
        Automaticas,
    ];
    let par = |x: &[Contexto], y: &[Contexto]| {
        (x.contains(&a) && y.contains(&b)) || (x.contains(&b) && y.contains(&a))
    };
    par(&comunes, &comunes)
        || par(&[Global, Movimiento], &secciones)
        || par(&[Anime], &[Lista, Ficha, Biblioteca, Buscar, Calendario])
        || par(&[Movimiento], &dialogos)
        || par(&[Vincular], &[Escribiendo, Campo])
}

impl Accion {
    /// ¿Va a otra sección?
    pub fn cambia_de_seccion(self) -> bool {
        use Accion::*;
        matches!(
            self,
            SeccionSiguiente
                | SeccionAnterior
                | IrLista
                | IrBiblioteca
                | IrTorrents
                | IrBuscar
                | IrCalendario
                | IrOpciones
        )
    }

    /// Qué hace, para el editor de teclas.
    pub fn descripcion(self) -> Cow<'static, str> {
        use Accion::*;
        match self {
            SeccionSiguiente => t!("sección siguiente"),
            SeccionAnterior => t!("sección anterior"),
            IrLista => t!("ir a la Lista"),
            IrBiblioteca => t!("ir a la Biblioteca"),
            IrTorrents => t!("ir a Torrents"),
            IrBuscar => t!("ir a Buscar"),
            IrCalendario => t!("ir al Calendario"),
            IrOpciones => t!("ir a Opciones"),
            Ayuda => t!("ayuda"),
            Deshacer => t!("deshacer el último cambio"),
            Salir => t!("salir"),
            Bajar => t!("bajar"),
            Subir => t!("subir"),
            BajarPagina => t!("bajar una página"),
            SubirPagina => t!("subir una página"),
            Inicio => t!("ir al principio"),
            Final => t!("ir al final"),
            Confirmar => t!("aceptar"),
            BorrarPalabra => t!("borrar la palabra anterior"),
            BorrarHastaInicio => t!("borrar hasta el principio"),
            BorrarHastaFinal => t!("borrar hasta el final"),
            BorrarAtras => t!("borrar hacia atrás"),
            BorrarDelante => t!("borrar hacia delante"),
            CursorIzquierda => t!("cursor a la izquierda"),
            CursorDerecha => t!("cursor a la derecha"),
            PalabraIzquierda => t!("palabra anterior"),
            PalabraDerecha => t!("palabra siguiente"),
            CursorInicio => t!("cursor al principio"),
            CursorFinal => t!("cursor al final"),
            Elegir => t!("elegir"),
            Cancelar => t!("cancelar"),
            Cerrar => t!("cerrar"),
            Volver => t!("volver"),
            Si => t!("sí, hacerlo"),
            EpisodioSiguiente => t!("episodio siguiente"),
            EpisodioAnterior => t!("episodio anterior"),
            CambiarEstado => t!("cambiar estado"),
            Puntuar => t!("puntuar"),
            AbrirAnilist => t!("abrir en AniList"),
            Recargar => t!("recargar"),
            Reproducir => t!("reproducir"),
            GestionarEpisodios => t!("gestionar episodios"),
            BorrarVistos => t!("borrar los vistos"),
            BorrarAnime => t!("borrar el anime entero"),
            BuscarTorrents => t!("buscar torrents"),
            Siguiente => t!("siguiente"),
            Anterior => t!("anterior"),
            AbrirFicha => t!("ver la ficha"),
            Buscar => t!("buscar"),
            Filtros => t!("filtros"),
            Orden => t!("orden"),
            Marcar => t!("marcar"),
            MarcarTodos => t!("marcar todos"),
            Borrar => t!("borrar"),
            Organizar => t!("organizar"),
            Vincular => t!("vincular"),
            EditarBusqueda => t!("editar la búsqueda"),
            Descargar => t!("descargar"),
            Comprobar => t!("comprobar los subtítulos"),
            AbrirNyaa => t!("abrir su página"),
            Seguir => t!("descarga automática"),
            GestionarAutomaticas => t!("gestionar las descargas automáticas"),
            Pausar => t!("pausar / reanudar"),
            EpisodioInicial => t!("cambiar el primer episodio"),
            Grupos => t!("grupos preferidos"),
            SoloNekobt => t!("buscar solo en nekoBT, o también en nyaa"),
            Temporada => t!("temporada actual"),
            Hoy => t!("hoy"),
            Abrir => t!("abrir"),
            Quitar => t!("quitar"),
            QuitarTodas => t!("quitar todas"),
            MoverArriba => t!("mover arriba"),
            MoverAbajo => t!("mover abajo"),
            Añadir => t!("añadir"),
            VerArchivo => t!("ver el archivo"),
            PorDefecto => t!("volver al valor por defecto"),
        }
    }
}

/// Lo que hace una tecla. El mismo nombre sirve en varios contextos (p. ej. «Reproducir»).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Accion {
    // Global
    SeccionSiguiente,
    SeccionAnterior,
    IrLista,
    IrBiblioteca,
    IrTorrents,
    IrBuscar,
    IrCalendario,
    IrOpciones,
    Ayuda,
    Deshacer,
    Salir,
    // Movimiento
    Bajar,
    Subir,
    BajarPagina,
    SubirPagina,
    Inicio,
    Final,
    // Escribir
    Confirmar,
    BorrarPalabra,
    BorrarHastaInicio,
    BorrarHastaFinal,
    BorrarAtras,
    BorrarDelante,
    CursorIzquierda,
    CursorDerecha,
    PalabraIzquierda,
    PalabraDerecha,
    CursorInicio,
    CursorFinal,
    // Menús y diálogos
    Elegir,
    Cancelar,
    Cerrar,
    Volver,
    Si,
    // Un anime
    EpisodioSiguiente,
    EpisodioAnterior,
    CambiarEstado,
    Puntuar,
    AbrirAnilist,
    Recargar,
    Reproducir,
    GestionarEpisodios,
    BorrarVistos,
    BorrarAnime,
    BuscarTorrents,
    // Secciones
    Siguiente,
    Anterior,
    AbrirFicha,
    Buscar,
    Filtros,
    Orden,
    Marcar,
    MarcarTodos,
    Borrar,
    Organizar,
    Vincular,
    EditarBusqueda,
    Descargar,
    Comprobar,
    AbrirNyaa,
    Seguir,
    GestionarAutomaticas,
    Pausar,
    EpisodioInicial,
    Grupos,
    SoloNekobt,
    Temporada,
    Hoy,
    Abrir,
    Quitar,
    QuitarTodas,
    MoverArriba,
    MoverAbajo,
    Añadir,
    VerArchivo,
    PorDefecto,
}

/// Teclas de fábrica de una acción en un contexto.
pub struct Def {
    pub contexto: Contexto,
    pub accion: Accion,
    /// Nombre en la configuración, dentro del contexto.
    pub clave: &'static str,
    /// En el formato de [`Combo::leer`].
    pub teclas: &'static [&'static str],
}

const fn d(
    contexto: Contexto,
    accion: Accion,
    clave: &'static str,
    teclas: &'static [&'static str],
) -> Def {
    Def {
        contexto,
        accion,
        clave,
        teclas,
    }
}

use Accion as A;
use Contexto as C;

/// Todas las teclas de fábrica.
pub const DEFS: &[Def] = &[
    // Global
    d(
        C::Global,
        A::SeccionSiguiente,
        "seccion_siguiente",
        &["tab"],
    ),
    d(
        C::Global,
        A::SeccionAnterior,
        "seccion_anterior",
        &["shift+tab"],
    ),
    d(C::Global, A::IrLista, "ir_lista", &["f1"]),
    d(C::Global, A::IrBiblioteca, "ir_biblioteca", &["f2"]),
    d(C::Global, A::IrTorrents, "ir_torrents", &["f3"]),
    d(C::Global, A::IrBuscar, "ir_buscar", &["f4"]),
    d(C::Global, A::IrCalendario, "ir_calendario", &["f5"]),
    d(C::Global, A::IrOpciones, "ir_opciones", &["f6"]),
    d(C::Global, A::Ayuda, "ayuda", &["?"]),
    d(C::Global, A::Deshacer, "deshacer", &["u"]),
    // Movimiento
    d(C::Movimiento, A::Bajar, "bajar", &["down", "j"]),
    d(C::Movimiento, A::Subir, "subir", &["up", "k"]),
    d(C::Movimiento, A::BajarPagina, "bajar_pagina", &["pagedown"]),
    d(C::Movimiento, A::SubirPagina, "subir_pagina", &["pageup"]),
    d(C::Movimiento, A::Inicio, "inicio", &["home", "g"]),
    d(C::Movimiento, A::Final, "final", &["end", "G"]),
    // Escribiendo
    d(C::Escribiendo, A::Confirmar, "confirmar", &["enter"]),
    d(C::Escribiendo, A::Bajar, "bajar", &["down", "ctrl+j"]),
    d(C::Escribiendo, A::Subir, "subir", &["up", "ctrl+k"]),
    d(
        C::Escribiendo,
        A::BajarPagina,
        "bajar_pagina",
        &["pagedown"],
    ),
    d(C::Escribiendo, A::SubirPagina, "subir_pagina", &["pageup"]),
    // Campo
    d(
        C::Campo,
        A::BorrarPalabra,
        "borrar_palabra",
        &["ctrl+w", "ctrl+backspace", "alt+backspace"],
    ),
    d(
        C::Campo,
        A::BorrarHastaInicio,
        "borrar_hasta_inicio",
        &["ctrl+u"],
    ),
    d(
        C::Campo,
        A::BorrarHastaFinal,
        "borrar_hasta_final",
        &["ctrl+k"],
    ),
    d(C::Campo, A::BorrarAtras, "borrar_atras", &["backspace"]),
    d(C::Campo, A::BorrarDelante, "borrar_delante", &["delete"]),
    d(C::Campo, A::CursorIzquierda, "cursor_izquierda", &["left"]),
    d(C::Campo, A::CursorDerecha, "cursor_derecha", &["right"]),
    d(
        C::Campo,
        A::PalabraIzquierda,
        "palabra_izquierda",
        &["ctrl+left"],
    ),
    d(
        C::Campo,
        A::PalabraDerecha,
        "palabra_derecha",
        &["ctrl+right"],
    ),
    d(C::Campo, A::CursorInicio, "cursor_inicio", &["home"]),
    d(C::Campo, A::CursorFinal, "cursor_final", &["end", "ctrl+e"]),
    // Menús
    d(C::Menu, A::Elegir, "elegir", &["enter"]),
    d(C::Menu, A::Cancelar, "cancelar", &["q"]),
    // Un anime (en las tablas de anime y en su ficha)
    d(
        C::Anime,
        A::EpisodioSiguiente,
        "episodio_siguiente",
        &["+", "="],
    ),
    d(C::Anime, A::EpisodioAnterior, "episodio_anterior", &["-"]),
    d(C::Anime, A::CambiarEstado, "estado", &["e"]),
    d(C::Anime, A::Puntuar, "puntuar", &["s"]),
    d(C::Anime, A::AbrirAnilist, "abrir_anilist", &["a"]),
    d(C::Anime, A::Recargar, "recargar", &["r"]),
    d(C::Anime, A::Reproducir, "reproducir", &["p"]),
    d(C::Anime, A::GestionarEpisodios, "episodios", &["v"]),
    d(C::Anime, A::BorrarVistos, "borrar_vistos", &["x"]),
    d(C::Anime, A::BorrarAnime, "borrar_anime", &["X", "D"]),
    d(C::Anime, A::BuscarTorrents, "buscar_torrents", &["b"]),
    // Lista
    d(C::Lista, A::Salir, "salir", &["q"]),
    d(C::Lista, A::Siguiente, "pestaña_siguiente", &["right", "l"]),
    d(C::Lista, A::Anterior, "pestaña_anterior", &["left", "h"]),
    d(C::Lista, A::AbrirFicha, "ficha", &["enter", "i"]),
    d(C::Lista, A::Buscar, "buscar", &["/"]),
    d(C::Lista, A::Filtros, "filtros", &["f"]),
    d(C::Lista, A::Temporada, "temporada", &["t"]),
    d(C::Lista, A::Orden, "orden", &["o"]),
    // Ficha
    d(C::Ficha, A::Volver, "volver", &["backspace"]),
    d(C::Ficha, A::Cerrar, "cerrar", &["q"]),
    d(
        C::Ficha,
        A::Siguiente,
        "relacion_siguiente",
        &["right", "l"],
    ),
    d(C::Ficha, A::Anterior, "relacion_anterior", &["left", "h"]),
    d(C::Ficha, A::Abrir, "abrir_relacion", &["enter"]),
    // Biblioteca
    d(C::Biblioteca, A::Salir, "salir", &["q"]),
    d(
        C::Biblioteca,
        A::Siguiente,
        "pestaña_siguiente",
        &["right", "l"],
    ),
    d(
        C::Biblioteca,
        A::Anterior,
        "pestaña_anterior",
        &["left", "h"],
    ),
    d(C::Biblioteca, A::Vincular, "vincular", &["enter"]),
    d(C::Biblioteca, A::AbrirFicha, "ficha", &["i"]),
    d(C::Biblioteca, A::Reproducir, "reproducir", &["p"]),
    d(C::Biblioteca, A::Marcar, "marcar", &["space"]),
    d(C::Biblioteca, A::MarcarTodos, "marcar_todos", &["*"]),
    d(C::Biblioteca, A::Borrar, "borrar", &["d", "delete"]),
    d(C::Biblioteca, A::Buscar, "buscar", &["/"]),
    d(C::Biblioteca, A::Orden, "orden", &["o"]),
    d(C::Biblioteca, A::Organizar, "organizar", &["O"]),
    d(C::Biblioteca, A::Recargar, "recargar", &["r"]),
    // Torrents
    d(C::Torrents, A::Salir, "salir", &["q"]),
    d(C::Torrents, A::Buscar, "buscar", &["/"]),
    d(C::Torrents, A::EditarBusqueda, "editar_busqueda", &["e"]),
    d(C::Torrents, A::Descargar, "descargar", &["enter", "d"]),
    d(C::Torrents, A::AbrirFicha, "ficha", &["i"]),
    d(C::Torrents, A::AbrirNyaa, "abrir_nyaa", &["a"]),
    d(C::Torrents, A::Comprobar, "comprobar", &["c"]),
    d(C::Torrents, A::Seguir, "automatica", &["s"]),
    d(
        C::Torrents,
        A::GestionarAutomaticas,
        "gestionar_automaticas",
        &["S"],
    ),
    d(C::Torrents, A::Orden, "orden", &["o"]),
    d(C::Torrents, A::SoloNekobt, "solo_nekobt", &["f"]),
    d(C::Torrents, A::Grupos, "grupos", &["P"]),
    d(C::Torrents, A::Recargar, "repetir_busqueda", &["r"]),
    // Buscar
    d(C::Buscar, A::Salir, "salir", &["q"]),
    d(C::Buscar, A::Buscar, "buscar", &["/"]),
    d(C::Buscar, A::Filtros, "filtros", &["f"]),
    d(C::Buscar, A::Orden, "orden", &["o"]),
    d(C::Buscar, A::Temporada, "temporada", &["t"]),
    d(C::Buscar, A::AbrirFicha, "ficha", &["enter", "i"]),
    d(C::Buscar, A::Recargar, "repetir_busqueda", &["r"]),
    // Calendario
    d(C::Calendario, A::Salir, "salir", &["q"]),
    d(
        C::Calendario,
        A::Siguiente,
        "semana_siguiente",
        &["right", "l"],
    ),
    d(
        C::Calendario,
        A::Anterior,
        "semana_anterior",
        &["left", "h"],
    ),
    d(C::Calendario, A::Hoy, "hoy", &["t"]),
    d(C::Calendario, A::AbrirFicha, "ficha", &["enter", "i"]),
    d(C::Calendario, A::BuscarTorrents, "buscar_torrents", &["b"]),
    d(C::Calendario, A::Reproducir, "reproducir", &["p"]),
    d(C::Calendario, A::Buscar, "buscar", &["/"]),
    d(C::Calendario, A::Recargar, "recargar", &["r"]),
    // Opciones
    d(C::Opciones, A::Salir, "salir", &["q"]),
    d(C::Opciones, A::Anterior, "anterior", &["left", "h"]),
    d(C::Opciones, A::Siguiente, "siguiente", &["right", "l"]),
    d(C::Opciones, A::Elegir, "elegir", &["enter"]),
    d(C::Opciones, A::PorDefecto, "por_defecto", &["d"]),
    // Editor de teclas
    d(C::Teclas, A::Cerrar, "cerrar", &["q"]),
    d(C::Teclas, A::Añadir, "añadir", &["enter", "a"]),
    d(C::Teclas, A::Quitar, "quitar", &["x", "delete"]),
    d(C::Teclas, A::PorDefecto, "por_defecto", &["d"]),
    // Episodios descargados
    d(C::Episodios, A::Cancelar, "cerrar", &["q"]),
    d(C::Episodios, A::Reproducir, "reproducir", &["enter", "p"]),
    d(C::Episodios, A::Marcar, "marcar", &["space"]),
    d(C::Episodios, A::MarcarTodos, "marcar_todos", &["*"]),
    d(C::Episodios, A::Borrar, "borrar", &["d", "delete"]),
    d(C::Episodios, A::BorrarVistos, "borrar_vistos", &["x"]),
    // Grupos preferidos
    d(C::Grupos, A::Cerrar, "cerrar", &["enter", "q", "P"]),
    d(
        C::Grupos,
        A::MoverArriba,
        "mover_arriba",
        &["shift+up", "K"],
    ),
    d(
        C::Grupos,
        A::MoverAbajo,
        "mover_abajo",
        &["shift+down", "J"],
    ),
    d(C::Grupos, A::Añadir, "añadir", &["a", "+"]),
    d(
        C::Grupos,
        A::Quitar,
        "quitar",
        &["d", "x", "-", "delete", "backspace"],
    ),
    // Filtros
    d(C::Filtros, A::Cerrar, "cerrar", &["q", "f"]),
    d(
        C::Filtros,
        A::Abrir,
        "abrir",
        &["enter", "space", "right", "l"],
    ),
    d(C::Filtros, A::Temporada, "temporada_actual", &["t"]),
    d(
        C::Filtros,
        A::Quitar,
        "quitar",
        &["x", "d", "delete", "backspace"],
    ),
    d(C::Filtros, A::QuitarTodas, "quitar_todos", &["X"]),
    // Submenú de los filtros
    d(C::Selector, A::Elegir, "elegir", &["enter"]),
    d(C::Selector, A::Volver, "volver", &["left", "h", "q"]),
    // Vincular
    d(C::Vincular, A::AbrirAnilist, "abrir_anilist", &["ctrl+a"]),
    d(C::Vincular, A::VerArchivo, "ver_archivo", &["ctrl+p"]),
    // Diálogos
    d(C::Confirmar, A::Si, "si", &["s", "S", "y", "Y"]),
    d(C::Descargar, A::Si, "si", &["enter", "s", "S", "y", "Y"]),
    d(C::Descargar, A::AbrirNyaa, "abrir_nyaa", &["a"]),
    d(C::Seguir, A::Si, "si", &["enter", "s", "S", "y", "Y"]),
    d(C::Seguir, A::Quitar, "quitar", &["d", "x", "delete"]),
    // Gestionar las descargas automáticas
    d(C::Automaticas, A::Cerrar, "cerrar", &["q"]),
    d(C::Automaticas, A::Pausar, "pausar", &["p", "space"]),
    d(C::Automaticas, A::EpisodioInicial, "episodio", &["e"]),
    d(C::Automaticas, A::BuscarTorrents, "buscar_torrents", &["b"]),
    d(C::Automaticas, A::AbrirFicha, "ficha", &["enter", "i"]),
    d(C::Automaticas, A::Recargar, "revisar", &["r"]),
    d(C::Automaticas, A::Quitar, "quitar", &["d", "x", "delete"]),
];

fn en_ingles() -> bool {
    &*rust_i18n::locale() == "en"
}

/// Una tecla con sus modificadores (Ctrl, Alt, Mayús).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Combo {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

impl Combo {
    /// Cómo se enseña: «Intro», «Ctrl+W», «G», «↑», «espacio».
    pub fn texto(&self) -> String {
        // Nombres de teclas según el idioma de la interfaz (fuera de las traducciones porque
        // «Inicio» y «Fin» ya son otras claves con otro sentido).
        let en = en_ingles();
        let n = |es: &'static str, ing: &'static str| if en { ing } else { es };
        let mut t = String::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            t.push_str("Ctrl+");
        }
        if self.mods.contains(KeyModifiers::ALT) {
            t.push_str("Alt+");
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            t.push_str(n("Mayús+", "Shift+"));
        }
        let ctrl_o_alt = self
            .mods
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match self.code {
            KeyCode::Char(' ') => t.push_str(n("espacio", "space")),
            // Ctrl+W, como se suele escribir.
            KeyCode::Char(c) if ctrl_o_alt => t.extend(c.to_uppercase()),
            KeyCode::Char(c) => t.push(c),
            KeyCode::Enter => t.push_str(n("Intro", "Enter")),
            KeyCode::Tab => t.push_str("Tab"),
            KeyCode::BackTab => t.push_str(n("Mayús+Tab", "Shift+Tab")),
            KeyCode::Backspace => t.push_str(n("Retroceso", "Backspace")),
            KeyCode::Delete => t.push_str(n("Supr", "Del")),
            KeyCode::Insert => t.push_str("Insert"),
            KeyCode::Up => t.push('↑'),
            KeyCode::Down => t.push('↓'),
            KeyCode::Left => t.push('←'),
            KeyCode::Right => t.push('→'),
            KeyCode::Home => t.push_str(n("Inicio", "Home")),
            KeyCode::End => t.push_str(n("Fin", "End")),
            KeyCode::PageUp => t.push_str(n("RePág", "PgUp")),
            KeyCode::PageDown => t.push_str(n("AvPág", "PgDn")),
            KeyCode::F(n) => t.push_str(&format!("F{n}")),
            KeyCode::Esc => t.push_str("Esc"),
            otra => t.push_str(&format!("{otra:?}")),
        }
        t
    }

    /// La tecla pulsada. Con letras y símbolos la Mayús ya va en el carácter («G»), así que no
    /// se guarda aparte; Mayús+Tab llega como `BackTab`.
    pub fn de(t: &KeyEvent) -> Combo {
        let mut mods =
            t.modifiers & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT);
        if matches!(t.code, KeyCode::Char(_) | KeyCode::BackTab) {
            mods.remove(KeyModifiers::SHIFT);
        }
        Combo { code: t.code, mods }
    }

    /// Lee `"ctrl+j"`, `"G"`, `"shift+up"`, `"f5"`, `"space"`… (sin distinguir mayúsculas en
    /// los nombres; sí en las letras sueltas).
    pub fn leer(texto: &str) -> Option<Combo> {
        let mut mods = KeyModifiers::NONE;
        let mut resto = texto;
        // «+» suelto es una tecla, no un separador.
        while let Some((m, r)) = resto.split_once('+').filter(|(_, r)| !r.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods |= KeyModifiers::CONTROL,
                "alt" => mods |= KeyModifiers::ALT,
                "shift" | "mayus" | "mayús" => mods |= KeyModifiers::SHIFT,
                _ => return None,
            }
            resto = r;
        }
        let mut chars = resto.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(c), None) => KeyCode::Char(c),
            _ => match resto.to_ascii_lowercase().as_str() {
                "enter" | "intro" => KeyCode::Enter,
                "tab" => KeyCode::Tab,
                "backtab" => KeyCode::BackTab,
                "space" | "espacio" => KeyCode::Char(' '),
                "backspace" => KeyCode::Backspace,
                "delete" | "supr" => KeyCode::Delete,
                "insert" => KeyCode::Insert,
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "home" | "inicio" => KeyCode::Home,
                "end" | "fin" => KeyCode::End,
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                f => KeyCode::F(
                    f.strip_prefix('f')?
                        .parse()
                        .ok()
                        .filter(|n| (1..=12).contains(n))?,
                ),
            },
        };
        // Mayús+Tab es BackTab; con letras, la Mayús va en el carácter.
        let code = match code {
            KeyCode::Tab if mods.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
            c => c,
        };
        if matches!(code, KeyCode::Char(_) | KeyCode::BackTab) {
            mods.remove(KeyModifiers::SHIFT);
        }
        Some(Combo { code, mods })
    }

    /// Al revés que [`Combo::leer`]: como se escribe en config.toml («ctrl+j», «shift+up»).
    pub fn escribir(&self) -> String {
        let mut t = String::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            t.push_str("ctrl+");
        }
        if self.mods.contains(KeyModifiers::ALT) {
            t.push_str("alt+");
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            t.push_str("shift+");
        }
        match self.code {
            KeyCode::Char(' ') => t.push_str("space"),
            KeyCode::Char(c) => t.push(c),
            KeyCode::Enter => t.push_str("enter"),
            KeyCode::Tab => t.push_str("tab"),
            KeyCode::BackTab => t.push_str("shift+tab"),
            KeyCode::Backspace => t.push_str("backspace"),
            KeyCode::Delete => t.push_str("delete"),
            KeyCode::Insert => t.push_str("insert"),
            KeyCode::Up => t.push_str("up"),
            KeyCode::Down => t.push_str("down"),
            KeyCode::Left => t.push_str("left"),
            KeyCode::Right => t.push_str("right"),
            KeyCode::Home => t.push_str("home"),
            KeyCode::End => t.push_str("end"),
            KeyCode::PageUp => t.push_str("pageup"),
            KeyCode::PageDown => t.push_str("pagedown"),
            KeyCode::F(n) => t.push_str(&format!("f{n}")),
            KeyCode::Esc => t.push_str("esc"),
            otra => t.push_str(&format!("{otra:?}").to_lowercase()),
        }
        t
    }

    /// ¿Escribe un carácter? (Letras, números, símbolos y espacio, sin Ctrl ni Alt.)
    pub fn escribe(&self) -> bool {
        matches!(self.code, KeyCode::Char(_))
            && !self
                .mods
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    }
}

/// Por qué no se puede usar una tecla en un contexto (None si se puede).
pub fn prohibida(contexto: Contexto, c: &Combo) -> Option<Cow<'static, str>> {
    if c.code == KeyCode::Esc {
        return Some(t!("Esc siempre cancela o vuelve; no se puede asignar"));
    }
    if c.code == KeyCode::Char('c') && c.mods == KeyModifiers::CONTROL {
        return Some(t!("Ctrl+C siempre sale; no se puede asignar"));
    }
    if matches!(c.code, KeyCode::Char('0'..='9')) && c.mods.is_empty() {
        return Some(t!("Los números están reservados (pestañas y menús)"));
    }
    if contexto.se_escribe() && c.escribe() {
        return Some(t!(
            "Aquí se escribe: elige una tecla que no escriba (Ctrl/Alt+…, F1–F12, Intro, flechas…)"
        ));
    }
    None
}

/// Cambios de `[teclas]` en config.toml: contexto → acción → teclas.
pub type Cambios = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// Las teclas en uso: las de fábrica con los cambios de `[teclas]`.
#[derive(Clone)]
pub struct Teclado {
    mapa: HashMap<(Contexto, Combo), Accion>,
    /// Teclas de cada acción, en orden (la primera es la que se enseña en la barra).
    teclas: HashMap<(Contexto, Accion), Vec<Combo>>,
}

impl Default for Teclado {
    fn default() -> Self {
        Teclado::con_cambios(&Cambios::new()).0
    }
}

/// Teclas de fábrica de una acción.
pub fn de_fabrica(def: &Def) -> Vec<Combo> {
    def.teclas
        .iter()
        .map(|t| Combo::leer(t).unwrap_or_else(|| panic!("tecla de fábrica mal escrita: {t}")))
        .collect()
}

impl Teclado {
    /// Las de fábrica con los cambios de la configuración. Lo que no se entiende o no se
    /// puede asignar se ignora y se devuelve como aviso.
    pub fn con_cambios(cambios: &Cambios) -> (Teclado, Vec<String>) {
        let mut avisos = Vec::new();
        let mut teclas = HashMap::new();
        for def in DEFS {
            let propias = cambios
                .get(def.contexto.clave())
                .and_then(|m| m.get(def.clave));
            let lista = match propias {
                None => de_fabrica(def),
                Some(v) => v
                    .iter()
                    .filter_map(|t| match Combo::leer(t) {
                        Some(c) if prohibida(def.contexto, &c).is_none() => Some(c),
                        _ => {
                            let (contexto, accion) = (def.contexto.clave(), def.clave);
                            avisos.push(format!("{contexto}.{accion} = \"{t}\""));
                            None
                        }
                    })
                    .collect(),
            };
            teclas.insert((def.contexto, def.accion), lista);
        }
        for (ctx, m) in cambios {
            for clave in m.keys() {
                if !DEFS
                    .iter()
                    .any(|d| d.contexto.clave() == ctx && d.clave == clave)
                {
                    avisos.push(format!("{ctx}.{clave}"));
                }
            }
        }
        (Teclado::desde(teclas), avisos)
    }

    /// Arma el mapa de búsqueda. Si dos acciones de un contexto comparten tecla, gana la
    /// que va antes en la tabla.
    fn desde(teclas: HashMap<(Contexto, Accion), Vec<Combo>>) -> Teclado {
        let mut mapa = HashMap::new();
        for def in DEFS {
            for &c in teclas
                .get(&(def.contexto, def.accion))
                .into_iter()
                .flatten()
            {
                mapa.entry((def.contexto, c)).or_insert(def.accion);
            }
        }
        Teclado { mapa, teclas }
    }

    /// Copia con otras teclas para una acción.
    pub fn con_teclas(&self, contexto: Contexto, accion: Accion, nuevas: Vec<Combo>) -> Teclado {
        let mut teclas = self.teclas.clone();
        teclas.insert((contexto, accion), nuevas);
        Teclado::desde(teclas)
    }

    /// ¿Tiene una acción sus teclas de fábrica?
    pub fn de_fabrica(&self, def: &Def) -> bool {
        self.teclas(def.contexto, def.accion) == de_fabrica(def).as_slice()
    }

    /// Otras acciones que ya usan esa tecla, en el mismo contexto o en uno que se mira a la
    /// vez. Las que tienen el mismo nombre en otro contexto no cuentan (la de la sección
    /// manda a propósito, como «recargar» en Buscar).
    pub fn choques(&self, contexto: Contexto, accion: Accion, c: Combo) -> Vec<(Contexto, Accion)> {
        let mut v: Vec<_> = self
            .mapa
            .iter()
            .filter(|((ctx, k), a)| {
                *k == c
                    && !(*ctx == contexto && **a == accion)
                    && (*ctx == contexto || (se_miran_juntos(*ctx, contexto) && **a != accion))
            })
            .map(|((ctx, _), a)| (*ctx, *a))
            .collect();
        v.sort_by_key(|(ctx, _)| *ctx != contexto);
        v
    }
}

/// Lo que se enseña cuando una acción no tiene ninguna tecla.
pub const SIN_TECLA: &str = "—";

impl Teclado {
    /// Teclas de una acción, en orden.
    pub fn teclas(&self, contexto: Contexto, accion: Accion) -> &[Combo] {
        self.teclas
            .get(&(contexto, accion))
            .map_or(&[], Vec::as_slice)
    }

    /// La tecla principal de una acción, para las pistas («Intro: ver ficha»).
    pub fn texto(&self, contexto: Contexto, accion: Accion) -> String {
        let teclas = self.teclas(contexto, accion);
        // «s» de sí o «y» de yes: valen las dos, y se enseña la del idioma.
        let de_yes = |c: &&Combo| c.code == KeyCode::Char('y') && en_ingles();
        let yes = match (contexto, accion) {
            (C::Confirmar, A::Si) => teclas.iter().find(de_yes),
            _ => None,
        };
        yes.or(teclas.first())
            .map_or_else(|| SIN_TECLA.into(), Combo::texto)
    }

    /// Todas las teclas de una acción, para la ayuda («Intro  i»).
    pub fn todas(&self, contexto: Contexto, accion: Accion) -> String {
        let v: Vec<_> = self
            .teclas(contexto, accion)
            .iter()
            .map(Combo::texto)
            .collect();
        if v.is_empty() {
            SIN_TECLA.into()
        } else {
            v.join("  ")
        }
    }

    /// Acciones que van juntas («←/→  h/l»): si tienen las mismas teclas, emparejadas; si
    /// no, la principal de cada una («+/-»).
    pub fn juntas(&self, contexto: Contexto, acciones: &[Accion]) -> String {
        let listas: Vec<_> = acciones.iter().map(|&a| self.teclas(contexto, a)).collect();
        let n = listas[0].len();
        if n > 0 && listas.iter().all(|l| l.len() == n) {
            (0..n)
                .map(|i| {
                    let v: Vec<_> = listas.iter().map(|l| l[i].texto()).collect();
                    v.join("/")
                })
                .collect::<Vec<_>>()
                .join("  ")
        } else {
            self.principales(contexto, acciones)
        }
    }

    /// La principal de cada acción, separadas por «/» («↑/↓»).
    pub fn principales(&self, contexto: Contexto, acciones: &[Accion]) -> String {
        let v: Vec<_> = acciones.iter().map(|&a| self.texto(contexto, a)).collect();
        v.join("/")
    }

    /// Acción de esa tecla en ese contexto. Si con Mayús no hay ninguna, se prueba sin ella
    /// (Mayús+← mueve el cursor igual que ←).
    pub fn accion(&self, contexto: Contexto, t: &KeyEvent) -> Option<Accion> {
        let combo = Combo::de(t);
        self.mapa.get(&(contexto, combo)).copied().or_else(|| {
            combo.mods.contains(KeyModifiers::SHIFT).then(|| {
                let sin = Combo {
                    mods: combo.mods - KeyModifiers::SHIFT,
                    ..combo
                };
                self.mapa.get(&(contexto, sin)).copied()
            })?
        })
    }

    /// Cuántas filas moverse en una tabla, si la tecla es de movimiento.
    pub fn desplazamiento(&self, t: &KeyEvent) -> Option<isize> {
        Some(match self.accion(Contexto::Movimiento, t)? {
            A::Bajar => 1,
            A::Subir => -1,
            A::BajarPagina => 10,
            A::SubirPagina => -10,
            A::Inicio => isize::MIN,
            A::Final => isize::MAX,
            _ => return None,
        })
    }

    /// Lo mismo mientras se escribe en un campo (ahí las letras solas son texto).
    pub fn desplazamiento_escribiendo(&self, t: &KeyEvent) -> Option<isize> {
        Some(match self.accion(Contexto::Escribiendo, t)? {
            A::Bajar => 1,
            A::Subir => -1,
            A::BajarPagina => 10,
            A::SubirPagina => -10,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn todas_las_de_fabrica_se_leen_y_no_chocan() {
        let mut vistas = HashSet::new();
        let mut claves = HashSet::new();
        for def in DEFS {
            assert!(
                claves.insert((def.contexto, def.clave)),
                "clave repetida: {}.{}",
                def.contexto.clave(),
                def.clave
            );
            for t in def.teclas {
                let c = Combo::leer(t).unwrap_or_else(|| panic!("no se lee «{t}»"));
                assert!(c.code != KeyCode::Esc, "Esc no se asigna");
                assert!(
                    vistas.insert((def.contexto, c)),
                    "«{t}» repetida en {}",
                    def.contexto.clave()
                );
            }
        }
    }

    #[test]
    fn leer_teclas() {
        let c = |code, mods| Some(Combo { code, mods });
        assert_eq!(Combo::leer("j"), c(KeyCode::Char('j'), KeyModifiers::NONE));
        assert_eq!(Combo::leer("G"), c(KeyCode::Char('G'), KeyModifiers::NONE));
        assert_eq!(Combo::leer("+"), c(KeyCode::Char('+'), KeyModifiers::NONE));
        assert_eq!(
            Combo::leer("ctrl++"),
            c(KeyCode::Char('+'), KeyModifiers::CONTROL)
        );
        assert_eq!(
            Combo::leer("Ctrl+J"),
            c(KeyCode::Char('J'), KeyModifiers::CONTROL)
        );
        assert_eq!(
            Combo::leer("shift+tab"),
            c(KeyCode::BackTab, KeyModifiers::NONE)
        );
        assert_eq!(Combo::leer("shift+up"), c(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(Combo::leer("F5"), c(KeyCode::F(5), KeyModifiers::NONE));
        assert_eq!(
            Combo::leer("space"),
            c(KeyCode::Char(' '), KeyModifiers::NONE)
        );
        assert_eq!(Combo::leer("f13"), None);
        assert_eq!(Combo::leer("hiper+a"), None);
        assert_eq!(Combo::leer("nada"), None);
    }

    #[test]
    fn textos_de_las_teclas() {
        let t = Teclado::default();
        assert_eq!(t.todas(C::Lista, A::AbrirFicha), "Intro  i");
        assert_eq!(t.juntas(C::Lista, &[A::Anterior, A::Siguiente]), "←/→  h/l");
        assert_eq!(
            t.juntas(C::Anime, &[A::EpisodioSiguiente, A::EpisodioAnterior]),
            "+/-"
        );
        assert_eq!(t.texto(C::Campo, A::BorrarPalabra), "Ctrl+W");
        assert_eq!(t.texto(C::Global, A::SeccionAnterior), "Mayús+Tab");
        assert_eq!(t.texto(C::Grupos, A::MoverArriba), "Mayús+↑");
        assert_eq!(t.texto(C::Biblioteca, A::Marcar), "espacio");
        assert_eq!(t.texto(C::Lista, A::Marcar), SIN_TECLA);
    }

    #[test]
    fn se_confirma_con_la_s_o_con_la_y() {
        let t = Teclado::default();
        for contexto in [C::Confirmar, C::Descargar, C::Seguir] {
            for tecla in ['s', 'S', 'y', 'Y'] {
                let tecla = k(KeyCode::Char(tecla), KeyModifiers::NONE);
                assert_eq!(t.accion(contexto, &tecla), Some(A::Si));
            }
        }
        assert_eq!(t.texto(C::Confirmar, A::Si), "s");
        assert_eq!(t.texto(C::Descargar, A::Si), "Intro");
    }

    #[test]
    fn la_mayus_va_en_la_letra() {
        let t = Teclado::default();
        // Algunos terminales mandan «G» con Mayús y otros sin ella.
        for mods in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
            assert_eq!(
                t.desplazamiento(&k(KeyCode::Char('G'), mods)),
                Some(isize::MAX)
            );
            assert_eq!(
                t.accion(C::Global, &k(KeyCode::BackTab, mods)),
                Some(A::SeccionAnterior)
            );
        }
        // Mayús+↑ en los grupos sube el grupo; en un campo, Mayús+← es como ←.
        assert_eq!(
            t.accion(C::Grupos, &k(KeyCode::Up, KeyModifiers::SHIFT)),
            Some(A::MoverArriba)
        );
        assert_eq!(
            t.accion(C::Campo, &k(KeyCode::Left, KeyModifiers::SHIFT)),
            Some(A::CursorIzquierda)
        );
        // Ctrl+q no es q.
        assert_eq!(
            t.accion(C::Lista, &k(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            None
        );
    }

    #[test]
    fn las_de_fabrica_no_chocan_entre_contextos() {
        let t = Teclado::default();
        for def in DEFS {
            for c in de_fabrica(def) {
                let v = t.choques(def.contexto, def.accion, c);
                assert!(
                    v.is_empty(),
                    "{}.{}: {v:?}",
                    def.contexto.clave(),
                    def.clave
                );
            }
        }
    }

    #[test]
    fn cambios_de_la_configuracion() {
        let mut cambios = Cambios::new();
        cambios.entry("lista".into()).or_default().insert(
            "salir".into(),
            vec!["ctrl+q".into(), "esc".into(), "nada".into()],
        );
        cambios
            .entry("campo".into())
            .or_default()
            .insert("borrar_palabra".into(), vec!["w".into()]);
        cambios
            .entry("lista".into())
            .or_default()
            .insert("no_existe".into(), vec![]);
        let (t, avisos) = Teclado::con_cambios(&cambios);
        assert_eq!(t.todas(C::Lista, A::Salir), "Ctrl+Q");
        assert_eq!(t.texto(C::Campo, A::BorrarPalabra), SIN_TECLA);
        assert_eq!(avisos.len(), 4, "{avisos:?}");
        // Lo escrito se vuelve a leer igual.
        for def in DEFS {
            for c in de_fabrica(def) {
                assert_eq!(Combo::leer(&c.escribir()), Some(c), "{}", c.escribir());
            }
        }
    }
}
