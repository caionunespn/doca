//! What is painted on each piece. Sizes in logical pixels.
use crate::plan::*;
use crate::Tab;
use doca_i18n::t;
use doca_status::calendar::DAYS;
use doca_types::Image;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;

fn style_of(size: f32, weight: u16, color: Color) -> TextStyle {
    TextStyle { size, weight, align: Align::Left, color, wrap: false }
}
fn tone(t: Tone, p: &Palette) -> Color {
    match t {
        Tone::Text => p.text,
        Tone::Gentle => p.dim,
        Tone::Weak => p.faint,
    }
}

/// `None` if the size doesn't match the pixels.
fn bitmap(i: &Image) -> Option<Rc<Bitmap>> {
    let correct = i.width > 0 && i.height > 0 && i.bgra.len() as u64 == i.width as u64 * i.height as u64 * 4;
    correct.then(|| Bitmap::new(i.width, i.height, i.bgra.clone()))
}

/// The icon, or a plate with the initial in a color picked by the name.
fn icon(q: &Painter, f: &Photo, name: &str, a: Rect) {
    if let Some(b) = f.0.as_deref().and_then(bitmap) {
        return q.image_fit(&b, a, 1.0);
    }
    let h = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color = Color::from_hsl(h as f32, 0.62, 0.52);
    q.fill_gradient(a, a.w * 0.26, &[(0.0, color.mix(Color::WHITE, 0.22)), (1.0, color.mix(Color::BLACK, 0.14))], false);
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    q.text(&letter, a, TextStyle { align: Align::Center, ..style_of(a.w * 0.54, 600, Color::WHITE) });
}

pub fn chunk(q: &mut Painter, d: &Drawing, p: &Palette) {
    let a = q.area();
    match d {
        Drawing::Nothing => {}
        Drawing::CardView => q.fill(a, 14.0, p.card),
        Drawing::ColorCard(color) => {
            q.fill(a, 14.0, p.card);
            let stops = if p.dark {
                [(0.0, color.mix(Color::BLACK, 0.35).alpha(0.36)), (0.55, color.mix(Color::BLACK, 0.55).alpha(0.16)), (1.0, color.alpha(0.03))]
            } else {
                [(0.0, color.mix(Color::WHITE, 0.25).alpha(0.30)), (0.55, color.mix(Color::WHITE, 0.55).alpha(0.14)), (1.0, color.alpha(0.02))]
            };
            q.fill_gradient(a, 14.0, &stops, true);
            q.stroke(a, 14.0, 1.0, color.alpha(if p.dark { 0.24 } else { 0.26 }));
        }
        Drawing::Section(t) => q.text(t, a, style_of(12.0, 600, p.dim)),
        Drawing::Title(t) => q.text(t, a.inset(9.0, 0.0), style_of(14.0, 600, p.text)),
        Drawing::Text(t, align, c) => q.text(t, a, TextStyle { align: *align, ..style_of(12.0, if *align == Align::Center { 600 } else { 400 }, tone(*c, p)) }),
        Drawing::Glyph(g, t, c) => q.icon(*g, a, *t, tone(*c, p)),
        Drawing::Music { title, artist, cover } => music(q, title, artist, cover, p),
        Drawing::Slider { value, dimmed, fine, color } => slider(q, *value, *dimmed, *fine, *color, p),
        Drawing::Output { name, active, opened, input_window } => {
            let (g, t) = match active {
                None => (if *input_window { '\u{E720}' } else { '\u{E7F5}' }, 15.0),
                Some(true) => ('\u{E73E}', 13.0),
                Some(false) => (' ', 13.0),
            };
            q.icon(g, rect(1.0, 0.0, 34.0, a.h), t, if active.is_some() { p.accent } else { p.text });
            q.text(name, rect(42.0, 0.0, a.w - 42.0 - 36.0, a.h - 1.0), style_of(12.5, if *active == Some(true) { 600 } else { 400 }, if *active == Some(false) { p.dim } else { p.text }));
            if active.is_none() {
                q.icon(if *opened { '\u{E70E}' } else { '\u{E70D}' }, rect(a.w - 34.0, 0.0, 34.0, a.h), 10.0, p.dim);
            }
        }
        Drawing::Program { name, icon: i } => {
            icon(q, i, name, rect(0.0, 7.0, 26.0, 26.0));
            q.text(name, rect(36.0, 1.0, a.w - 40.0, 18.0), style_of(12.5, 500, p.text));
        }
        Drawing::Icon { name, icon: i } => icon(q, i, name, a.center(16.0, 16.0)),
        Drawing::Shortcut(i) => {
            let (g, name, _) = SHORTCUTS[*i];
            q.fill(a, 12.0, p.card);
            q.icon(g, rect(0.0, 7.0, a.w, 22.0), 17.0, p.text);
            q.text(t(name), rect(2.0, 31.0, a.w - 4.0, 16.0), TextStyle { align: Align::Center, ..style_of(11.0, 400, p.dim) });
        }
        Drawing::Key { glyph, enabled } => {
            q.fill(a, a.h / 2.0, if *enabled { p.accent } else { p.track });
            q.icon(*glyph, a, 16.0, if *enabled { p.on_accent } else { p.text });
        }
        Drawing::Radio { name, state, opened } => {
            let w = a.w - 30.0;
            q.text(name, rect(6.0, 4.0, w, 18.0), style_of(12.5, 600, p.text));
            q.text(state, rect(6.0, 21.0, w, 17.0), style_of(11.5, 400, p.dim));
            q.icon(if *opened { '\u{E70E}' } else { '\u{E70D}' }, rect(a.w - 24.0, 0.0, 20.0, a.h), 10.0, p.dim);
        }
        Drawing::Row { glyph, name, detail, active } => {
            q.icon(*glyph, rect(1.0, 0.0, 34.0, a.h), 15.0, if *active { p.accent } else { p.text });
            let w = q.measure(detail, 11.5, 400);
            q.text(name, rect(42.0, 0.0, a.w - 42.0 - w - 22.0, a.h - 1.0), style_of(12.5, if *active { 600 } else { 400 }, p.text));
            q.text(detail, rect(a.w - w - 12.0, 0.0, w + 2.0, a.h - 1.0), style_of(11.5, 400, p.dim));
        }
        Drawing::Week(start) => {
            for (i, c) in a.columns(7, 0.0).into_iter().enumerate() {
                q.text(t(DAYS[(i + *start as usize) % 7]), c, TextStyle { align: Align::Center, ..style_of(11.0, 500, p.faint) });
            }
        }
        Drawing::Days { month, today, start } => {
            let h = a.h / 6.0;
            for (i, (day, of_this)) in month.grid(*start).into_iter().enumerate() {
                let c = rect((i % 7) as f32 * a.w / 7.0, (i / 7) as f32 * h, a.w / 7.0, h);
                let is_today = of_this && *today == (*month, day);
                if is_today {
                    q.circle(c.cx(), c.cy(), 13.0, p.accent);
                }
                let (load, color) = match (is_today, of_this) {
                    (true, _) => (700, p.on_accent),
                    (_, true) => (400, p.text),
                    _ => (400, p.faint.alpha(p.faint.a * 0.7)),
                };
                q.text(&day.to_string(), c.offset(0.0, -0.5), TextStyle { align: Align::Center, ..style_of(12.5, load, color) });
            }
        }
        Drawing::Group { name, how_many_of } => {
            icon(q, &Photo(None), name, rect(2.0, 5.0, 16.0, 16.0));
            let w = q.measure(name, 12.0, 600).min(a.w - 70.0);
            q.text(name, rect(25.0, 0.0, w + 1.0, a.h - 1.0), style_of(12.0, 600, p.dim));
            if *how_many_of > 1 {
                q.text(&how_many_of.to_string(), rect(25.0 + w + 8.0, 0.0, 30.0, a.h - 1.0), style_of(12.0, 400, p.faint));
            }
        }
        Drawing::Notice { title, text, hour } => {
            q.fill(a, 14.0, p.card);
            q.text(title, rect(14.0, 9.0, NOTICE.1, 20.0), style_of(13.0, 600, p.text));
            q.text(hour, rect(a.w - 36.0 - 74.0, 9.0, 74.0, 20.0), TextStyle { align: Align::Right, ..style_of(11.5, 400, p.dim) });
            if !text.is_empty() {
                q.text(text, rect(14.0, 30.0, NOTICE.0, a.h - 38.0), TextStyle { wrap: true, ..style_of(NOTICE_TEXT, 400, p.dim) });
            }
        }
        Drawing::NoteMsg(g, t) => {
            q.icon(*g, rect(0.0, 4.0, a.w, 30.0), 24.0, p.faint);
            q.text(t, rect(0.0, 42.0, a.w, 20.0), TextStyle { align: Align::Center, ..style_of(13.0, 500, p.dim) });
        }
        Drawing::Button(t) => {
            q.fill(a, 10.0, p.accent);
            q.text(t, a.offset(0.0, -0.5), TextStyle { align: Align::Center, ..style_of(12.5, 600, p.on_accent) });
        }
    }
}

fn music(q: &Painter, title: &str, artist: &str, cover: &Photo, p: &Palette) {
    let c = rect(0.0, 0.0, 72.0, 72.0);
    match cover.0.as_deref().and_then(bitmap) {
        Some(b) => q.image(&b, c, 10.0, 1.0),
        None => {
            q.fill_gradient(c, 10.0, &[(0.0, p.accent.mix(Color::WHITE, 0.15)), (1.0, p.accent.mix(Color::BLACK, 0.25))], false);
            q.icon('\u{EC4F}', c, 28.0, p.on_accent.alpha(0.85));
        }
    }
    q.stroke(c, 10.0, 1.0, if p.dark { Color::WHITE.alpha(0.12) } else { Color::BLACK.alpha(0.10) });
    let w = q.size.0 - 84.0;
    let title = if title.trim().is_empty() { t("Sem título") } else { title };
    q.text(title, rect(84.0, 0.0, w, 20.0), style_of(14.0, 600, p.text));
    q.text(artist, rect(84.0, 19.0, w, 17.0), style_of(12.5, 400, p.dim));
}

fn slider(q: &Painter, value: f32, dimmed: bool, fine: bool, color: Option<Color>, p: &Palette) {
    let a = q.area();
    let (r, h) = (button(fine), if fine { 4.0 } else { 6.0 });
    let x = x_of(a, fine, value);
    let rail = rect(a.x + 1.0, a.cy() - h / 2.0, a.w - 2.0, h);
    let mut fullscreen = color.unwrap_or(p.accent);
    if !p.dark && color.is_some() {
        for _ in 0..10 {
            if fullscreen.contrast(Color::WHITE) >= 3.5 {
                break;
            }
            fullscreen = fullscreen.mix(Color::BLACK, 0.08);
        }
    }
    q.fill(rail, h / 2.0, p.text.alpha(if p.dark { 0.17 } else { 0.13 }));
    q.fill(rect(rail.x, rail.y, x - rail.x, h), h / 2.0, if dimmed { p.faint } else { fullscreen });
    // A dark halo in place of the shadow lifts the knob off the track.
    q.circle(x, a.cy(), r, Color::BLACK.alpha(if p.dark { 0.30 } else { 0.22 }));
    q.circle(x, a.cy(), r - 1.0, Color::WHITE.mix(Color::BLACK, if dimmed && p.dark { 0.25 } else { 0.0 }));
}

pub fn tabs(q: &Painter, tab: Tab, notices: usize, p: &Palette) {
    let a = q.area();
    for (c, t, e) in [(rect(0.0, 0.0, a.w / 2.0, a.h), t("Controles"), Tab::ControlState), (rect(a.w / 2.0, 0.0, a.w / 2.0, a.h), t("Avisos"), Tab::Notices)] {
        let color = if e == tab { p.text } else { p.dim };
        let w = q.measure(t, 13.0, 600);
        let n = if e == Tab::Notices && notices > 0 { notices.min(99).to_string() } else { String::new() };
        let wn = if n.is_empty() { 0.0 } else { q.measure(&n, 11.0, 600).max(8.0) + 10.0 };
        let x = c.cx() - (w + if wn > 0.0 { wn + 6.0 } else { 0.0 }) / 2.0;
        q.text(t, rect(x, -0.5, w + 2.0, a.h), style_of(13.0, 600, color));
        if wn > 0.0 {
            let b = rect(x + w + 6.0, a.cy() - 8.0, wn, 16.0);
            q.fill(b, 8.0, p.accent);
            q.text(&n, b, TextStyle { align: Align::Center, ..style_of(11.0, 600, p.on_accent) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_broken_image_becomes_the_initial() {
        assert!(bitmap(&Image { width: 2, height: 2, bgra: vec![0; 15] }).is_none());
        assert!(bitmap(&Image { width: 0, height: 0, bgra: vec![] }).is_none());
        assert!(bitmap(&Image { width: 2, height: 2, bgra: vec![0; 16] }).is_some());
    }
}
