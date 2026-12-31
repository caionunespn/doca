//! Paints the pieces in place.
use crate::halftone::{Dots, Shades};
use crate::layout::{weight, Placing, What, BIG};
use doca_i18n::t;
use doca_status::calendar::DAYS;
use doca_types::*;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub struct Style<'a> {
    pub p: &'a Palette,
    pub texture: Texture,
    /// 1 for the usual corners, 0 for square ones.
    pub round: f32,
}

/// How many screen pixels a dot takes.
fn cell(scale: f32) -> u32 {
    (2.0 * scale).round().max(1.0) as u32
}

/// `over` is the piece under the pointer.
pub fn paint(q: &mut Painter, v: &[Placing], s: &Style, over: Option<usize>) {
    let p = s.p;
    let dots = (s.texture == Texture::Dots && !p.is_contrast).then(|| Shades::new(p));
    let ink = |c: PieceColor| match c {
        PieceColor::Text => p.text,
        PieceColor::Dim => p.dim,
        PieceColor::Accent => p.accent,
    };
    for (i, Placing { at, what }) in v.iter().enumerate() {
        let at = *at;
        match what {
            What::Text { text, size, strong, centered, color } => {
                let align = if *centered { Align::Center } else { Align::Left };
                let style = TextStyle { size: *size, weight: weight(*strong), align, color: ink(*color), wrap: false };
                // The digits are taller than the box they were given, which has no room for accents.
                let area = if *size >= BIG { rect(at.x, at.cy() - size * 0.75, at.w, size * 1.5) } else { at };
                match &dots {
                    Some(d) if *size >= BIG => digits(q, d, text, area, style),
                    _ => q.text(text, area, style),
                }
            }
            What::Icon { name, size, color } => q.icon(glyph(*name), at, *size, ink(*color)),
            What::Cover(c) => cover(q, c.as_ref().map(|c| &c.0), at, s, dots.as_ref()),
            What::Bar(l) => match &dots {
                Some(d) => {
                    let c = cell(q.scale);
                    dotted(q, d.bar((at.w * q.scale / c as f32) as u32, 3, l.unwrap_or(0.0)), at.x, at.cy() - 1.5 * c as f32 / q.scale)
                }
                None => {
                    q.fill(at, at.h / 2.0, p.track);
                    q.fill(rect(at.x, at.y, at.w * l.unwrap_or(0.0).clamp(0.0, 1.0), at.h), at.h / 2.0, p.accent);
                }
            },
            What::Ring(l) => match &dots {
                Some(d) => {
                    let n = (at.w * q.scale / cell(q.scale) as f32) as u32;
                    dotted(q, d.ring(n, l.unwrap_or(0.0)), at.x, at.y)
                }
                None => {
                    let wide = if at.w < 60.0 { at.w * 0.116 } else { at.w * 0.072 };
                    q.ring(at.cx(), at.cy(), (at.w - wide) / 2.0 - 0.5, wide, l.unwrap_or(0.0), p.accent, p.track)
                }
            },
            What::Chart(lines) => {
                // The first is the one that matters, so it goes on top.
                for (i, l) in lines.iter().enumerate().rev() {
                    // While there is little, it comes in from the right.
                    let part = (l.len() as f32 / crate::data::POINTS as f32).min(1.0);
                    let area = rect(at.right() - at.w * part, at.y + 1.0, at.w * part, at.h - 2.0);
                    q.chart(area, l, 2.0, if i == 0 { p.accent } else { p.faint }, false);
                }
            }
            What::Month { month, day, start, title } => month_grid(q, at, s, &month.grid(*start), *day, *start, title),
            What::Devices(d) => devices(q, at, p, d),
            What::Notes(n) => notes(q, at, p, n),
            What::Button { action, playing, works } => {
                if over == Some(i) && *works {
                    q.fill(at, 9.0 * s.round, p.glow);
                }
                let g = match action {
                    PieceAction::Play if *playing => '\u{E769}',
                    PieceAction::Play => '\u{E768}',
                    PieceAction::Back => '\u{E892}',
                    PieceAction::Forward => '\u{E893}',
                };
                q.icon(g, at, 15.0, if *works { p.text } else { p.faint });
            }
        }
    }
}

fn dotted(q: &Painter, d: Dots, x: f32, y: f32) {
    if d.w > 0 && d.h > 0 {
        q.pixels(&Bitmap::new(d.w, d.h, d.bgra), x, y, cell(q.scale));
    }
}

fn digits(q: &Painter, d: &Shades, text: &str, a: Rect, style: TextStyle) {
    let c = cell(q.scale) as f32;
    let (w, h) = ((a.w * q.scale / c) as u32, (a.h * q.scale / c) as u32);
    if w == 0 || h == 0 {
        return;
    }
    let drawn = q.mask(w, h, q.scale / c, |m| m.text(text, rect(0.0, 0.0, a.w, a.h), TextStyle { color: Color::WHITE, ..style }));
    match drawn {
        Some(alpha) => dotted(q, d.digits(w, h, &alpha), a.x, a.y),
        None => q.text(text, a, style),
    }
}

thread_local! {
    /// The last cover, already in the video card.
    static COVER: RefCell<Option<(Arc<Image>, Rc<Bitmap>)>> = const { RefCell::new(None) };
}

/// Has to be called before the thread ends: at that point Direct2D is already being taken down, and the process would end
/// with an error.
pub fn drop_cover() {
    COVER.set(None);
}

fn cover(q: &Painter, image: Option<&Arc<Image>>, a: Rect, s: &Style, dots: Option<&Shades>) {
    let radius = a.w * 0.1 * s.round;
    let good = image.filter(|i| i.width > 0 && i.height > 0 && i.bgra.len() == (i.width * i.height * 4) as usize);
    match (good, dots) {
        (None, _) => {
            q.fill(a, radius, s.p.track);
            q.icon('\u{EC4F}', a, a.w * 0.3, s.p.dim);
        }
        (Some(i), Some(d)) => dotted(q, d.picture((a.w * q.scale / cell(q.scale) as f32) as u32, (i.width, i.height), &i.bgra, s.p.solid), a.x, a.y),
        (Some(i), None) => {
            let ready = COVER.with_borrow(|c| c.as_ref().filter(|c| Arc::ptr_eq(&c.0, i)).map(|c| c.1.clone()));
            let b = ready.unwrap_or_else(|| {
                let b = Bitmap::new(i.width, i.height, i.bgra.clone());
                COVER.set(Some((i.clone(), b.clone())));
                b
            });
            q.image(&b, a, radius, 1.0)
        }
    }
}

fn month_grid(q: &Painter, a: Rect, s: &Style, grid: &[(u32, bool); 42], today: u32, start: u32, title: &str) {
    let p = s.p;
    let line = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
    let mut rest = a;
    q.text(title, rest.cut_top(a.h * 0.09), line(14.0, 600, Align::Left, p.text));
    rest.cut_top(a.h * 0.03);
    for (i, r) in rest.cut_top(a.h * 0.08).columns(7, 0.0).into_iter().enumerate() {
        let name = t(DAYS[(i + start as usize) % 7]).chars().next().unwrap_or(' ').to_uppercase().to_string();
        q.text(&name, r, line(11.0, 400, Align::Center, p.dim));
    }
    let high = rest.h / 6.0;
    for (i, (n, mine)) in grid.iter().enumerate() {
        let r = rect(rest.x + (i % 7) as f32 * rest.w / 7.0, rest.y + (i / 7) as f32 * high, rest.w / 7.0, high);
        let now = *mine && *n == today;
        if now {
            let side = r.w.min(r.h).min(30.0);
            q.fill(r.center(side, side), side / 2.0 * s.round.min(1.0), p.accent);
        }
        let color = if now {
            p.on_accent
        } else if *mine {
            p.text
        } else {
            p.faint
        };
        q.text(&n.to_string(), r, line(12.5, if now { 600 } else { 400 }, Align::Center, color));
    }
}

fn devices(q: &Painter, a: Rect, p: &Palette, list: &[(String, u8)]) {
    let line = |weight, align, color| TextStyle { size: 12.5, weight, align, color, wrap: false };
    if list.is_empty() {
        return q.text(t("Nenhum aparelho"), a, TextStyle { wrap: true, ..line(400, Align::Left, p.dim) });
    }
    const HIGH: f32 = 26.0;
    let n = list.len().min((a.h / HIGH) as usize).max(1);
    let mut rows = a.center(a.w, n as f32 * HIGH);
    for (name, charge) in &list[..n] {
        let mut r = rows.cut_top(HIGH);
        let end = r.cut_right(42.0);
        q.text(name, r, line(400, Align::Left, p.dim));
        q.text(&format!("{charge}%"), end, line(600, Align::Right, p.text));
    }
}

fn notes(q: &mut Painter, a: Rect, p: &Palette, text: &str) {
    let line = |weight, color| TextStyle { size: 13.0, weight, align: Align::Left, color, wrap: false };
    if text.trim().is_empty() {
        return q.text(t("Escreva aqui"), rect(a.x, a.y, a.w, 20.0), line(400, p.dim));
    }
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    q.text(first.trim_end(), rect(a.x, a.y, a.w, 20.0), line(600, p.text));
    let mut y = a.y + 24.0;
    q.clip(a);
    for l in rest.lines() {
        if y >= a.bottom() {
            break;
        }
        let h = if l.is_empty() { 20.0 } else { q.height(l, 13.0, 400, a.w).max(20.0) };
        // Up to the edge of the paper and no further: half a line reads as one more line below.
        q.text(l, rect(a.x, y, a.w, h), TextStyle { wrap: true, ..line(400, p.text) });
        y += h;
    }
    q.unclip();
}

pub fn glyph(g: Glyph) -> char {
    match g {
        Glyph::Clock => '\u{E823}',
        Glyph::Calendar => '\u{E787}',
        Glyph::Music => '\u{EC4F}',
        Glyph::Battery => '\u{E83F}',
        Glyph::Processor => '\u{E950}',
        Glyph::Memory => '\u{E964}',
        Glyph::Note => '\u{E70B}',
    }
}
