//! Um texto de uma linha com cursor, seleção e desfazer: as buscas e o nome da pasta. Não desenha nada.
//! O que sai daqui é zerado: a busca dos copiados pode repetir algo secreto.
use std::ops::Range;

/// As posições são em bytes, sempre no limite de um caractere.
#[derive(Clone, Default, PartialEq)]
pub struct TextEdit {
    pub text: String,
    pub cursor: usize,
    /// A outra ponta da seleção; igual ao cursor quando não há nenhuma.
    anchor: usize,
    before: Vec<(String, usize, usize)>,
}

/// Escrita volátil: uma comum em memória que ninguém mais lê o compilador pode tirar.
fn zero_out(s: &mut String) {
    // SAFETY: zeros são UTF-8 válido.
    for b in unsafe { s.as_bytes_mut() } {
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    s.clear();
}

impl Drop for TextEdit {
    fn drop(&mut self) {
        zero_out(&mut self.text);
        self.before.iter_mut().for_each(|a| zero_out(&mut a.0));
    }
}

impl TextEdit {
    /// Com o cursor no fim.
    pub fn new_one(text: String) -> TextEdit {
        let end = text.len();
        TextEdit { text, cursor: end, anchor: end, before: vec![] }
    }
    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }
    /// Sem seleção e com o cursor no fim, onde as setas dos lados não têm o que fazer.
    pub fn at_the_end(&self) -> bool {
        self.selection() == (self.text.len()..self.text.len())
    }
    fn switch(&mut self, where_to: Range<usize>, put: &str) {
        // Já do tamanho certo: crescer deixaria uma cópia para trás.
        let mut fresh = String::with_capacity(self.text.len() + put.len());
        fresh.extend([&self.text[..where_to.start], put, &self.text[where_to.end..]]);
        self.before.push((std::mem::replace(&mut self.text, fresh), self.cursor, self.anchor));
        self.cursor = where_to.start + put.len();
        self.anchor = self.cursor;
    }
    /// No lugar da seleção, até o texto ter `maximum` letras. Todos daqui para baixo dizem se algo mudou.
    pub fn insert(&mut self, s: &str, maximum: usize) -> bool {
        let they_stay = self.text.chars().count() - self.selected().chars().count();
        let mut fresh = String::with_capacity(s.len());
        fresh.extend(s.chars().filter(|c| !c.is_control()).take(maximum.saturating_sub(they_stay)));
        let has = !fresh.is_empty();
        if has {
            self.switch(self.selection(), &fresh);
        }
        zero_out(&mut fresh);
        has
    }
    /// O que se colou, numa linha só.
    pub fn paste(&mut self, mut s: String, maximum: usize) -> bool {
        let mut row = String::with_capacity(s.len());
        for p in s.split_whitespace() {
            row.extend([if row.is_empty() { "" } else { " " }, p]);
        }
        let changed = self.insert(&row, maximum);
        zero_out(&mut row);
        zero_out(&mut s);
        changed
    }
    /// A seleção ou, sem ela, a letra ou palavra ao lado do cursor.
    pub fn erase(&mut self, front: bool, word: bool) -> bool {
        let mut where_to = self.selection();
        if where_to.is_empty() {
            let until = self.neighbor(front, word);
            where_to = until.min(self.cursor)..until.max(self.cursor);
        }
        let has = !where_to.is_empty();
        if has {
            self.switch(where_to, "");
        }
        has
    }
    pub fn undo(&mut self) -> bool {
        let Some(a) = self.before.pop() else { return false };
        zero_out(&mut self.text);
        (self.text, self.cursor, self.anchor) = a;
        true
    }
    pub fn select_all(&mut self) -> bool {
        let before = self.selection();
        (self.anchor, self.cursor) = (0, self.text.len());
        before != self.selection()
    }
    /// `mark_it` estica a seleção até lá.
    pub fn go_to(&mut self, dest: usize, mark_it: bool) -> bool {
        let before = (self.cursor, self.anchor);
        self.cursor = dest;
        if !mark_it {
            self.anchor = dest;
        }
        before != (self.cursor, self.anchor)
    }
    /// Mexe por `f` numa busca, onde só espaços valem como nada. Diz se algo mudou, nem que só o cursor.
    pub fn in_a_search(&mut self, f: impl FnOnce(&mut TextEdit) -> bool) -> bool {
        let before = self.clone();
        if !f(self) {
            return false;
        }
        if self.text.trim().is_empty() {
            zero_out(&mut self.text);
            (self.cursor, self.anchor) = (0, 0);
        }
        let changed = (&self.text, self.cursor, self.anchor) != (&before.text, before.cursor, before.anchor);
        if !changed {
            *self = before;
        }
        changed
    }
    pub fn floor_level(&mut self, front: bool, word: bool, mark_it: bool) -> bool {
        let s = self.selection();
        let dest = match (s.is_empty() || mark_it || word, front) {
            (true, _) => self.neighbor(front, word),
            (_, true) => s.end,
            _ => s.start,
        };
        self.go_to(dest, mark_it)
    }
    fn neighbor(&self, front: bool, word: bool) -> usize {
        let (behind, ahead) = self.text.split_at(self.cursor);
        match (front, word) {
            (false, false) => behind.char_indices().next_back().map_or(0, |(i, _)| i),
            (false, true) => behind.trim_end().rfind(' ').map_or(0, |i| i + 1),
            (true, false) => self.cursor + ahead.chars().next().map_or(0, char::len_utf8),
            (true, true) => self.text.len() - ahead.trim_start_matches(|c| c != ' ').trim_start().len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_over_and_erasing() {
        let mut e = TextEdit::new_one("Pasta".into());
        e.select_all();
        assert!(!e.insert("\r", 40) && e.selected() == "Pasta");
        assert!(e.insert("J", 40) && e.insert("á", 40) && e.text == "Já" && e.at_the_end());
        assert!(e.erase(false, false) && e.text == "J" && e.erase(false, true) && !e.erase(false, false));
    }

    #[test]
    fn cursor_in_the_middle() {
        let mut e = TextEdit::default();
        assert!(e.insert("ação já feita", 64));
        assert!(e.floor_level(false, true, false) && &e.text[e.cursor..] == "feita");
        assert!(e.floor_level(false, true, true) && e.selected() == "já ");
        assert!(e.floor_level(true, false, false) && &e.text[e.cursor..] == "feita", "sem Shift, vai à ponta da seleção");
        assert!(e.go_to(0, false) && e.floor_level(true, false, false) && e.erase(true, false) && e.text == "aão já feita");
        assert!(e.erase(true, true) && e.text == "ajá feita");
        assert!(e.insert("çã", 10) && e.text == "açjá feita", "só cabe uma");
        assert!(e.undo() && e.undo() && e.undo() && e.text == "ação já feita");
        assert!(e.undo() && e.text.is_empty() && !e.undo());
    }

    #[test]
    fn pasting_over_the_selection_counts_what_leaves() {
        let mut e = TextEdit::default();
        e.insert("abcd", 4);
        assert!(!e.insert("x", 4) && e.select_all() && !e.select_all() && e.paste(" w  x\nyz".into(), 4) && e.text == "w x ");
        assert!(!e.in_a_search(|e| e.go_to(4, false)));
        e.select_all();
        assert!(e.in_a_search(|e| e.insert(" ", 4)) && e.text.is_empty() && !e.in_a_search(|e| e.insert(" ", 4)));
    }
}
