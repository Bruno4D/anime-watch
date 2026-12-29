//! Campo de texto de una línea con cursor: el mismo para las búsquedas y para editar valores.
//!
//! Los que se abren con algo ya escrito lo traen seleccionado, como la barra de direcciones de
//! un navegador: escribir lo sustituye y mover el cursor lo suelta para corregirlo.
//!
//! Las teclas de edición son las del contexto `Campo` del [`Teclado`]: por defecto ←/→ (Ctrl:
//! por palabras), Inicio/Fin (también Ctrl+E), Retroceso/Supr, Ctrl+W o Ctrl+Retroceso borra la
//! palabra anterior, Ctrl+U hasta el principio y Ctrl+K hasta el final (en las búsquedas,
//! Ctrl+J/K mueven la lista antes de llegar aquí).

use std::ops::Range;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use super::teclado::{Accion, Contexto, Teclado};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Campo {
    texto: String,
    /// Posición del cursor en caracteres (no bytes).
    cursor: usize,
    /// Todo el texto está seleccionado: lo que se escriba lo sustituye.
    seleccionado: bool,
}

/// Qué ha hecho una tecla en el campo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edicion {
    /// Ha cambiado el texto.
    Cambiado,
    /// Solo se ha movido el cursor.
    Movido,
    /// La tecla no es de edición.
    Ignorada,
}

impl Campo {
    /// Campo con ese texto y el cursor al final.
    pub fn new(texto: impl Into<String>) -> Self {
        let texto = texto.into();
        let cursor = texto.chars().count();
        Self {
            texto,
            cursor,
            seleccionado: false,
        }
    }

    /// Lo mismo con el texto seleccionado, para abrir un campo que ya tiene un valor.
    pub fn con_valor(texto: impl Into<String>) -> Self {
        let mut c = Self::new(texto);
        c.seleccionar();
        c
    }

    /// Selecciona todo el texto (si hay): lo siguiente que se escriba lo sustituye.
    pub fn seleccionar(&mut self) {
        self.cursor = self.largo();
        self.seleccionado = !self.texto.is_empty();
    }

    /// Lo suelta y deja el cursor al final.
    pub fn soltar(&mut self) {
        self.cursor = self.largo();
        self.seleccionado = false;
    }

    /// ¿Está todo seleccionado? (Lo que se escriba ahora empieza de cero.)
    pub fn seleccionado(&self) -> bool {
        self.seleccionado
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn largo(&self) -> usize {
        self.texto.chars().count()
    }

    /// Byte donde empieza el carácter `i`.
    fn byte(&self, i: usize) -> usize {
        self.texto
            .char_indices()
            .nth(i)
            .map_or(self.texto.len(), |(b, _)| b)
    }

    fn borrar(&mut self, desde: usize, hasta: usize) -> Edicion {
        if desde >= hasta {
            return Edicion::Movido;
        }
        let (a, b) = (self.byte(desde), self.byte(hasta));
        self.texto.replace_range(a..b, "");
        self.cursor = desde;
        Edicion::Cambiado
    }

    /// Principio de la palabra anterior al cursor.
    fn palabra_atras(&self) -> usize {
        let cs: Vec<char> = self.texto.chars().collect();
        let mut i = self.cursor;
        while i > 0 && !cs[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && cs[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }

    /// Final de la palabra siguiente al cursor.
    fn palabra_adelante(&self) -> usize {
        let cs: Vec<char> = self.texto.chars().collect();
        let mut i = self.cursor;
        while i < cs.len() && !cs[i].is_alphanumeric() {
            i += 1;
        }
        while i < cs.len() && cs[i].is_alphanumeric() {
            i += 1;
        }
        i
    }

    fn mover(&mut self, a: usize) -> Edicion {
        self.cursor = a.min(self.largo());
        Edicion::Movido
    }

    pub fn tecla(&mut self, t: &KeyEvent, teclado: &Teclado) -> Edicion {
        self.tecla_de(t, teclado, usize::MAX, |_| true)
    }

    /// Lo mismo en un campo que solo admite esos caracteres (una nota, un episodio…) y hasta
    /// `maximo`.
    pub fn tecla_de(
        &mut self,
        t: &KeyEvent,
        teclado: &Teclado,
        maximo: usize,
        admite: impl Fn(char) -> bool,
    ) -> Edicion {
        let accion = teclado.accion(Contexto::Campo, t);
        let letra = match t.code {
            KeyCode::Char(c)
                if !t
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                Some(c).filter(|&c| admite(c))
            }
            _ => None,
        };
        // Lo que no es de edición no suelta lo seleccionado (p. ej. moverse por la lista).
        if accion.is_none() && letra.is_none() {
            return Edicion::Ignorada;
        }
        let todo = std::mem::take(&mut self.seleccionado);
        match (accion, letra) {
            (Some(a), _) => match a {
                Accion::BorrarPalabra
                | Accion::BorrarHastaInicio
                | Accion::BorrarHastaFinal
                | Accion::BorrarAtras
                | Accion::BorrarDelante
                    if todo =>
                {
                    self.borrar(0, self.largo())
                }
                Accion::BorrarPalabra => self.borrar(self.palabra_atras(), self.cursor),
                Accion::BorrarHastaInicio => self.borrar(0, self.cursor),
                Accion::BorrarHastaFinal => self.borrar(self.cursor, self.largo()),
                Accion::BorrarAtras => self.borrar(self.cursor.saturating_sub(1), self.cursor),
                Accion::BorrarDelante => {
                    self.borrar(self.cursor, (self.cursor + 1).min(self.largo()))
                }
                Accion::CursorIzquierda => self.mover(self.cursor.saturating_sub(1)),
                Accion::CursorDerecha => self.mover(self.cursor + 1),
                Accion::PalabraIzquierda => self.mover(self.palabra_atras()),
                Accion::PalabraDerecha => self.mover(self.palabra_adelante()),
                Accion::CursorInicio => self.mover(0),
                Accion::CursorFinal => self.mover(usize::MAX),
                _ => Edicion::Ignorada,
            },
            (None, Some(c)) => {
                if todo {
                    self.clear();
                }
                if self.largo() >= maximo {
                    return Edicion::Ignorada;
                }
                let b = self.byte(self.cursor);
                self.texto.insert(b, c);
                self.cursor += 1;
                Edicion::Cambiado
            }
            (None, None) => Edicion::Ignorada,
        }
    }

    /// El texto con el cursor dibujado (o sin él si no se está editando) en `ancho` columnas: si
    /// no cabe, lo que hay alrededor del cursor, con «…» por donde sigue. Seleccionado, en
    /// vídeo inverso.
    pub fn spans(&self, estilo: Style, cursor: Option<Style>, ancho: usize) -> Vec<Span<'static>> {
        let invertido = estilo.add_modifier(Modifier::REVERSED);
        let mut letras: Vec<char> = self.texto.chars().collect();
        let (n, i) = (letras.len(), self.cursor);
        let tramos = match cursor {
            None => vec![(0..n, estilo)],
            // Al final, una raya; en medio, el carácter en vídeo inverso.
            Some(raya) if i == n => {
                letras.push('▏');
                let texto = if self.seleccionado { invertido } else { estilo };
                vec![(0..n, texto), (n..n + 1, raya)]
            }
            Some(_) => vec![(0..i, estilo), (i..i + 1, invertido), (i + 1..n, estilo)],
        };
        let vista = ventana(&letras, if cursor.is_some() { i } else { 0 }, ancho);
        let sigue = |s: bool| s.then(|| Span::styled("…", estilo));
        let visibles = tramos.into_iter().filter_map(|(t, estilo)| {
            let (a, b) = (t.start.max(vista.start), t.end.min(vista.end));
            (a < b).then(|| Span::styled(letras[a..b].iter().collect::<String>(), estilo))
        });
        sigue(vista.start > 0)
            .into_iter()
            .chain(visibles)
            .chain(sigue(vista.end < letras.len()))
            .collect()
    }
}

/// Qué caracteres se ven en `ancho` columnas: todos o, si no caben, los de alrededor de `centro`,
/// dejando sitio para «…» en los lados por los que sigue.
fn ventana(letras: &[char], centro: usize, ancho: usize) -> Range<usize> {
    let columnas = |a: usize, b: usize| -> usize {
        let letra = |c: &char| Span::raw(&*c.encode_utf8(&mut [0; 4])).width();
        letras[a..b].iter().map(letra).sum()
    };
    let total = letras.len();
    if columnas(0, total) <= ancho {
        return 0..total;
    }
    let cabe =
        |a: usize, b: usize| columnas(a, b) + usize::from(a > 0) + usize::from(b < total) <= ancho;
    let (mut a, mut b) = (centro, centro + 1);
    loop {
        let antes = (a, b);
        if b < total && cabe(a, b + 1) {
            b += 1;
        }
        if a > 0 && cabe(a - 1, b) {
            a -= 1;
        }
        if (a, b) == antes {
            return a..b;
        }
    }
}

impl std::ops::Deref for Campo {
    type Target = str;
    fn deref(&self) -> &str {
        &self.texto
    }
}

impl std::fmt::Display for Campo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texto)
    }
}

impl From<&str> for Campo {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for Campo {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl PartialEq<&str> for Campo {
    fn eq(&self, o: &&str) -> bool {
        self.texto == *o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }
    fn ctrl(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::CONTROL)
    }

    impl Campo {
        /// Edita con las teclas de fábrica.
        fn pulsar(&mut self, t: &KeyEvent) -> Edicion {
            self.tecla(t, &Teclado::default())
        }
    }

    #[test]
    fn editar_en_medio() {
        let mut c = Campo::new("sayonara lara");
        for _ in 0..4 {
            c.pulsar(&k(KeyCode::Left));
        }
        c.pulsar(&k(KeyCode::Backspace));
        assert_eq!(c, "sayonaralara");
        c.pulsar(&k(KeyCode::Char('-')));
        assert_eq!(c, "sayonara-lara");
        c.pulsar(&k(KeyCode::Home));
        c.pulsar(&k(KeyCode::Delete));
        assert_eq!(c, "ayonara-lara");
        c.pulsar(&k(KeyCode::End));
        c.pulsar(&k(KeyCode::Char('!')));
        assert_eq!(c, "ayonara-lara!");
    }

    #[test]
    fn palabras_y_acentos() {
        let mut c = Campo::new("ñandú del Japón 1080p");
        c.pulsar(&ctrl(KeyCode::Char('w')));
        assert_eq!(c, "ñandú del Japón ");
        c.pulsar(&ctrl(KeyCode::Left));
        c.pulsar(&ctrl(KeyCode::Char('k')));
        assert_eq!(c, "ñandú del ");
        c.pulsar(&ctrl(KeyCode::Left));
        c.pulsar(&k(KeyCode::Char('x')));
        assert_eq!(c, "ñandú xdel ");
        c.pulsar(&ctrl(KeyCode::Char('u')));
        assert_eq!(c, "del ");
        assert_eq!(c.pulsar(&ctrl(KeyCode::Char('p'))), Edicion::Ignorada);
        assert_eq!(c.pulsar(&k(KeyCode::Up)), Edicion::Ignorada);
    }

    #[test]
    fn seleccionado_escribir_sustituye_y_moverse_corrige() {
        // Escribir empieza de cero.
        let mut c = Campo::con_valor("re zero");
        assert!(c.seleccionado());
        assert_eq!(c.pulsar(&k(KeyCode::Char('f'))), Edicion::Cambiado);
        assert_eq!(c, "f");
        c.pulsar(&k(KeyCode::Char('r')));
        assert_eq!(c, "fr");

        // Mover el cursor lo suelta, desde el final, y ya se corrige.
        let mut c = Campo::con_valor("re zeto");
        assert_eq!(c.pulsar(&k(KeyCode::Left)), Edicion::Movido);
        assert!(!c.seleccionado());
        c.pulsar(&k(KeyCode::Backspace));
        c.pulsar(&k(KeyCode::Char('r')));
        assert_eq!(c, "re zero");

        // Borrar lo que sea lo quita entero.
        for t in [
            k(KeyCode::Backspace),
            k(KeyCode::Delete),
            ctrl(KeyCode::Char('w')),
            ctrl(KeyCode::Char('u')),
        ] {
            let mut c = Campo::con_valor("re zero");
            assert_eq!(c.pulsar(&t), Edicion::Cambiado);
            assert!(c.is_empty());
        }

        // Las teclas que no son del campo (Ctrl+J mueve la lista) no lo sueltan.
        let mut c = Campo::con_valor("re zero");
        assert_eq!(c.pulsar(&ctrl(KeyCode::Char('j'))), Edicion::Ignorada);
        assert!(c.seleccionado());
        let v = c.spans(Style::new(), Some(Style::new()), 80);
        assert!(v[0].style.add_modifier.contains(Modifier::REVERSED));

        // Sin texto no hay nada que seleccionar.
        assert!(!Campo::con_valor("").seleccionado());
    }

    #[test]
    fn campos_que_solo_admiten_numeros() {
        let mut c = Campo::con_valor("12");
        let pulsar = |c: &mut Campo, l: char| {
            c.tecla_de(&k(KeyCode::Char(l)), &Teclado::default(), 3, |x| {
                x.is_ascii_digit()
            })
        };
        // Lo que no se admite no cambia nada (ni suelta lo seleccionado).
        assert_eq!(pulsar(&mut c, 'x'), Edicion::Ignorada);
        assert!(c.seleccionado());
        for l in ['1', '0', '5'] {
            assert_eq!(pulsar(&mut c, l), Edicion::Cambiado);
        }
        assert_eq!(pulsar(&mut c, '9'), Edicion::Ignorada);
        assert_eq!(c, "105");
    }

    /// Los trozos que se dibujan mientras se edita.
    fn dibujado(c: &Campo, ancho: usize) -> Vec<String> {
        let v = c.spans(Style::new(), Some(Style::new()), ancho);
        v.into_iter().map(|s| s.content.into_owned()).collect()
    }

    #[test]
    fn cursor_dibujado() {
        let mut c = Campo::new("abc");
        assert_eq!(dibujado(&c, 80), ["abc", "▏"]);
        c.pulsar(&k(KeyCode::Left));
        assert_eq!(dibujado(&c, 80), ["ab", "c"]);
        c.pulsar(&k(KeyCode::Left));
        assert_eq!(dibujado(&c, 80), ["a", "b", "c"]);
    }

    #[test]
    fn si_no_cabe_se_ve_alrededor_del_cursor() {
        let mut c = Campo::new("0123456789abcdefghij");
        assert_eq!(dibujado(&c, 21).concat(), "0123456789abcdefghij▏");
        assert_eq!(dibujado(&c, 10).concat(), "…cdefghij▏");
        for _ in 0..10 {
            c.pulsar(&k(KeyCode::Left));
        }
        assert_eq!(dibujado(&c, 10), ["…", "789", "a", "bcde", "…"]);
        c.pulsar(&k(KeyCode::Home));
        assert_eq!(dibujado(&c, 10), ["0", "12345678", "…"]);
        // Sin editarlo, el principio.
        c.pulsar(&k(KeyCode::End));
        let quieto = c.spans(Style::new(), None, 10);
        assert_eq!(quieto[0].content, "012345678");
        // Las letras japonesas ocupan dos columnas.
        let c = Campo::new("葬送のフリーレン");
        assert_eq!(dibujado(&c, 9).concat(), "…ーレン▏");
        // Sin sitio para nada, al menos no se cuelga.
        dibujado(&c, 0);
    }
}
