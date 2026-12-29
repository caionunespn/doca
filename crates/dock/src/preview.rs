//! The card with the windows of the app under the pointer. The thumbnails belong to Windows and sit on top of
//! everything; here we say where. That's why the card doesn't grow or rise when opening: they wouldn't keep up.
use crate::calc;
use crate::painting;
use crate::pane::Pane;
use crate::scene::{Ambience, Metrics, FOLLOWS};
use crate::side;
use doca_types::{ItemDock, Side, Window};
use smooth_compose::glass::{fade, go};
use smooth_compose::parts::Frame;
use smooth_compose::{Align, Gfx, GlassStyle, Layer, TextStyle};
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

#[derive(Clone, PartialEq)]
pub struct Mini {
    pub window: Window,
    pub title: String,
    /// `None` when there is no thumbnail, as with minimized ones.
    pub size: Option<(f32, f32)>,
}

pub struct Preview {
    pane: Pane,
    layer_view: Layer,
    /// Stands upright what is on the card; inside it the math is the screen's.
    foot: ContainerVisual,
    highlighter: Frame,
    close_box: Layer,
    p: Palette,
    /// The app the windows belong to; `None` with the card closed.
    pub owner_window: Option<String>,
    mini_views: Vec<Mini>,
    /// In the dock window.
    pub ret: Rect,
    /// From the card's corner, as seen on screen.
    cells: Vec<Rect>,
    under_pointer: Option<(Window, bool)>,
    side: Side,
}

impl Preview {
    pub fn new_one(gfx: &Rc<Gfx>, m: &Metrics, amb: &Ambience, lens: &CompositionPropertySet, style_of: &GlassStyle, p: Palette) -> Result<Preview> {
        let pane = Pane::fresh(gfx, (m.width, m.height), amb.height as f32, "0", "l.t", ["g.x", "g.y", "g.w", "g.h"], lens, style_of, &p)?;
        pane.props.InsertScalar(h!("r"), amb.corner(18.0, 100.0))?;
        pane.root.SetOpacity(0.0)?;
        let highlighter = Frame::new(gfx, (m.width, m.height), 0.0, p.text.alpha(0.11))?;
        let (layer_view, close_box) = (gfx.layer()?, gfx.layer()?);
        close_box.visual.SetOpacity(0.0)?;
        let foot = gfx.compositor.CreateContainerVisual()?;
        foot.Children()?.InsertAtTop(&highlighter.visual)?;
        for l in [&layer_view, &close_box] {
            foot.Children()?.InsertAtTop(&l.visual)?;
        }
        pane.contents.Children()?.InsertAtTop(&foot)?;
        Ok(Preview { pane, layer_view, foot, highlighter, close_box, p, owner_window: None, mini_views: vec![], ret: Rect::default(), cells: vec![], under_pointer: None, side: amb.side })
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
        let (border, indent, title) = (q(BORDER), q(INDENT), q(TITLE));
        let n = mini_views.len() as f32;
        let sizes: Vec<_> = mini_views.iter().map(|m| m.size).collect();
        if amb.upright() {
            return self.opens_upright(m, amb, motion, (middle_point, base), item, mini_views);
        }
        let free = m.width - 2.0 * (m.gap + border) - 2.0 * indent * n;
        let (widths, tall) = calc::thumbnails(&sizes, free, (q(LARGER.0), q(LARGER.1)), q(SMALLER));
        let (w, h) = (2.0 * border + widths.iter().sum::<f32>() + 2.0 * indent * n, 2.0 * border + title + tall + indent);
        let x = (middle_point - w / 2.0).round().min(m.width - m.gap - w).max(m.gap);
        let ret = rect(x, (base - h).round(), w, h);
        if self.owner_window.as_ref() == Some(&item.app.id) && self.mini_views == mini_views && self.ret == ret {
            return Ok(None);
        }
        let mut cx = border;
        let cells = widths
            .iter()
            .map(|l| {
                let c = rect(cx, border, l + 2.0 * indent, title + tall + indent);
                cx += c.w;
                c
            })
            .collect();
        self.shows(amb, motion, ret, cells, item, mini_views).map(Some)
    }

    /// One thumbnail below the other, all the same width.
    fn opens_upright(&mut self, m: &Metrics, amb: &Ambience, motion: &Motion, (middle_point, base): (f32, f32), item: &ItemDock, mini_views: Vec<Mini>) -> Result<Option<Vec<(isize, Rect)>>> {
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (border, indent, title) = (q(BORDER), q(INDENT), q(TITLE));
        let n = mini_views.len() as f32;
        let free = m.width - 2.0 * (m.gap + border) - (title + indent) * n;
        let sizes: Vec<_> = mini_views.iter().map(|m| m.size.map(|(w, h)| (h, w))).collect();
        // Same math as the side-by-side ones, with height in place of width.
        let (tall_ones, width_px) = calc::thumbnails(&sizes, free, (q(LARGER.1), q(LARGER.0) * 0.8), q(80.0));
        let (cw, ch) = (2.0 * border + width_px + 2.0 * indent, 2.0 * border + tall_ones.iter().sum::<f32>() + (title + indent) * n);
        let x = (middle_point - ch / 2.0).round().min(m.width - m.gap - ch).max(m.gap);
        let ret = rect(x, (base - cw).round(), ch, cw);
        if self.owner_window.as_ref() == Some(&item.app.id) && self.mini_views == mini_views && self.ret == ret {
            return Ok(None);
        }
        let mut cy = border;
        let cells = tall_ones
            .iter()
            .map(|a| {
                let c = rect(border, cy, width_px + 2.0 * indent, title + a + indent);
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
        let (indent, title) = (q(INDENT), q(TITLE));
        let opened = self.owner_window.is_some();
        (self.side, self.cells) = (amb.side, cells);
        self.foot.SetTransformMatrix(side::unflip(amb.side, ret.h))?;
        let (w, h) = if amb.upright() { (ret.h, ret.w) } else { (ret.w, ret.h) };
        let placement = |c: &Rect| rect(c.x + indent, c.y + title, c.w - 2.0 * indent, c.h - title - indent);
        self.layer_view.paint(w / k, h / k, k, |q| {
            for (c, m) in self.cells.iter().zip(&mini_views) {
                let a = c.scale(1.0 / k);
                let name = if m.title.trim().is_empty() { &item.app.name } else { m.title.trim() };
                q.text(name, rect(a.x + INDENT + 3.0, a.y, a.w - 2.0 * INDENT - CLOSE_BOX - 5.0, TITLE), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: self.p.text, wrap: false });
                if m.size.is_none() {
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

    /// The window size, if there is a thumbnail of it on the card.
    pub fn has(&self, j: Window) -> bool {
        self.mini_views.iter().any(|m| m.window == j && m.size.is_some())
    }

    /// The window under the point, and whether it's on its X; `Some(None)` on the card's edge, `None` outside it.
    pub fn at_place(&self, x: f32, y: f32, k: f32) -> Option<Option<(Window, bool)>> {
        if self.owner_window.is_none() || !self.ret.contains(x, y) {
            return None;
        }
        let p = side::to_screen(self.side, self.ret.h, rect(x - self.ret.x, y - self.ret.y, 0.0, 0.0));
        let (x, y) = (p.x, p.y);
        let i = self.cells.iter().position(|c| c.contains(x, y));
        Some(i.map(|i| (self.mini_views[i].window, Self::close_box_at(&self.cells[i], k).contains(x, y))))
    }

    pub fn point_at(&mut self, under_pointer: Option<(Window, bool)>, k: f32, motion: &Motion) -> Result<()> {
        // The caller may not yet know the window closed.
        let under_pointer = under_pointer.filter(|(j, _)| self.mini_views.iter().any(|m| m.window == *j));
        if self.under_pointer == under_pointer {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.under_pointer, under_pointer);
        let placement = under_pointer.and_then(|(j, on_x)| Some((self.cells[self.mini_views.iter().position(|m| m.window == j)?], on_x)));
        let Some((c, on_x)) = placement else {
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
    pub fn press_down(&self, sim: bool, k: f32, motion: &Motion) -> Result<()> {
        self.highlighter.squeeze(if sim { 2.5 * k } else { 0.0 }, motion.feedback())
    }
}
