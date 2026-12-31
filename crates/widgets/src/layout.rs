//! Where each piece of a widget goes. An item only says what comes beside what; the sizes are settled here, so that
//! nothing it can say leaves the card.
use crate::data::{capital, Data};
use doca_i18n::t;
use doca_status::calendar::{self, Month};
use doca_types::*;
use smooth_shapes::{rect, Rect};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const LINE: f32 = 5.0;
const BUTTON: (f32, f32) = (36.0, 32.0);
/// From here up the text is a number to see from afar: it takes only the height of the digits.
pub const BIG: f32 = 30.0;

/// Compared by address first: the same cover arrives many times.
#[derive(Clone, Debug)]
pub struct Cover(pub Arc<Image>);
impl PartialEq for Cover {
    fn eq(&self, o: &Cover) -> bool {
        Arc::ptr_eq(&self.0, &o.0) || self.0 == o.0
    }
}

/// A piece ready to paint, with the data already in it: two equal lists give the same picture.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Text { text: String, size: f32, strong: bool, centered: bool, color: PieceColor },
    Icon { name: Glyph, size: f32, color: PieceColor },
    Cover(Option<Cover>),
    Bar(Option<f32>),
    Ring(Option<f32>),
    Chart(Vec<Vec<f32>>),
    Month { month: Month, day: u32, start: u32, title: String },
    Devices(Vec<(String, u8)>),
    Notes(String),
    Button { action: PieceAction, playing: bool, works: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placing {
    pub at: Rect,
    pub what: What,
}

/// Width and height of a line of text, by size and weight.
pub type Measure<'a> = &'a dyn Fn(&str, f32, u16) -> (f32, f32);

pub struct Asks<'a> {
    pub form: &'a Form,
    pub options: &'a [ItemOption],
    /// What the person chose; the rest is as the item says.
    pub chosen: &'a BTreeMap<String, bool>,
    pub upright: bool,
    pub notes: &'a str,
}

pub fn weight(strong: bool) -> u16 {
    if strong {
        600
    } else {
        400
    }
}

/// The card, standing or not.
pub fn area(size: WidgetSize, upright: bool) -> (f32, f32) {
    let (w, h) = size.area();
    if upright {
        (h, w)
    } else {
        (w, h)
    }
}

pub fn place(asks: &Asks, data: &Data, measure: Measure) -> Vec<Placing> {
    let (w, h) = area(asks.form.size, asks.upright);
    let margin = if matches!(asks.form.size, WidgetSize::Tiny | WidgetSize::Strip) { 12.0 } else { 18.0 };
    let (root, turned) = match &asks.form.upright {
        Some(r) if asks.upright => (r, false),
        _ => (&asks.form.root, asks.upright),
    };
    let mut l = Layout { asks, data, measure, turned, out: vec![] };
    l.put(root, rect(0.0, 0.0, w, h).inset(margin, margin));
    l.out
}

/// The pieces in use that something has to keep watching for.
pub fn any(asks: &Asks, is: &dyn Fn(&Piece) -> bool) -> bool {
    fn go(p: &Piece, asks: &Asks, is: &dyn Fn(&Piece) -> bool) -> bool {
        is(p) || shown(std::slice::from_ref(p), asks).iter().any(|q| if std::ptr::eq(*q, p) { p.children().any(|c| go(c, asks, is)) } else { go(q, asks, is) })
    }
    let root = asks.form.upright.as_ref().filter(|_| asks.upright).unwrap_or(&asks.form.root);
    go(root, asks, is)
}

/// The pieces with each `When` replaced by the side in use.
fn shown<'p>(items: &'p [Piece], asks: &Asks) -> Vec<&'p Piece> {
    let mut v = vec![];
    for p in items {
        match p {
            Piece::When { option, items, otherwise } => {
                let on = asks.chosen.get(option).copied().unwrap_or_else(|| asks.options.iter().any(|o| o.id == *option && o.on));
                v.extend(shown(if on { items } else { otherwise }, asks));
            }
            _ => v.push(p),
        }
    }
    v
}

#[derive(Clone, Copy, Debug, Default)]
struct Want {
    w: f32,
    h: f32,
    /// Takes what is left in that direction.
    more_w: bool,
    more_h: bool,
    /// Has text, which can be cut short.
    soft: bool,
}

struct Layout<'a> {
    asks: &'a Asks<'a>,
    data: &'a Data,
    measure: Measure<'a>,
    /// Rows and columns trade places.
    turned: bool,
    out: Vec<Placing>,
}

impl Layout<'_> {
    /// What to write, and whether it's the real data and not what goes in its place.
    fn text(&self, value: &str) -> (String, bool) {
        let mut s = String::new();
        for b in bits(value).unwrap_or_default() {
            match b {
                Bit::Plain(p) => s += &p,
                Bit::Datum(d) => match self.data.text(d) {
                    Ok(v) => s += &v,
                    Err(why) => return (why.into(), false),
                },
            }
        }
        (s, true)
    }
    /// The lines and the size of a text piece.
    fn lines(&self, value: &str, size: u8) -> (Vec<String>, f32) {
        let (s, real) = self.text(value);
        let size = if real { f32::from(size) } else { f32::from(size).min(13.0) };
        // Standing, the hour doesn't fit in one line.
        if self.asks.upright && value == "{time}" {
            let n: Vec<String> = s.split(|c: char| !c.is_numeric()).filter(|p| !p.is_empty()).take(2).map(Into::into).collect();
            if n.len() == 2 {
                return (n, size);
            }
        }
        (vec![s], size)
    }
    fn line_height(&self, size: f32, weight: u16) -> f32 {
        if size >= BIG {
            size * 0.95
        } else {
            (self.measure)("0", size, weight).1
        }
    }

    /// `high` is the height at hand, which square pieces turn into width.
    fn want(&self, p: &Piece, high: f32) -> Want {
        match p {
            Piece::Column { items, gap } | Piece::Row { items, gap } => {
                let row = matches!(p, Piece::Row { .. }) != self.turned;
                let v: Vec<_> = shown(items, self.asks).into_iter().map(|i| self.want(i, high)).collect();
                let gaps = f32::from(*gap) * v.len().saturating_sub(1) as f32;
                let (sum, max) = (|f: fn(&Want) -> f32| v.iter().map(f).sum::<f32>() + gaps, |f: fn(&Want) -> f32| v.iter().map(f).fold(0.0, f32::max));
                let (w, h) = if row { (sum(|k| k.w), max(|k| k.h)) } else { (max(|k| k.w), sum(|k| k.h)) };
                let space = shown(items, self.asks).iter().any(|i| matches!(i, Piece::Space {}));
                let any = |f: fn(&Want) -> bool| v.iter().any(f);
                Want { w, h, more_w: (row && space) || any(|k| k.more_w), more_h: (!row && space) || any(|k| k.more_h), soft: any(|k| k.soft) }
            }
            Piece::Stack { items } => shown(items, self.asks).into_iter().map(|i| self.want(i, high)).fold(Want::default(), |a, b| Want {
                w: a.w.max(b.w),
                h: a.h.max(b.h),
                more_w: a.more_w || b.more_w,
                more_h: a.more_h || b.more_h,
                soft: a.soft || b.soft,
            }),
            Piece::Text { value, size, strong, .. } => {
                let (lines, size) = self.lines(value, *size);
                let w = lines.iter().map(|s| (self.measure)(s, size, weight(*strong)).0).fold(0.0, f32::max);
                Want { w: w.ceil(), h: (self.line_height(size, weight(*strong)) * lines.len() as f32).ceil(), soft: true, ..Default::default() }
            }
            Piece::Icon { size, .. } => Want { w: f32::from(*size) * 1.25, h: f32::from(*size) * 1.25, ..Default::default() },
            Piece::Cover {} | Piece::Ring { .. } => Want { w: high, h: high, more_h: true, ..Default::default() },
            Piece::Bar { .. } => Want { w: 24.0, h: LINE, more_w: true, ..Default::default() },
            Piece::Chart { .. } => Want { w: 24.0, h: 16.0, more_w: true, more_h: true, ..Default::default() },
            Piece::Month { .. } | Piece::Devices {} | Piece::Notes {} => Want { w: 60.0, h: 40.0, more_w: true, more_h: true, ..Default::default() },
            Piece::Button { .. } => Want { w: BUTTON.0, h: BUTTON.1, ..Default::default() },
            Piece::Space {} | Piece::When { .. } => Want::default(),
        }
    }

    fn put(&mut self, p: &Piece, a: Rect) {
        match p {
            Piece::Column { items, gap } | Piece::Row { items, gap } => {
                let row = matches!(p, Piece::Row { .. }) != self.turned;
                self.share(&shown(items, self.asks), f32::from(*gap), row, a);
            }
            Piece::Stack { items } => {
                for i in shown(items, self.asks) {
                    let k = self.want(i, a.h);
                    let (w, h) = (if k.more_w { a.w } else { k.w.min(a.w) }, if k.more_h { a.h } else { k.h.min(a.h) });
                    let from = self.out.len();
                    self.put(i, a.center(w, h));
                    for q in &mut self.out[from..] {
                        if let What::Text { centered, .. } = &mut q.what {
                            *centered = true;
                        }
                    }
                }
            }
            Piece::When { .. } => {
                for i in shown(std::slice::from_ref(p), self.asks) {
                    self.put(i, a);
                }
            }
            Piece::Space {} => {}
            Piece::Text { value, size, strong, color } => {
                let (lines, size) = self.lines(value, *size);
                let wide = lines.iter().map(|s| (self.measure)(s, size, weight(*strong)).0).fold(0.0, f32::max);
                // A number is only useful whole.
                let size = if size >= 18.0 && wide > a.w { (size * a.w / wide * 0.98).max(size * 0.5) } else { size };
                let h = a.h / lines.len() as f32;
                for (i, text) in lines.into_iter().enumerate() {
                    self.push(rect(a.x, a.y + h * i as f32, a.w, h), What::Text { text, size, strong: *strong, centered: false, color: *color });
                }
            }
            Piece::Icon { name, size, color } => self.push(a, What::Icon { name: *name, size: f32::from(*size), color: *color }),
            Piece::Cover {} => {
                let cover = self.data.music.as_ref().and_then(|m| m.cover.clone()).map(Cover);
                self.push(square(a), What::Cover(cover))
            }
            Piece::Ring { value } => self.push(square(a), What::Ring(self.data.level(*value))),
            Piece::Bar { value } => self.push(a.center(a.w, LINE.min(a.h)), What::Bar(self.data.level(*value))),
            Piece::Chart { values } => self.push(a, What::Chart(values.iter().map(|l| self.data.series(*l).to_vec()).collect())),
            Piece::Month { monday } => {
                let (month, day) = self.data.month;
                let start = if *monday { 1 } else { calendar::start() };
                self.push(a, What::Month { month, day, start, title: capital(&month.name()) })
            }
            Piece::Devices {} => self.push(a, What::Devices(self.data.devices.clone())),
            Piece::Notes {} => self.push(a, What::Notes(self.asks.notes.into())),
            Piece::Button { action } => {
                let m = self.data.music.as_ref();
                let works = m.is_some_and(|m| match action {
                    PieceAction::Play => true,
                    PieceAction::Back => m.can_go_back,
                    PieceAction::Forward => m.can_advance,
                });
                let at = a.center(BUTTON.0.min(a.w), BUTTON.1.min(a.h));
                self.push(at, What::Button { action: *action, playing: m.is_some_and(|m| m.playing), works })
            }
        }
    }

    fn push(&mut self, at: Rect, what: What) {
        self.out.push(Placing { at, what });
    }

    /// Side by side or one below the other. What doesn't fit is taken first from the texts, then from all alike.
    fn share(&mut self, items: &[&Piece], gap: f32, row: bool, a: Rect) {
        let v: Vec<Want> = items.iter().map(|i| self.want(i, a.h)).collect();
        // In a column these are as tall as they are wide, and leave the rest to the others.
        let square = |i: usize| !row && is_square(items[i]);
        let more = |i: usize| matches!(items[i], Piece::Space {}) || if row { v[i].more_w } else { v[i].more_h && !square(i) };
        let gap = if items.len() > 1 { gap.min(0.3 * if row { a.w } else { a.h } / (items.len() - 1) as f32) } else { 0.0 };
        let all = (if row { a.w } else { a.h }) - gap * items.len().saturating_sub(1) as f32;
        let mut long: Vec<f32> = (0..items.len())
            .map(|i| {
                if row {
                    v[i].w
                } else if square(i) {
                    a.w.min(all)
                } else {
                    v[i].h
                }
            })
            .collect();
        let over = long.iter().sum::<f32>() - all;
        if over > 0.0 {
            let soft: f32 = (0..items.len()).filter(|&i| row && v[i].soft).map(|i| long[i]).sum();
            let k = if soft > 0.0 { ((soft - over) / soft).max(0.0) } else { 1.0 };
            (0..items.len()).filter(|&i| row && v[i].soft).for_each(|i| long[i] *= k);
            let still = long.iter().sum::<f32>();
            if still > all {
                long.iter_mut().for_each(|l| *l *= all.max(0.0) / still);
            }
        } else {
            let n = (0..items.len()).filter(|&i| more(i)).count().max(1) as f32;
            (0..items.len()).filter(|&i| more(i)).for_each(|i| long[i] -= over / n);
        }
        let mut from = if row { a.x } else { a.y };
        for (i, p) in items.iter().enumerate() {
            let at = if row {
                let h = if v[i].more_h { a.h } else { v[i].h.min(a.h) };
                rect(from, a.cy() - h / 2.0, long[i], h)
            } else {
                // A button or an icon alone in a column stays on the left, like the text.
                let w = if matches!(p, Piece::Button { .. } | Piece::Icon { .. }) { v[i].w.min(a.w) } else { a.w };
                rect(a.x, from, w, long[i])
            };
            self.put(p, at);
            from += long[i] + gap;
        }
    }
}

fn is_square(p: &Piece) -> bool {
    match p {
        Piece::Cover {} | Piece::Ring { .. } => true,
        Piece::Stack { items } => items.iter().any(is_square),
        _ => false,
    }
}

fn square(a: Rect) -> Rect {
    let n = a.w.min(a.h);
    a.center(n, n)
}

/// What a screen reader says of the widget, besides its name.
pub fn spoken(v: &[Placing]) -> String {
    let percent = |l: &Option<f32>| l.map(|l| format!("{}%", (l * 100.0).round()));
    let of = |p: &Placing| match &p.what {
        What::Text { text, .. } => Some(text.clone()),
        What::Ring(l) | What::Bar(l) => percent(l),
        What::Month { title, day, .. } => Some(format!("{day}, {title}")),
        What::Devices(d) if d.is_empty() => Some(t("Nenhum aparelho").into()),
        What::Devices(d) => Some(d.iter().map(|(n, c)| format!("{n} {c}%")).collect::<Vec<_>>().join(", ")),
        What::Notes(n) => Some(n.clone()),
        _ => None,
    };
    let mut said: Vec<String> = v.iter().filter_map(of).filter(|s| !s.is_empty()).collect();
    // The ring and the number inside it say the same.
    said.dedup();
    said.join(", ")
}
