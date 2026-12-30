//! Los filtros de Torrents: dónde se busca y los de nekoBT, con los valores que espera su API.
//! nyaa no los tiene: con alguno puesto se busca solo en nekoBT. Duran hasta que se cierra aw;
//! dónde se busca se guarda (también está en Opciones).

use std::borrow::Cow;

use aw_comun::nekobt::{Filtro, Filtros};

use super::selector::{Eleccion, OpcionFiltro, Selector};
use super::*;

/// Una fila del panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilaTorrents {
    BuscarEn,
    De(Filtro),
}

impl FilaTorrents {
    pub fn todas() -> impl Iterator<Item = FilaTorrents> {
        std::iter::once(FilaTorrents::BuscarEn).chain(Filtro::TODOS.map(FilaTorrents::De))
    }
}

/// El panel abierto: se aplica al cerrarlo.
pub struct EditorFiltrosTorrents {
    pub solo_nekobt: bool,
    pub filtros: Filtros,
    pub lista: ListState,
    /// El menú de la fila elegida, si está abierto.
    pub selector: Option<Selector>,
}

impl EditorFiltrosTorrents {
    pub fn fila(&self) -> FilaTorrents {
        let i = self.lista.selected().unwrap_or(0);
        FilaTorrents::todas()
            .nth(i)
            .unwrap_or(FilaTorrents::BuscarEn)
    }

    /// El valor de la opción puesta en esa fila.
    pub fn valor(&self, fila: FilaTorrents) -> &str {
        match fila {
            FilaTorrents::BuscarEn if self.solo_nekobt => SOLO_NEKOBT,
            FilaTorrents::BuscarEn => "",
            FilaTorrents::De(f) => self.filtros.valor(f),
        }
    }

    fn poner(&mut self, fila: FilaTorrents, valor: &str) {
        match fila {
            FilaTorrents::BuscarEn => self.solo_nekobt = !valor.is_empty(),
            FilaTorrents::De(f) => self.filtros.poner(f, valor),
        }
    }
}

const SOLO_NEKOBT: &str = "nekobt";

/// Las opciones de una fila, la de por defecto la primera.
pub fn opciones_torrents(fila: FilaTorrents) -> Vec<OpcionFiltro> {
    let nada = || Cow::from("");
    let f = match fila {
        FilaTorrents::BuscarEn => {
            return opciones([
                ("", t!("nekoBT y nyaa"), nada()),
                (SOLO_NEKOBT, t!("solo nekoBT"), nada()),
            ]);
        }
        FilaTorrents::De(f) => f,
    };
    let mut v = opciones([("", t!("cualquiera"), nada())]);
    v.extend(match f {
        Filtro::Audio | Filtro::Subs | Filtro::Fansub => opciones([
            ("es-es", t!("español de España"), nada()),
            ("es-419", t!("español latino"), nada()),
            ("en", t!("inglés"), nada()),
            ("ja", t!("japonés"), nada()),
            ("pt-br", t!("portugués de Brasil"), nada()),
            ("pt-pt", t!("portugués de Portugal"), nada()),
            ("fr-fr", t!("francés"), nada()),
            ("de", t!("alemán"), nada()),
            ("it", t!("italiano"), nada()),
            ("ru", t!("ruso"), nada()),
            ("ar", t!("árabe"), nada()),
        ]),
        Filtro::Video => opciones([
            ("11,12,13,14", "Blu-ray".into(), t!("cualquiera de los BD")),
            ("7,8,9", "WEB".into(), t!("cualquiera de los WEB")),
            (
                "14",
                "BD Remux".into(),
                t!("el vídeo del disco, sin recomprimir"),
            ),
            (
                "13",
                "BD Encode".into(),
                t!("recomprimido cuidando la calidad"),
            ),
            (
                "12",
                "BD Mini".into(),
                t!("recomprimido para que ocupe poco"),
            ),
            ("11", "BD Disc".into(), t!("el disco tal cual")),
            (
                "9",
                "WEB-DL".into(),
                t!("copia directa de la web de streaming"),
            ),
            (
                "8",
                "WEB Encode".into(),
                t!("recomprimido cuidando la calidad"),
            ),
            (
                "7",
                "WEB Mini".into(),
                t!("recomprimido para que ocupe poco"),
            ),
            (
                "15",
                t!("híbrido"),
                t!("de varias fuentes, casi siempre WEB y BD"),
            ),
            ("5,6,16", "DVD".into(), nada()),
            ("3,4", "TV".into(), nada()),
            ("0,1,2", t!("otra fuente"), "LaserDisc, VHS…".into()),
        ]),
        Filtro::Codec => opciones([
            ("1", "H.264".into(), "AVC, x264".into()),
            ("2", "H.265".into(), "HEVC, x265".into()),
            ("3", "AV1".into(), nada()),
            ("0,4,5,6,7,8", t!("otro códec"), "VP9, MPEG-2, WMV…".into()),
        ]),
        Filtro::Nivel => opciones([
            ("0", t!("nivel 0"), t!("los oficiales, tal cual")),
            ("1", t!("nivel 1"), t!("los oficiales, con retoques")),
            ("2", t!("nivel 2"), t!("fansub pequeño")),
            (
                "3",
                t!("nivel 3"),
                t!("fansub completo: carteles, canciones y revisión"),
            ),
            ("2,3", t!("nivel 2 o 3"), t!("cualquier fansub")),
        ]),
        Filtro::Temporada => opciones([
            ("true", t!("solo temporadas enteras"), nada()),
            ("false", t!("sin temporadas enteras"), nada()),
        ]),
        Filtro::Incrustados => opciones([
            (
                "true",
                t!("solo con subtítulos incrustados"),
                t!("van en la imagen: no se pueden quitar"),
            ),
            ("false", t!("sin subtítulos incrustados"), nada()),
        ]),
        Filtro::Automatica => opciones([
            ("true", t!("solo traducción automática"), nada()),
            ("false", t!("sin traducción automática"), nada()),
        ]),
        Filtro::Propia => opciones([
            (
                "true",
                t!("solo traducción propia"),
                t!("del fansub, y no a partir de la oficial"),
            ),
            ("false", t!("sin traducción propia"), nada()),
        ]),
        Filtro::Reemplazado => opciones([
            ("false", t!("sin los reemplazados"), nada()),
            (
                "true",
                t!("solo los reemplazados"),
                t!("hay otro más nuevo que lo sustituye"),
            ),
        ]),
    });
    v
}

fn opciones<const N: usize>(
    de: [(&'static str, Cow<'static, str>, Cow<'static, str>); N],
) -> Vec<OpcionFiltro> {
    de.into_iter()
        .map(|(valor, nombre, detalle)| OpcionFiltro {
            valor: valor.into(),
            nombre,
            detalle,
        })
        .collect()
}

impl App {
    /// ¿Se busca solo en nekoBT? Por elección, o porque hay algún filtro puesto.
    pub fn solo_nekobt(&self) -> bool {
        self.config_descargas.solo_nekobt || !self.torrents.filtros.ninguno()
    }

    pub(super) fn abrir_filtros_torrents(&mut self) {
        if !self.hay_servidor() {
            return;
        }
        self.modo = Modo::FiltrosTorrents(Box::new(EditorFiltrosTorrents {
            solo_nekobt: self.config_descargas.solo_nekobt,
            filtros: self.torrents.filtros.clone(),
            lista: ListState::default().with_selected(Some(0)),
            selector: None,
        }));
    }

    pub(super) fn tecla_filtros_torrents(
        &mut self,
        t: KeyEvent,
        mut ed: Box<EditorFiltrosTorrents>,
    ) {
        let fila = ed.fila();
        if let Some(mut s) = ed.selector.take() {
            let opciones = s.visibles(opciones_torrents(fila));
            match s.tecla(&t, &self.teclado, opciones.len()) {
                Eleccion::Abierto | Eleccion::Buscando => ed.selector = Some(s),
                Eleccion::Elegida(i) => ed.poner(fila, &opciones[i].valor),
                Eleccion::Volver => {}
            }
            self.modo = Modo::FiltrosTorrents(ed);
            return;
        }
        let accion = if t.code == KeyCode::Esc {
            Some(Accion::Cerrar)
        } else {
            self.teclado.accion(Contexto::Filtros, &t)
        };
        match accion {
            // Cerrar aplica los cambios.
            Some(Accion::Cerrar) => return self.aplicar_filtros_torrents(*ed),
            Some(Accion::Abrir) => {
                let s = Selector::de_una(&opciones_torrents(fila), ed.valor(fila));
                ed.selector = Some(s);
            }
            Some(Accion::Quitar) => ed.poner(fila, ""),
            // Dónde se busca no es un filtro: se queda como está.
            Some(Accion::QuitarTodas) => ed.filtros = Filtros::default(),
            _ => {
                if let Some(d) = self.teclado.desplazamiento(&t) {
                    mover_lista(&mut ed.lista, FilaTorrents::todas().count(), d);
                }
            }
        }
        self.modo = Modo::FiltrosTorrents(ed);
    }

    fn aplicar_filtros_torrents(&mut self, ed: EditorFiltrosTorrents) {
        let otro_sitio = ed.solo_nekobt != self.config_descargas.solo_nekobt;
        if otro_sitio {
            self.cambiar_opcion(Opcion::BuscarEn, 1);
        }
        if otro_sitio || ed.filtros != self.torrents.filtros {
            self.poner_filtros_torrents(ed.filtros);
        }
    }

    /// Vuelve a buscar con esos filtros. Lo que se veía no los cumple: se quita ya.
    pub(super) fn poner_filtros_torrents(&mut self, f: Filtros) {
        self.torrents.filtros = f;
        self.torrents.resultados.clear();
        self.buscar_torrents();
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{app_con, config_con_servidor, pantalla, pulsar, rss};
    use super::*;

    /// App en Torrents con lo último ya buscado.
    fn app() -> App {
        let mut app = app_con(config_con_servidor());
        app.seccion = Seccion::Torrents;
        app.buscar_torrents();
        llegan(&mut app);
        app
    }

    /// Llega lo último que se ha pedido.
    fn llegan(app: &mut App) {
        app.nyaa_recibido(app.busquedas, Ok(rss()));
    }

    /// Elige con su número una opción de la fila `fila` del panel abierto.
    fn elegir(app: &mut App, fila: FilaTorrents, numero: char) {
        pulsar(app, KeyCode::Home);
        for _ in 0..FilaTorrents::todas().position(|f| f == fila).unwrap() {
            pulsar(app, KeyCode::Down);
        }
        pulsar(app, KeyCode::Enter);
        pulsar(app, KeyCode::Char(numero));
    }

    fn puestos(app: &App) -> Vec<(&'static str, &str)> {
        app.torrents.filtros.parametros().collect()
    }

    #[tokio::test]
    async fn se_filtra_con_los_de_nekobt() {
        let mut app = app();
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("buscar torrents en nekoBT y nyaa"), "{p}");
        assert!(p.contains("f filtros"), "{p}");
        pulsar(&mut app, KeyCode::Char('f'));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Buscar en") && p.contains("Traducción propia"));
        assert!(!p.contains("nyaa no tiene estos filtros"), "{p}");

        // Subtítulos oficiales en español de España, y solo Blu-ray.
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("1 ● Cualquiera"), "{p}");
        assert!(p.contains("2 ○ Español de España"), "{p}");
        pulsar(&mut app, KeyCode::Char('2'));
        elegir(&mut app, FilaTorrents::De(Filtro::Video), '2');
        // Con número, solo las que se pueden elegir con él.
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("9 ○ WEB Encode") && p.contains("○ DVD"), "{p}");
        assert!(!p.contains("10 ○"), "{p}");
        pulsar(&mut app, KeyCode::Esc);
        // nyaa no sabe de esto, y se dice en el momento. Hasta cerrarlo, no se busca.
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("solo nekoBT · nyaa no tiene estos"), "{p}");
        assert!(!app.torrents.buscando && !app.solo_nekobt());

        pulsar(&mut app, KeyCode::Esc);
        assert!(app.torrents.buscando && app.solo_nekobt());
        assert!(!app.config_descargas.solo_nekobt);
        let filtros = [("sub_lang", "es-es"), ("video_type", "11,12,13,14")];
        assert_eq!(puestos(&app), filtros);
        // Lo de antes no los cumple: no se queda debajo de su título.
        assert!(app.torrents.resultados.is_empty());
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Buscando…"), "{p}");
        assert!(p.contains("buscar torrents en nekoBT "), "{p}");
        llegan(&mut app);
        let p = pantalla(&mut app, 160, 30);
        let titulo = "Lo último en nekoBT · 3 · filtros: subtítulos: español de España · Blu-ray";
        assert!(p.contains(titulo), "{p}");
        assert!(p.contains("Esc quitar los filtros"), "{p}");

        // Sin cambiar nada no se vuelve a buscar.
        pulsar(&mut app, KeyCode::Char('f'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.torrents.buscando);
        // Si no hay nada con ellos, se dice por qué.
        app.nyaa_recibido(app.busquedas, Ok(vec![]));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Nada coincide con los filtros."), "{p}");
        // Esc los quita, y se busca otra vez en las dos.
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.torrents.buscando && !app.solo_nekobt());
        llegan(&mut app);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Lo último publicado · 3"), "{p}");
    }

    #[tokio::test]
    async fn en_los_menus_largos_se_busca() {
        use super::super::pruebas::escribir;
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('f'));
        let abrir = |app: &mut App, f: Filtro| {
            pulsar(app, KeyCode::Home);
            for _ in 0..FilaTorrents::todas()
                .position(|x| x == FilaTorrents::De(f))
                .unwrap()
            {
                pulsar(app, KeyCode::Down);
            }
            pulsar(app, KeyCode::Enter);
        };
        // Los que tienen más opciones que números, escribiendo…
        abrir(&mut app, Filtro::Video);
        escribir(&mut app, "dvd");
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Buscar: dvd▏") && p.contains("1 ○ DVD"), "{p}");
        assert!(!p.contains("BD Remux"), "{p}");
        pulsar(&mut app, KeyCode::Enter);
        // …también por el código del idioma, o sin escribir, con el número.
        abrir(&mut app, Filtro::Audio);
        escribir(&mut app, "ja");
        pulsar(&mut app, KeyCode::Enter);
        abrir(&mut app, Filtro::Subs);
        pulsar(&mut app, KeyCode::Char('2'));
        // Con números entre lo que se ve, solo los de las opciones que hay.
        abrir(&mut app, Filtro::Fansub);
        escribir(&mut app, "esp5");
        let p = pantalla(&mut app, 160, 30);
        assert!(
            p.contains("Buscar: esp▏") && p.contains("2 ○ Español latino"),
            "{p}"
        );
        pulsar(&mut app, KeyCode::Char('2'));
        // Los cortos, como los demás menús: ahí las letras no buscan.
        abrir(&mut app, Filtro::Codec);
        pulsar(&mut app, KeyCode::Char('j'));
        assert!(!pantalla(&mut app, 160, 30).contains("Buscar:"));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Esc);
        let filtros = [
            ("audio_lang", "ja"),
            ("sub_lang", "es-es"),
            ("fansub_lang", "es-419"),
            ("video_type", "5,6,16"),
            ("video_codec", "1"),
        ];
        assert_eq!(puestos(&app), filtros);
    }

    #[tokio::test]
    async fn quitar_uno_o_todos() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('f'));
        elegir(&mut app, FilaTorrents::De(Filtro::Codec), '3');
        elegir(&mut app, FilaTorrents::De(Filtro::Temporada), '3');
        elegir(&mut app, FilaTorrents::BuscarEn, '2');
        // Del menú se vuelve sin elegir con Esc o con ←; del panel, no se sale.
        for tecla in [KeyCode::Esc, KeyCode::Left] {
            pulsar(&mut app, KeyCode::Right);
            pulsar(&mut app, KeyCode::Down);
            pulsar(&mut app, tecla);
        }
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(puestos(&app), [("video_codec", "2"), ("batch", "false")]);
        assert!(app.config_descargas.solo_nekobt);
        pulsar(&mut app, KeyCode::Char('f'));
        elegir(&mut app, FilaTorrents::De(Filtro::Temporada), '3');
        pulsar(&mut app, KeyCode::Char('x'));
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(puestos(&app), [("video_codec", "2")]);
        // Quitarlos todos no cambia dónde se busca.
        pulsar(&mut app, KeyCode::Char('f'));
        pulsar(&mut app, KeyCode::Char('X'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(puestos(&app).is_empty() && app.solo_nekobt());
    }

    #[tokio::test]
    async fn solo_en_nekobt() {
        let mut app = app();
        pulsar(&mut app, KeyCode::Char('f'));
        elegir(&mut app, FilaTorrents::BuscarEn, '2');
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.config_descargas.solo_nekobt && app.torrents.buscando);
        llegan(&mut app);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Lo último en nekoBT · 3 "), "{p}");
        // Es una opción, y no un filtro que quite Esc.
        assert_eq!(app.capa(), None);
        // Si allí no hay nada, se dice cómo buscar en las dos.
        app.nyaa_recibido(app.busquedas, Ok(vec![]));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("Con f se puede buscar también en nyaa"), "{p}");
        // Desde Opciones es lo mismo: al ir a Torrents se busca otra vez.
        assert_eq!(app.valor_opcion(Opcion::BuscarEn), "solo nekoBT");
        assert!(!app.torrents.falta_buscar());
        app.cambiar_opcion(Opcion::BuscarEn, 1);
        assert_eq!(app.valor_opcion(Opcion::BuscarEn), "nekoBT y nyaa");
        assert!(app.torrents.falta_buscar());
    }

    /// Los valores van tal cual en la URL, y cada opción es distinta de las demás.
    #[test]
    fn valores_de_las_opciones() {
        for fila in FilaTorrents::todas() {
            let opciones = opciones_torrents(fila);
            assert!(opciones.len() > 1 && opciones[0].valor.is_empty());
            for (i, o) in opciones.iter().enumerate() {
                let vale =
                    |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b",-".contains(&b);
                assert!(o.valor.bytes().all(vale), "{}", o.valor);
                assert!(!opciones[..i].iter().any(|x| x.valor == o.valor));
                assert!(!opciones[..i].iter().any(|x| x.nombre == o.nombre));
            }
        }
    }
}
