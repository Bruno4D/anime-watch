//! Sección «Biblioteca»: archivos del servidor y diálogo para vincularlos a un anime.

use aw_comun::anilist::Titulo;
use aw_comun::api::{Alcance, ResultadoVincular, Vincular};

use super::busqueda::{ESPERA_BUSQUEDA, Vuelta};
use super::orden::OrdenBiblioteca;
use super::*;
use crate::entradas::Buscado;
use crate::textos::plural;

/// Si el servidor no responde, cuándo volver a intentarlo. Cada vez es el doble…
pub(super) const ESPERA_SERVIDOR: Duration = Duration::from_secs(5);
/// …hasta esto.
const ESPERA_SERVIDOR_MAXIMA: Duration = Duration::from_secs(30);
/// Retraso antes de cargar la vista previa del candidato seleccionado.
const ESPERA_FICHA: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PestañaBiblioteca {
    #[default]
    SinIdentificar,
    Todos,
}

impl PestañaBiblioteca {
    pub const TODAS: [PestañaBiblioteca; 2] =
        [PestañaBiblioteca::SinIdentificar, PestañaBiblioteca::Todos];

    pub fn nombre(self) -> Cow<'static, str> {
        match self {
            PestañaBiblioteca::SinIdentificar => t!("Sin identificar"),
            PestañaBiblioteca::Todos => t!("Todos"),
        }
    }
}

/// Estado de la sección «Biblioteca».
#[derive(Default)]
pub struct VistaBiblioteca {
    pub pestaña: PestañaBiblioteca,
    /// Dónde volver al quitar la búsqueda, que pasa a «Todos».
    pub(super) vuelta: Option<Vuelta<PestañaBiblioteca>>,
    pub tabla: TableState,
    /// Búsqueda por el nombre del archivo o el anime.
    pub consulta: Campo,
    /// Archivos marcados (para borrar varios a la vez).
    pub marcados: HashSet<String>,
    pub orden: OrdenBiblioteca,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasoVinculo {
    /// Buscar y elegir el anime.
    Buscar,
    /// Elegir a qué archivos se aplica y el episodio.
    Alcance,
}

pub struct Candidato {
    /// None = ignorar el archivo.
    pub media_id: Option<u64>,
    /// El título que se muestra.
    pub titulo: String,
    /// El que se guarda en el servidor (el de tu cuenta).
    preferido: String,
    pub detalle: String,
    pub en_lista: bool,
    /// Cuántos tiene, si se sabe.
    episodios: Option<u32>,
}

impl Candidato {
    fn new(titulo: &Titulo, media_id: u64, episodios: Option<u32>, detalle: &[String]) -> Self {
        Self {
            media_id: Some(media_id),
            titulo: titulo.visible().to_string(),
            preferido: titulo.preferido.clone(),
            detalle: detalle.join(" · "),
            en_lista: false,
            episodios,
        }
    }
}

/// Lo que se sabe de un candidato, para distinguirlo de los que se llaman parecido: qué es, de
/// qué año y cuántos episodios tiene.
fn datos_del_candidato(
    formato: Option<&str>,
    año: Option<i32>,
    episodios: Option<u32>,
) -> Vec<String> {
    let mut v = vec![crate::textos::formato(formato.unwrap_or("")).to_string()];
    v.extend(año.map(|a| a.to_string()));
    v.extend(episodios.map(|n| plural!("%{n} ep(s)", n = n)));
    v
}

pub struct Vinculo {
    pub archivo: Archivo,
    /// Las rutas de los que se llaman igual, con la suya. Vacío si su nombre no dice el título.
    iguales: HashSet<String>,
    pub paso: PasoVinculo,
    pub consulta: Campo,
    pub candidatos: Vec<Candidato>,
    pub lista: ListState,
    pub buscando: bool,
    pub error: Option<String>,
    pub alcance: ListState,
    /// Episodio de AniList que corresponde a este archivo (editable).
    pub episodio: Campo,
    remotos: Vec<ResultadoBusqueda>,
    peticion: u64,
    buscar_en: Option<Instant>,
    /// Ficha (portada, sinopsis…) que hay que pedir para la vista previa del candidato
    /// seleccionado; se espera un momento para no pedir todas al moverse rápido.
    ficha_en: Option<(u64, Instant)>,
}

impl Vinculo {
    /// A qué se puede aplicar. Un archivo suelto no tiene carpeta: sería toda la biblioteca.
    pub fn alcances(&self) -> Vec<Alcance> {
        let se_puede = |a: &Alcance| match a {
            Alcance::Titulo => !self.iguales.is_empty(),
            Alcance::Carpeta => !self.archivo.carpeta().is_empty(),
            Alcance::Archivo => true,
        };
        Alcance::TODOS.into_iter().filter(se_puede).collect()
    }

    /// Los archivos a los que se aplicaría. Si «- 13» va a ser el episodio 1, los de antes no
    /// entran: son de otro anime.
    fn alcanzados<'a>(
        &self,
        alcance: Alcance,
        archivos: &'a [Archivo],
    ) -> impl Iterator<Item = &'a Archivo> {
        let (este, desfase) = (&self.archivo.ruta, self.desfase());
        let carpeta = format!("{}/", self.archivo.carpeta());
        archivos.iter().filter(move |a| {
            let toca = match alcance {
                Alcance::Titulo => self.iguales.contains(&a.ruta),
                Alcance::Carpeta => a.ruta.starts_with(&carpeta),
                Alcance::Archivo => false,
            };
            let an = &a.analisis;
            let cuenta = an.episodio.is_none() || an.episodio_con(desfase).is_some();
            a.ruta == *este || (toca && cuenta)
        })
    }

    pub fn cuantos(&self, alcance: Alcance, archivos: &[Archivo]) -> usize {
        self.alcanzados(alcance, archivos).count()
    }

    pub fn elegido(&self) -> Option<&Candidato> {
        self.candidatos.get(self.lista.selected()?)
    }

    fn alcance_elegido(&self) -> Alcance {
        self.alcances()[self.alcance.selected().unwrap_or(0)]
    }

    /// Lo que se suma al episodio del nombre para tener el de AniList.
    fn desfase(&self) -> i32 {
        let en_nombre = self
            .archivo
            .analisis
            .episodio
            .filter(|_| self.pide_episodio());
        match (en_nombre, self.episodio.parse::<i64>()) {
            (Some(en_nombre), Ok(destino)) if destino > 0 => {
                (destino - i64::from(en_nombre)) as i32
            }
            _ => 0,
        }
    }

    /// Cuántos de los archivos a los que se va a aplicar pasan del último episodio del anime
    /// elegido, y cuántos episodios tiene. None: ninguno, o no se sabe.
    pub fn se_pasan(&self, archivos: &[Archivo]) -> Option<(usize, u32)> {
        let total = self.elegido()?.episodios.filter(|&n| n > 0)?;
        let (alcance, desfase) = (self.alcance_elegido(), i64::from(self.desfase()));
        let se_pasa = |a: &&Archivo| {
            let ultimo = a.analisis.episodio_fin.or(a.analisis.episodio);
            ultimo.is_some_and(|ep| i64::from(ep) + desfase > i64::from(total))
        };
        // El número de un extra no es el de un episodio, salvo que se diga de él.
        let cuenta = |a: &&Archivo| alcance != Alcance::Carpeta || !a.analisis.extra;
        let alcanzados = self.alcanzados(alcance, archivos).filter(cuenta);
        let cuantos = alcanzados.filter(se_pasa).count();
        (cuantos > 0).then_some((cuantos, total))
    }

    /// Lo que se dice si no hay ningún anime que elegir. (Si no se ha podido buscar, ya se ve
    /// por qué.)
    pub fn sin_candidatos(&self) -> Option<Cow<'static, str>> {
        if self.error.is_some() || self.candidatos.iter().any(|c| c.media_id.is_some()) {
            None
        } else if self.consulta.trim().is_empty() {
            Some(t!("Escribe el título del anime."))
        } else if self.buscando || self.buscar_en.is_some() {
            Some(t!("Buscando…"))
        } else {
            Some(t!("Sin resultados. Prueba con otro título."))
        }
    }

    /// ¿Tiene sentido pedir el episodio? (hay episodio en el nombre y no se va a ignorar)
    pub fn pide_episodio(&self) -> bool {
        self.archivo.analisis.episodio.is_some()
            && self.elegido().is_some_and(|c| c.media_id.is_some())
    }
}

impl App {
    /// Índices (en `archivos`) de lo que se ve en la pestaña actual.
    pub fn archivos_visibles(&self) -> Vec<usize> {
        let mut v = self.archivos_de(self.biblioteca.pestaña);
        if self.biblioteca.orden == OrdenBiblioteca::Fecha {
            // Estable: a igual fecha, en el orden de la biblioteca (por carpeta y nombre).
            v.sort_by_key(|&i| std::cmp::Reverse(self.archivos[i].modificado));
        }
        v
    }

    /// Los de una pestaña que coinciden con la búsqueda, si la hay.
    fn archivos_de(&self, p: PestañaBiblioteca) -> Vec<usize> {
        let buscado = Buscado::new(&self.biblioteca.consulta);
        self.archivos
            .iter()
            .enumerate()
            .filter(|(_, a)| p == PestañaBiblioteca::Todos || a.sin_identificar())
            .filter(|(_, a)| self.archivo_coincide(&buscado, a))
            .map(|(i, _)| i)
            .collect()
    }

    /// ¿Coincide el archivo con lo buscado? Se mira en la ruta, el título detectado, el anime
    /// vinculado y, si está en tu lista, sus otros títulos.
    fn archivo_coincide(&self, buscado: &Buscado, a: &Archivo) -> bool {
        buscado.vacio()
            || buscado.esta_en(&a.ruta)
            || buscado.esta_en(&a.analisis.titulo)
            || a.titulo_anime
                .as_deref()
                .is_some_and(|t| buscado.esta_en(t))
            || a.media_id
                .and_then(|id| self.entrada(id))
                .is_some_and(|e| buscado.en_entrada(e))
    }

    pub fn cuenta_biblioteca(&self, p: PestañaBiblioteca) -> usize {
        self.archivos_de(p).len()
    }

    /// Al entrar, si no queda nada por identificar, directamente a «Todos»: la otra pestaña
    /// está vacía.
    pub(super) fn entrar_en_biblioteca(&mut self) {
        if self.biblioteca.pestaña == PestañaBiblioteca::SinIdentificar
            && !self.archivos.is_empty()
            && !self.archivos.iter().any(Archivo::sin_identificar)
        {
            self.biblioteca.pestaña = PestañaBiblioteca::Todos;
            self.primera_fila(Seccion::Biblioteca);
        }
    }

    pub fn archivo_seleccionado(&self) -> Option<&Archivo> {
        let i = *self
            .archivos_visibles()
            .get(self.biblioteca.tabla.selected()?)?;
        self.archivos.get(i)
    }

    // ---------- red ----------

    pub fn refrescar_biblioteca(&mut self) {
        if self.servidor.is_none() {
            self.proxima_biblioteca = Instant::now() + Duration::from_secs(3600 * 24 * 365);
            return;
        }
        if self.cargando_biblioteca {
            self.biblioteca_otra_vez = true;
            return;
        }
        self.cargando_biblioteca = true;
        self.proxima_biblioteca =
            Instant::now() + Duration::from_secs(self.config_interfaz.intervalo_biblioteca.max(5));
        self.al_servidor(|s| async move { s.biblioteca().await }, Mensaje::Biblioteca);
    }

    pub(super) fn biblioteca_recibida(&mut self, r: Result<Biblioteca, String>) {
        self.cargando_biblioteca = false;
        let otra_vez = std::mem::take(&mut self.biblioteca_otra_vez);
        match r {
            Ok(b) => {
                self.descargados = servidor::agrupar(&b.archivos, self.config_descargas.subs);
                let primera = self.archivos.is_empty();
                self.conservando_fila(Seccion::Biblioteca, |app| app.archivos = b.archivos);
                if primera && self.seccion == Seccion::Biblioteca {
                    self.entrar_en_biblioteca();
                }
                self.totales = b.totales;
                self.emparejando = b.emparejando;
                self.ffprobe = b.ffprobe;
                self.seguimientos_recibidos(b.seguimientos, b.terminados);
                self.qbit_interfaz_web = b.qbit_interfaz_web;
                self.espacio = b.espacio;
                self.antiguedad_servidor =
                    aw_servidor::compilacion().del_servidor(b.compilacion.as_ref());
                self.estado_servidor = EstadoServidor::Conectado;
                self.espera_servidor = ESPERA_SERVIDOR;
                self.avisar_sin_castellano();
                self.revisar_espacio();
                // Mientras el servidor busca en AniList o revisa lo que se está mirando, recargar
                // más a menudo.
                if b.emparejando > 0 || self.revisando_automaticas() {
                    self.proxima_biblioteca = Instant::now() + Duration::from_secs(5);
                }
                if otra_vez {
                    self.refrescar_biblioteca();
                }
            }
            Err(e) => {
                // Se dice una vez; luego ya se ve arriba.
                if !matches!(self.estado_servidor, EstadoServidor::SinConexion(_)) {
                    self.avisar_error(crate::textos::primera_mayuscula(&e));
                }
                self.estado_servidor = EstadoServidor::SinConexion(e);
                self.proxima_biblioteca = Instant::now() + self.espera_servidor;
                self.espera_servidor = (self.espera_servidor * 2).min(ESPERA_SERVIDOR_MAXIMA);
            }
        }
    }

    /// ¿Queda menos espacio libre que el umbral de las opciones?
    pub fn espacio_bajo(&self) -> bool {
        let umbral = self.config_descargas.aviso_espacio_gb;
        self.espacio
            .is_some_and(|e| umbral > 0 && e.libre < umbral.saturating_mul(1 << 30))
    }

    /// Avisa (una vez) si el disco del servidor se está quedando sin espacio.
    pub(super) fn revisar_espacio(&mut self) {
        if !self.espacio_bajo() {
            self.espacio_avisado = false;
            return;
        }
        if self.espacio_avisado {
            return;
        }
        self.espacio_avisado = true;
        if let Some(e) = self.espacio {
            let [libre, total] = [e.libre, e.total].map(servidor::texto_tamaño);
            let texto = if self.en_este_pc() {
                t!(
                    "Queda poco espacio en el disco: %{libre} libres de %{total}",
                    libre = libre,
                    total = total
                )
            } else {
                t!(
                    "Queda poco espacio en el disco del servidor: %{libre} libres de %{total}",
                    libre = libre,
                    total = total
                )
            };
            self.noticia(texto.into(), true);
        }
    }

    /// Avisa si un episodio recién descargado ha resultado no tener castellano (según sus
    /// pistas reales). Solo de lo que se analiza mientras aw está abierto y es reciente.
    fn avisar_sin_castellano(&mut self) {
        use aw_comun::subs::Subs;
        let cual = |a: &Archivo| (a.nombre().to_string(), a.tamaño);
        let con_subs = self.archivos.iter().filter(|a| a.subs.is_some()).map(cual);
        let Some(mut vistos) = self.subs_vistos.take() else {
            // Primera carga: solo recordar lo que ya estaba analizado.
            self.subs_vistos = Some(con_subs.collect());
            return;
        };
        let hace_dos_dias = aw_comun::ahora() - 2 * 86400;
        let mut sin: Vec<Cow<str>> = Vec::new();
        for a in &self.archivos {
            let Some(c) = &a.subs else { continue };
            if !vistos.insert(cual(a)) {
                continue;
            }
            if self.config_descargas.subs.descarta(c) && a.modificado > hace_dos_dias {
                let titulo = a
                    .media_id
                    .and_then(|id| self.entrada(id))
                    .map(|e| e.media.titulo.visible().to_string())
                    .or(a.titulo_anime.clone())
                    .unwrap_or_else(|| a.analisis.titulo.clone());
                let que = if self.config_descargas.subs == aw_comun::subs::Exigencia::Ingles {
                    t!("sin inglés")
                } else if c.subs == Subs::Latino {
                    t!("solo latino")
                } else {
                    t!("sin español")
                };
                sin.push(match a.episodio {
                    Some(ep) => t!(
                        "«%{titulo}» ep %{ep} (%{que})",
                        titulo = titulo,
                        ep = ep,
                        que = que
                    ),
                    None => t!("«%{titulo}» (%{que})", titulo = titulo, que = que),
                });
            }
        }
        self.subs_vistos = Some(vistos);
        let subs = crate::textos::subs_exigidos(self.config_descargas.subs);
        let texto = match sin.as_slice() {
            [] => return,
            [uno] => t!("Ha llegado sin %{subs}: %{uno}", subs = subs, uno = uno),
            varios => t!(
                "Han llegado %{n} episodios sin %{subs}: %{primero}…",
                subs = subs,
                n = varios.len(),
                primero = varios[0]
            ),
        };
        self.noticia(texto.into(), true);
    }

    /// Con el título del anime elegido (None: se han ignorado).
    pub(super) fn vinculado(
        &mut self,
        titulo: Option<String>,
        r: Result<Option<ResultadoVincular>, String>,
    ) {
        let r = match r {
            Ok(r) => r,
            Err(e) => return self.avisar_error(t!("No se pudo vincular: %{e}", e = e).into()),
        };
        let mut texto = match (r.map(|r| r.cambiados), titulo) {
            // Un servidor de una versión anterior no dice cuántos.
            (None, _) => t!("Vinculado").into(),
            (Some(0), _) => t!("No ha cambiado nada: ya estaba así").into(),
            (Some(n), None) => plural!("Ignorado(s) %{n} archivo(s)", n = n),
            (Some(n), Some(titulo)) => plural!(
                "Vinculado(s) %{n} archivo(s) a «%{titulo}»",
                n = n,
                titulo = titulo
            ),
        };
        if let Some(n) = r.map(|r| r.aparte).filter(|&n| n > 0) {
            texto.push_str(&plural!(
                ". Y %{n} más está(n) vinculado(s) a otro anime: no se toca(n)",
                n = n
            ));
        }
        self.avisar(texto);
        self.refrescar_biblioteca();
    }

    fn buscar_en_anilist(&mut self, v: &mut Vinculo) {
        v.buscar_en = None;
        let texto = v.consulta.trim().to_string();
        if texto.is_empty() {
            v.remotos.clear();
            v.buscando = false;
            return;
        }
        self.busquedas += 1;
        v.peticion = self.busquedas;
        v.buscando = true;
        // Búsqueda anónima: no necesita sesión y funciona aunque el token haya caducado.
        let (n, cliente, tx) = (v.peticion, Cliente::new(None), self.tx.clone());
        tokio::spawn(async move {
            let r = cliente.buscar(&texto, 10).await.map_err(|e| e.to_string());
            let _ = tx.send(Mensaje::Resultados(n, r));
        });
    }

    pub(super) fn resultados_recibidos(
        &mut self,
        n: u64,
        r: Result<Vec<ResultadoBusqueda>, String>,
    ) {
        // Solo si el diálogo sigue abierto y es la respuesta de la última búsqueda.
        if !matches!(&self.modo, Modo::Vincular(v) if v.peticion == n) {
            return;
        }
        self.con_vinculo(|app, v| {
            v.buscando = false;
            match r {
                Ok(rs) => {
                    v.remotos = rs;
                    v.error = None;
                }
                Err(e) => v.error = Some(e),
            }
            app.reconstruir_candidatos(v);
        });
    }

    /// Ejecuta `f` con el diálogo de vincular abierto (sacándolo de `modo` mientras tanto).
    fn con_vinculo(&mut self, f: impl FnOnce(&mut Self, &mut Vinculo)) {
        let Modo::Vincular(mut v) = std::mem::replace(&mut self.modo, Modo::Normal) else {
            return;
        };
        f(self, &mut v);
        self.modo = Modo::Vincular(v);
    }

    pub(super) fn tick_vincular(&mut self, ahora: Instant) {
        if matches!(&self.modo, Modo::Vincular(v) if v.buscar_en.is_some_and(|t| t <= ahora)) {
            self.con_vinculo(Self::buscar_en_anilist);
        }
        let ficha = match &mut self.modo {
            Modo::Vincular(v) => match v.ficha_en {
                Some((id, t)) if t <= ahora => {
                    v.ficha_en = None;
                    Some(id)
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(id) = ficha {
            self.pedir_ficha(id);
        }
    }

    /// Programa la carga de la vista previa del candidato seleccionado.
    fn previsualizar_candidato(v: &mut Vinculo) {
        v.ficha_en = v
            .elegido()
            .and_then(|c| c.media_id)
            .map(|id| (id, Instant::now() + ESPERA_FICHA));
    }

    /// Abre el archivo en mpv para ver de qué anime es (sin marcar nada como visto).
    fn ver_archivo(&mut self, archivo: &Archivo) {
        self.reproducir(archivo, 0, 0, archivo.nombre());
    }

    /// Candidatos: coincidencias en tu lista, luego resultados de AniList y por último «ignorar»,
    /// que solo se elige a propósito: nunca está elegido de antemano.
    fn reconstruir_candidatos(&self, v: &mut Vinculo) {
        let elegido = v.elegido().map(|c| c.media_id);
        let mut c: Vec<Candidato> = Vec::new();
        let consulta = v.consulta.trim();
        if !consulta.is_empty() {
            for e in entradas::buscar(&self.mi_lista.entradas, consulta)
                .into_iter()
                .take(6)
            {
                let m = &e.media;
                let mut datos = datos_del_candidato(m.formato.as_deref(), m.año, m.episodios);
                datos.push(e.estado.nombre().into());
                c.push(Candidato {
                    en_lista: true,
                    ..Candidato::new(&m.titulo, m.id, m.episodios, &datos)
                });
            }
        }
        for r in &v.remotos {
            if c.iter().any(|x| x.media_id == Some(r.id)) {
                continue;
            }
            let datos = datos_del_candidato(r.format.as_deref(), r.season_year, r.episodes);
            c.push(Candidato {
                en_lista: self.entrada(r.id).is_some(),
                ..Candidato::new(&r.titulo, r.id, r.episodes, &datos)
            });
        }
        c.push(Candidato {
            media_id: None,
            titulo: t!("Ignorar (no es un episodio: opening, extra…)").into(),
            preferido: String::new(),
            detalle: String::new(),
            en_lista: false,
            episodios: None,
        });
        let pos = elegido
            .and_then(|id| c.iter().position(|x| x.media_id == id))
            .or_else(|| c.iter().position(|x| x.media_id.is_some()));
        v.candidatos = c;
        v.lista.select(pos);
        Self::previsualizar_candidato(v);
    }

    fn abrir_vincular(&mut self) {
        if !self.hay_servidor() {
            return;
        }
        let Some(archivo) = self.archivo_seleccionado().cloned() else {
            return;
        };
        let consulta = archivo.analisis.busqueda();
        let episodio = archivo
            .episodio
            .or(archivo.analisis.episodio)
            .map(|e| e.to_string())
            .unwrap_or_default();
        let clave = archivo.analisis.clave();
        let se_llama_igual = |a: &&Archivo| !clave.is_empty() && a.analisis.clave() == clave;
        let iguales = self.archivos.iter().filter(se_llama_igual);
        let iguales = iguales.map(|a| a.ruta.clone()).collect();
        let mut v = Box::new(Vinculo {
            archivo,
            iguales,
            paso: PasoVinculo::Buscar,
            consulta: Campo::con_valor(consulta),
            candidatos: Vec::new(),
            lista: ListState::default(),
            buscando: false,
            error: None,
            alcance: ListState::default().with_selected(Some(0)),
            episodio: Campo::con_valor(episodio),
            remotos: Vec::new(),
            peticion: 0,
            buscar_en: None,
            ficha_en: None,
        });
        self.reconstruir_candidatos(&mut v);
        self.buscar_en_anilist(&mut v);
        self.modo = Modo::Vincular(v);
    }

    fn confirmar_vincular(&mut self, v: &Vinculo) {
        let Some(c) = v.elegido() else { return };
        let peticion = Vincular {
            ruta: v.archivo.ruta.clone(),
            alcance: v.alcance_elegido(),
            media_id: c.media_id,
            titulo_anime: c.media_id.map(|_| c.preferido.clone()),
            desfase: v.desfase(),
        };
        let titulo = c.media_id.map(|_| c.titulo.clone());
        self.al_servidor(
            move |s| async move { s.vincular(&peticion).await },
            |r| Mensaje::Vinculado(titulo, r),
        );
    }

    // ---------- teclado ----------

    pub(super) fn accion_biblioteca(&mut self, a: Accion) {
        match a {
            Accion::Siguiente => self.pasar_de_pestaña(1),
            Accion::Anterior => self.pasar_de_pestaña(-1),
            Accion::Vincular => self.abrir_vincular(),
            Accion::AbrirFicha => {
                if let Some(id) = self.media_o_aviso() {
                    self.abrir_ficha(id);
                }
            }
            Accion::Reproducir => self.reproducir_seleccionado(),
            Accion::Marcar => self.alternar_marca(),
            Accion::MarcarTodos => self.alternar_marca_todos(),
            Accion::Borrar => self.borrar_seleccion_biblioteca(),
            Accion::Organizar => self.pedir_plan_organizar(),
            Accion::Recargar => self.refrescar_biblioteca(),
            _ => {}
        }
    }

    /// El archivo elegido, no el siguiente por ver de su anime. Si no se sabe qué episodio es,
    /// se abre sin más: no hay nada que marcar como visto.
    fn reproducir_seleccionado(&mut self) {
        let Some(a) = self.archivo_seleccionado().cloned() else {
            return;
        };
        match (a.media_id, a.episodio) {
            (Some(id), Some(ep)) => self.reproducir(&a, id, ep, &self.titulo_visible(id)),
            _ => self.ver_archivo(&a),
        }
    }

    pub(super) fn tecla_vincular(&mut self, t: KeyEvent, mut v: Box<Vinculo>) {
        // En los dos pasos: abrir el candidato en AniList (Ctrl+A) y el archivo en el reproductor (Ctrl+P).
        // El resto de combinaciones con Ctrl (Ctrl+W, Ctrl+U…) editan la búsqueda.
        match self.teclado.accion(Contexto::Vincular, &t) {
            Some(Accion::AbrirAnilist) => {
                if let Some(id) = v.elegido().and_then(|c| c.media_id) {
                    self.abrir_en_anilist(id);
                }
                self.modo = Modo::Vincular(v);
                return;
            }
            Some(Accion::VerArchivo) => {
                let archivo = v.archivo.clone();
                self.ver_archivo(&archivo);
                self.modo = Modo::Vincular(v);
                return;
            }
            _ => {}
        }
        let confirmar = self.teclado.accion(Contexto::Escribiendo, &t) == Some(Accion::Confirmar);
        match v.paso {
            PasoVinculo::Buscar => match t.code {
                KeyCode::Esc => return,
                _ if confirmar => {
                    if v.elegido().is_some() {
                        v.paso = PasoVinculo::Alcance;
                    }
                }
                _ if let Some(d) = self.teclado.desplazamiento_escribiendo(&t) => {
                    let n = v.candidatos.len();
                    mover_lista(&mut v.lista, n, d);
                    Self::previsualizar_candidato(&mut v);
                }
                _ => {
                    if v.consulta.tecla(&t, &self.teclado) == Edicion::Cambiado {
                        v.buscar_en = Some(Instant::now() + ESPERA_BUSQUEDA);
                        v.lista.select(None);
                        self.reconstruir_candidatos(&mut v);
                    }
                }
            },
            PasoVinculo::Alcance => match t.code {
                KeyCode::Esc => v.paso = PasoVinculo::Buscar,
                _ if confirmar => {
                    self.confirmar_vincular(&v);
                    return;
                }
                _ if let Some(d) = self.teclado.desplazamiento(&t) => {
                    let n = v.alcances().len();
                    mover_lista(&mut v.alcance, n, d);
                }
                _ => {
                    v.episodio
                        .tecla_de(&t, &self.teclado, 4, |c| c.is_ascii_digit());
                }
            },
        }
        self.modo = Modo::Vincular(v);
    }
}

/// Prueba de extremo a extremo contra un aw-servidor real y mpv (sin ventana).
/// `AW_PRUEBA_URL=http://127.0.0.1:18081 AW_PRUEBA_TOKEN=… cargo test -p aw -- --ignored`
#[cfg(test)]
mod integracion {
    use super::super::pruebas::{entrada, pantalla, pulsar, sesion};
    use super::*;
    use crate::config::ConfigServidor;
    use tokio::sync::mpsc::UnboundedReceiver;

    async fn siguiente(rx: &mut UnboundedReceiver<Mensaje>) -> Mensaje {
        tokio::time::timeout(Duration::from_secs(30), rx.recv())
            .await
            .expect("tiempo agotado esperando un mensaje")
            .unwrap()
    }

    #[tokio::test]
    #[ignore]
    async fn flujo_completo() {
        let url = std::env::var("AW_PRUEBA_URL").expect("falta AW_PRUEBA_URL");
        let token = std::env::var("AW_PRUEBA_TOKEN").expect("falta AW_PRUEBA_TOKEN");
        let mut config = Config {
            servidor: Some(ConfigServidor { url, token }),
            ..Default::default()
        };
        config.reproductor.argumentos = vec!["--vo=null".into(), "--ao=null".into()];
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(sesion(), config, tx, Picker::halfblocks());
        let mut frieren = entrada(154587, "Sousou no Frieren");
        frieren.progreso = 2;
        frieren.media.episodios = Some(28);
        frieren.media.formato = Some("TV".into());
        frieren.media.emision = Some("FINISHED".into());
        app.mi_lista.entradas = vec![frieren];
        app.lista.tabla.select(Some(0));

        // 1. Biblioteca
        app.refrescar_biblioteca();
        let m = siguiente(&mut rx).await;
        app.recibir(m);
        assert!(matches!(app.estado_servidor, EstadoServidor::Conectado));
        assert_eq!(app.texto_descargados(154587).as_deref(), Some("1-3"));
        assert!(app.siguiente_descargado(&app.mi_lista.entradas[0].clone()));

        // 2. Reproducir el ep 3 con mpv: al pasar el 85 % se marca como visto.
        app.reproducir_siguiente();
        assert_eq!(app.reproduciendo, Some((154587, 3)));
        loop {
            match siguiente(&mut rx).await {
                m @ Mensaje::Reproductor {
                    evento: reproductor::Evento::Cerrado,
                    ..
                } => {
                    app.recibir(m);
                    break;
                }
                Mensaje::Reproductor {
                    evento: reproductor::Evento::Error(e),
                    ..
                } => panic!("{e}"),
                m => app.recibir(m),
            }
        }
        assert_eq!(app.mi_lista.entradas[0].progreso, 3);
        assert_eq!(app.reproduciendo, None);
        assert!(
            app.sin_guardar(154587),
            "el cambio debe quedar pendiente de enviar"
        );

        // 3. Vincular un archivo sin identificar marcándolo como ignorado.
        app.seccion = Seccion::Biblioteca;
        let antes = app.cuenta_biblioteca(PestañaBiblioteca::SinIdentificar);
        assert!(antes > 0, "debe haber algo sin identificar");
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(app.modo, Modo::Vincular(_)));
        let m = siguiente(&mut rx).await; // resultados de AniList
        app.recibir(m);
        if let Modo::Vincular(v) = &app.modo {
            assert!(v.candidatos.last().unwrap().media_id.is_none());
        }
        let dibujar = |app: &mut App| println!("{}", pantalla(app, 120, 30));
        // Corregir la búsqueda a mano, como haría el usuario.
        for _ in 0..40 {
            pulsar(&mut app, KeyCode::Backspace);
        }
        for c in "dandadan".chars() {
            pulsar(&mut app, KeyCode::Char(c));
        }
        tokio::time::sleep(ESPERA_BUSQUEDA + Duration::from_millis(100)).await;
        app.tick();
        // Puede llegar antes la respuesta (ya obsoleta) de la primera búsqueda: esperar a que
        // no quede ninguna búsqueda en curso.
        while matches!(&app.modo, Modo::Vincular(v) if v.buscando) {
            let m = siguiente(&mut rx).await;
            app.recibir(m);
        }
        if let Modo::Vincular(v) = &app.modo {
            assert!(
                v.candidatos.len() > 1,
                "debería haber resultados de AniList"
            );
        }
        dibujar(&mut app);
        // Bajar hasta «Ignorar», que siempre es la última opción.
        for _ in 0..20 {
            pulsar(&mut app, KeyCode::Down);
        }
        pulsar(&mut app, KeyCode::Enter); // → alcance
        dibujar(&mut app);
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Down); // «Solo este archivo»
        pulsar(&mut app, KeyCode::Enter); // vincular
        assert!(matches!(app.modo, Modo::Normal));
        let m = siguiente(&mut rx).await; // Vinculado
        app.recibir(m);
        let m = siguiente(&mut rx).await; // Biblioteca recargada
        app.recibir(m);
        assert_eq!(
            app.cuenta_biblioteca(PestañaBiblioteca::SinIdentificar),
            antes - 1
        );

        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        println!("{}", pantalla(&mut app, 120, 24));
    }
}

#[cfg(test)]
mod tests {
    use super::super::pruebas::{
        app_con, app_con_servidor, archivo, archivo_de, biblioteca, config_con_servidor, escribir,
        pantalla, pulsar,
    };
    use super::*;

    #[test]
    fn avisa_una_vez_si_queda_poco_espacio() {
        use aw_comun::api::Espacio;
        let gb = 1u64 << 30;
        let mut app = app_con_servidor();
        let con = |libre: u64| Biblioteca {
            espacio: Some(Espacio {
                libre,
                total: 1000 * gb,
            }),
            ..biblioteca(vec![archivo_de("Serie/04.mkv", 7, 4)])
        };
        app.recibir(Mensaje::Biblioteca(Ok(con(100 * gb))));
        assert!(app.aviso.is_none());
        assert!(!app.espacio_bajo());
        app.recibir(Mensaje::Biblioteca(Ok(con(5 * gb))));
        let aviso = app.aviso.take().expect("sin aviso");
        assert!(
            aviso.error && aviso.texto.contains("5.0 GB"),
            "{}",
            aviso.texto
        );
        // No se repite en cada recarga…
        app.recibir(Mensaje::Biblioteca(Ok(con(4 * gb))));
        assert!(app.aviso.is_none());
        // …y se ve en la Biblioteca.
        app.seccion = Seccion::Biblioteca;
        let p = pantalla(&mut app, 120, 20);
        assert!(p.contains("4.0 GB libres de 1000.0 GB"), "{p}");
        // Sin sitio, lo que quepa sin tapar el título.
        app.biblioteca.pestaña = PestañaBiblioteca::SinIdentificar;
        let mut titulo = |ancho| {
            let p = pantalla(&mut app, ancho, 20);
            let marco = p.lines().find(|l| l.contains('╭')).unwrap();
            marco.trim_matches(['"', '╭', '─', '╮']).trim().to_string()
        };
        assert_eq!(titulo(40), "Sin identificar ────── 4.0 GB libres");
        assert_eq!(titulo(30), "Sin identificar");
        // Si se libera espacio y vuelve a bajar, se avisa otra vez.
        app.recibir(Mensaje::Biblioteca(Ok(con(50 * gb))));
        app.recibir(Mensaje::Biblioteca(Ok(con(3 * gb))));
        assert!(app.aviso.is_some());
    }

    #[test]
    fn avisa_si_llega_un_episodio_sin_castellano() {
        use aw_comun::subs::{Comprobacion, Subs};
        let mut app = app_con_servidor();
        let en = |carpeta: &str, subs: Option<Subs>| {
            con_archivos(vec![Archivo {
                modificado: aw_comun::ahora(),
                subs: subs.map(|s| Comprobacion {
                    subs: s,
                    confirmado: true,
                    detalle: vec![],
                    cabecera: false,
                    ingles: Default::default(),
                }),
                ..archivo_de(&format!("{carpeta}/04.mkv"), 7, 4)
            }])
        };
        // Primera carga: aún sin analizar.
        app.recibir(en("Serie", None));
        assert!(app.aviso.is_none());
        // El servidor termina de analizarlo: solo tiene latino → aviso.
        app.recibir(en("Serie", Some(Subs::Latino)));
        let aviso = app.aviso.as_ref().expect("debería avisar");
        assert!(
            aviso.error && aviso.texto.contains("solo latino"),
            "{}",
            aviso.texto
        );
        // No se repite en la siguiente recarga, ni al organizar (es el mismo archivo).
        app.aviso = None;
        app.recibir(en("Serie", Some(Subs::Latino)));
        assert!(app.aviso.is_none());
        app.recibir(en("Otra carpeta", Some(Subs::Latino)));
        assert!(app.aviso.is_none());
    }

    /// Llega la biblioteca del servidor.
    fn con_archivos(archivos: Vec<Archivo>) -> Mensaje {
        Mensaje::Biblioteca(Ok(biblioteca(archivos)))
    }

    #[tokio::test]
    async fn si_se_pide_con_una_en_camino_se_vuelve_a_pedir() {
        let mut app = app_con_servidor();
        app.refrescar_biblioteca();
        assert!(app.cargando_biblioteca);
        // Que toque recargarla mientras llega no cuenta.
        app.proxima_biblioteca = Instant::now();
        app.tick();
        app.recibir(con_archivos(vec![]));
        assert!(!app.cargando_biblioteca);
        // Vincular algo sí: la que está en camino puede no saberlo.
        app.refrescar_biblioteca();
        app.vinculado(None, Ok(None));
        app.recibir(con_archivos(vec![]));
        assert!(app.cargando_biblioteca);
        app.recibir(con_archivos(vec![]));
        assert!(!app.cargando_biblioteca);
    }

    #[test]
    fn si_se_pierde_el_servidor_se_dice_una_vez() {
        let mut app = app_con_servidor();
        app.recibir(con_archivos(vec![archivo_de("Serie/04.mkv", 7, 4)]));
        let caido = || Mensaje::Biblioteca(Err("el servidor no responde".into()));
        app.recibir(caido());
        assert_eq!(app.aviso.take().unwrap().texto, "El servidor no responde");
        assert!(pantalla(&mut app, 100, 20).contains("● servidor sin conexión"));
        // Se vuelve a intentar solo, cada vez más tarde y sin repetirlo.
        let mut antes = app.espera_servidor;
        for _ in 0..5 {
            app.recibir(caido());
            assert!(app.aviso.is_none());
            assert!(app.espera_servidor >= antes);
            antes = app.espera_servidor;
        }
        assert_eq!(app.espera_servidor, ESPERA_SERVIDOR_MAXIMA);
        // Cuando vuelve, como al principio.
        app.recibir(con_archivos(vec![]));
        assert_eq!(app.espera_servidor, ESPERA_SERVIDOR);
        app.recibir(caido());
        assert!(app.aviso.is_some());
    }

    #[tokio::test]
    async fn ignorar_solo_se_elige_a_proposito() {
        let mut app = app_con(config_con_servidor());
        app.mi_lista.entradas = vec![pruebas::entrada(7, "Rara")];
        app.archivos = vec![archivo("[A] Desconocida - 01.mkv")];
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.tabla.select(Some(0));
        let elegido = |app: &App| match &app.modo {
            Modo::Vincular(v) => v.elegido().map(|c| c.media_id),
            _ => panic!("debería seguir la ventana"),
        };
        let llegan = |app: &mut App, ids: &[u64]| {
            let r = |&id: &u64| ResultadoBusqueda {
                id,
                titulo: pruebas::entrada(id, "Otra").media.titulo,
                synonyms: vec![],
                format: None,
                episodes: Some(1),
                season_year: None,
                status: None,
                nota_media: None,
            };
            app.recibir(Mensaje::Resultados(
                app.busquedas,
                Ok(ids.iter().map(r).collect()),
            ));
        };
        pulsar(&mut app, KeyCode::Enter);
        // Aún no hay nada que elegir: Intro no hace nada.
        assert_eq!(elegido(&app), None);
        assert!(pantalla(&mut app, 100, 24).contains("Buscando…"));
        pulsar(&mut app, KeyCode::Enter);
        assert!(matches!(&app.modo, Modo::Vincular(v) if v.paso == PasoVinculo::Buscar));
        llegan(&mut app, &[]);
        assert_eq!(elegido(&app), None);
        assert!(pantalla(&mut app, 100, 24).contains("Sin resultados."));
        // Los que lleguen después no cambian el que ya has elegido.
        llegan(&mut app, &[20, 21]);
        assert_eq!(elegido(&app), Some(Some(20)));
        pulsar(&mut app, KeyCode::Down);
        llegan(&mut app, &[22, 21]);
        assert_eq!(elegido(&app), Some(Some(21)));
        // Con otro texto se empieza de nuevo, por lo de tu lista.
        escribir(&mut app, "rara");
        assert_eq!(elegido(&app), Some(Some(7)));
        // Y a propósito, sí: es el último.
        for _ in 0..5 {
            pulsar(&mut app, KeyCode::Down);
        }
        assert_eq!(elegido(&app), Some(None));
    }

    #[tokio::test]
    async fn avisa_si_los_episodios_no_caben_en_el_anime() {
        let mut app = app_con(config_con_servidor());
        let mut ova = pruebas::entrada(7, "Serie Zoku OVA");
        ova.media.episodios = Some(1);
        ova.media.formato = Some("OVA".into());
        ova.media.año = Some(2016);
        app.mi_lista.entradas = vec![ova, pruebas::entrada(8, "Larga")];
        let mut archivos: Vec<Archivo> = (1..=4)
            .map(|ep| archivo(&format!("Zoku/[A] Serie Zoku - 0{ep}.mkv")))
            .collect();
        archivos.push(archivo("Zoku/[A] Serie Zoku S2 OVA.mkv"));
        app.archivos = archivos;
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        app.biblioteca.tabla.select(Some(0));
        pulsar(&mut app, KeyCode::Enter);
        // Se ve qué es cada uno, aunque sea de tu lista.
        assert!(pantalla(&mut app, 160, 30).contains("OVA · 2016 · 1 ep · Viendo"));
        // Este cabe, pero no los demás que se llaman igual.
        pulsar(&mut app, KeyCode::Enter);
        let aviso = "⚠ Solo tiene 1 episodio, y 3 archivos pasan de ahí.";
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains(aviso), "{p}");
        // Los de la carpeta, tampoco; él solo, sí.
        pulsar(&mut app, KeyCode::Down);
        assert!(pantalla(&mut app, 160, 30).contains(aviso));
        pulsar(&mut app, KeyCode::Down);
        let p = pantalla(&mut app, 160, 30);
        assert!(
            !p.contains("Solo tiene") && p.contains("Cámbialo si"),
            "{p}"
        );
        // Con el número cambiado cuenta lo que quedaría.
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Up);
        pulsar(&mut app, KeyCode::Backspace);
        pulsar(&mut app, KeyCode::Char('9'));
        assert!(pantalla(&mut app, 160, 30).contains("y 4 archivos pasan de ahí"));
        // Si tiene secuela, el servidor los pasa a ella.
        let ficha = serde_json::from_value(serde_json::json!({
            "id": 7, "title": { "userPreferred": "Serie Zoku OVA" },
            "startDate": {}, "endDate": {}, "studios": { "nodes": [] }, "siteUrl": "",
            "coverImage": {}, "relations": { "edges": [{ "relationType": "SEQUEL", "node": {
                "id": 9, "type": "ANIME", "title": { "userPreferred": "Serie Kan" } } }] },
        }));
        app.fichas.insert(7, Carga::Lista(ficha.unwrap()));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("contarán como de «Serie Kan»"), "{p}");
    }

    #[test]
    fn un_episodio_que_no_cabe_se_ve_en_su_fila() {
        let mut app = app_con(config_con_servidor());
        let mut e = pruebas::entrada(7, "Corta");
        e.media.episodios = Some(12);
        app.mi_lista.entradas = vec![e];
        let de = |nombre: &str, ep: u32| Archivo {
            media_id: Some(7),
            episodio: Some(ep),
            ..archivo(nombre)
        };
        // De los que no están en tu lista, los dice el servidor.
        let ajeno = Archivo {
            media_id: Some(9),
            titulo_anime: Some("Una OVA".into()),
            ..archivo("[B] Otra - 05.mkv")
        };
        app.recibir(Mensaje::Biblioteca(Ok(Biblioteca {
            totales: HashMap::from([(9, 1), (7, 100)]),
            ..biblioteca(vec![
                de("[A] Corta - 75.mkv", 63),
                de("[A] Corta - 12.mkv", 12),
                ajeno,
            ])
        })));
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        for (fila, detalle) in [
            "episodio 75 en el nombre, 63 en AniList, pero el anime solo tiene 12 · grupo A",
            "«Corta» · episodio 12 · grupo A",
            "episodio 5, pero el anime solo tiene 1 · grupo B",
        ]
        .into_iter()
        .enumerate()
        {
            app.biblioteca.tabla.select(Some(fila));
            let p = pantalla(&mut app, 160, 20);
            assert!(p.contains(detalle), "falta «{detalle}»:\n{p}");
        }
    }

    #[test]
    fn se_abre_por_todos_si_no_queda_nada_por_identificar() {
        let todo = || vec![archivo_de("Serie/01.mkv", 7, 1)];
        let con_uno = || [todo(), vec![archivo("[A] Rara - 01.mkv")]].concat();
        let app_en_la_biblioteca = || {
            let mut app = app_con(config_con_servidor());
            pulsar(&mut app, KeyCode::F(2));
            app
        };
        // Al abrir aw en ella se decide en cuanto se sabe lo que hay…
        let mut app = app_en_la_biblioteca();
        app.recibir(con_archivos(todo()));
        assert_eq!(app.biblioteca.pestaña, PestañaBiblioteca::Todos);
        assert!(app.archivo_seleccionado().is_some());
        // …y, ya dentro, no se cambia sola.
        let mut app = app_en_la_biblioteca();
        app.recibir(con_archivos(con_uno()));
        assert_eq!(app.biblioteca.pestaña, PestañaBiblioteca::SinIdentificar);
        app.recibir(con_archivos(todo()));
        assert_eq!(app.biblioteca.pestaña, PestañaBiblioteca::SinIdentificar);
        // Al volver a entrar, sí.
        pulsar(&mut app, KeyCode::F(1));
        pulsar(&mut app, KeyCode::F(2));
        assert_eq!(app.biblioteca.pestaña, PestañaBiblioteca::Todos);
    }

    /// Se ve a cuántos archivos se va a aplicar y, después, qué ha cambiado.
    #[tokio::test]
    async fn se_dice_a_cuantos_se_vincula() {
        let mut app = app_con(config_con_servidor());
        let mut segunda = pruebas::entrada(7, "Serie 2");
        segunda.media.episodios = Some(12);
        app.mi_lista.entradas = vec![segunda];
        let serie = (1..=24).map(|n| archivo(&format!("Serie/[A] Serie - {n:02}.mkv")));
        app.archivos = serie
            .chain([archivo("Serie/[A] Serie - NCED 2.mkv")])
            .collect();
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        // El 13.
        app.biblioteca.tabla.select(Some(12));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('2'));
        pulsar(&mut app, KeyCode::Enter);
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("24 archivos, y los que lleguen después"), "{p}");
        assert!(p.contains("25 archivos: «Serie» y sus subcarpetas"), "{p}");
        assert!(p.contains("y 12 archivos pasan de ahí"), "{p}");
        // Si es el episodio 1, los doce de antes son de otro anime.
        pulsar(&mut app, KeyCode::Char('1'));
        let p = pantalla(&mut app, 160, 30);
        assert!(p.contains("12 archivos, y los que lleguen después"), "{p}");
        assert!(p.contains("13 archivos: «Serie» y sus subcarpetas"), "{p}");
        assert!(!p.contains("pasan de ahí"), "{p}");

        let mut aviso = |titulo: Option<&str>, r: Option<(usize, usize)>| {
            let r = r.map(|(cambiados, aparte)| ResultadoVincular { cambiados, aparte });
            app.recibir(Mensaje::Vinculado(titulo.map(Into::into), Ok(r)));
            app.aviso.take().unwrap().texto
        };
        assert_eq!(
            aviso(Some("Serie 2"), Some((12, 0))),
            "Vinculados 12 archivos a «Serie 2»"
        );
        assert_eq!(aviso(None, Some((1, 0))), "Ignorado 1 archivo");
        let algunos =
            "Vinculado 1 archivo a «Serie 2». Y 3 más están vinculados a otro anime: no se tocan";
        assert_eq!(aviso(Some("Serie 2"), Some((1, 3))), algunos);
        assert_eq!(
            aviso(Some("Serie 2"), Some((0, 0))),
            "No ha cambiado nada: ya estaba así"
        );
        assert_eq!(aviso(Some("Serie 2"), None), "Vinculado");
    }

    #[tokio::test]
    async fn un_archivo_suelto_no_ofrece_vincular_su_carpeta() {
        let mut app = app_con(config_con_servidor());
        app.archivos = vec![
            archivo("Serie/[A] Uno - 01.mkv"),
            archivo("[B] Dos - 01.mkv"),
            archivo("Serie/S02E01.mkv"),
        ];
        app.seccion = Seccion::Biblioteca;
        let mut alcances = |fila| {
            app.biblioteca.tabla.select(Some(fila));
            pulsar(&mut app, KeyCode::Enter);
            let Modo::Vincular(v) = &app.modo else {
                panic!()
            };
            let alcances = v.alcances();
            pulsar(&mut app, KeyCode::Esc);
            alcances
        };
        assert_eq!(alcances(0), Alcance::TODOS);
        // Su carpeta es la biblioteca entera.
        assert_eq!(alcances(1), [Alcance::Titulo, Alcance::Archivo]);
        // Su nombre no dice el título.
        assert_eq!(alcances(2), [Alcance::Carpeta, Alcance::Archivo]);
    }

    #[test]
    fn dialogo_de_organizar() {
        use aw_comun::api::{Movimiento, PlanOrganizar};
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        let mov = |d: &str, h: &str| Movimiento {
            desde: d.into(),
            hasta: h.into(),
        };
        app.recibir(Mensaje::PlanOrganizar(Ok(PlanOrganizar {
            movimientos: vec![
                mov("a/01.mkv", "Sousou no Frieren/01.mkv"),
                mov("b/02.mkv", "Sousou no Frieren/02.mkv"),
                mov("03.mkv", "Dandadan/03.mkv"),
            ],
            omitidos: vec![("c/04.mkv".into(), aw_comun::api::Motivo::Descargando)],
            torrents: 1,
        })));
        let pantalla = pantalla(&mut app, 110, 34);
        for texto in [
            "Se moverán 3 archivos a 2 carpetas",
            "Sousou no Frieren/  (2)",
            "Dandadan/  (1)",
            "qBittorrent",
            "04.mkv: se está descargando",
        ] {
            assert!(pantalla.contains(texto), "falta «{texto}»:\n{pantalla}");
        }
        // Cualquier tecla que no sea «s» cancela sin pedir nada al servidor.
        pulsar(&mut app, KeyCode::Esc);
        assert!(matches!(app.modo, Modo::Normal));
        assert!(
            app.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("No se ha movido"))
        );
    }
    #[test]
    fn marcar_y_borrar_en_la_biblioteca() {
        let mut app = app_con_servidor();
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        app.biblioteca.tabla.select(Some(0));
        // Sin marcas, «d» borra el seleccionado.
        pulsar(&mut app, KeyCode::Char('d'));
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv"]);
        pulsar(&mut app, KeyCode::Esc);

        // Espacio marca sin moverse, como en los episodios; «d» borra los marcados.
        pulsar(&mut app, KeyCode::Char(' '));
        assert_eq!(app.biblioteca.tabla.selected(), Some(0));
        pulsar(&mut app, KeyCode::Down);
        pulsar(&mut app, KeyCode::Char(' '));
        assert_eq!(app.biblioteca.marcados.len(), 2);
        pulsar(&mut app, KeyCode::Delete);
        let Modo::Confirmar(c) = &app.modo else {
            panic!()
        };
        assert_eq!(c.rutas, ["Serie/01.mkv", "Serie/02.mkv"]);
        pulsar(&mut app, KeyCode::Char('n'));

        // «*» al buscar marca todos los que se ven; otra vez, los desmarca.
        app.biblioteca.marcados.clear();
        app.biblioteca.consulta = Campo::new("otra");
        pulsar(&mut app, KeyCode::Char('*'));
        assert_eq!(app.biblioteca.marcados.len(), 1);
        pulsar(&mut app, KeyCode::Char('*'));
        assert!(app.biblioteca.marcados.is_empty());
    }
    #[test]
    fn buscar_en_la_biblioteca() {
        let mut app = app_con(config_con_servidor());
        let archivo = |ruta: &str, media_id: Option<u64>| Archivo {
            media_id,
            titulo_anime: media_id.map(|_| "Beta (anime)".into()),
            ..archivo(ruta)
        };
        app.archivos = vec![
            archivo(
                "Re/[A] ReːZero kara Hajimeru Isekai Seikatsu - 01.mkv",
                None,
            ),
            archivo("Otra/[A] Algo Distinto - 01.mkv", None),
            archivo("[B] Nombre Raro - 03.mkv", Some(2)),
        ];
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        assert_eq!(app.archivos_visibles().len(), 3);

        // «/» y escribir: busca solo en la biblioteca, no en la lista.
        pulsar(&mut app, KeyCode::Char('/'));
        escribir(&mut app, "re zero");
        assert_eq!(app.biblioteca.consulta, "re zero");
        assert!(app.lista.consulta.is_empty());
        // Tolera la puntuación: «re zero» encuentra «ReːZero».
        assert_eq!(app.archivos_visibles(), [0]);
        pulsar(&mut app, KeyCode::Enter);

        // Por el título del anime vinculado (no aparece en el nombre del archivo).
        app.biblioteca.consulta = Campo::new("beta");
        assert_eq!(app.archivos_visibles(), [2]);
        // Por la carpeta.
        app.biblioteca.consulta = Campo::new("otra/");
        assert_eq!(app.archivos_visibles(), [1]);

        // Esc quita la búsqueda.
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.biblioteca.consulta.is_empty());
        assert!(!app.saliendo());
    }

    #[test]
    fn ordenar_por_fecha() {
        let mut app = app_con(config_con_servidor());
        app.seccion = Seccion::Biblioteca;
        app.biblioteca.pestaña = PestañaBiblioteca::Todos;
        let a = |ruta: &str, t: i64| Archivo {
            modificado: t,
            ..archivo(ruta)
        };
        app.archivos = vec![a("a.mkv", 300), a("b.mkv", 100), a("c.mkv", 200)];
        app.biblioteca.tabla.select(Some(1));
        let rutas = |app: &App| -> Vec<String> {
            app.archivos_visibles()
                .iter()
                .map(|&i| app.archivos[i].ruta.clone())
                .collect()
        };
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Char('2'));
        assert_eq!(rutas(&app), ["a.mkv", "c.mkv", "b.mkv"]);
        // La selección sigue en el mismo archivo.
        assert_eq!(app.archivo_seleccionado().unwrap().ruta, "b.mkv");
        assert!(pantalla(&mut app, 140, 20).contains("orden: fecha"));
        pulsar(&mut app, KeyCode::Char('o'));
        pulsar(&mut app, KeyCode::Char('1'));
        assert_eq!(rutas(&app), ["a.mkv", "b.mkv", "c.mkv"]);
    }
}
