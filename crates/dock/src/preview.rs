//! The card with the windows of the app under the pointer. The thumbnails belong to Windows and sit on top of
//! everything; here we say where. That's why the card doesn't grow or rise when opening: they wouldn't keep up.
use crate::calc;
use crate::painting;
use crate::pane::Pane;
use crate::scene::{Ambience, Metrics, FOLLOWS};
use crate::side;
use doca_access::{Kind as Heard, Part};
use doca_i18n::{t, tf};
use doca_types::{Image, ItemDock, Side, ThumbButton, Window};
use smooth_compose::glass::{fade, go};
use smooth_compose::parts::Frame;
use smooth_compose::{Align, Bitmap, Gfx, GlassStyle, Layer, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::{CompositionPropertySet, ContainerVisual};
use windows_numerics::Vector3;

const BORDER: f32 = 7.0;
const INDENT: f32 = 6.0;
const TITLE: f32 = 28.0;
const CLOSE_BOX: f32 = 20.0;
/// The largest slot for a thumbnail, and the smallest width that still leaves the title readable.
const LARGER: (f32, f32) = (236.0, 132.0);
const SMALLER: f32 = 128.0;
pub const CORNER: f32 = 6.0;
/// The strip with the program's own buttons, and each one of them.
const BUTTONS: f32 = 32.0;
const BUTTON: (f32, f32) = (32.0, 26.0);

/// What is under the pointer in the piece of one window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Window,
    CloseBox,
    Button(u32),
}

#[derive(Clone, PartialEq)]
pub struct Mini {
    pub window: Window,
    pub title: String,
    /// `None` when there is no thumbnail, as with minimized ones.
    pub size: Option<(f32, f32)>,
    pub buttons: Vec<ThumbButton>,
}

pub struct Preview {
    pane: Pane,
    layer_view: Layer,
    /// Stands upright what is on the card; inside it the math is the screen's.
    foot: ContainerVisual,
    highlighter: Frame,
    button_light: Frame,
    close_box: Layer,
    p: Palette,
    /// The app the windows belong to; `None` with the card closed.
    pub owner_window: Option<String>,
    mini_views: Vec<Mini>,
    /// In the dock window.
    pub ret: Rect,
    /// From the card's corner, as seen on screen.
    cells: Vec<Rect>,
    under_pointer: Option<(Window, Spot)>,
    side: Side,
}

impl Preview {
    pub fn new_one(gfx: &Rc<Gfx>, m: &Metrics, amb: &Ambience, lens: &CompositionPropertySet, style_of: &GlassStyle, p: Palette) -> Result<Preview> {
        let pane = Pane::fresh(gfx, (m.width, m.height), amb.height as f32, "0", "l.t", ["g.x", "g.y", "g.w", "g.h"], lens, style_of, &p)?;
        pane.props.InsertScalar(h!("r"), amb.corner(18.0, 100.0))?;
        pane.root.SetOpacity(0.0)?;
        let highlighter = Frame::new(gfx, (m.width, m.height), 0.0, p.text.alpha(0.11))?;
        let button_light = Frame::new(gfx, (m.width, m.height), 0.0, p.text.alpha(0.13))?;
        let (layer_view, close_box) = (gfx.layer()?, gfx.layer()?);
        close_box.visual.SetOpacity(0.0)?;
        let foot = gfx.compositor.CreateContainerVisual()?;
        foot.Children()?.InsertAtTop(&highlighter.visual)?;
        foot.Children()?.InsertAtTop(&button_light.visual)?;
        for l in [&layer_view, &close_box] {
            foot.Children()?.InsertAtTop(&l.visual)?;
        }
        pane.contents.Children()?.InsertAtTop(&foot)?;
        Ok(Preview {
            pane,
            layer_view,
            foot,
            highlighter,
            button_light,
            close_box,
            p,
            owner_window: None,
            mini_views: vec![],
            ret: Rect::default(),
            cells: vec![],
            under_pointer: None,
            side: amb.side,
        })
    }
    pub fn root(&self) -> &windows::UI::Composition::ContainerVisual {
        &self.pane.root
    }
    pub fn tint_with(&mut self, c: &windows::UI::Composition::Compositor, p: Palette) -> Result<()> {
        self.p = p;
        self.pane.tint_with(c, &p)
    }

    /// Shows the windows of `item` with the card's base at `base`. Returns the place of each thumbnail, or
    /// `None` if nothing changed.
    pub fn opens(&mut self, m: &Metrics, amb: &Ambience, motion: &Motion, (middle_point, base): (f32, f32), item: &ItemDock, mini_views: Vec<Mini>) -> Result<Option<Vec<(isize, Rect)>>> {
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (border, indent, title, strip) = (q(BORDER), q(INDENT), q(TITLE), q(Self::strip(&mini_views)));
        let n = mini_views.len() as f32;
        let sizes: Vec<_> = mini_views.iter().map(|m| m.size).collect();
        if amb.upright() {
            return self.opens_upright(m, amb, motion, (middle_point, base), item, mini_views);
        }
        let free = m.width - 2.0 * (m.gap + border) - 2.0 * indent * n;
        let (widths, tall) = calc::thumbnails(&sizes, free, (q(LARGER.0), q(LARGER.1)), q(SMALLER));
        let (w, h) = (2.0 * border + widths.iter().sum::<f32>() + 2.0 * indent * n, 2.0 * border + title + tall + indent + strip);
        let x = (middle_point - w / 2.0).round().min(m.width - m.gap - w).max(m.gap);
        let ret = rect(x, (base - h).round(), w, h);
        if self.owner_window.as_ref() == Some(&item.app.id) && self.mini_views == mini_views && self.ret == ret {
            return Ok(None);
        }
        let mut cx = border;
        let cells = widths
            .iter()
            .map(|l| {
                let c = rect(cx, border, l + 2.0 * indent, title + tall + indent + strip);
                cx += c.w;
                c
            })
            .collect();
        self.shows(amb, motion, ret, cells, item, mini_views).map(Some)
    }

    /// One thumbnail below the other, all the same width.
    fn opens_upright(&mut self, m: &Metrics, amb: &Ambience, motion: &Motion, (middle_point, base): (f32, f32), item: &ItemDock, mut mini_views: Vec<Mini>) -> Result<Option<Vec<(isize, Rect)>>> {
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (border, indent, title) = (q(BORDER), q(INDENT), q(TITLE));
        let free = m.width - 2.0 * (m.gap + border);
        let sizes: Vec<_> = mini_views.iter().map(|m| m.size).collect();
        let around = title + indent + q(Self::strip(&mini_views));
        let (tall_ones, width_px) = calc::stacked(&sizes, free, around, (q(LARGER.0) * 0.8, q(LARGER.1)), (q(SMALLER), q(40.0))).unwrap_or_else(|| {
            // shortcut: titles that don't fit either are left out; Alt+Tab has them all. A list that scrolls, if it bothers anyone.
            mini_views.truncate((free / (title + indent)).max(1.0) as usize);
            for m in &mut mini_views {
                (m.size, m.buttons) = (None, vec![]);
            }
            (vec![0.0; mini_views.len()], q(LARGER.0) * 0.8)
        });
        let (n, strip) = (mini_views.len() as f32, q(Self::strip(&mini_views)));
        let (cw, ch) = (2.0 * border + width_px + 2.0 * indent, 2.0 * border + tall_ones.iter().sum::<f32>() + (title + indent + strip) * n);
        let x = (middle_point - ch / 2.0).round().min(m.width - m.gap - ch).max(m.gap);
        let ret = rect(x, (base - cw).round(), ch, cw);
        if self.owner_window.as_ref() == Some(&item.app.id) && self.mini_views == mini_views && self.ret == ret {
            return Ok(None);
        }
        let mut cy = border;
        let cells = tall_ones
            .iter()
            .map(|a| {
                let c = rect(border, cy, width_px + 2.0 * indent, title + a + indent + strip);
                cy += c.h;
                c
            })
            .collect();
        self.shows(amb, motion, ret, cells, item, mini_views).map(Some)
    }

    /// Paints the card in `ret` of the scene with these cells, which are in screen terms, and returns the thumbnails'
    /// place in the scene.
    fn shows(&mut self, amb: &Ambience, motion: &Motion, ret: Rect, cells: Vec<Rect>, item: &ItemDock, mini_views: Vec<Mini>) -> Result<Vec<(isize, Rect)>> {
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (indent, title, strip) = (q(INDENT), q(TITLE), q(Self::strip(&mini_views)));
        let opened = self.owner_window.is_some();
        (self.side, self.cells) = (amb.side, cells);
        self.foot.SetTransformMatrix(side::unflip(amb.side, ret.h))?;
        let (w, h) = if amb.upright() { (ret.h, ret.w) } else { (ret.w, ret.h) };
        let placement = |c: &Rect| rect(c.x + indent, c.y + title, c.w - 2.0 * indent, c.h - title - indent - strip);
        self.layer_view.paint(w / k, h / k, k, |q| {
            for (c, m) in self.cells.iter().zip(&mini_views) {
                let a = c.scale(1.0 / k);
                let name = if m.title.trim().is_empty() { &item.app.name } else { m.title.trim() };
                q.text(name, rect(a.x + INDENT + 3.0, a.y, a.w - 2.0 * INDENT - CLOSE_BOX - 5.0, TITLE), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: self.p.text, wrap: false });
                for (i, b) in m.buttons.iter().enumerate() {
                    let r = Self::button_at(c, m, i, k).scale(1.0 / k);
                    if let Some(image) = drawing(&b.icon, self.p.dark) {
                        q.image_fit(&image, r.center(16.0, 16.0), if b.enabled { 1.0 } else { 0.35 });
                    }
                }
                if m.size.is_none() && placement(c).h > 0.0 {
                    let b = placement(c).scale(1.0 / k);
                    q.fill(b, CORNER, self.p.text.alpha(0.07));
                    let l = 48f32.min(b.h * 0.7).min(b.w * 0.7);
                    q.inner(b.center(l, l), |q| painting::icon(q, &item.app, item.icon.as_deref(), amb.is_dark));
                }
            }
        })?;
        let spring = (opened && !motion.reduced).then_some(FOLLOWS);
        for (n, v) in [(h!("x"), ret.x), (h!("y"), ret.y), (h!("w"), ret.w), (h!("h"), ret.h)] {
            go(&self.pane.props, n, None, v, spring, Duration::ZERO)?;
        }
        if !opened {
            fade(&self.pane.root, None, 1.0, motion.content_out(), Duration::ZERO)?;
        }
        let placements = self.cells.iter().zip(&mini_views).filter(|(_, m)| m.size.is_some()).map(|(c, m)| (m.window, side::of_screen(amb.side, ret.h, placement(c)).offset(ret.x, ret.y))).collect();
        (self.owner_window, self.mini_views, self.ret) = (Some(item.app.id.clone()), mini_views, ret);
        // The cells moved under the highlight.
        self.under_pointer = None;
        self.highlighter.hide(Duration::ZERO)?;
        self.button_light.hide(Duration::ZERO)?;
        self.close_box.visual.SetOpacity(0.0)?;
        fade(&self.close_box.visual, None, 0.0, Duration::ZERO, Duration::ZERO)?;
        Ok(placements)
    }

    /// Returns whether it was open.
    pub fn closes(&mut self, motion: &Motion) -> Result<bool> {
        let was_there = self.owner_window.take().is_some();
        if was_there {
            self.mini_views.clear();
            self.point_at(None, 1.0, motion)?;
            fade(&self.pane.root, None, 0.0, motion.content_out(), Duration::ZERO)?;
        }
        Ok(was_there)
    }

    fn close_box_at(c: &Rect, k: f32) -> Rect {
        let l = (CLOSE_BOX * k).round();
        rect(c.right() - (INDENT * k).round() - l, c.y + ((TITLE * k - l) / 2.0).round(), l, l)
    }

    /// Height of the strip with the buttons, the same for all when any window has them.
    fn strip(mini_views: &[Mini]) -> f32 {
        if mini_views.iter().any(|m| !m.buttons.is_empty()) {
            BUTTONS
        } else {
            0.0
        }
    }
    /// Button `i` of this window, centered at the foot of its cell. Many in a narrow cell get closer together.
    fn button_at(c: &Rect, m: &Mini, i: usize, k: f32) -> Rect {
        let n = m.buttons.len() as f32;
        let w = (BUTTON.0 * k).min((c.w - 2.0 * INDENT * k) / n);
        let y = c.bottom() - (BUTTONS + BUTTON.1) / 2.0 * k;
        rect((c.cx() - w * n / 2.0 + w * i as f32).round(), y.round(), w, (BUTTON.1 * k).round())
    }

    /// The window size, if there is a thumbnail of it on the card.
    pub fn has(&self, j: Window) -> bool {
        self.mini_views.iter().any(|m| m.window == j && m.size.is_some())
    }

    /// The window under the point and what of it; `Some(None)` on the card's edge or on a button that does nothing now,
    /// `None` outside it.
    pub fn at_place(&self, x: f32, y: f32, k: f32) -> Option<Option<(Window, Spot)>> {
        if self.owner_window.is_none() || !self.ret.contains(x, y) {
            return None;
        }
        let p = side::to_screen(self.side, self.ret.h, rect(x - self.ret.x, y - self.ret.y, 0.0, 0.0));
        let (x, y) = (p.x, p.y);
        let Some((c, m)) = self.cells.iter().zip(&self.mini_views).find(|(c, _)| c.contains(x, y)) else { return Some(None) };
        let spot = match (0..m.buttons.len()).find(|i| Self::button_at(c, m, *i, k).contains(x, y)) {
            Some(i) if m.buttons[i].clickable => Spot::Button(m.buttons[i].id),
            Some(_) => return Some(None),
            None if Self::close_box_at(c, k).contains(x, y) => Spot::CloseBox,
            None => Spot::Window,
        };
        Some(Some((m.window, spot)))
    }

    /// What there is on the card, for the screen reader.
    pub fn heard(&self, k: f32) -> Vec<Part> {
        let mut v = vec![];
        if self.owner_window.is_none() {
            return v;
        }
        for (c, m) in self.cells.iter().zip(&self.mini_views) {
            let mut put = |name: String, r: Rect| v.push(Part::new(Heard::Button, name, side::of_screen(self.side, self.ret.h, r).offset(self.ret.x, self.ret.y)));
            put(m.title.clone(), *c);
            for i in (0..m.buttons.len()).filter(|i| m.buttons[*i].clickable) {
                put(tf("Botão {}", &[&(i + 1)]), Self::button_at(c, m, i, k));
            }
            put(format!("{}: {}", t("Fechar janela"), m.title), Self::close_box_at(c, k));
        }
        v
    }

    pub fn point_at(&mut self, under_pointer: Option<(Window, Spot)>, k: f32, motion: &Motion) -> Result<()> {
        // The caller may not yet know the window closed.
        let under_pointer = under_pointer.filter(|(j, _)| self.mini_views.iter().any(|m| m.window == *j));
        if self.under_pointer == under_pointer {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.under_pointer, under_pointer);
        let placement = under_pointer.and_then(|(j, spot)| Some((self.mini_views.iter().position(|m| m.window == j)?, spot)));
        let button = placement.and_then(|(i, spot)| {
            let m = &self.mini_views[i];
            let b = m.buttons.iter().position(|b| spot == Spot::Button(b.id))?;
            Some(Self::button_at(&self.cells[i], m, b, k))
        });
        match button {
            Some(r) => self.button_light.go(r, 7.0 * k, motion.follow(), motion.content_out())?,
            None => self.button_light.hide(motion.content_out())?,
        }
        let Some((c, on_x)) = placement.map(|(i, spot)| (self.cells[i], spot == Spot::CloseBox)) else {
            self.highlighter.hide(motion.content_out())?;
            return fade(&self.close_box.visual, None, 0.0, motion.content_out(), Duration::ZERO);
        };
        self.highlighter.go(c, 12.0 * k, motion.follow(), motion.content_out())?;
        let r = Self::close_box_at(&c, k);
        self.close_box.paint(r.w / k, r.h / k, k, |q| {
            let a = q.area();
            q.circle(a.cx(), a.cy(), a.w / 2.0, if on_x { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { self.p.text.alpha(0.12) });
            q.icon('\u{E711}', a, 8.5, if on_x { Color::WHITE } else { self.p.text });
        })?;
        self.close_box.visual.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        if was.is_none() {
            fade(&self.close_box.visual, None, 1.0, motion.content_out(), Duration::ZERO)?;
        }
        Ok(())
    }
    /// Whether the click on this button also closes the card.
    pub fn closes_on(&self, j: Window, id: u32) -> bool {
        self.mini_views.iter().any(|m| m.window == j && m.buttons.iter().any(|b| b.id == id && b.closes))
    }

    pub fn press_down(&self, sim: bool, k: f32, motion: &Motion) -> Result<()> {
        self.highlighter.squeeze(if sim { 2.5 * k } else { 0.0 }, motion.feedback())
    }
}

/// White figures, which is what nearly every program sends, vanish on light glass: there they become dark.
fn drawing(i: &Image, is_dark: bool) -> Option<Rc<Bitmap>> {
    if is_dark || !painting::almost_white(i) {
        return painting::bitmap(i);
    }
    let bgra = i.bgra.as_chunks::<4>().0.iter().flat_map(|p| [0, 0, 0, (p[3] as u32 * 85 / 100) as u8]).collect();
    painting::bitmap(&Image { width: i.width, height: i.height, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_stay_in_the_cell_without_overlapping() {
        let icon = std::sync::Arc::new(Image { width: 1, height: 1, bgra: vec![255; 4] });
        for (n, width, k) in [(1, 248.0, 1.0), (3, 248.0, 1.25), (7, 140.0, 1.0), (7, 210.0, 1.5)] {
            let buttons = (0..n).map(|id| ThumbButton { id, icon: icon.clone(), enabled: true, clickable: true, closes: false }).collect();
            let m = Mini { window: 1, title: String::new(), size: None, buttons };
            let c = rect(30.0, 10.0, width, 200.0);
            let all: Vec<Rect> = (0..n as usize).map(|i| Preview::button_at(&c, &m, i, k)).collect();
            assert!(all.iter().all(|r| r.x >= c.x && r.right() <= c.right() && r.y > c.y && r.bottom() <= c.bottom()), "{n} in {width}");
            // They are rounded to whole pixels.
            assert!(all.windows(2).all(|p| p[0].right() <= p[1].x + 1.0), "{n} in {width}");
        }
        assert_eq!(Preview::strip(&[Mini { window: 1, title: String::new(), size: None, buttons: vec![] }]), 0.0);
    }
}
