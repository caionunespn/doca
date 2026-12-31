//! What is on screen. Takes plans in logical pixels and only touches what changed since the last one; the compositor
//! does the animating. The origin is the corner of the showing window, which is as tall as the monitor.
use crate::ambience::Ambience;
use crate::painting;
use crate::plan::*;
use crate::Tab;
use smooth_compose::glass::{fade, go, put, scale, single, span};
use smooth_compose::parts::{glide, soft_edges, Frame};
use smooth_compose::wallpaper;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
use smooth_motion::{Animated, Motion, Spring};
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Room for the shadow around the panel.
const MARGIN: f32 = 44.0;
const JA: Duration = Duration::ZERO;

struct SmallZone {
    /// Clips what scrolls out.
    base: ContainerVisual,
    runs: ContainerVisual,
    scrolled: Animated,
    highlighter: Frame,
    parts_list: ContainerVisual,
    ring_shape: Frame,
    bar: Frame,
    /// View, total and scale bound to the bar's expression.
    measured_bar: Option<(f32, f32, f32)>,
}

/// No overshoot: a list that bounces at the end or on every notch feels loose.
pub fn scroll_spring(m: &Motion) -> Option<Spring> {
    (!m.reduced).then_some(Spring::new(24.0, 1.0))
}

fn scroll_visual(v: &Visual, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    if a.target() == target && (spring.is_some() || a.settled(now)) {
        return Ok(());
    }
    let de = a.value(now);
    let speed_of = a.glide(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = v.Compositor()?.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(de)?)?;
            x.SetInitialVelocity(speed_of)?;
            x.SetFinalValue(&single(target)?)?;
            v.StartAnimation(h!("Offset.Y"), &x)
        }
        _ => {
            v.SetOffset(Vector3 { X: 0.0, Y: target, Z: 0.0 })?;
            put(v, h!("Offset.Y"), target)
        }
    }
}

struct IsAlive {
    chunk: Chunk,
    layer_view: Layer,
    /// Place in the list, view and total as of when the edges were faded.
    soft_one: Option<(f32, f32, f32)>,
}

struct Leaf {
    tab: Tab,
    root: ContainerVisual,
    /// In `Zone` order.
    zones: [SmallZone; 3],
    alive_ones: Vec<IsAlive>,
}

pub struct Scene {
    pub gfx: Rc<Gfx>,
    pub amb: Ambience,
    pub motion: Motion,
    p: Palette,
    pub stage: ContainerVisual,
    pane: Glass,
    pill: Frame,
    leaves: ContainerVisual,
    names: Layer,
    painted_ones: Option<(Tab, usize)>,
    tag: Glass,
    tag_sheet: Layer,
    hint: Option<(String, Rect)>,
    wallpaper: Option<Layer>,
    _styles: [GlassStyle; 2],
    leaf: Option<Leaf>,
    /// What is fading out and where to remove it from afterwards.
    remains: Vec<(ContainerVisual, Visual)>,
    /// The panel's still edge, from the top of the monitor: its bottom, or its top if it `goes_down` from a bar at the
    /// top.
    border: f32,
    goes_down: bool,
    pub paintings: u32,
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl Scene {
    pub fn new_one(gfx: &Rc<Gfx>, amb: Ambience) -> Result<Scene> {
        let (c, k) = (&gfx.compositor, amb.scale);
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        // Denser than the dock: there is small text here.
        let mut p = Palette::under(amb.contrast, amb.is_dark, amb.highlight_text, if amb.is_dark { 0.60 } else { 0.52 });
        if !p.is_contrast {
            p.rim = p.rim.alpha(if amb.is_dark { 0.30 } else { 0.95 });
        }
        let screen = if amb.transparent { None } else { wallpaper::blurred(gfx, amb.width as f32, amb.height as f32).ok() };
        if let Some(l) = &screen {
            l.brush().SetScale(v2(wallpaper::ENLARGE, wallpaper::ENLARGE))?;
        }
        let wallpaper = screen;
        let background = || -> Result<Backdrop> {
            Ok(match &wallpaper {
                _ if amb.transparent => Backdrop::Live,
                Some(l) => Backdrop::Wallpaper(l.brush().cast()?),
                None => Backdrop::Solid,
            })
        };
        let strength = if amb.is_dark { 0.85 } else { 0.5 };
        let styles = [GlassStyle::new(gfx, background()?, k, strength)?, GlassStyle::new(gfx, background()?, k * 0.4, strength)?];
        let area = ((WIDTH * k).round() + 2.0 * (MARGIN * k).round(), amb.height as f32);

        let stage = c.CreateContainerVisual()?;
        stage.SetSize(v2(area.0, area.1))?;
        stage.SetOpacity(0.0)?;
        let pane = Glass::new(gfx, area)?;
        pane.style(&styles[0], &p)?;
        // Pinned by the top and the right: the same spring moves top and height, so the bottom stays put.
        pane.set_anchor(1.0, 0.0)?;
        pane.show()?;
        let inside = c.CreateContainerVisual()?;
        pane.content.Children()?.InsertAtTop(&inside)?;
        pane.pin(&inside, (WIDTH * k).round(), area.1)?;

        let (well, names, leaves) = (gfx.layer()?, gfx.layer()?, c.CreateContainerVisual()?);
        let a = crate::plan::well();
        let pill = Frame::new(gfx, ((WIDTH * k).round(), 80.0 * k), 0.0, p.raised)?;
        well.paint(a.w, a.h, k, |q| q.fill(q.area(), 12.0, p.well))?;
        for l in [&well, &names] {
            l.visual.SetOffset(Vector3 { X: (a.x * k).round(), Y: (a.y * k).round(), Z: 0.0 })?;
        }
        for v in [&well.visual.cast::<Visual>()?, &pill.visual.cast()?, &leaves.cast()?, &names.visual.cast()?] {
            inside.Children()?.InsertAtTop(v)?;
        }

        let tag = Glass::new(gfx, area)?;
        tag.over()?;
        tag.style(&styles[1], &Palette::under(amb.contrast, amb.is_dark, amb.highlight_text, 0.80))?;
        tag.show()?;
        tag.root.SetOpacity(0.0)?;
        let tag_sheet = gfx.layer()?;
        let held_one = c.CreateContainerVisual()?;
        tag.pin(&held_one, 0.0, 0.0)?;
        held_one.Children()?.InsertAtTop(&tag_sheet.visual)?;
        tag.content.Children()?.InsertAtTop(&held_one)?;
        for g in [&pane, &tag] {
            stage.Children()?.InsertAtTop(&g.root)?;
        }
        Ok(Scene {
            gfx: gfx.clone(),
            amb,
            motion,
            p,
            stage,
            pane,
            pill,
            leaves,
            names,
            painted_ones: None,
            tag,
            tag_sheet,
            hint: None,
            wallpaper,
            _styles: styles,
            leaf: None,
            remains: vec![],
            border: 0.0,
            goes_down: false,
            paintings: 0,
        })
    }

    /// Docks the panel at the requested corner, without leaving the monitor. Returns the rectangle of the showing
    /// window.
    pub fn dock_edges(&mut self, (right_side, border, goes_down): (i32, i32, bool)) -> Result<(i32, i32, i32, i32)> {
        let (a, k) = (self.amb, self.amb.scale);
        let (l, m) = ((WIDTH * k).round() as i32, (MARGIN * k).round() as i32);
        let right_side = right_side.min(a.x + a.width).max(a.x + l);
        (self.border, self.goes_down) = ((border - a.y).clamp(1, a.height) as f32, goes_down);
        let x = right_side - l - m;
        if let Some(b) = &self.wallpaper {
            b.brush().SetOffset(v2((a.x - x) as f32, 0.0))?;
        }
        Ok((x, a.y, l + 2 * m, a.height))
    }
    /// The height the panel may have.
    pub fn maximum(&self) -> f32 {
        self.space() / self.amb.scale - 10.0
    }
    fn space(&self) -> f32 {
        if self.goes_down {
            self.amb.height as f32 - self.border
        } else {
            self.border
        }
    }
    /// The panel inside the showing window, at rest, for a logical height.
    pub fn ret(&self, height: f32) -> Rect {
        let k = self.amb.scale;
        let h = (height * k).round().min(self.space());
        rect((MARGIN * k).round(), if self.goes_down { self.border } else { self.border - h }, (WIDTH * k).round(), h)
    }

    fn small_zone(&self) -> Result<SmallZone> {
        let (c, k) = (&self.gfx.compositor, self.amb.scale);
        let quad = |row, color| Frame::new(&self.gfx, (0.0, 0.0), row, color);
        let z = SmallZone {
            base: c.CreateContainerVisual()?,
            runs: c.CreateContainerVisual()?,
            scrolled: Animated::new(0.0),
            highlighter: quad(0.0, self.p.text.alpha(if self.p.dark { 0.10 } else { 0.07 }))?,
            parts_list: c.CreateContainerVisual()?,
            ring_shape: quad((2.0 * k).round(), self.p.accent)?,
            bar: quad(0.0, self.p.text.alpha(0.28))?,
            measured_bar: None,
        };
        z.base.SetClip(&c.CreateInsetClip()?)?;
        for v in [&z.highlighter.visual.cast::<Visual>()?, &z.parts_list.cast()?, &z.ring_shape.visual.cast()?] {
            z.runs.Children()?.InsertAtTop(v)?;
        }
        z.base.Children()?.InsertAtTop(&z.runs)?;
        z.base.Children()?.InsertAtTop(&z.bar.visual)?;
        Ok(z)
    }

    /// Puts the requested tab's sheet in place of the current one. Returns whether it swapped.
    fn flip_page(&mut self, tab: Tab, animate: bool) -> Result<bool> {
        if self.leaf.as_ref().is_some_and(|f| f.tab == tab) {
            return Ok(false);
        }
        let root = self.gfx.compositor.CreateContainerVisual()?;
        let zones = [self.small_zone()?, self.small_zone()?, self.small_zone()?];
        zones[1].runs.Children()?.InsertAbove(&zones[2].base, &zones[1].parts_list)?;
        root.Children()?.InsertAtTop(&zones[1].base)?;
        root.Children()?.InsertAtTop(&zones[0].base)?;
        self.leaves.Children()?.InsertAtTop(&root)?;
        let side = if tab == Tab::Notices { 1.0 } else { -1.0 } * 26.0 * self.amb.scale;
        if let Some(f) = self.leaf.take() {
            fade(&f.root, None, 0.0, self.motion.content_out(), JA)?;
            go(&f.root, h!("Offset.X"), None, -side, self.motion.panel(), JA)?;
            self.remains.push((self.leaves.clone(), f.root.cast()?));
        }
        if animate {
            fade(&root, Some(0.0), 1.0, self.motion.content_in(), self.motion.content_out() / 2)?;
            go(&root, h!("Offset.X"), Some(side), 0.0, self.motion.panel(), JA)?;
        }
        self.leaf = Some(Leaf { tab, root, zones, alive_ones: vec![] });
        Ok(true)
    }

    /// Brings the screen to the plan.
    pub fn apply(&mut self, tab: Tab, notices: usize, plan: &Plan, scrolled: Scroll, animate: bool) -> Result<()> {
        let k = self.amb.scale;
        let spring = if animate { self.motion.panel() } else { None };
        let flipped = self.flip_page(tab, animate)?;
        self.pane.move_to(Shape { rect: self.ret(plan.height), radius: (RADIUS * k).round() }, spring)?;
        if self.painted_ones != Some((tab, notices)) {
            let a = well();
            self.names.paint(a.w, a.h, k, |q| painting::tabs(q, tab, notices, &self.p))?;
            self.paintings += 1;
            self.painted_ones = Some((tab, notices));
            if let Some(p) = plan.chunk(&Id::Tab(tab)) {
                self.pill.go(p.area.scale(k), 9.0 * k, if animate { self.motion.follow() } else { None }, JA)?;
            }
        }
        // On a new sheet everything is born in place; it is the sheet as a whole that enters.
        let (spring, animate) = if flipped { (None, false) } else { (spring, animate) };
        let width = (WIDTH * k).round();
        let Some(f) = &self.leaf else { return Ok(()) };
        for (z, j) in f.zones.iter().zip([View { y: 0.0, h: plan.height, total: plan.height }, plan.body, plan.list]) {
            z.base.SetSize(v2(width, (j.h * k).round()))?;
            glide(&z.base, 0.0, (j.y * k).round(), spring)?;
            for q in [&z.highlighter, &z.ring_shape] {
                q.visual.SetSize(v2(width, (j.total * k).ceil()))?;
            }
            z.bar.visual.SetSize(v2(width, (j.h * k).round()))?;
        }
        self.scroll_by(plan, scrolled, if animate { scroll_spring(&self.motion) } else { None })?;
        self.parts_list(plan, scrolled, spring, animate)
    }

    /// Only the scroll changed.
    pub fn scroll_by(&mut self, plan: &Plan, scrolled: Scroll, spring: Option<Spring>) -> Result<()> {
        let k = self.amb.scale;
        let now = Instant::now();
        let Some(f) = &mut self.leaf else { return Ok(()) };
        let [_, body, list] = &mut f.zones;
        for (z, j, r) in [(body, plan.body, scrolled.0), (list, plan.list, scrolled.1)] {
            scroll_visual(&z.runs.cast()?, &mut z.scrolled, -(r * k).round(), spring, now)?;
            match j.bar(r) {
                Some((_, t)) => {
                    z.bar.go(rect(WIDTH - 8.5, 4.0, 3.0, t).scale(k), 1.5 * k, None, self.motion.content_in())?;
                    let measurement = Some((j.h, j.total, k));
                    if z.measured_bar != measurement {
                        // The bar follows the same motion as the list, frame by frame, with no spring of its own.
                        let spare = (j.spare() * k).max(1.0);
                        let course = (j.h - 8.0 - t).max(0.0) * k;
                        let e = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Clamp(-s.Offset.Y / {spare}, 0, 1) * {course}")))?;
                        e.SetReferenceParameter(h!("s"), &z.runs)?;
                        z.bar.visual.StartAnimation(h!("Offset.Y"), &e)?;
                        z.measured_bar = measurement;
                    }
                }
                None => {
                    z.bar.hide(JA)?;
                    z.measured_bar = None;
                }
            }
        }
        Ok(())
    }

    /// Creates, moves, repaints or removes pieces. From the list, only those near the view exist.
    pub fn parts_list(&mut self, plan: &Plan, scrolled: Scroll, spring: Option<Spring>, animate: bool) -> Result<()> {
        let k = self.amb.scale;
        let Some(f) = &mut self.leaf else { return Ok(()) };
        let mut old_ones = std::mem::take(&mut f.alive_ones);
        let view = plan.list.h;
        let near = |p: &Chunk, n: f32| p.zone != Zone::List || (p.area.bottom() > scrolled.1 - n * view && p.area.y < scrolled.1 + (1.0 + n) * view);
        for p in plan.parts_list.iter().filter(|p| p.drawing != Drawing::Nothing) {
            let i = old_ones.iter().position(|v| v.chunk.id == p.id && v.chunk.zone == p.zone);
            if !near(p, if i.is_some() { 3.0 } else { 1.0 }) {
                continue;
            }
            let (x, y) = ((p.area.x * k).round(), (p.area.y * k).round());
            let paints = |l: &Layer| l.paint(p.area.w, p.area.h, k, |q| painting::chunk(q, &p.drawing, &self.p));
            let mut v = match i {
                Some(i) => {
                    let v = old_ones.swap_remove(i);
                    if v.chunk.drawing != p.drawing || (v.chunk.area.w, v.chunk.area.h) != (p.area.w, p.area.h) {
                        paints(&v.layer_view)?;
                        self.paintings += 1;
                    }
                    if (v.chunk.area.x, v.chunk.area.y) != (p.area.x, p.area.y) {
                        glide(&v.layer_view.visual, x, y, spring)?;
                    }
                    IsAlive { chunk: p.clone(), ..v }
                }
                None => {
                    let layer_view = self.gfx.layer()?;
                    paints(&layer_view)?;
                    self.paintings += 1;
                    glide(&layer_view.visual, x, y, None)?;
                    let children = f.zones[p.zone as usize].parts_list.Children()?;
                    // A card that arrives later doesn't cover what is already there.
                    if matches!(p.drawing, Drawing::CardView | Drawing::ColorCard(_)) {
                        children.InsertAtBottom(&layer_view.visual)?;
                    } else {
                        children.InsertAtTop(&layer_view.visual)?;
                    }
                    if animate {
                        fade(&layer_view.visual, Some(0.0), 1.0, self.motion.content_in(), JA)?;
                    }
                    IsAlive { chunk: p.clone(), layer_view, soft_one: None }
                }
            };
            let scrolls = p.zone == Zone::List && plan.list.spare() > 0.5;
            let soft_one = scrolls.then_some((y, (plan.list.h * k).round(), (plan.list.total * k).round()));
            if v.soft_one != soft_one {
                match soft_one {
                    Some((y, view, total)) => soft_edges(&self.gfx, &v.layer_view, &f.zones[2].runs.cast()?, y, view, total, (16.0 * k).round())?,
                    None => v.layer_view.visual.SetBrush(v.layer_view.brush())?,
                }
                v.soft_one = soft_one;
            }
            f.alive_ones.push(v);
        }
        for v in old_ones {
            let parent = &f.zones[v.chunk.zone as usize].parts_list;
            fade(&v.layer_view.visual, None, 0.0, if animate { self.motion.content_out() } else { JA }, JA)?;
            self.remains.push((parent.clone(), v.layer_view.visual.cast()?));
        }
        Ok(())
    }

    /// Removes from the tree what has already faded out.
    pub fn cleanup(&mut self) {
        for (parent, v) in self.remains.drain(..) {
            let _ = parent.Children().and_then(|c| c.Remove(&v));
        }
    }
    pub fn has_remains(&self) -> bool {
        !self.remains.is_empty()
    }
    /// Releases everything painted: closed, the panel keeps only the glass.
    pub fn empty_out(&mut self) {
        self.cleanup();
        if let Some(f) = self.leaf.take() {
            let _ = self.leaves.Children().and_then(|c| c.Remove(&f.root));
        }
    }

    fn quad(&self, p: Option<&Chunk>, which: fn(&SmallZone) -> &Frame) -> Result<()> {
        let Some(f) = &self.leaf else { return Ok(()) };
        for (i, z) in f.zones.iter().enumerate() {
            match p.filter(|p| p.zone as usize == i) {
                Some(p) => which(z).go(p.area.scale(self.amb.scale), p.target.unwrap_or(0.0) * self.amb.scale, self.motion.follow(), self.motion.content_in())?,
                None => which(z).hide(self.motion.content_in())?,
            }
        }
        Ok(())
    }
    /// What is under the pointer. A slider already responds with its knob.
    pub fn highlight(&self, p: Option<&Chunk>) -> Result<()> {
        self.quad(p.filter(|p| !matches!(p.id, Id::Ctl(_))), |z| &z.highlighter)
    }
    /// What has the keyboard.
    pub fn ring_it(&self, p: Option<&Chunk>) -> Result<()> {
        self.quad(p, |z| &z.ring_shape)
    }
    pub fn press_down(&self, sim: bool) -> Result<()> {
        let Some(f) = &self.leaf else { return Ok(()) };
        f.zones.iter().try_for_each(|z| z.highlighter.squeeze(if sim { 2.0 * self.amb.scale } else { 0.0 }, self.motion.feedback()))
    }

    /// Shows a name above `a`, in the showing window, or hides the tooltip.
    pub fn hint(&mut self, new_one: Option<(String, Rect)>) -> Result<()> {
        let k = self.amb.scale;
        if self.hint == new_one {
            return Ok(());
        }
        let Some((text, a)) = &new_one else {
            self.hint = None;
            return fade(&self.tag.root, None, 0.0, self.motion.content_out(), JA);
        };
        let style_of = TextStyle { size: 12.5, weight: 500, align: Align::Center, color: self.p.text, wrap: false };
        let w = ((self.gfx.shared.measure(text, style_of.size, style_of.weight, None).0 + 22.0).min(WIDTH) * k).ceil();
        let h = (27.0 * k).round();
        if self.hint.as_ref().is_none_or(|d| d.0 != *text) {
            self.tag_sheet.paint(w / k, h / k, k, |q| q.text(text, rect(8.0, -0.5, q.size.0 - 16.0, q.size.1), style_of))?;
        }
        let width = (WIDTH + 2.0 * MARGIN) * k;
        let x = (a.cx() - w / 2.0).clamp(8.0 * k, (width - 8.0 * k - w).max(8.0 * k)).round();
        // No spring: sliding while the width changes would leave the text out of place.
        self.tag.move_to(Shape { rect: rect(x, (a.y - h - 5.0 * k).round(), w, h), radius: (8.0 * k).round() }, None)?;
        if self.hint.is_none() {
            fade(&self.tag.root, None, 1.0, self.motion.content_in(), JA)?;
        }
        self.hint = new_one;
        Ok(())
    }

    /// Rises from the island. If it was still leaving, it just turns around. Which side the bar it comes out of is on:
    /// 1 bottom, -1 top.
    fn outward(&self) -> f32 {
        if self.goes_down {
            -1.0
        } else {
            1.0
        }
    }
    pub fn go_in(&self, from_scratch: bool) -> Result<()> {
        let (k, spring) = (self.amb.scale, self.motion.panel());
        self.stage.SetCenterPoint(Vector3 { X: ((MARGIN + WIDTH) * k).round(), Y: self.border, Z: 0.0 })?;
        let de = |v: f32| from_scratch.then_some(v);
        go(&self.stage, h!("Offset.Y"), de(self.outward() * 34.0 * k), 0.0, spring, JA)?;
        scale(&self.stage, de(0.92), 1.0, spring, JA)?;
        fade(&self.stage, de(0.0), 1.0, self.motion.popover(), JA)
    }
    /// Returns how long it takes.
    pub fn quit(&self) -> Result<Duration> {
        let (k, t) = (self.amb.scale, self.motion.popover());
        go(&self.stage, h!("Offset.Y"), None, self.outward() * 22.0 * k, self.motion.retreat(), JA)?;
        scale(&self.stage, None, 0.95, self.motion.retreat(), JA)?;
        fade(&self.stage, None, 0.0, t, JA)?;
        Ok(t)
    }
}
