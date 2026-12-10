//! Campo de texto de una línea con cursor, para búsquedas y filtros.
//!
//! Las teclas de edición son las del contexto `Campo` del [`Teclado`]: por defecto ←/→ (Ctrl:
//! por palabras), Inicio/Fin (también Ctrl+E), Retroceso/Supr, Ctrl+W o Ctrl+Retroceso borra la
//! palabra anterior, Ctrl+U hasta el principio y Ctrl+K hasta el final (en las búsquedas,
//! Ctrl+J/K mueven la lista antes de llegar aquí).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use super::teclado::{Accion, Contexto, Teclado};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Campo {
    texto: String,
    /// Posición del cursor en caracteres (no bytes).
    cursor: usize,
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
        Self { texto, cursor }
    }

    pub fn clear(&mut self) {
        self.texto.clear();
        self.cursor = 0;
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
        if let Some(a) = teclado.accion(Contexto::Campo, t) {
            return match a {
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
            };
        }
        let ctrl = t.modifiers.contains(KeyModifiers::CONTROL);
        let alt = t.modifiers.contains(KeyModifiers::ALT);
        match t.code {
            KeyCode::Char(_) if ctrl || alt => Edicion::Ignorada,
            KeyCode::Char(c) => {
                let b = self.byte(self.cursor);
                self.texto.insert(b, c);
                self.cursor += 1;
                Edicion::Cambiado
            }
            _ => Edicion::Ignorada,
        }
    }

    /// El texto con el cursor dibujado (o sin él si no se está editando).
    pub fn spans(&self, estilo: Style, cursor: Option<Style>) -> Vec<Span<'static>> {
        let Some(estilo_cursor) = cursor else {
            return vec![Span::styled(self.texto.clone(), estilo)];
        };
        let (a, b) = (self.byte(self.cursor), self.byte(self.cursor + 1));
        let mut v = vec![Span::styled(self.texto[..a].to_string(), estilo)];
        if a == self.texto.len() {
            v.push(Span::styled("▏", estilo_cursor));
        } else {
            // Cursor en medio: el carácter bajo el cursor en vídeo inverso.
            v.push(Span::styled(
                self.texto[a..b].to_string(),
                estilo.add_modifier(Modifier::REVERSED),
            ));
            v.push(Span::styled(self.texto[b..].to_string(), estilo));
        }
        v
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
    fn cursor_dibujado() {
        let mut c = Campo::new("abc");
        let fin = c.spans(Style::new(), Some(Style::new()));
        assert_eq!(fin.last().unwrap().content, "▏");
        c.pulsar(&k(KeyCode::Left));
        let medio = c.spans(Style::new(), Some(Style::new()));
        let textos: Vec<_> = medio.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(textos, ["ab", "c", ""]);
    }
}
