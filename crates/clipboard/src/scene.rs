//! What you see: the glass, the search, the list and the two buttons. Exists only while the window is open, so what
//! was painted goes away with it. Sizes in logical pixels, from the corner of the glass.
use crate::ambience::Ambience;
use crate::background::Photo;
use crate::gist::Gist;
use crate::history::{has_some, Item, Kind, Model, Thumbnail};
use crate::secret::{zero_out, zero_text};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use smooth_compose::glass::{go, put};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Animated;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 480.0;
/// Where the shadow fits.
const MARGIN: f32 = 42.0;
const CORNER: f32 = 22.0;
const TOP_Y: f32 = 62.0;
const FOOT: f32 = 50.0;
/// How much of the list is painted beyond what shows, so it can slide.
const SPARE: f32 = 160.0;
const GAP: f32 = 4.0;
const QUERY: Rect = rect(14.0, 14.0, WIDTH - 28.0, 38.0);
/// Where the text sits inside it.
const FIELD: Rect = rect(QUERY.x + 38.0, QUERY.y, QUERY.w - 54.0, QUERY.h);

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Item(u64),
    /// The button that shows the link as a QR code.
    Qr(u64),
    Clear,
    Erase,
    Query,
    Pane,
    Outside,
}

pub struct Scene {
    gfx: Rc<Gfx>,
    pub amb: Ambience,
    high: f32,
    /// Of the window, with the margin: x, y, width and height in screen pixels.
    pub placement: (i32, i32, i32, i32),
    p: Palette,
    pane: Glass,
    wallpaper: Layer,
    fixed: Layer,
    list: Layer,
    cursor: Caret,
    /// How much of the start of a long search is left outside the field.
    spare: Cell<f32>,
    scroll: Animated,
}

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}
fn letter(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}
/// In the row of the chosen link, in place of the time.
fn qr_button(r: Rect) -> Rect {
    rect(r.right() - 46.0, r.cy() - 17.0, 34.0, 34.0)
}
fn height(i: &Item) -> f32 {
    if i.fresh.thumbnail.is_some() {
        88.0
    } else {
        62.0
    }
}

impl Scene {
    pub fn new_one(gfx: &Rc<Gfx>, target: &DesktopWindowTarget, amb: Ambience, background: i32) -> Result<Scene> {
        let c = &gfx.compositor;
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        // On a short screen the list shrinks.
        let high = HEIGHT.min((background - amb.y) as f32 / k - 12.0).max(TOP_Y + FOOT + 62.0).floor();
        let (m, w, h) = (q(MARGIN), q(WIDTH), q(high));
        let placement = (amb.x + (amb.w - w as i32) / 2 - m as i32, background - h as i32 - m as i32, (w + 2.0 * m) as i32, (h + 2.0 * m) as i32);
        let area = (w + 2.0 * m, h + 2.0 * m);
        let p = Palette::under(amb.contrast, amb.is_dark, amb.highlight_text, if amb.is_dark { 0.70 } else { 0.62 });

        let pane = Glass::new(gfx, area)?;
        pane.move_to(Shape { rect: rect(m, m, w, h), radius: q(CORNER) }, None)?;
        let inside = c.CreateContainerVisual()?;
        inside.SetOffset(v3(m, m))?;
        inside.SetSize(Vector2 { X: w, Y: h })?;
        let (wallpaper, fixed, list) = (gfx.layer()?, gfx.layer()?, gfx.layer()?);
        let window = c.CreateContainerVisual()?;
        window.SetOffset(v3(0.0, q(TOP_Y)))?;
        window.SetSize(Vector2 { X: w, Y: h - q(TOP_Y) - q(FOOT) })?;
        window.SetClip(&c.CreateInsetClip()?)?;
        window.Children()?.InsertAtTop(&list.visual)?;
        list.visual.SetOffset(v3(0.0, -q(SPARE)))?;
        let cursor = Caret::new(gfx, p.accent)?;
        for v in [&fixed.visual.cast::<Visual>()?, &window.cast()?, &cursor.visual.cast()?] {
            inside.Children()?.InsertAtTop(v)?;
        }
        pane.content.Children()?.InsertAtTop(&inside)?;
        target.SetRoot(&pane.root)?;
        Ok(Scene { gfx: gfx.clone(), amb, high, placement, p, pane, wallpaper, fixed, list, cursor, spare: Cell::new(0.0), scroll: Animated::new(0.0) })
    }

    /// Without a shot the glass is opaque frost.
    pub fn dress(&self, photo: Option<Photo>) -> Result<()> {
        let background = match photo {
            Some(f) => {
                let b = Bitmap::new(f.w, f.h, f.bgra);
                self.wallpaper.paint(f.w as f32, f.h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
                self.wallpaper.stretch()?;
                Backdrop::Wallpaper(self.wallpaper.brush().cast()?)
            }
            None => Backdrop::Solid,
        };
        self.pane.style(&GlassStyle::new(&self.gfx, background, self.amb.scale, if self.amb.is_dark { 0.85 } else { 0.5 })?, &self.p)
    }
    /// Grows from the bottom, from where the click was.
    pub fn go_in(&self) -> Result<()> {
        let k = self.amb.scale;
        self.pane.pop_in(((MARGIN + WIDTH / 2.0) * k, (MARGIN + self.high) * k), self.amb.movement.popover())
    }
    pub fn quit(&self) -> Result<Duration> {
        let t = self.amb.movement.popover() * 3 / 4;
        self.pane.pop_out(t).map(|_| t)
    }

    fn view(&self) -> f32 {
        self.high - TOP_Y - FOOT
    }
    fn limit(&self, m: &Model) -> f32 {
        (m.visible_ones().map(height).sum::<f32>() + 2.0 * GAP - self.view()).max(0.0)
    }
    /// Each list item with its place on the glass, already scrolled.
    fn rows<'a>(&self, m: &'a Model) -> impl Iterator<Item = (&'a Item, Rect)> {
        let mut y = TOP_Y + GAP - self.scroll.target();
        m.visible_ones().map(move |i| {
            let r = rect(8.0, y, WIDTH - 16.0, height(i));
            y += r.h;
            (i, r)
        })
    }
    fn buttons(&self) -> [(Target, &'static str, Rect); 2] {
        let y = self.high - FOOT + 8.0;
        [(Target::Clear, t("Limpar tudo"), rect(10.0, y, 104.0, 34.0)), (Target::Erase, t("Apagar tudo, até os fixados"), rect(WIDTH - 10.0 - 206.0, y, 206.0, 34.0))]
    }
    /// For the screen reader.
    pub fn heard(&self, m: &Model) -> Hears {
        let mut parts = vec![Part::new(Heard::Field(m.query.text.clone()), t("Buscar no que copiei"), QUERY)];
        let mut focus = Some(0);
        for (i, r) in self.rows(m) {
            if (TOP_Y..self.high - FOOT).contains(&r.cy()) {
                if m.chosen == Some(i.id) {
                    focus = Some(parts.len());
                }
                parts.push(Part::new(Heard::Button, i.digest().replace('\n', ", "), r));
                if m.chosen == Some(i.id) && i.gist() == Some(Gist::Link) {
                    parts.push(Part::new(Heard::Button, t("Abrir no celular"), qr_button(r)));
                }
            }
        }
        if !m.items.is_empty() {
            parts.extend(self.buttons().map(|(_, name, r)| Part::new(Heard::Button, name, r)));
        }
        parts.iter_mut().for_each(|p| p.area = p.area.offset(MARGIN, MARGIN).scale(self.amb.scale));
        Hears { title: t("Copiados").into(), parts, focus }
    }
    /// `x` and `y` in window pixels.
    pub fn at_place(&self, m: &Model, x: i32, y: i32) -> Target {
        let k = self.amb.scale;
        let (x, y) = (x as f32 / k - MARGIN, y as f32 / k - MARGIN);
        if !rect(0.0, 0.0, WIDTH, self.high).contains(x, y) {
            return Target::Outside;
        }
        if (TOP_Y..self.high - FOOT).contains(&y) {
            return self.rows(m).find(|(_, r)| r.contains(x, y)).map_or(Target::Pane, |(i, r)| {
                let qr = m.chosen == Some(i.id) && qr_button(r).contains(x, y) && i.gist() == Some(Gist::Link);
                if qr {
                    Target::Qr(i.id)
                } else {
                    Target::Item(i.id)
                }
            });
        }
        if QUERY.contains(x, y) {
            return Target::Query;
        }
        self.buttons().into_iter().find(|b| !m.items.is_empty() && b.2.contains(x, y)).map_or(Target::Pane, |b| b.0)
    }

    /// The position in the search text closest to `x`, in window pixels.
    pub fn letter_at(&self, m: &Model, x: i32) -> usize {
        let x = x as f32 / self.amb.scale - MARGIN - FIELD.x + self.spare.get();
        let n = self.gfx.shared.char_at(&m.query.text, 14.0, 400, x);
        m.query.text.char_indices().nth(n).map_or(m.query.text.len(), |(i, _)| i)
    }

    /// Scrolls `d` logical pixels. Doesn't paint.
    pub fn scroll_by(&mut self, m: &Model, d: f32) -> Result<()> {
        let now = Instant::now();
        let dest = (self.scroll.target() + d).clamp(0.0, self.limit(m));
        if dest == self.scroll.target() {
            return Ok(());
        }
        let has_moved = (dest - self.scroll.value(now)).clamp(-SPARE, SPARE);
        self.scroll.set(dest - has_moved);
        let spring = self.amb.movement.retreat().filter(|_| has_moved.abs() > 0.5);
        self.scroll.go(now, dest, spring);
        // The list is already painted at the destination; what slides is the remainder.
        let k = self.amb.scale;
        let base = -(SPARE * k).round();
        go(&self.list.visual, h!("Offset.Y"), spring.map(|_| base + has_moved * k), base, spring, Duration::ZERO)
    }
    /// At once: the search swapped the list.
    pub fn jump_to_top(&mut self) -> Result<()> {
        self.scroll.set(0.0);
        put(&self.list.visual, h!("Offset.Y"), -(SPARE * self.amb.scale).round())
    }
    /// Enough for the selected one to show whole.
    pub fn show_chosen(&mut self, m: &Model) -> Result<()> {
        let Some(r) = self.rows(m).find(|(i, _)| Some(i.id) == m.chosen).map(|(_, r)| r) else { return self.scroll_by(m, 0.0) };
        let above = r.y - GAP - TOP_Y;
        let below = r.bottom() + GAP - (self.high - FOOT);
        self.scroll_by(m, if above < 0.0 { above } else { below.max(0.0) })
    }

    pub fn paint(&self, m: &Model, enabled: bool, under_pointer: Option<Target>) -> Result<()> {
        self.paint_fixed(m, enabled, under_pointer)?;
        self.paint_listing(m, under_pointer)
    }
    fn paint_fixed(&self, m: &Model, enabled: bool, under_pointer: Option<Target>) -> Result<()> {
        let (k, p) = (self.amb.scale, &self.p);
        let field = FIELD;
        // With a wrapping width, the measurement isn't cached: the search may repeat something copied.
        let until = |i: usize| self.gfx.shared.measure(&m.query.text[..i], 14.0, 400, Some(1e5)).0;
        let (width, cursor, marked) = (until(m.query.text.len()), until(m.query.cursor), m.query.selection());
        // Long text only moves when the cursor would leave the field.
        let spare = self.spare.get().min(cursor).max(cursor - field.w).clamp(0.0, (width - field.w).max(0.0));
        self.spare.set(spare);
        self.fixed.paint(WIDTH, self.high, k, |q| {
            q.fill(QUERY, QUERY.h / 2.0, p.well);
            q.stroke(QUERY, QUERY.h / 2.0, 1.0, p.line);
            q.icon('\u{e721}', rect(QUERY.x + 12.0, QUERY.y, 18.0, QUERY.h), 14.0, p.dim);
            if m.query.text.is_empty() {
                q.text(t("Buscar no que copiei"), field.offset(5.0, 0.0), letter(14.0, 400, Align::Left, p.dim));
            } else {
                q.clip(field);
                if !marked.is_empty() {
                    let x = until(marked.start);
                    q.fill(rect(field.x - spare + x, field.y + 8.0, until(marked.end) - x, field.h - 16.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&m.query.text, rect(field.x - spare, field.y, width + 8.0, field.h), letter(14.0, 400, Align::Left, p.text));
                q.unclip();
            }
            if m.list.is_empty() {
                let (icon, phrase) = match (enabled, m.items.is_empty()) {
                    (false, _) => ('\u{e77f}', t("Guardar o que copio está desligado")),
                    (_, true) => ('\u{e77f}', t("O que você copiar aparece aqui")),
                    _ => ('\u{e721}', t("Nada encontrado")),
                };
                let y = TOP_Y + self.view() / 2.0;
                q.icon(icon, rect(0.0, y - 52.0, WIDTH, 40.0), 32.0, p.faint);
                q.text(phrase, rect(16.0, y - 2.0, WIDTH - 32.0, 24.0), letter(15.0, 400, Align::Center, p.dim));
            }
            q.fill(rect(0.0, self.high - FOOT, WIDTH, 1.0), 0.0, p.line);
            for (target, name, r) in self.buttons() {
                if under_pointer == Some(target) {
                    q.fill(r, 10.0, p.track);
                }
                let color = if target == Target::Erase { p.bad } else { p.text };
                q.text(name, r, letter(13.0, 500, Align::Center, if m.items.is_empty() { p.faint } else { color }));
            }
            let limit = self.limit(m);
            if limit > 0.0 {
                let v = self.view();
                let h = (v * v / (v + limit)).max(28.0);
                q.fill(rect(WIDTH - 5.5, TOP_Y + (v - h) * self.scroll.target() / limit, 3.0, h), 1.5, p.faint);
            }
        })?;
        let c = rect((field.x + cursor - spare + 1.0) * k, (QUERY.cy() - 9.0) * k, 1.5 * k, 18.0 * k);
        self.cursor.place(c)
    }
    fn paint_listing(&self, m: &Model, under_pointer: Option<Target>) -> Result<()> {
        let now = Instant::now();
        let rises = SPARE - TOP_Y;
        self.list.paint(WIDTH, self.view() + 2.0 * SPARE, self.amb.scale, |q| {
            for (i, r) in self.rows(m) {
                let r = r.offset(0.0, rises);
                if q.sees(r) {
                    self.row(q, i, r, Some(i.id) == m.chosen, under_pointer == Some(Target::Qr(i.id)), now);
                }
            }
        })
    }
    fn row(&self, q: &Painter, i: &Item, r: Rect, chosen: bool, on_qr: bool, now: Instant) {
        let p = &self.p;
        let gist = i.gist();
        if chosen {
            q.fill(r.inset(0.0, 1.0), 13.0, if p.dark { p.track } else { p.raised.alpha(0.72) });
        }
        let x = match &i.fresh.thumbnail {
            Some(mini) => {
                let a = rect(r.x + 10.0, r.cy() - 34.0, 112.0, 68.0);
                q.fill(a, 9.0, p.track);
                thumbnail(q, mini, a, i.fresh.measurement);
                q.stroke(a, 9.0, 1.0, p.line);
                a.right()
            }
            None => {
                let a = rect(r.x + 10.0, r.cy() - 18.0, 36.0, 36.0);
                if let Some(Gist::Color(c)) = gist {
                    q.fill(a, 10.0, c);
                    q.stroke(a, 10.0, 1.0, p.text.alpha(0.2));
                } else {
                    q.fill(a, 10.0, p.track);
                    let glyph = match (&gist, i.fresh.kind) {
                        (Some(_), _) => '\u{e774}',
                        (_, Kind::Text) => '\u{e8d2}',
                        _ => '\u{e8b7}',
                    };
                    q.icon(glyph, a, 16.0, p.dim);
                }
                a.right()
            }
        };
        let a = rect(x + 12.0, r.y, r.right() - 78.0 - x - 12.0, r.h);
        let s = i.digest();
        if let Some(Gist::Color(c)) = gist {
            // The other ways of writing it.
            let hex = c.hex().to_uppercase();
            let others = [hex, c.rgb_text(), c.hsl_text()].into_iter().filter(|o| !o.eq_ignore_ascii_case(s.trim())).collect::<Vec<_>>().join("   ");
            q.text(&s, rect(a.x, r.cy() - 19.0, a.w, 20.0), letter(13.5, 500, Align::Left, p.text));
            q.text(&others, rect(a.x, r.cy() + 1.0, a.w, 18.0), letter(12.0, 400, Align::Left, p.dim));
        } else if i.fresh.kind == Kind::Text {
            const TWO_LINES: f32 = 37.0;
            let h = q.height(&s, 13.5, 400, a.w).min(TWO_LINES);
            q.text(&s, a.center(a.w, h + 0.5), TextStyle { wrap: true, ..letter(13.5, 400, Align::Left, p.text) });
        } else if let Some((name, rest)) = s.split_once('\n') {
            q.text(name, rect(a.x, r.cy() - 19.0, a.w, 20.0), letter(13.5, 500, Align::Left, p.text));
            q.text(rest, rect(a.x, r.cy() + 1.0, a.w, 18.0), letter(12.0, 400, Align::Left, p.dim));
        }
        zero_text(s);
        if chosen && gist == Some(Gist::Link) {
            let a = qr_button(r);
            q.fill(a, 10.0, if on_qr { p.accent } else { p.track });
            return q.icon('\u{ed14}', a, 16.0, if on_qr { p.on_accent } else { p.text });
        }
        let hour = rect(r.right() - 78.0, if i.pinned { r.cy() - 19.0 } else { r.cy() - 9.0 }, 66.0, 18.0);
        q.text(&has_some(now.saturating_duration_since(i.when)), hour, letter(11.5, 400, Align::Right, p.dim));
        if i.pinned {
            q.icon('\u{e840}', rect(hour.right() - 15.0, r.cy() + 2.0, 15.0, 15.0), 13.0, p.accent);
        }
    }
}

fn thumbnail(q: &Painter, m: &Thumbnail, a: Rect, measurement: (u32, u32)) {
    let b = Bitmap::new(m.width, m.height, m.bgra.to_vec());
    if measurement.0 as f32 >= a.w && measurement.1 as f32 >= a.h {
        q.image(&b, a, 9.0, 1.0);
    } else {
        // A small image is not scaled up.
        q.image_fit(&b, a.center((measurement.0 as f32).min(a.w), (measurement.1 as f32).min(a.h)), 1.0);
    }
    if let Ok(mut b) = Rc::try_unwrap(b) {
        zero_out(&mut b.bgra);
    }
}
