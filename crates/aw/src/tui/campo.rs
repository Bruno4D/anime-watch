//! Campo de texto de una línea con cursor, para búsquedas y filtros.
//!
//! Teclas: ←/→ (Ctrl: por palabras), Inicio/Fin (también Ctrl+E), Retroceso/Supr,
//! Ctrl+W o Ctrl+Retroceso borra la palabra anterior, Ctrl+U hasta el principio y
//! Ctrl+K hasta el final (en las búsquedas, Ctrl+J/K mueven la lista antes de llegar aquí).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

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

    pub fn tecla(&mut self, t: &KeyEvent) -> Edicion {
        let ctrl = t.modifiers.contains(KeyModifiers::CONTROL);
        let alt = t.modifiers.contains(KeyModifiers::ALT);
        match t.code {
            KeyCode::Char('w') if ctrl => self.borrar(self.palabra_atras(), self.cursor),
            KeyCode::Char('u') if ctrl => self.borrar(0, self.cursor),
            KeyCode::Char('k') if ctrl => self.borrar(self.cursor, self.largo()),
            KeyCode::Char('e') if ctrl => self.mover(usize::MAX),
            KeyCode::Char(_) if ctrl || alt => Edicion::Ignorada,
            KeyCode::Char(c) => {
                let b = self.byte(self.cursor);
                self.texto.insert(b, c);
                self.cursor += 1;
                Edicion::Cambiado
            }
            KeyCode::Backspace if ctrl || alt => self.borrar(self.palabra_atras(), self.cursor),
            KeyCode::Backspace => self.borrar(self.cursor.saturating_sub(1), self.cursor),
            KeyCode::Delete => self.borrar(self.cursor, (self.cursor + 1).min(self.largo())),
            KeyCode::Left if ctrl => self.mover(self.palabra_atras()),
            KeyCode::Right if ctrl => self.mover(self.palabra_adelante()),
            KeyCode::Left => self.mover(self.cursor.saturating_sub(1)),
            KeyCode::Right => self.mover(self.cursor + 1),
            KeyCode::Home => self.mover(0),
            KeyCode::End => self.mover(usize::MAX),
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

    #[test]
    fn editar_en_medio() {
        let mut c = Campo::new("sayonara lara");
        for _ in 0..4 {
            c.tecla(&k(KeyCode::Left));
        }
        c.tecla(&k(KeyCode::Backspace));
        assert_eq!(c, "sayonaralara");
        c.tecla(&k(KeyCode::Char('-')));
        assert_eq!(c, "sayonara-lara");
        c.tecla(&k(KeyCode::Home));
        c.tecla(&k(KeyCode::Delete));
        assert_eq!(c, "ayonara-lara");
        c.tecla(&k(KeyCode::End));
        c.tecla(&k(KeyCode::Char('!')));
        assert_eq!(c, "ayonara-lara!");
    }

    #[test]
    fn palabras_y_acentos() {
        let mut c = Campo::new("ñandú del Japón 1080p");
        c.tecla(&ctrl(KeyCode::Char('w')));
        assert_eq!(c, "ñandú del Japón ");
        c.tecla(&ctrl(KeyCode::Left));
        c.tecla(&ctrl(KeyCode::Char('k')));
        assert_eq!(c, "ñandú del ");
        c.tecla(&ctrl(KeyCode::Left));
        c.tecla(&k(KeyCode::Char('x')));
        assert_eq!(c, "ñandú xdel ");
        c.tecla(&ctrl(KeyCode::Char('u')));
        assert_eq!(c, "del ");
        assert_eq!(c.tecla(&ctrl(KeyCode::Char('p'))), Edicion::Ignorada);
        assert_eq!(c.tecla(&k(KeyCode::Up)), Edicion::Ignorada);
    }

    #[test]
    fn cursor_dibujado() {
        let mut c = Campo::new("abc");
        let fin = c.spans(Style::new(), Some(Style::new()));
        assert_eq!(fin.last().unwrap().content, "▏");
        c.tecla(&k(KeyCode::Left));
        let medio = c.spans(Style::new(), Some(Style::new()));
        let textos: Vec<_> = medio.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(textos, ["ab", "c", ""]);
    }
}
