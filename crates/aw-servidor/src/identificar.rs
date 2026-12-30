//! De qué anime y qué episodio es cada archivo: lo que se ha dicho al vincular, descargar u
//! organizar (las reglas) y, si no se ha dicho nada, lo que se ha encontrado en AniList con su
//! título o con el de su carpeta.

use std::collections::{HashMap, HashSet};

use aw_comun::anilist::InfoMedio;
use aw_comun::api::{Alcance, Archivo, Origen, Vincular, carpeta_de};
use aw_comun::nombre::{self, Analisis};

/// Lo que se ha dicho de un archivo, o de los que se llaman igual o están en una carpeta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regla {
    pub alcance: Alcance,
    /// La ruta del archivo o de la carpeta, o la clave del título.
    pub valor: String,
    /// None: se ignoran.
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    /// Lo que se suma al número del nombre para tener el episodio.
    pub desfase: i32,
}

impl Regla {
    /// Por lo que se guarda: no hay dos iguales.
    pub fn cual(&self) -> (Alcance, &str) {
        (self.alcance, &self.valor)
    }

    /// ¿Le toca a ese archivo? (`clave` es la de su título.)
    fn toca_a(&self, a: &Archivo, clave: &str) -> bool {
        let dentro = |resto: &str| resto.starts_with('/');
        let toca = match self.alcance {
            Alcance::Archivo => return self.valor == a.ruta,
            // Sin título no hay otros que se llamen igual.
            Alcance::Titulo => !clave.is_empty() && self.valor == clave,
            Alcance::Carpeta => {
                self.valor.is_empty() || a.ruta.strip_prefix(&self.valor).is_some_and(dentro)
            }
        };
        // Si «Serie - 13» es el episodio 1, del 1 al 12 son de otro anime.
        let an = &a.analisis;
        toca && (an.episodio.is_none() || an.episodio_con(self.desfase).is_some())
    }

    /// La más concreta gana a las demás (ver `Indice::para`).
    fn concrecion(&self) -> (u8, usize) {
        match self.alcance {
            Alcance::Archivo => (2, 0),
            Alcance::Titulo => (1, 0),
            Alcance::Carpeta => (0, self.valor.len()),
        }
    }
}

/// Las reglas, por lo que se guardan.
struct Indice<'a>(HashMap<(Alcance, &'a str), &'a Regla>);

impl<'a> Indice<'a> {
    fn new(reglas: &'a [Regla]) -> Self {
        Self(reglas.iter().map(|r| (r.cual(), r)).collect())
    }

    /// La que vale para un archivo: la suya; si no, la de su título, y si no, la de su carpeta o
    /// la primera que tenga una de las de más arriba.
    fn para(&self, a: &Archivo, clave: &str) -> Option<&'a Regla> {
        let carpetas = std::iter::successors(Some(a.carpeta()), |c| match *c {
            "" => None,
            c => Some(carpeta_de(c)),
        });
        [
            (Alcance::Archivo, a.ruta.as_str()),
            (Alcance::Titulo, clave),
        ]
        .into_iter()
        .chain(carpetas.map(|c| (Alcance::Carpeta, c)))
        .filter_map(|cual| self.0.get(&cual).copied())
        .find(|r| r.toca_a(a, clave))
    }
}

/// Identificación de un archivo antes de pasar los episodios de más a la secuela: lo que hay
/// que conservar en una regla si el archivo cambia de sitio.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Base {
    pub media_id: Option<u64>,
    pub titulo: Option<String>,
    pub desfase: i32,
    pub ignorado: bool,
}

impl Base {
    /// La regla con la que un archivo conserva su identificación, si tiene alguna.
    pub fn regla(&self, ruta: &str) -> Option<Regla> {
        (self.media_id.is_some() || self.ignorado).then(|| Regla {
            alcance: Alcance::Archivo,
            valor: ruta.to_string(),
            media_id: self.media_id,
            titulo: self.titulo.clone(),
            desfase: self.desfase,
        })
    }
}

/// Un archivo sin identificar, con las claves de su título y del de su carpeta.
pub struct Fila {
    pub archivo: Archivo,
    pub clave: String,
    pub clave_carpeta: String,
}

/// Un archivo, con lo que se ha decidido de él.
pub struct Identificado {
    pub archivo: Archivo,
    pub base: Base,
    clave: String,
    /// Un especial u otro extra que está en la carpeta de un anime: no es un episodio suyo.
    ajeno: bool,
    /// Se sabe de qué anime es su carpeta, pero su título puede decir que es de otra temporada.
    pub falta_su_titulo: bool,
    /// Los anime cuyos datos hacen falta para decidirlo.
    pub depende_de: Vec<u64>,
}

/// Con qué se decide.
pub struct Identificador {
    pub reglas: Vec<Regla>,
    /// De cada título, el anime que se encontró en AniList.
    pub busquedas: HashMap<String, (u64, Option<String>)>,
    pub medios: HashMap<u64, InfoMedio>,
}

/// El primer número y el último de los archivos que se llaman igual en el mismo sitio.
type Numeros = (u32, u32);

impl Identificador {
    pub fn identificar(&self, filas: Vec<Fila>) -> Vec<Identificado> {
        let indice = Indice::new(&self.reglas);
        let regla = |f: &Fila| indice.para(&f.archivo, &f.clave);
        let reglas: Vec<Option<&Regla>> = filas.iter().map(regla).collect();
        let numeros: Vec<Option<Numeros>> = {
            let grupo = |f: &Fila, r: Option<&Regla>| {
                let sitio = r.map(|r| (r.alcance, r.valor.clone()));
                (sitio, f.clave.clone())
            };
            let mut grupos: HashMap<_, Numeros> = HashMap::new();
            for (f, r) in filas.iter().zip(&reglas) {
                if let Some(eps) = f.archivo.analisis.episodios() {
                    let (primero, ultimo) = eps.into_inner();
                    let g = grupos.entry(grupo(f, *r)).or_insert((primero, ultimo));
                    *g = (g.0.min(primero), g.1.max(ultimo));
                }
            }
            let pares = filas.iter().zip(&reglas);
            pares
                .map(|(f, r)| grupos.get(&grupo(f, *r)).copied())
                .collect()
        };
        let mut v: Vec<Identificado> = filas
            .into_iter()
            .zip(reglas)
            .zip(numeros)
            .map(|((fila, regla), numeros)| self.uno(fila, regla, numeros))
            .collect();
        self.numerar_los_de_uno(&mut v);
        v
    }

    /// El total de episodios de un anime, si se sabe.
    fn total(&self, id: u64) -> Option<u32> {
        self.medios.get(&id)?.episodios.filter(|&n| n > 0)
    }

    /// Numeración continua entre temporadas (p. ej. Erai-raws «01 ~ 24» con el título de la 1.ª):
    /// si el episodio pasa del total del anime, corresponde a su secuela. Se repite para series
    /// con más de dos temporadas. Devuelve también por cuáles se ha pasado.
    fn seguir(&self, mut id: u64, mut ep: u32) -> (u64, u32, Vec<u64>) {
        let mut pasa_por = vec![id];
        while let Some(total) = self.total(id).filter(|&total| ep > total)
            && let Some(secuela) = self.medios.get(&id).and_then(|m| m.secuela)
            && !pasa_por.contains(&secuela)
        {
            id = secuela;
            ep -= total;
            pasa_por.push(id);
        }
        (id, ep, pasa_por)
    }

    /// Un anime y todas sus secuelas, de las que se sabe.
    fn secuelas(&self, id: u64) -> Vec<u64> {
        self.seguir(id, u32::MAX).2
    }

    fn uno(&self, fila: Fila, regla: Option<&Regla>, numeros: Option<Numeros>) -> Identificado {
        let extra = fila.archivo.analisis.extra;
        let numeros = fila.archivo.analisis.episodio.and(numeros);
        let mut i = Identificado {
            archivo: fila.archivo,
            base: Base::default(),
            clave: fila.clave,
            ajeno: extra && regla.is_some_and(|r| r.alcance == Alcance::Carpeta),
            falta_su_titulo: false,
            depende_de: Vec::new(),
        };
        match regla {
            Some(regla) => self.por_regla(&mut i, regla, numeros),
            // Openings, endings, especiales…: ignorados sin necesidad de regla.
            None if extra => i.base.ignorado = true,
            None => self.por_su_titulo(&mut i, &fila.clave_carpeta, numeros),
        }
        let (a, base) = (&mut i.archivo, &i.base);
        a.media_id = base.media_id;
        a.titulo_anime = base.titulo.clone();
        a.ignorado = base.ignorado;
        a.episodio = match base.media_id {
            Some(_) if !i.ajeno => a.analisis.episodio_con(base.desfase),
            _ => None,
        };
        if let (Some(id), Some(ep)) = (a.media_id, a.episodio) {
            let (id_final, ep, por) = self.seguir(id, ep);
            if id_final != id {
                a.media_id = Some(id_final);
                a.episodio = Some(ep);
                a.titulo_anime = self.medios.get(&id_final).map(|m| m.titulo.clone());
            }
            i.depende_de.extend(por);
        }
        i.depende_de.extend(a.media_id);
        i
    }

    fn por_regla(&self, i: &mut Identificado, regla: &Regla, numeros: Option<Numeros>) {
        i.archivo.origen = Some(Origen::Regla);
        i.base = Base {
            media_id: regla.media_id,
            titulo: regla.titulo.clone(),
            desfase: regla.desfase,
            ignorado: regla.media_id.is_none(),
        };
        // Lo que se dice de una carpeta no se ha dicho mirando cada archivo. (Con un desfase, sí
        // se ha mirado cómo cuentan.)
        let general = regla.alcance == Alcance::Carpeta && regla.desfase == 0;
        let (true, false, Some(carpeta), Some(numeros)) =
            (general, i.archivo.analisis.extra, regla.media_id, numeros)
        else {
            return;
        };
        let otro_titulo = |t: &String| nombre::normalizar(t) != i.clave;
        i.falta_su_titulo = !i.clave.is_empty() && regla.titulo.as_ref().is_none_or(otro_titulo);
        if let Some((otro, titulo)) = self.busquedas.get(&i.clave)
            && *otro != carpeta
        {
            i.depende_de = [self.secuelas(carpeta), self.secuelas(*otro)].concat();
            if self.es_de_otra_temporada(i, *otro, carpeta, numeros) {
                i.archivo.origen = Some(Origen::Automatico);
                i.base.media_id = Some(*otro);
                i.base.titulo = titulo.clone();
            }
        }
    }

    /// En la carpeta de un anime hay un archivo que se llama como otro. ¿Es del otro? Solo si son
    /// temporadas de la misma serie, y se nota: «Serie S2 - 05» en la carpeta de la primera no es
    /// el 5 de la primera, y «Serie - 13» en la de la segunda es su episodio 1.
    fn es_de_otra_temporada(
        &self,
        i: &Identificado,
        otro: u64,
        carpeta: u64,
        (primero, ultimo): Numeros,
    ) -> bool {
        let la_dice = i.archivo.analisis.temporada.is_some();
        if self.secuelas(carpeta).contains(&otro) {
            let titulo = self.medios.get(&otro).map(|m| &m.titulo);
            return la_dice || titulo.is_some_and(|t| nombre::normalizar(t) == i.clave);
        }
        // Con el título de una anterior y sin decir cuál es, tiene que notarse en los números.
        let llega = |ep| self.seguir(otro, ep).2.contains(&carpeta);
        let no_caben = self.total(carpeta).is_some_and(|total| ultimo > total);
        self.secuelas(otro).contains(&carpeta)
            && (la_dice || llega(primero) || (no_caben && llega(ultimo)))
    }

    /// Por lo que se encontró en AniList con su título o, si no, con el de su carpeta.
    fn por_su_titulo(&self, i: &mut Identificado, carpeta: &str, numeros: Option<Numeros>) {
        let ultimo = numeros.map_or(1, |(_, ultimo)| ultimo);
        let encontrados = [&i.clave, carpeta].map(|clave| self.busquedas.get(clave));
        for (id, titulo) in encontrados.into_iter().flatten() {
            let (llega_a, ep, por) = self.seguir(*id, ultimo);
            i.depende_de.extend(por);
            // Una película o una OVA no tiene episodio 5: se llama parecido, pero no es. (El 2 sí
            // puede ser la segunda película.)
            if self.total(*id) != Some(1) || (self.total(llega_a), ep) == (Some(1), 1) {
                i.archivo.origen = Some(Origen::Automatico);
                i.base.media_id = Some(*id);
                i.base.titulo = titulo.clone();
                return;
            }
        }
    }

    /// Las películas y los especiales de un solo episodio no llevan número en el nombre: su
    /// episodio 1 es el archivo más grande, y los que se llamen como él. (Lo demás serán extras
    /// de la edición.) Un extra solo cuenta si no hay otra cosa: «Serie - 12.5», vinculado al
    /// especial que es.
    fn numerar_los_de_uno(&self, archivos: &mut [Identificado]) {
        let es_de_uno = |id: &u64| self.total(*id) == Some(1);
        let de_uno = |i: &Identificado| i.archivo.media_id.filter(|id| !i.ajeno && es_de_uno(id));
        let titulo = |a: &Archivo| nombre::normalizar(&a.analisis.titulo);
        // De cada anime, el mayor de los que no tienen número (None: ya hay uno que sí).
        let mut mayores: HashMap<u64, Option<(bool, u64, String)>> = HashMap::new();
        for i in archivos.iter() {
            let Some(id) = de_uno(i) else { continue };
            let a = &i.archivo;
            let normal = !a.analisis.extra;
            let mayor = mayores
                .entry(id)
                .or_insert_with(|| Some(Default::default()));
            if normal && a.episodio.is_some() {
                *mayor = None;
            }
            if let Some(mayor) = mayor {
                *mayor = std::mem::take(mayor).max((normal, a.tamaño, titulo(a)));
            }
        }
        for i in archivos {
            let mayor = de_uno(i).and_then(|id| mayores.get(&id)?.as_ref());
            let a = &mut i.archivo;
            if mayor.is_some_and(|(normal, _, t)| *normal != a.analisis.extra && *t == titulo(a)) {
                a.episodio = Some(1);
            }
        }
    }
}

/// Lo que hay que cambiar en las reglas para vincular unos archivos.
pub struct Cambio {
    pub borrar: Vec<Regla>,
    pub guardar: Vec<Regla>,
    /// A cuáles de los archivos, por orden, se refiere.
    suyos: Vec<bool>,
    /// A cuántos más les tocaría, pero estaban vinculados aparte a otro anime.
    pub aparte: usize,
}

impl Cambio {
    /// Cuántos de los suyos han cambiado.
    pub fn cambiados(&self, antes: &[Identificado], ahora: &[Identificado]) -> usize {
        let como = |i: &Identificado| (i.archivo.media_id, i.archivo.episodio, i.archivo.ignorado);
        let pares = antes.iter().zip(ahora).zip(&self.suyos);
        pares
            .filter(|((antes, ahora), suyo)| **suyo && como(antes) != como(ahora))
            .count()
    }
}

/// Qué reglas hay que cambiar para que lo que ha dicho el usuario valga para todos los archivos a
/// los que alcanza, aunque tengan una más concreta (la suya, si se ha organizado la biblioteca).
/// Los que tienen una que dice otra cosa que del archivo elegido se quedan como están: son de
/// otro anime. None si no hay tal archivo.
pub fn vincular(antes: &[Identificado], reglas: &[Regla], v: &Vincular) -> Option<Cambio> {
    let este = antes.iter().find(|i| i.archivo.ruta == v.ruta)?;
    let (alcance, valor) = match v.alcance {
        Alcance::Titulo if !este.clave.is_empty() => (Alcance::Titulo, este.clave.as_str()),
        Alcance::Carpeta => (Alcance::Carpeta, este.archivo.carpeta()),
        _ => (Alcance::Archivo, v.ruta.as_str()),
    };
    let nueva = Regla {
        alcance,
        valor: valor.to_string(),
        media_id: v.media_id,
        titulo: v.titulo_anime.clone(),
        desfase: v.desfase,
    };
    let anime = |b: &Base| (b.media_id, b.ignorado);
    // Lo que se dijo de la misma carpeta, o de otra que la contiene, es lo que se está cambiando.
    // (Con un título no: puede haber dos temporadas que se llamen igual.)
    let de_la_carpeta = |r: &Regla| {
        let carpetas = [r, &nueva].iter().all(|r| r.alcance == Alcance::Carpeta);
        carpetas && r.concrecion() <= nueva.concrecion()
    };

    let indice = Indice::new(reglas);
    let regla = |i: &Identificado| indice.para(&i.archivo, &i.clave);
    let seguia: Vec<Option<&Regla>> = antes.iter().map(regla).collect();
    let mut aparte = 0;
    let mut suyos = Vec::with_capacity(antes.len());
    for (i, regla) in antes.iter().zip(&seguia) {
        let toca = nueva.toca_a(&i.archivo, &i.clave);
        let puesto_aparte =
            regla.is_some_and(|r| !de_la_carpeta(r)) && anime(&i.base) != anime(&este.base);
        if toca && puesto_aparte && anime(&i.base) != (v.media_id, v.media_id.is_none()) {
            aparte += 1;
        }
        suyos.push(toca && !puesto_aparte);
    }

    // Las más concretas que seguían los suyos ganarían a la nueva: sobran, si no las sigue nadie más.
    let que_siguen = |suyo: bool| -> HashSet<(Alcance, &str)> {
        let pares = seguia.iter().zip(&suyos).filter(|(_, s)| **s == suyo);
        pares
            .filter_map(|(r, _)| Some(r.as_ref()?.cual()))
            .collect()
    };
    let (de_los_suyos, de_los_demas) = (que_siguen(true), que_siguen(false));
    let sobra = |r: &&Regla| {
        r.concrecion() > nueva.concrecion()
            && de_los_suyos.contains(&r.cual())
            && !de_los_demas.contains(&r.cual())
    };
    let borrar: Vec<Regla> = reglas.iter().filter(sobra).cloned().collect();

    let mut quedan: Vec<Regla> = reglas
        .iter()
        .filter(|r| r.cual() != nueva.cual() && !borrar.contains(r))
        .cloned()
        .collect();
    quedan.push(nueva.clone());
    let indice = Indice::new(&quedan);
    let mut guardar = vec![nueva.clone()];
    for ((i, seguia), suyo) in antes.iter().zip(&seguia).zip(&suyos) {
        let sigue = indice.para(&i.archivo, &i.clave);
        guardar.extend(if *suyo {
            // Aún hay otra más concreta, que vale para más archivos.
            (sigue != Some(&nueva)).then(|| Regla {
                alcance: Alcance::Archivo,
                valor: i.archivo.ruta.clone(),
                ..nueva.clone()
            })
        } else if sigue != *seguia {
            // Lo que no es suyo se queda como estaba.
            i.base.regla(&i.archivo.ruta)
        } else {
            None
        });
    }
    Some(Cambio {
        borrar,
        guardar,
        suyos,
        aparte,
    })
}

/// Cambiar al modificar el análisis de nombres: fuerza a reanalizar la biblioteca al arrancar.
pub const VERSION_ANALISIS: &str = "6";

/// Resultado de analizar la ruta de un archivo.
pub struct AnalisisRuta {
    pub analisis: Analisis,
    pub clave: String,
    /// Clave del título de la carpeta que lo contiene ("" si no hay carpeta o no aporta nada).
    pub clave_carpeta: String,
    texto_carpeta: String,
}

impl AnalisisRuta {
    /// Pares (clave, texto) que hay que buscar en AniList para este archivo.
    pub fn busquedas(&self) -> Vec<(String, String)> {
        if self.analisis.extra {
            return Vec::new();
        }
        let del_titulo = (self.clave.clone(), self.analisis.busqueda());
        let de_la_carpeta = (self.clave_carpeta.clone(), self.texto_carpeta.clone());
        let mut v = vec![del_titulo, de_la_carpeta];
        v.retain(|(clave, _)| !clave.is_empty());
        v
    }
}

/// Analiza el nombre del archivo y, como alternativa, el de su carpeta
/// (p. ej. «KiseKoi - S02E01.mkv» dentro de «Sono Bisque Doll wa Koi o Suru (Season 02)»).
pub fn analizar_ruta(ruta: &str) -> AnalisisRuta {
    let (carpeta, nombre_archivo) = ruta.rsplit_once('/').unwrap_or(("", ruta));
    let analisis = nombre::analizar(nombre_archivo);
    let c = analisis.clave();
    let (mut clave_carpeta, mut texto_carpeta) = (String::new(), String::new());
    if let Some(dir) = carpeta.rsplit('/').next().filter(|d| !d.is_empty()) {
        let mut a = nombre::analizar(dir);
        // Si el archivo indica la temporada (S02E01), vale también para la carpeta.
        if a.temporada.is_none() {
            a.temporada = analisis.temporada;
        }
        let cc = a.clave();
        if !cc.is_empty() && cc != c && !a.extra {
            clave_carpeta = cc;
            texto_carpeta = a.busqueda();
        }
    }
    AnalisisRuta {
        analisis,
        clave: c,
        clave_carpeta,
        texto_carpeta,
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::*;
    use crate::bd::{Bd, EnDisco};

    /// Una biblioteca con esos archivos.
    struct Prueba(Bd);

    impl Prueba {
        fn new(rutas: &[String]) -> Self {
            let en_disco = |ruta: &String| EnDisco {
                ruta: ruta.clone(),
                tamaño: 100,
                modificado: 1,
            };
            let bd = Bd::en_memoria().unwrap();
            let archivos: Vec<EnDisco> = rutas.iter().map(en_disco).collect();
            bd.sincronizar(&archivos).unwrap();
            Self(bd)
        }

        /// Lo que se ha encontrado en AniList con un título.
        fn encontrado(self, titulo: &str, id: u64) -> Self {
            let clave = nombre::normalizar(titulo);
            self.0.guardar_busqueda(&clave, Some(id), None).unwrap();
            self
        }

        fn anime(self, id: u64, titulo: &str, episodios: u32, secuela: Option<u64>) -> Self {
            let medio = InfoMedio {
                id,
                episodios: Some(episodios),
                titulo: titulo.into(),
                secuela,
            };
            self.0.guardar_medio(&medio).unwrap();
            self
        }

        fn regla(self, alcance: Alcance, valor: &str, id: u64) -> Self {
            let regla = Regla {
                alcance,
                valor: valor.into(),
                media_id: Some(id),
                titulo: None,
                desfase: 0,
            };
            self.0.guardar_regla(&regla).unwrap();
            self
        }

        /// Cuántos cambian y cuántos se quedan aparte.
        fn vincular(&self, ruta: &str, alcance: Alcance, id: u64, desfase: i32) -> (usize, usize) {
            let v = Vincular {
                ruta: ruta.into(),
                alcance,
                media_id: Some(id),
                titulo_anime: None,
                desfase,
            };
            let r = self.0.vincular(&v).unwrap().unwrap();
            (r.cambiados, r.aparte)
        }

        /// De qué anime y episodio son los archivos cuya ruta empieza así.
        fn son(&self, principio: &str) -> Vec<(Option<u64>, Option<u32>)> {
            let archivos = self.0.biblioteca().unwrap().into_iter();
            let v: Vec<_> = archivos
                .filter(|a| a.ruta.starts_with(principio))
                .map(|a| (a.media_id, a.episodio))
                .collect();
            assert!(!v.is_empty(), "no hay «{principio}»");
            v
        }

        fn por_buscar(&self) -> Vec<String> {
            let pares = self.0.por_emparejar().unwrap().into_iter();
            pares.map(|(clave, _)| clave).collect()
        }
    }

    /// «<serie> - 01.mkv», «<serie> - 02.mkv»…
    fn numerados(serie: &str, eps: RangeInclusive<u32>) -> Vec<String> {
        eps.map(|n| format!("{serie} - {n:02}.mkv")).collect()
    }

    fn de(id: u64, eps: RangeInclusive<u32>) -> Vec<(Option<u64>, Option<u32>)> {
        eps.map(|ep| (Some(id), Some(ep))).collect()
    }

    /// Organizar la biblioteca le pone a cada archivo su propia regla, que gana a las demás.
    #[test]
    fn vincular_por_el_titulo_vale_para_los_ya_organizados() {
        let mut rutas = numerados("Kitto/[A] Serie Zoku", 1..=13);
        rutas.push("Kitto/[A] Serie - OVA.mkv".into());
        let mut p = Prueba::new(&rutas).regla(Alcance::Carpeta, "Kitto", 1);
        for ruta in &rutas {
            p = p.regla(Alcance::Archivo, ruta, 1);
        }
        assert_eq!(p.vincular(&rutas[4], Alcance::Titulo, 2, 0), (13, 0));
        assert_eq!(p.son("Kitto/[A] Serie Zoku"), de(2, 1..=13));
        assert_eq!(p.son("Kitto/[A] Serie - OVA")[0].0, Some(1));
        // Otra vez lo mismo no cambia nada.
        assert_eq!(p.vincular(&rutas[4], Alcance::Titulo, 2, 0), (0, 0));
        // Los que lleguen después, también; y uno solo se puede poner aparte.
        let nuevo = EnDisco {
            ruta: "Otra/[A] Serie Zoku - 14.mkv".into(),
            tamaño: 1,
            modificado: 1,
        };
        p.0.sincronizar(&[nuevo]).unwrap();
        assert_eq!(p.son("Otra"), de(2, 14..=14));
        assert_eq!(
            p.vincular("Otra/[A] Serie Zoku - 14.mkv", Alcance::Archivo, 3, -13),
            (1, 0)
        );
        assert_eq!(p.son("Otra"), de(3, 1..=1));
    }

    /// Dos temporadas que se llaman igual, cada una en su carpeta.
    #[test]
    fn vincular_no_toca_lo_que_es_de_otro_anime() {
        let (una, otra) = (numerados("Uno/Serie", 1..=3), numerados("Dos/Serie", 1..=4));
        let mut p = Prueba::new(&[&una[..], &otra[..]].concat())
            .regla(Alcance::Carpeta, "Uno", 1)
            .regla(Alcance::Carpeta, "Dos", 2);
        // En la segunda, uno se ha descargado después de organizar: solo le toca la de su carpeta.
        for ruta in &otra[..3] {
            p = p.regla(Alcance::Archivo, ruta, 2);
        }
        assert_eq!(p.vincular(&una[0], Alcance::Titulo, 5, 0), (3, 4));
        assert_eq!((p.son("Uno"), p.son("Dos")), (de(5, 1..=3), de(2, 1..=4)));
        assert_eq!(p.vincular(&otra[3], Alcance::Titulo, 6, 0), (4, 3));
        assert_eq!((p.son("Uno"), p.son("Dos")), (de(5, 1..=3), de(6, 1..=4)));
        // Los que ya son de ese no se cuentan aparte.
        assert_eq!(p.vincular(&una[0], Alcance::Titulo, 6, 0), (3, 0));
        assert_eq!((p.son("Uno"), p.son("Dos")), (de(6, 1..=3), de(6, 1..=4)));
    }

    #[test]
    fn vincular_la_carpeta_gana_a_lo_que_se_dijo_antes_de_su_titulo() {
        let dentro = numerados("Carpeta/Serie", 1..=2);
        let mas_adentro = numerados("Carpeta/S/Otra", 1..=2);
        let fuera = numerados("Fuera/Serie", 3..=3);
        let p = Prueba::new(&[&dentro[..], &mas_adentro[..], &fuera[..]].concat())
            .regla(Alcance::Titulo, "serie", 1)
            .regla(Alcance::Carpeta, "Carpeta/S", 1);
        // Las cuatro de la carpeta; la de fuera sigue siendo del que se dijo por su título.
        assert_eq!(p.vincular(&dentro[0], Alcance::Carpeta, 2, 0), (4, 0));
        assert_eq!(p.son("Carpeta/Serie"), de(2, 1..=2));
        assert_eq!(p.son("Carpeta/S/"), de(2, 1..=2));
        assert_eq!(p.son("Fuera"), de(1, 3..=3));
        // De la subcarpeta se puede decir otra cosa, aunque uno ya se hubiera puesto aparte.
        assert_eq!(p.vincular(&mas_adentro[0], Alcance::Archivo, 3, 0), (1, 0));
        assert_eq!(p.vincular(&mas_adentro[0], Alcance::Carpeta, 3, 0), (1, 0));
        assert_eq!(p.son("Carpeta/S/"), de(3, 1..=2));
        assert_eq!(p.son("Carpeta/Serie"), de(2, 1..=2));
    }

    /// «Serie - 13» es el episodio 1 de la segunda, que AniList no dice que sea su secuela.
    #[test]
    fn con_otra_cuenta_los_de_antes_se_quedan_como_estaban() {
        let rutas = numerados("Serie", 1..=24);
        let p = Prueba::new(&rutas)
            .encontrado("Serie", 1)
            .anime(1, "Serie", 12, None);
        assert_eq!(p.son("Serie"), de(1, 1..=24));
        assert_eq!(
            p.vincular("Serie - 13.mkv", Alcance::Titulo, 2, -12),
            (12, 0)
        );
        let dos = [de(1, 1..=12), de(2, 1..=12)].concat();
        assert_eq!(p.son("Serie"), dos);
        // También si se había dicho que todos eran de la primera.
        let p = Prueba::new(&rutas).regla(Alcance::Titulo, "serie", 1);
        assert_eq!(
            p.vincular("Serie - 13.mkv", Alcance::Titulo, 2, -12),
            (12, 0)
        );
        assert_eq!(p.son("Serie"), dos);
    }

    /// Hay animes que se llaman todos «S02E01» dentro de su carpeta.
    #[test]
    fn sin_titulo_no_hay_otros_que_se_llamen_igual() {
        let p = Prueba::new(&["Uno/S02E01.mkv".into(), "Dos/S02E01.mkv".into()]);
        assert_eq!(p.por_buscar(), ["dos season 2", "uno season 2"]);
        assert_eq!(p.vincular("Uno/S02E01.mkv", Alcance::Titulo, 1, 0), (1, 0));
        assert_eq!(
            (p.son("Uno"), p.son("Dos")),
            (de(1, 1..=1), vec![(None, None)])
        );
    }

    /// Hay una OVA que se llama como la serie, o como la carpeta de la serie.
    #[test]
    fn un_anime_de_un_episodio_no_se_queda_con_los_demas() {
        let mut rutas = numerados("Serie Kitto/Serie Zoku", 1..=13);
        rutas.push("Serie Kitto.mkv".into());
        rutas.extend(numerados("Serie Kan", 1..=2));
        let p = Prueba::new(&rutas)
            .encontrado("Serie Kitto", 1)
            .encontrado("Serie Kan", 3);
        // Hasta saber cuántos tiene.
        assert_eq!(p.son("Serie Kitto/"), de(1, 1..=13));
        let p = p
            .anime(1, "Serie Kitto", 1, None)
            .anime(3, "Serie Kan", 1, Some(4))
            .anime(4, "Serie Kan 2", 1, None);
        // Ni el primero: es de los otros doce.
        assert_eq!(p.son("Serie Kitto/"), vec![(None, None); 13]);
        assert_eq!(p.por_buscar(), ["serie zoku", "serie kitto"]);
        assert_eq!(p.son("Serie Kitto.mkv"), de(1, 1..=1));
        // Las de dos películas, sí.
        assert_eq!(p.son("Serie Kan"), [de(3, 1..=1), de(4, 1..=1)].concat());
        // Si el título es de una de uno, puede que el de la carpeta no.
        let p = Prueba::new(&numerados("Serie TV/Serie", 1..=3))
            .encontrado("Serie", 1)
            .encontrado("Serie TV", 2)
            .anime(1, "Serie", 1, None);
        assert_eq!(p.son("Serie TV"), de(2, 1..=3));
    }

    /// Un resumen entre dos episodios no es de la serie, pero puede tener su propia entrada.
    #[test]
    fn un_especial_vinculado_a_su_anime_es_su_episodio_1() {
        let rutas = [
            "Serie/Serie - 12.mkv",
            "Serie/Serie - 12.5.mkv",
            "Serie/Serie - NCED.mkv",
        ];
        let p = Prueba::new(&rutas.map(String::from))
            .encontrado("Serie", 1)
            .anime(1, "Serie", 24, None)
            .anime(2, "Serie: Resumen", 1, None);
        assert_eq!(p.vincular(rutas[1], Alcance::Archivo, 2, 0), (1, 0));
        // Por orden: el 12.5, el 12 y el NCED.
        let todos = [(Some(2), Some(1)), (Some(1), Some(12)), (None, None)];
        assert_eq!(p.son("Serie/"), todos);
        // Los extras de una película no son la película.
        let p = Prueba::new(&["Cine/Cine.mkv".into(), "Cine/Cine - NCED.mkv".into()])
            .regla(Alcance::Carpeta, "Cine", 3)
            .anime(3, "Cine", 1, None);
        assert_eq!(p.son("Cine/Cine.mkv"), de(3, 1..=1));
        assert_eq!(p.son("Cine/Cine - NCED"), [(Some(3), None)]);
        // Ni aunque solo queden ellos, porque ya se ha visto y borrado.
        let p = Prueba::new(&["Cine/Cine - NCED.mkv".into()])
            .regla(Alcance::Carpeta, "Cine", 3)
            .anime(3, "Cine", 1, None);
        assert_eq!(p.son("Cine/"), [(Some(3), None)]);
    }

    /// Tres temporadas de 12, 12 y 24 episodios, y una carpeta con archivos de la segunda.
    #[test]
    fn en_la_carpeta_de_una_temporada_hay_episodios_de_otra() {
        let con = |rutas: Vec<String>, carpeta: u64| {
            Prueba::new(&rutas)
                .regla(Alcance::Carpeta, "Serie", carpeta)
                .encontrado("Serie", 1)
                .encontrado("Serie Season 2", 2)
                .encontrado("Serie Season 3", 3)
                .encontrado("Serie Shippuuden", 3)
                .encontrado("Aparte", 9)
                .anime(1, "Serie", 12, Some(2))
                .anime(2, "Serie 2nd Season", 12, Some(3))
                .anime(3, "Serie Shippuuden", 24, None)
        };
        let son = |rutas, carpeta| con(rutas, carpeta).son("Serie/");
        let serie = |eps| numerados("Serie/Serie", eps);
        // Sigue contando desde la primera, aunque el número quepa en la suya.
        assert_eq!(son(serie(13..=24), 2), de(2, 1..=12));
        assert_eq!(son(serie(25..=26), 3), de(3, 1..=2));
        // Empieza de nuevo: los números son los suyos.
        assert_eq!(son(serie(1..=12), 2), de(2, 1..=12));
        assert_eq!(son(serie(13..=14), 3), de(3, 13..=14));
        assert_eq!(son(serie(1..=24), 3), de(3, 1..=24));
        // Todos los de la primera y la segunda, que en una sola no caben.
        let dos = [de(1, 1..=12), de(2, 1..=12)].concat();
        assert_eq!(son(serie(1..=24), 2), dos);
        assert_eq!(son(serie(1..=24), 1), dos);
        // Si dicen de qué temporada son, no hay duda. Ni si se llaman como otra.
        let lote = || {
            let t = |t: u32| (1..=12).map(move |n| format!("Serie/Lote/Serie - S0{t}E{n:02}.mkv"));
            t(1).chain(t(2)).collect::<Vec<_>>()
        };
        for carpeta in [1, 2, 3] {
            assert_eq!(son(lote(), carpeta), dos, "en la de la {carpeta}");
        }
        assert_eq!(
            son(numerados("Serie/Serie Shippuuden", 1..=2), 1),
            de(3, 1..=2)
        );
        // Lo que no es de la misma serie se queda en la que diga la carpeta.
        assert_eq!(son(numerados("Serie/Aparte", 1..=2), 2), de(2, 1..=2));
        assert_eq!(
            son(vec!["Serie/Serie S2 - OVA.mkv".into()], 1),
            [(Some(1), None)]
        );
    }

    /// Para eso hace falta saber qué es el título del archivo, y los datos de las demás.
    #[test]
    fn se_pregunta_lo_que_falta_para_saber_la_temporada() {
        let regla = Regla {
            alcance: Alcance::Carpeta,
            valor: "Serie 2nd Season".into(),
            media_id: Some(2),
            titulo: Some("Serie 2nd Season".into()),
            desfase: 0,
        };
        let en_su_carpeta = |archivo: &str| {
            let p = Prueba::new(&[format!("{}/{archivo}", regla.valor)]);
            p.0.guardar_regla(&regla).unwrap();
            p
        };
        // Se llama como su carpeta: no hay nada que preguntar.
        assert!(en_su_carpeta("Serie S2 - 05.mkv").por_buscar().is_empty());
        assert!(en_su_carpeta("Serie S2 - NCOP.mkv").por_buscar().is_empty());
        let p = en_su_carpeta("Serie - 13.mkv");
        assert_eq!(p.por_buscar(), ["serie"]);
        assert_eq!(p.0.medios_por_pedir().unwrap().0, [2]);
        let p = p
            .anime(2, "Serie 2nd Season", 13, None)
            .encontrado("Serie", 1);
        assert_eq!(p.son("Serie"), de(2, 13..=13));
        assert_eq!(p.0.medios_por_pedir().unwrap().0, [1]);
        let p = p.anime(1, "Serie", 12, Some(2));
        assert_eq!(p.son("Serie"), de(2, 1..=1));
        // Y si cambia de sitio sigue siendo el mismo episodio.
        let (_, base) = p.0.biblioteca_con_base().unwrap().remove(0);
        let (desde, hasta) = ("Serie 2nd Season/Serie - 13.mkv", "Otra/Serie - 13.mkv");
        p.0.archivo_movido(desde, hasta, &base).unwrap();
        let movido = EnDisco {
            ruta: hasta.into(),
            tamaño: 100,
            modificado: 1,
        };
        p.0.sincronizar(&[movido]).unwrap();
        assert_eq!(p.son("Otra"), de(2, 1..=1));
    }
}
