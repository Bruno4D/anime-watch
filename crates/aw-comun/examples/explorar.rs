//! Prueba manual: `cargo run -p aw-comun --example explorar`
use aw_comun::anilist::{Cliente, Filtros, OrdenBusqueda, Temporada, Tramo};

#[tokio::main]
async fn main() {
    let c = Cliente::new(None);
    let (t, a) = Temporada::actual();
    let pruebas = [
        ("tendencia", Filtros::default()),
        (
            "esta temporada, TV, por nota",
            Filtros {
                temporada: Some(t),
                años: Tramo::solo(a),
                formato: Some("TV".into()),
                orden: OrdenBusqueda::Nota,
                ..Default::default()
            },
        ),
        (
            "acción + isekai, finalizado",
            Filtros {
                generos: vec!["Action".into()],
                etiquetas: vec!["Isekai".into()],
                emision: Some("FINISHED".into()),
                orden: OrdenBusqueda::Popularidad,
                ..Default::default()
            },
        ),
        (
            "novela ligera, sin comedia ni isekai, ≤13 eps, nota ≥ 7.5, Japón",
            Filtros {
                fuente: Some("LIGHT_NOVEL".into()),
                generos_excluidos: vec!["Comedy".into()],
                etiquetas_excluidas: vec!["Isekai".into()],
                episodios: Tramo {
                    desde: None,
                    hasta: Some(13),
                },
                nota_minima: Some(75),
                pais: Some("JP".into()),
                orden: OrdenBusqueda::Popularidad,
                ..Default::default()
            },
        ),
        (
            "inviernos desde 2022 (con lo estrenado en diciembre de 2021)",
            Filtros {
                temporada: Some(Temporada::Winter),
                años: Tramo {
                    desde: Some(2022),
                    hasta: None,
                },
                orden: OrdenBusqueda::Popularidad,
                ..Default::default()
            },
        ),
        (
            "hasta 1999, de 24 episodios o más, por popularidad",
            Filtros {
                años: Tramo {
                    desde: None,
                    hasta: Some(1999),
                },
                episodios: Tramo {
                    desde: Some(24),
                    hasta: None,
                },
                orden: OrdenBusqueda::Popularidad,
                ..Default::default()
            },
        ),
        (
            "texto «frieren»",
            Filtros {
                texto: "frieren".into(),
                ..Default::default()
            },
        ),
    ];
    for (nombre, f) in pruebas {
        match c.explorar(&f, 1, 5).await {
            Ok(p) => {
                println!("== {nombre} (hay más: {})", p.hay_mas);
                for r in p.resultados {
                    println!(
                        "  {:>7} {:?} {:?} {:?}% {}",
                        r.id, r.format, r.season_year, r.nota_media, r.titulo.preferido
                    );
                }
            }
            Err(e) => println!("== {nombre}: error: {e}"),
        }
    }
    match c.catalogo().await {
        Ok(cat) => println!(
            "catálogo: {} géneros, {} etiquetas ({} adultas)",
            cat.generos.len(),
            cat.etiquetas.len(),
            cat.etiquetas.iter().filter(|e| e.adulta).count()
        ),
        Err(e) => println!("catálogo: error: {e}"),
    }
}
