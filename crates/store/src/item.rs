//! The rules the shape of the JSON doesn't cover.
use crate::Refused;
use doca_types::{bits, hex_color, Content, ItemInfo, ItemOption, Piece, ThemeSpec, WidgetSpec};

const PIECES: usize = 64;
const LEVELS: usize = 8;
const OPTIONS: usize = 4;

fn bad<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused::Header(why.into()))
}

/// Becomes a file name and an address.
pub fn good_id(id: &str) -> bool {
    let reserved = matches!(id, "con" | "nul" | "prn" | "aux") || (id.len() == 4 && (id.starts_with("com") || id.starts_with("lpt")));
    (3..=40).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')) && !reserved
}

pub fn good_picture_name(n: &str) -> bool {
    let stem = n.strip_suffix(".png").or(n.strip_suffix(".jpg"));
    stem.is_some_and(|s| (1..=60).contains(&s.len()) && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')))
}

/// A line someone reads, without characters that hide or reverse the others.
fn good_line(s: &str, maximum: usize) -> bool {
    let stranger = |c: char| c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    s.trim() == s && !s.is_empty() && s.chars().count() <= maximum && !s.contains(stranger)
}

fn good_version(s: &str) -> bool {
    let p: Vec<_> = s.split('.').collect();
    p.len() == 3 && p.iter().all(|n| n.parse::<u32>().is_ok_and(|v| v.to_string() == *n))
}

pub fn check(info: &ItemInfo, content: &Content) -> Result<(), Refused> {
    if !good_id(&info.id) {
        return bad("id");
    }
    if info.version == 0 || !good_version(&info.minimum) {
        return bad("version");
    }
    for (what, s, maximum) in [("name", &info.name, 40), ("author", &info.author, 40), ("description", &info.description, 140)] {
        if !good_line(s, maximum) {
            return bad(what);
        }
    }
    match content {
        Content::Theme(t) => theme(t),
        Content::Widget(w) => widget(w),
    }
}

/// Programs whose icon a theme changes.
const ICONS: usize = 200;

fn theme(t: &ThemeSpec) -> Result<(), Refused> {
    if t.magnifier > 90 || t.tint_strength > 60 || t.tint.len() > 2 {
        return bad("magnify or tint");
    }
    if let Some(c) = std::iter::once(&t.accent).chain(&t.tint).find(|c| hex_color(c).is_none()) {
        return bad(format!("color {c}"));
    }
    if t.icons.len() > ICONS || t.icons.keys().any(|k| k.is_empty() || k.len() > 200 || k.contains(char::is_control) || *k != k.to_lowercase()) {
        return bad("icons");
    }
    Ok(())
}

fn widget(w: &WidgetSpec) -> Result<(), Refused> {
    let o = &w.options;
    let repeats = o.iter().enumerate().any(|(i, a)| o[..i].iter().any(|b| a.id == b.id));
    if o.len() > OPTIONS || repeats || o.iter().any(|o| !good_id(&o.id) || !good_line(&o.name, 40)) {
        return bad("options");
    }
    [&w.compact, &w.full].into_iter().flat_map(|f| [Some(&f.root), f.upright.as_ref()]).flatten().try_for_each(|r| piece(r, o, 1, &mut 0))
}

fn piece(p: &Piece, options: &[ItemOption], level: usize, n: &mut usize) -> Result<(), Refused> {
    *n += 1;
    if *n > PIECES || level > LEVELS {
        return bad(format!("more than {PIECES} pieces or {LEVELS} levels"));
    }
    match p {
        Piece::Text { value, size, .. } if value.chars().count() > 200 || bits(value).is_none() || !(8..=100).contains(size) => return bad(format!("text {value}")),
        Piece::When { option, .. } if options.iter().all(|o| o.id != *option) => return bad(format!("option {option}")),
        Piece::Icon { size, .. } if !(8..=100).contains(size) => return bad("icon"),
        Piece::Chart { values } if values.is_empty() || values.len() > 3 => return bad("chart"),
        _ => {}
    }
    p.children().try_for_each(|c| piece(c, options, level + 1, n))
}
