//! O que está guardado, por quanto tempo, e o que a busca deixa ver. Sem nada de Windows além das letras.
use crate::secret::{zero_text, Secret};
use doca_i18n::{t, tf};
use doca_types::TextEdit;
use std::time::{Duration, Instant};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};

pub const MAX_ITEMS: usize = 60;
pub const MAX_TOTAL: usize = 64 << 20;
pub const MAX_ITEM: usize = 16 << 20;
/// Milhares de caminhos: eles são lidos de novo a cada pintura e a cada letra da busca.
pub const MAX_LISTING: usize = 1 << 20;
/// O nome de arquivo mais comprido que o Windows aceita tem 255.
const MAX_NAME: usize = 255;
pub const VALIDITY: Duration = Duration::from_secs(8 * 3600);
/// shortcut: a busca só olha o começo de cada texto; aumentar se alguém procurar no fim de textos enormes.
const SEEKS: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// UTF-16, sem o zero do fim.
    Text,
    Png,
    /// Um arquivo BMP: o CF_DIB começa depois dos 14 bytes do cabeçalho.
    Bmp,
    /// O CF_HDROP como veio.
    Files,
}

pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Secret,
}

pub struct Fresh {
    pub kind: Kind,
    pub info_data: Secret,
    pub thumbnail: Option<Thumbnail>,
    /// Da imagem inteira.
    pub measurement: (u32, u32),
}

pub struct Item {
    pub id: u64,
    pub fresh: Fresh,
    pub when: Instant,
    pub pinned: bool,
}

impl Fresh {
    pub fn bytes(&self) -> usize {
        self.info_data.len() + self.thumbnail.as_ref().map_or(0, |m| m.bgra.len())
    }
}

fn letters(b: &[u8]) -> impl Iterator<Item = char> + Clone + '_ {
    char::decode_utf16(b.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p))).map(|c| c.unwrap_or('\u{fffd}'))
}

/// Os caminhos de um DROPFILES. Vazio se ele não fizer sentido.
pub fn paths(b: &[u8]) -> Vec<String> {
    let number = |i: usize| b.get(i..i + 4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    let (Some(at_place), Some(wide_one)) = (number(0), number(16)) else { return vec![] };
    let Some(list) = b.get(at_place as usize..).filter(|_| at_place >= 20 && wide_one != 0) else { return vec![] };
    let read = |p: &[[u8; 2]]| char::decode_utf16(p.iter().map(|p| u16::from_le_bytes(*p))).map(|c| c.unwrap_or('\u{fffd}')).collect();
    list.as_chunks::<2>().0.split(|p| *p == [0, 0]).take_while(|p| !p.is_empty()).map(read).collect()
}

fn name(path: &str) -> &str {
    path.trim_end_matches('\\').rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or(path)
}

impl Item {
    /// Até duas linhas para mostrar; quem recebe apaga com `zero_text`.
    pub fn digest(&self) -> String {
        match self.fresh.kind {
            Kind::Text => {
                let mut s = String::with_capacity(1024);
                let (mut rows, mut in_this) = (0, 0);
                let mut rest = false;
                for c in letters(&self.fresh.info_data).take(4000) {
                    if c == '\n' || c == '\r' {
                        rows += (in_this > 0) as usize;
                        in_this = 0;
                    } else if c.is_whitespace() || c.is_control() {
                        if in_this > 0 && !s.ends_with(' ') {
                            s.push(' ');
                        }
                    } else if rows == 2 || s.len() > 240 {
                        rest = true;
                        break;
                    } else {
                        if in_this == 0 && rows > 0 {
                            s.push('\n');
                        }
                        s.push(c);
                        in_this += 1;
                    }
                }
                if rest {
                    s.push('…');
                }
                s
            }
            Kind::Files => {
                let v = paths(&self.fresh.info_data);
                let short = |s: &str| s.chars().take(MAX_NAME).collect::<String>();
                let s = match &v[..] {
                    [one] => {
                        let one = one.trim_end_matches('\\');
                        format!("{}\n{}", short(name(one)), short(one[..one.len() - name(one).len()].trim_end_matches('\\')))
                    }
                    _ => format!("{}\n{}", tf("{} arquivos", &[&v.len()]), v.iter().take(8).map(|c| short(name(c))).collect::<Vec<_>>().join(", ")),
                };
                v.into_iter().for_each(zero_text);
                s
            }
            Kind::Png | Kind::Bmp => format!("{}\n{} × {}", t("Imagem"), self.fresh.measurement.0, self.fresh.measurement.1),
        }
    }
    fn matches_with(&self, query: &[char]) -> bool {
        match self.fresh.kind {
            Kind::Text => does_contain(letters(&self.fresh.info_data[..self.fresh.info_data.len().min(SEEKS * 2)]), query),
            Kind::Files => paths(&self.fresh.info_data).into_iter().fold(false, |did_find, c| {
                let did_find = did_find || does_contain(name(&c).chars(), query);
                zero_text(c);
                did_find
            }),
            Kind::Png | Kind::Bmp => does_contain(t("Imagem").chars(), query),
        }
    }
}

/// Minúscula e sem acento. `None` para um acento solto.
fn fold_text(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c.to_ascii_lowercase());
    }
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return None;
    }
    let (mut de, mut dest) = ([0u16; 2], [0u16; 24]);
    let n = unsafe { NormalizeString(NormalizationD, c.encode_utf16(&mut de), Some(&mut dest)) };
    let base = char::decode_utf16(dest[..n.clamp(0, 24) as usize].iter().copied()).next().and_then(|c| c.ok()).unwrap_or(c);
    base.to_lowercase().next()
}

/// Letra a letra, para não deixar cópias do texto na memória.
fn does_contain(text: impl Iterator<Item = char> + Clone, query: &[char]) -> bool {
    let mut t = text.filter_map(fold_text);
    loop {
        let mut from_here = t.clone();
        if query.iter().all(|b| from_here.next() == Some(*b)) {
            return true;
        }
        if t.next().is_none() {
            return false;
        }
    }
}

/// "agora", "há 5 min", "há 2 h".
pub fn has_some(passed: Duration) -> String {
    match passed.as_secs() / 60 {
        0 => t("agora").into(),
        m @ 1..60 => tf("há {} min", &[&m]),
        m @ 60..1440 => tf("há {} h", &[&(m / 60)]),
        m if m < 2880 => t("há 1 dia").into(),
        m => tf("há {} dias", &[&(m / 1440)]),
    }
}

/// O histórico e o que a janela mostra dele.
#[derive(Default)]
pub struct Model {
    /// Do mais recente para o mais antigo.
    pub items: Vec<Item>,
    /// Posições de `items` que passaram pela busca.
    pub list: Vec<usize>,
    pub query: TextEdit,
    pub chosen: Option<u64>,
    last_item: u64,
}

impl Model {
    /// `false` se não coube e nada mudou.
    pub fn keep(&mut self, fresh: Fresh, now: Instant) -> bool {
        self.expire(now);
        if let Some(i) = self.items.iter().position(|i| i.fresh.kind == fresh.kind && *i.fresh.info_data == *fresh.info_data) {
            let mut item = self.items.remove(i);
            item.when = now;
            self.items.insert(0, item);
            self.refilter();
            return true;
        }
        let addition = |v: &[Item], pinned_only: bool| v.iter().filter(|i| i.pinned || !pinned_only).fold((0, 0), |s, i| (s.0 + 1, s.1 + i.fresh.bytes()));
        let fits = |(n, b): (usize, usize)| n < MAX_ITEMS && b + fresh.bytes() <= MAX_TOTAL;
        // Se nem tirando todos os outros caberia, os outros ficam.
        if fresh.info_data.is_empty() || fresh.info_data.len() > MAX_ITEM || !fits(addition(&self.items, true)) {
            return false;
        }
        while !fits(addition(&self.items, false)) {
            let Some(i) = self.items.iter().rposition(|i| !i.pinned) else { return false };
            self.items.remove(i);
        }
        self.last_item += 1;
        self.items.insert(0, Item { id: self.last_item, fresh, when: now, pinned: false });
        self.refilter();
        true
    }
    /// Os que já passaram da hora vão embora.
    pub fn expire(&mut self, now: Instant) -> bool {
        self.keep_only(|i| i.pinned || now.saturating_duration_since(i.when) < VALIDITY)
    }
    /// Quanto falta para o próximo ir embora.
    pub fn next_end(&self, now: Instant) -> Option<Duration> {
        self.items.iter().filter(|i| !i.pinned).map(|i| VALIDITY.saturating_sub(now.saturating_duration_since(i.when))).min()
    }
    fn keep_only(&mut self, stays: impl Fn(&Item) -> bool) -> bool {
        let (before, placement) = (self.items.len(), self.position());
        self.items.retain(stays);
        if self.items.len() == before {
            return false;
        }
        self.refilter();
        // A escolha passa para quem subiu para o lugar do que saiu.
        if let (Some(p), None) = (placement, self.position()) {
            self.choose(p.min(self.list.len().saturating_sub(1)));
        }
        true
    }
    pub fn erase(&mut self, id: u64) -> bool {
        self.keep_only(|i| i.id != id)
    }
    pub fn clear(&mut self) -> bool {
        self.keep_only(|i| i.pinned)
    }
    pub fn erase_all(&mut self) -> bool {
        self.keep_only(|_| false)
    }
    pub fn toggle_pinned(&mut self, id: u64) -> bool {
        let Some(i) = self.items.iter_mut().find(|i| i.id == id) else { return false };
        i.pinned = !i.pinned;
        true
    }
    pub fn item(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn visible_ones(&self) -> impl Iterator<Item = &Item> {
        self.list.iter().map(|&i| &self.items[i])
    }
    pub fn position(&self) -> Option<usize> {
        self.visible_ones().position(|i| Some(i.id) == self.chosen)
    }
    pub fn choose(&mut self, position: usize) {
        self.chosen = self.list.get(position).map(|&i| self.items[i].id);
    }
    pub fn move_by(&mut self, step: isize) {
        let p = self.position().map_or(0, |p| p.saturating_add_signed(step));
        self.choose(p.min(self.list.len().saturating_sub(1)));
    }
    fn refilter(&mut self) {
        let query: Vec<char> = self.query.text.trim().chars().filter_map(fold_text).collect();
        self.list = (0..self.items.len()).filter(|&i| query.is_empty() || self.items[i].matches_with(&query)).collect();
    }
    fn search(&mut self) {
        self.refilter();
        self.choose(0);
    }
    /// Mexe na busca por `f` e, se o texto mudou, procura de novo. Falso se nem o cursor saiu do lugar.
    pub fn edit(&mut self, f: impl FnOnce(&mut TextEdit) -> bool) -> bool {
        let before = self.query.clone();
        let changed = self.query.in_a_search(f);
        if self.query.text != before.text {
            self.search();
        }
        changed
    }
    pub fn clear_query(&mut self) {
        self.query = TextEdit::default();
        self.search();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::secret::ZEROED_ONES;

    pub fn text(s: &str) -> Fresh {
        Fresh { kind: Kind::Text, info_data: Secret::fresh(s.encode_utf16().flat_map(u16::to_le_bytes).collect()), thumbnail: None, measurement: (0, 0) }
    }
    fn load(n: usize, mark: u8) -> Fresh {
        Fresh { kind: Kind::Png, info_data: Secret::fresh(vec![mark; n]), thumbnail: None, measurement: (1, 1) }
    }
    #[test]
    fn files_digest() {
        let digest = |v: &[&str]| {
            let fresh = Fresh { kind: Kind::Files, info_data: Secret::fresh(file_listing(v)), thumbnail: None, measurement: (0, 0) };
            let mut m = Model::default();
            assert!(m.keep(fresh, Instant::now()));
            m.items[0].digest()
        };
        assert_eq!(digest(&[r"C:\a\b.txt"]), "b.txt\nC:\\a");
        // Terminar em barra já derrubou a Doca quando o nome tinha acento.
        assert_eq!(digest(&["C:\\é\\"]), "é\nC:");
        assert_eq!(digest(&["C:\\"]), "C:\n");
        digest(&["\\\\"]);
        assert!(digest(&[&"é".repeat(9000)]).chars().count() < 300);
        assert!(digest(&["é".repeat(9000).as_str(); 20]).chars().count() < 2200);
    }
    pub fn file_listing(v: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 20];
        (b[0], b[16]) = (20, 1);
        for c in v {
            b.extend(c.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        b.extend([0, 0]);
        b
    }
    fn seen(m: &Model) -> Vec<String> {
        m.visible_ones().map(|i| i.digest()).collect()
    }

    #[test]
    fn repeating_rises_without_duplicating() {
        let (mut m, t) = (Model::default(), Instant::now());
        for s in ["um", "dois", "um"] {
            assert!(m.keep(text(s), t));
        }
        assert_eq!(seen(&m), ["um", "dois"]);
        // O fixado continua fixado ao subir.
        let id = m.items[1].id;
        m.toggle_pinned(id);
        m.keep(text("dois"), t);
        assert!(m.items[0].pinned && m.items.len() == 2);
    }

    #[test]
    fn count_and_size_limits() {
        let (mut m, t) = (Model::default(), Instant::now());
        m.keep(text("fixo"), t);
        m.toggle_pinned(1);
        for i in 0..100 {
            m.keep(text(&format!("t{i}")), t);
        }
        assert_eq!(m.items.len(), MAX_ITEMS);
        assert!(m.items[0].id == 101 && m.items[MAX_ITEMS - 1].pinned);

        let mut m = Model::default();
        assert!(!m.keep(load(MAX_ITEM + 1, 0), t));
        for i in 0..6 {
            assert!(m.keep(load(MAX_ITEM, i), t));
        }
        assert_eq!(m.items.len(), 4);
        // Tudo fixado e cheio: o novo fica de fora e nada se perde.
        (m.items[0].pinned, m.items[1].pinned, m.items[2].pinned, m.items[3].pinned) = (true, true, true, true);
        assert!(!m.keep(text("não cabe"), t));
        assert_eq!(m.items.len(), 4);
    }

    #[test]
    fn vanish_after_eight_hours_except_the_pinned() {
        let (mut m, t) = (Model::default(), Instant::now());
        m.keep(text("velho"), t);
        m.keep(text("fixo"), t);
        m.toggle_pinned(2);
        m.keep(text("novo"), t + Duration::from_secs(60));
        assert_eq!(m.next_end(t + Duration::from_secs(60)), Some(VALIDITY - Duration::from_secs(60)));
        assert!(!m.expire(t + VALIDITY - Duration::from_secs(1)));
        assert!(m.expire(t + VALIDITY));
        assert_eq!(seen(&m), ["novo", "fixo"]);
        assert!(m.expire(t + VALIDITY * 20));
        assert_eq!(seen(&m), ["fixo"]);
        assert_eq!(m.next_end(t), None);
    }

    #[test]
    fn erasing_zeroes_every_byte() {
        let (mut m, t) = (Model::default(), Instant::now());
        m.keep(load(1000, 1), t);
        m.keep(load(500, 2), t);
        m.toggle_pinned(1);
        let before = ZEROED_ONES.get();
        assert!(m.clear());
        assert_eq!((ZEROED_ONES.get() - before, m.items.len()), (500, 1));
        assert!(m.erase_all());
        assert_eq!((ZEROED_ONES.get() - before, m.items.len()), (1500, 0));
        m.keep(load(300, 3), t);
        drop(m);
        assert_eq!(ZEROED_ONES.get() - before, 1800);
    }

    #[test]
    fn search_without_accents_and_choice() {
        let (mut m, t) = (Model::default(), Instant::now());
        m.keep(text("Reunião às 15h"), t);
        m.keep(Fresh { kind: Kind::Files, info_data: Secret::fresh(file_listing(&[r"C:\Reuniões\foto.png", r"C:\x\Relatório.docx"])), thumbnail: None, measurement: (0, 0) }, t);
        m.keep(text("outra coisa"), t);
        assert!(m.edit(|e| e.insert("reuniao", 64)));
        // A pasta não conta, só o nome do arquivo.
        assert_eq!(seen(&m), ["Reunião às 15h"]);
        assert_eq!(m.chosen, Some(1));
        m.clear_query();
        assert!(m.edit(|e| e.insert("RELATO", 64)));
        assert_eq!(seen(&m), ["2 arquivos\nfoto.png, Relatório.docx"]);
        assert!(m.edit(|e| e.erase(false, true)) && m.query.text.is_empty() && seen(&m).len() == 3);
        m.choose(1);
        m.erase(2);
        assert_eq!(m.chosen, Some(1));
        m.erase(1);
        assert_eq!(m.chosen, Some(3));
        m.erase(3);
        assert_eq!(m.chosen, None);
        m.move_by(1);
        assert_eq!(m.chosen, None);
    }

    #[test]
    fn digests() {
        let r = |s: &str| Item { id: 0, fresh: text(s), when: Instant::now(), pinned: false }.digest();
        assert_eq!(r("  a\t b \r\n\r\n   c\r\n"), "a b \nc");
        assert_eq!(r("a\nb\nc"), "a\nb…");
        assert!(r(&"x".repeat(9000)).len() < 260);
        assert_eq!(paths(&file_listing(&[r"C:\a.txt"])), [r"C:\a.txt"]);
        assert!(paths(&[1, 2, 3]).is_empty() && paths(&[255; 24]).is_empty() && paths(&[0; 40]).is_empty());
        let m = |n| has_some(Duration::from_secs(n));
        assert_eq!([m(59), m(300), m(7300), m(90000), m(200000)], [t("agora"), "há 5 min", "há 2 h", t("há 1 dia"), "há 2 dias"]);
    }
}
