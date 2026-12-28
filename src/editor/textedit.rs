//! Caret and selection inside the text of a Text mark. Positions are character indexes into the whole text
//! (newlines count as one character). Pure: widths come from a [`Measure`].

use super::marks::Measure;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub caret: usize,
    /// The other end of the selection; equal to `caret` when nothing is selected.
    pub anchor: usize,
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// (line number, column) of a character index.
fn line_col(text: &str, at: usize) -> (usize, usize) {
    let (mut line, mut col) = (0, 0);
    for c in text.chars().take(at) {
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn index_of(text: &str, line: usize, col: usize) -> usize {
    let mut at = 0;
    for (n, l) in text.split('\n').enumerate() {
        let len = l.chars().count();
        if n == line {
            return at + col.min(len);
        }
        at += len + 1;
    }
    text.chars().count()
}

impl TextEdit {
    pub fn at_end(text: &str) -> TextEdit {
        let end = text.chars().count();
        TextEdit {
            caret: end,
            anchor: end,
        }
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.caret != self.anchor)
            .then(|| (self.caret.min(self.anchor), self.caret.max(self.anchor)))
    }

    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.caret = text.chars().count();
    }

    /// Removes the selection and puts the caret where it was. Returns whether there was one.
    fn drop_selection(&mut self, text: &mut String) -> bool {
        let Some((a, b)) = self.selection() else {
            return false;
        };
        text.replace_range(byte_at(text, a)..byte_at(text, b), "");
        self.caret = a;
        self.anchor = a;
        true
    }

    /// Types `s` over the selection.
    pub fn insert(&mut self, text: &mut String, s: &str) {
        self.drop_selection(text);
        text.insert_str(byte_at(text, self.caret), s);
        self.caret += s.chars().count();
        self.anchor = self.caret;
    }

    pub fn backspace(&mut self, text: &mut String) {
        if self.drop_selection(text) || self.caret == 0 {
            return;
        }
        let at = byte_at(text, self.caret - 1);
        text.remove(at);
        self.caret -= 1;
        self.anchor = self.caret;
    }

    pub fn delete(&mut self, text: &mut String) {
        if self.drop_selection(text) || self.caret >= text.chars().count() {
            return;
        }
        text.remove(byte_at(text, self.caret));
    }

    /// Moves the caret; with `extend` the selection grows, else it collapses.
    pub fn motion(&mut self, text: &str, m: Motion, extend: bool) {
        let len = text.chars().count();
        let (line, col) = line_col(text, self.caret);
        let lines = text.split('\n').count();
        let line_len = |n: usize| text.split('\n').nth(n).map_or(0, |l| l.chars().count());
        self.caret = match m {
            // Without `extend`, a selection collapses to the end the arrow points at.
            Motion::Left => match self.selection() {
                Some((a, _)) if !extend => a,
                _ => self.caret.saturating_sub(1),
            },
            Motion::Right => match self.selection() {
                Some((_, b)) if !extend => b,
                _ => (self.caret + 1).min(len),
            },
            Motion::Up if line == 0 => 0,
            Motion::Up => index_of(text, line - 1, col),
            Motion::Down if line + 1 >= lines => len,
            Motion::Down => index_of(text, line + 1, col),
            Motion::Home => index_of(text, line, 0),
            Motion::End => index_of(text, line, line_len(line)),
        };
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// The character index nearest to a point `x` pixels into line `line` of the text.
    pub fn index_at(text: &str, line: usize, x: f32, size: f32, m: &dyn Measure) -> usize {
        let lines: Vec<&str> = text.split('\n').collect();
        let line = line.min(lines.len() - 1);
        let chars: Vec<char> = lines[line].chars().collect();
        let mut col = 0;
        for i in 0..chars.len() {
            let before: String = chars[..i].iter().collect();
            let after: String = chars[..=i].iter().collect();
            let mid = (m.width(&before, size) + m.width(&after, size)) / 2.0;
            if x > mid {
                col = i + 1;
            }
        }
        index_of(text, line, col)
    }

    /// (line, x offset in pixels) of a character index, for drawing the caret.
    pub fn position(text: &str, at: usize, size: f32, m: &dyn Measure) -> (usize, f32) {
        let (line, col) = line_col(text, at);
        let l = text.split('\n').nth(line).unwrap_or("");
        let prefix: String = l.chars().take(col).collect();
        (line, m.width(&prefix, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(caret: usize) -> TextEdit {
        TextEdit {
            caret,
            anchor: caret,
        }
    }

    #[test]
    fn typing_over_a_selection_replaces_it() {
        let mut t = String::from("hello world");
        let mut e = TextEdit {
            caret: 5,
            anchor: 0,
        };
        e.insert(&mut t, "bye");
        assert_eq!((t.as_str(), e.caret, e.selection()), ("bye world", 3, None));
    }

    #[test]
    fn multibyte_characters_count_once() {
        let mut t = String::from("aéb");
        let mut e = ed(2);
        e.backspace(&mut t);
        assert_eq!(t, "ab");
    }
}
