//! What a short copied text is, beyond the letters: a color or a link.
use crate::history::{Item, Kind};
use crate::secret::zero_text;
use smooth_shapes::color::Color;

#[derive(Clone, Debug, PartialEq)]
pub enum Gist {
    Color(Color),
    Link,
}

/// A longer link makes a QR code with dots too small for a phone to read.
const MAX_LINK: usize = 600;

impl Item {
    pub fn gist(&self) -> Option<Gist> {
        let s = self.short()?;
        let g = gist(&s);
        zero_text(s);
        g
    }
    pub fn link(&self) -> Option<String> {
        self.short().filter(|s| gist(s) == Some(Gist::Link))
    }
    fn short(&self) -> Option<String> {
        let b = &self.fresh.info_data;
        (self.fresh.kind == Kind::Text && b.len() <= 2 * MAX_LINK).then(|| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect::<Vec<_>>()))
    }
}

fn gist(s: &str) -> Option<Gist> {
    let s = s.trim();
    if let Some(c) = Color::read(s) {
        return Some(Gist::Color(c));
    }
    let rest = ["https://", "http://"].iter().find_map(|p| s.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &s[p.len()..]));
    rest.is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace)).then_some(Gist::Link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_link_and_a_color() {
        assert_eq!(gist(" https://exemplo.com/a?b=c \n"), Some(Gist::Link));
        assert!(["HTTP://a", "http://é.fr", "https://é.fr"].iter().all(|s| gist(s) == Some(Gist::Link)));
        for s in ["https://", "http://", "veja https://a.com", "https://a.com b", "ftp://a", "ação ação", "", "javascript:alert(1)"] {
            assert_eq!(gist(s), None, "{s}");
        }
        assert!(matches!(gist("#3a7bff"), Some(Gist::Color(_))));
        assert_eq!(gist("123456"), None);
    }
}
