//! A grid of icons that turns by pages, with highlight and dots: the screen's and the one inside a folder.
use crate::ambience::Ambience;
use crate::grid::{Grid, ICON};
use crate::model::Thing;
use crate::scene::{bitmap, initial, text, v3};
use doca_types::Image;
use smooth_compose::glass::{ease, fade, span};
use smooth_compose::parts::glide;
use smooth_compose::{Align, Gfx, Layer, Painter};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;

const NAME: (f32, f32) = (134.0, 20.0);
/// The name of an app being dragged.
const FAR_NAME: f32 = 0.35;

/// What the strip should show: the page, the neighbors and the selection.
pub struct View<'a> {
    pub grid: Grid,
    total: usize,
    page: usize,
    chosen: Option<usize>,
    things: Vec<(usize, Thing<'a>)>,
}

impl<'a> View<'a> {
    pub fn new_one(grid: Grid, total: usize, page: usize, chosen: Option<usize>, thing: impl Fn(usize) -> Option<Thing<'a>>) -> View<'a> {
        let n = grid.per_page();
        let alive_ones = page.saturating_sub(1) * n..((page + 2) * n).min(total);
        View { grid, total, page, chosen, things: alive_ones.filter_map(|p| Some((p, thing(p)?))).collect() }
    }
}

/// An icon with the name underneath.
struct CellSize {
    root: ContainerVisual,
    icon: Layer,
    name: Layer,
    /// In track pixels.
    where_to: (f32, f32),
    position: usize,
    painted: String,
    icons: Vec<(String, Option<Arc<Image>>)>,
}

pub struct Strip {
    gfx: Rc<Gfx>,
    amb: Ambience,
    pub root: ContainerVisual,
    /// What slides when the page turns.
    pub rail: ContainerVisual,
    highlighter: Layer,
    /// Where the highlight is, in list positions.
    highlighted: Option<usize>,
    dots: Layer,
    point: Layer,
    /// How many dots are painted, and where.
    little_dots: (usize, Rect),
    cells: HashMap<String, CellSize>,
    /// Fading out; removed on the next `sweep`.
    leaving: Vec<ContainerVisual>,
    grid: Grid,
    page: usize,
    x: f32,
}

impl Strip {
    pub fn new_one(gfx: &Rc<Gfx>, amb: Ambience, grid: Grid) -> Result<Strip> {
        let c = &gfx.compositor;
        let k = amb.scale;
        let (root, rail) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let (highlighter, dots, point) = (gfx.layer()?, gfx.layer()?, gfx.layer()?);
        highlighter.visual.SetOpacity(0.0)?;
        rail.Children()?.InsertAtTop(&highlighter.visual)?;
        root.Children()?.InsertAtTop(&rail)?;
        for v in [&dots.visual, &point.visual] {
            root.Children()?.InsertAtTop(v)?;
        }
        let a = grid.box_rect(0);
        highlighter.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, 20.0, amb.highlight_text.mix(amb.ink(), 0.7).alpha(0.17));
            p.stroke(r, 20.0, 1.0, amb.soft(0.20));
        })?;
        point.paint(8.0, 8.0, k, |p| p.circle(4.0, 4.0, 4.0, amb.soft(0.95)))?;
        let (cells, leaving) = Default::default();
        Ok(Strip { gfx: gfx.clone(), amb, root, rail, highlighter, highlighted: None, dots, point, little_dots: Default::default(), cells, leaving, grid, page: 0, x: 0.0 })
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.amb.scale).round()
    }
    fn width(&self) -> f32 {
        self.px(self.grid.w)
    }
    pub fn icon(&self, id: &str) -> Option<&Layer> {
        self.cells.get(id).map(|c| &c.icon)
    }
    pub fn icons(&self) -> impl Iterator<Item = &Layer> {
        self.cells.values().map(|c| &c.icon)
    }
    /// The icon's corner, in `root` pixels with the page already at rest; `None` if it's on another page.
    pub fn icon_place(&self, id: &str) -> Option<(f32, f32)> {
        let c = self.cells.get(id).filter(|c| c.position / self.grid.per_page() == self.page)?;
        let (dx, dy) = self.icon_in_cell();
        Some((c.where_to.0 + self.x + dx, c.where_to.1 + dy))
    }
    fn icon_in_cell(&self) -> (f32, f32) {
        (((self.grid.box_rect(0).w * self.amb.scale - self.px(ICON)) / 2.0).round(), self.px(14.0))
    }
    /// While an app is dragged, its icon is under the pointer and not here.
    pub fn hide_icon(&self, id: &str, sim: bool) -> Result<()> {
        let Some(c) = self.cells.get(id) else { return Ok(()) };
        fade(&c.icon.visual, None, if sim { 0.0 } else { 1.0 }, Duration::ZERO, Duration::ZERO)?;
        fade(&c.name.visual, None, if sim { FAR_NAME } else { 1.0 }, self.amb.movement.content_in(), Duration::ZERO)
    }

    /// Where a list position is, in track pixels.
    fn placement(&self, position: usize) -> (f32, f32) {
        let n = self.grid.per_page();
        let a = self.grid.box_rect(position % n);
        ((position / n) as f32 * self.width() + self.px(a.x), self.px(a.y))
    }

    /// Gets the current page and the neighbors ready. `new_listing` removes what left the list and moves the rest to
    /// its new place; without it, what ended up far stays until `sweep`, because it may still be passing by.
    pub fn arrange_all(&mut self, v: &View, dragged: Option<&str>, new_listing: bool, animate_it: bool) -> Result<()> {
        self.grid = v.grid;
        let n = self.grid.per_page();
        let motion = self.amb.movement;
        let width = self.width();
        let spring = motion.follow().filter(|_| animate_it && self.page == v.page);
        if new_listing {
            let they_stay: HashMap<&str, usize> = v.things.iter().map(|(p, c)| (c.id, *p)).collect();
            // Whatever leaves this page fades where it is; in the new place, out of view, another one is born.
            let vanish = |id: &str, c: &CellSize| they_stay.get(id).is_none_or(|p| animate_it && c.page(width) == self.page && p / n != v.page);
            let outside: Vec<String> = self.cells.iter().filter(|(id, c)| vanish(id, c)).map(|(id, _)| id.clone()).collect();
            for c in outside.iter().filter_map(|id| self.cells.remove(id)) {
                if animate_it && c.page(width) == self.page {
                    fade(&c.root, None, 0.0, motion.content_out(), Duration::ZERO)?;
                    self.leaving.push(c.root);
                } else {
                    self.rail.Children()?.Remove(&c.root)?;
                }
            }
        }
        for (p, thing) in &v.things {
            let p = *p;
            let (x, y) = self.placement(p);
            if let Some(c) = self.cells.get_mut(thing.id) {
                c.paint(self.amb, thing)?;
                c.position = p;
                if c.where_to != (x, y) {
                    let near = c.page(width) == v.page && p / n == v.page;
                    c.where_to = (x, y);
                    glide(&c.root, x, y, spring.filter(|_| near))?;
                }
            } else {
                let c = self.cell_size(p, (x, y), thing)?;
                c.root.SetOffset(v3(x, y))?;
                self.rail.Children()?.InsertAtTop(&c.root)?;
                if animate_it && new_listing && p / n == v.page {
                    fade(&c.root, Some(0.0), 1.0, motion.content_in(), Duration::ZERO)?;
                }
                self.cells.insert(thing.id.into(), c);
                if dragged == Some(thing.id) {
                    self.hide_icon(thing.id, true)?;
                }
            }
        }
        self.turn_over(v.page, animate_it && !new_listing)?;
        self.highlight_it(v.chosen, animate_it)?;
        self.arrange_dots(v, animate_it)
    }

    fn cell_size(&self, position: usize, where_to: (f32, f32), thing: &Thing) -> Result<CellSize> {
        let root = self.gfx.compositor.CreateContainerVisual()?;
        let (icon, name) = (self.gfx.layer()?, self.gfx.layer()?);
        let a = self.grid.box_rect(0);
        let side = self.px(ICON);
        let (dx, dy) = self.icon_in_cell();
        icon.visual.SetOffset(v3(dx, dy))?;
        icon.visual.SetCenterPoint(v3(side / 2.0, side / 2.0))?;
        name.visual.SetOffset(v3(self.px((a.w - NAME.0) / 2.0), self.px(96.0)))?;
        root.Children()?.InsertAtTop(&icon.visual)?;
        root.Children()?.InsertAtTop(&name.visual)?;
        let mut c = CellSize { root, icon, name, where_to, position, painted: String::new(), icons: vec![] };
        c.paint(self.amb, thing)?;
        Ok(c)
    }

    fn turn_over(&mut self, page: usize, animate_it: bool) -> Result<()> {
        self.page = page;
        let x = -(page as f32) * self.width();
        if std::mem::replace(&mut self.x, x) == x {
            return Ok(());
        }
        // No overshoot: on a full screen, the bounce would show the next page.
        glide(&self.rail, x, 0.0, self.amb.movement.retreat().filter(|_| animate_it))
    }
    fn highlight_it(&mut self, chosen: Option<usize>, animate_it: bool) -> Result<()> {
        let motion = self.amb.movement;
        let v = &self.highlighter.visual;
        match chosen {
            Some(p) => {
                let (x, y) = self.placement(p);
                glide(v, x, y, motion.follow().filter(|_| animate_it && self.highlighted.is_some()))?;
                if self.highlighted.is_none() {
                    fade(v, None, 1.0, motion.content_in(), Duration::ZERO)?;
                }
            }
            None if self.highlighted.is_some() => fade(v, None, 0.0, motion.content_out(), Duration::ZERO)?,
            None => {}
        }
        self.highlighted = chosen;
        Ok(())
    }
    fn arrange_dots(&mut self, v: &View, animate_it: bool) -> Result<()> {
        let n = self.grid.pages(v.total);
        let (a, b) = (self.grid.point(0, n), self.grid.point(v.page, n));
        let changed = self.little_dots != (n, a);
        if changed {
            self.little_dots = (n, a);
            self.dots.paint(a.w * n as f32, a.h, self.amb.scale, |p| {
                for i in 0..n {
                    p.circle((i as f32 + 0.5) * a.w, a.h / 2.0, 3.5, self.amb.ink().alpha(0.34));
                }
            })?;
            self.dots.visual.SetOffset(v3(self.px(a.x), self.px(a.y)))?;
        }
        for v in [&self.dots.visual, &self.point.visual] {
            v.SetIsVisible(n > 1)?;
        }
        glide(&self.point.visual, self.px(b.cx() - 4.0), self.px(b.cy() - 4.0), self.amb.movement.follow().filter(|_| animate_it && !changed))
    }

    /// Releases what is no longer visible or adjacent; with `all_things`, also what is visible.
    pub fn sweep(&mut self, all_things: bool) -> Result<()> {
        let children = self.rail.Children()?;
        for v in self.leaving.drain(..) {
            children.Remove(&v)?;
        }
        let n = self.grid.per_page();
        let page = self.page;
        let far: Vec<String> = self.cells.iter().filter(|(_, c)| all_things || (c.position / n).abs_diff(page) > 1).map(|(id, _)| id.clone()).collect();
        for c in far.iter().filter_map(|id| self.cells.remove(id)) {
            children.Remove(&c.root)?;
        }
        Ok(())
    }

    /// On the first or last page the strip gives a little and springs back.
    pub fn yield_to(&self, forward: bool) -> Result<()> {
        if self.amb.movement.reduced {
            return Ok(());
        }
        let c = &self.gfx.compositor;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(0.3, self.x + self.px(if forward { -36.0 } else { 36.0 }), &ease(c)?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, self.x, &ease(c)?)?;
        a.SetDuration(span(Duration::from_millis(420)))?;
        self.rail.StartAnimation(h!("Offset.X"), &a)
    }
}

impl CellSize {
    fn page(&self, width: f32) -> usize {
        (self.where_to.0 / width) as usize
    }
    fn paint(&mut self, amb: Ambience, c: &Thing) -> Result<()> {
        let k = amb.scale;
        // Without an image, the icon is the name's initial.
        let same_as = self.icons.len() == c.apps.len()
            && self.icons.iter().zip(&c.apps).all(|((name, icon), b)| match (icon, &b.icon) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => *name == b.app.name,
                _ => false,
            });
        if !same_as {
            self.icon.paint(ICON, ICON, k, |p| paint_icon(p, c, amb.ink()))?;
            self.icons = c.apps.iter().map(|i| (i.app.name.clone(), i.icon.clone())).collect();
        }
        if self.painted != c.name {
            self.name.paint(NAME.0, NAME.1, k, |p| {
                let t = |color| text(13.0, 500, Align::Center, color);
                if amb.contrast.is_none() {
                    p.text(c.name, p.area().offset(0.0, 1.0), t(Color::BLACK.alpha(0.45)));
                }
                p.text(c.name, p.area(), t(amb.ink()));
            })?;
            self.painted = c.name.into();
        }
        Ok(())
    }
}

/// The app's icon, or the glass frame with the folder's thumbnails.
pub fn paint_icon(p: &mut Painter, c: &Thing, ink: Color) {
    if c.folder {
        quad(p, ink);
    }
    for (i, item) in c.apps.iter().enumerate() {
        let r = if c.folder { rect(10.0 + (i % 3) as f32 * 18.0, 10.0 + (i / 3) as f32 * 18.0, 16.0, 16.0) } else { p.area() };
        match item.icon.as_deref().and_then(bitmap) {
            Some(b) => p.image_fit(&b, r, 1.0),
            None => initial(p, r, &item.app.name),
        }
    }
}

/// Glass the size of the whole area.
pub fn quad(p: &mut Painter, ink: Color) {
    let r = p.area().inset(2.0, 2.0);
    let radius = r.w * 0.24;
    p.fill_gradient(r, radius, &[(0.0, ink.alpha(0.30)), (1.0, ink.alpha(0.18))], false);
    p.stroke(r, radius, 1.0, ink.alpha(0.30));
}
