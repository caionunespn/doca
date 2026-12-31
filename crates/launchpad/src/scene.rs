//! What you see: background, search, icons, results, the open folder and the app being dragged. The compositor
//! animates; here we only paint what changed.
use crate::ambience::Ambience;
use crate::background::Photo;
use crate::grid::{Grid, ICON};
use crate::model::{Model, Thing};
use crate::strip::{paint_icon, quad, Strip, View};
use doca_i18n::t;
use doca_types::{Hit, HitKind, Image, TextEdit};
use smooth_compose::glass::{fade, go, scale, ui_color, zoom};
use smooth_compose::parts::{glide, Caret};
use smooth_compose::{Align, Bitmap, Gfx, Layer, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Side of a result's icon.
const HIT_ICON: f32 = 34.0;
/// A half-typed search, like "2+", finds nothing yet; the message waits for the person to stop.
const BEFORE_NOTHING: Duration = Duration::from_millis(350);
const CORNER: f32 = 16.0;
/// The frame around an app that is about to become a folder.
const FRAME: f32 = 92.0;

pub fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// A result: the glass with the texts, and the icon on top, which grows under the pointer.
struct CardView {
    root: ContainerVisual,
    pane: Layer,
    icon: Layer,
    where_to: Rect,
    painted: Hit,
}

/// The open folder's card. It's always the same one; closed, it just isn't visible.
struct Inside {
    root: ContainerVisual,
    pane: Layer,
    name: Layer,
    painted: Option<(String, Option<TextEdit>)>,
    cursor: Caret,
    strip: Strip,
    opened: Option<String>,
    where_to: Rect,
}

/// The app being dragged, above everything.
struct Loose {
    layer_view: Layer,
    app: Option<String>,
    /// From the pointer to the icon's corner, in pixels.
    grabbed: (f32, f32),
}

pub struct Scene {
    gfx: Rc<Gfx>,
    pub amb: Ambience,
    pub grid: Grid,
    background: Layer,
    /// Kept to repaint if the monitor or graphics card changes while it's open.
    pub photo: Option<Photo>,
    ink: SpriteVisual,
    contents: ContainerVisual,
    /// Everything that disappears behind an open folder.
    behind: ContainerVisual,
    strip: Strip,
    inside: Inside,
    loose: Loose,
    /// The frame that appears around an app when another is about to join it.
    frame: Layer,
    aimed: Option<String>,
    query: Layer,
    /// How much of the start of a long search is left outside the field.
    spare: Cell<f32>,
    cursor: Caret,
    blank: Layer,
    telling_empty: bool,
    list: ContainerVisual,
    cards: HashMap<String, CardView>,
    hit_highlighter: Layer,
    /// The size at which the results highlight is visible.
    highlighted_hit: Option<(f32, f32)>,
    /// Fading out; removed on the next `sweep`.
    leaving: Vec<ContainerVisual>,
    pub below_pointer: Option<String>,
    pressed: Option<String>,
}

impl Scene {
    pub fn new_one(gfx: &Rc<Gfx>, target: &DesktopWindowTarget, amb: Ambience) -> Result<Scene> {
        let c = &gfx.compositor;
        let k = amb.scale;
        let (w, h) = (amb.w as f32, amb.h as f32);
        let grid = Grid::below_of(amb.dock.1 as f32 / k, w / k, (h - amb.dock.0 as f32) / k);
        let root = c.CreateContainerVisual()?;
        let (background, ink) = (gfx.layer()?, c.CreateSpriteVisual()?);
        for v in [&background.visual, &ink] {
            v.SetSize(Vector2 { X: w, Y: h })?;
            v.SetOpacity(0.0)?;
            root.Children()?.InsertAtTop(v)?;
        }
        // Dark enough for the white name to be readable even over a white window.
        let g = c.CreateLinearGradientBrush()?;
        g.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        g.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        for (at_place, a) in [(0.0, 0.64), (0.35, 0.56), (0.75, 0.58), (1.0, 0.70)] {
            g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at_place, ui_color(amb.night(a)))?)?;
        }
        ink.SetBrush(&g)?;

        let contents = c.CreateContainerVisual()?;
        contents.SetSize(Vector2 { X: w, Y: h })?;
        contents.SetCenterPoint(v3(w / 2.0, h / 2.0))?;
        contents.SetOpacity(0.0)?;
        let behind = c.CreateContainerVisual()?;
        behind.SetSize(Vector2 { X: w, Y: h })?;
        behind.SetCenterPoint(v3(w / 2.0, h / 2.0))?;
        let strip = Strip::new_one(gfx, amb, grid)?;
        let frame = gfx.layer()?;
        frame.paint(FRAME, FRAME, k, |p| quad(p, amb.ink()))?;
        frame.visual.SetOpacity(0.0)?;
        frame.visual.SetCenterPoint(v3(FRAME * k / 2.0, FRAME * k / 2.0))?;
        strip.root.Children()?.InsertAtBottom(&frame.visual)?;
        let (query, blank) = (gfx.layer()?, gfx.layer()?);
        let (list, hit_highlighter) = (c.CreateContainerVisual()?, gfx.layer()?);
        hit_highlighter.visual.SetOpacity(0.0)?;
        list.Children()?.InsertAtTop(&hit_highlighter.visual)?;
        let cursor = Caret::new(gfx, amb.highlight_text.mix(amb.ink(), 0.35))?;
        let children = behind.Children()?;
        children.InsertAtTop(&strip.root)?;
        children.InsertAtTop(&list)?;
        for v in [&query.visual, &cursor.visual, &blank.visual] {
            children.InsertAtTop(v)?;
        }
        let inside = Inside::fresh(gfx, amb, grid)?;
        let loose = Loose { layer_view: gfx.layer()?, app: None, grabbed: (0.0, 0.0) };
        loose.layer_view.visual.SetOpacity(0.0)?;
        loose.layer_view.visual.SetCenterPoint(v3(ICON * k / 2.0, ICON * k / 2.0))?;
        contents.Children()?.InsertAtTop(&behind)?;
        contents.Children()?.InsertAtTop(&inside.root)?;
        contents.Children()?.InsertAtTop(&loose.layer_view.visual)?;
        root.Children()?.InsertAtTop(&contents)?;

        blank.visual.SetOpacity(0.0)?;
        target.SetRoot(&root)?;
        Ok(Scene {
            gfx: gfx.clone(),
            amb,
            grid,
            background,
            photo: None,
            ink,
            contents,
            behind,
            strip,
            inside,
            loose,
            frame,
            aimed: None,
            query,
            spare: Cell::new(0.0),
            cursor,
            blank,
            telling_empty: false,
            list,
            cards: HashMap::new(),
            hit_highlighter,
            highlighted_hit: None,
            leaving: vec![],
            below_pointer: None,
            pressed: None,
        })
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.amb.scale).round()
    }

    /// Without a screenshot, only the night color is left.
    pub fn paint_background(&mut self, photo: Option<Photo>) -> Result<()> {
        self.photo = photo;
        match &self.photo {
            Some(f) => {
                let b = Bitmap::new(f.w, f.h, f.bgra.clone());
                self.background.paint(f.w as f32, f.h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
            }
            None => self.background.paint(1.0, 1.0, 1.0, |p| p.fill(p.area(), 0.0, self.amb.night(1.0)))?,
        }
        // `paint` sizes the visual to the painting; here it gets stretched.
        self.background.stretch()?;
        self.background.visual.SetSize(Vector2 { X: self.amb.w as f32, Y: self.amb.h as f32 })
    }

    /// Comes in from a little closer and settles.
    pub fn go_in(&self) -> Result<()> {
        let m = self.amb.movement;
        let t = if m.reduced { Duration::ZERO } else { Duration::from_millis(200) };
        self.cursor_at(None)?;
        fade(&self.background.visual, None, 1.0, t, Duration::ZERO)?;
        // An already dark screen needs less shading, and its colors show through.
        let photo = self.photo.as_ref().filter(|_| self.amb.contrast.is_none());
        let shade = photo.map_or(1.0, |f| ((1.0 - 0.46 / f.light.max(0.01)) / 0.56).clamp(0.5, 1.0));
        fade(&self.ink, None, shade, t, Duration::ZERO)?;
        fade(&self.contents, None, 1.0, t, Duration::ZERO)?;
        zoom(&self.contents, (!t.is_zero()).then_some(1.09), 1.0, t * 3 / 2)
    }
    /// Returns when nothing is visible anymore. The opened app jumps forward as it vanishes.
    pub fn quit(&self, did_open: Option<&str>) -> Result<Duration> {
        let m = self.amb.movement;
        let t = if m.reduced { Duration::ZERO } else { Duration::from_millis(170) };
        for v in [&self.background.visual, &self.ink] {
            fade(v, None, 0.0, t, Duration::ZERO)?;
        }
        // The content goes before the background, so names don't sit over the sharp screen.
        fade(&self.contents, None, 0.0, t * 3 / 4, Duration::ZERO)?;
        if !t.is_zero() {
            zoom(&self.contents, None, 1.05, t)?;
            if let Some(icon) = did_open.and_then(|id| self.icon_of(id)) {
                scale(&icon.visual, None, 1.35, m.follow(), Duration::ZERO)?;
            }
        }
        Ok(t)
    }
    /// Hidden, not even the cursor blinks.
    pub fn stop(&mut self) -> Result<()> {
        self.point_to(None)?;
        self.press(None)?;
        for icon in self.strip.icons().chain(self.inside.strip.icons()).chain(self.cards.values().map(|c| &c.icon)) {
            scale(&icon.visual, None, 1.0, None, Duration::ZERO)?;
        }
        self.paint_background(None)?;
        self.inside.cursor.visual.StopAnimation(h!("Opacity"))?;
        self.cursor.visual.StopAnimation(h!("Opacity"))
    }

    pub fn paint_query(&self, m: &Model) -> Result<()> {
        let a = self.grid.query();
        let k = self.amb.scale;
        let field = self.field();
        let until = |i: usize| self.gfx.shared.measure(&m.query.text[..i], 15.0, 400, None).0;
        let (width, cursor, marked) = (until(m.query.text.len()), until(m.query.cursor), m.query.selection());
        // Long text only moves when the cursor would leave the field.
        let spare = self.spare.get().min(cursor).max(cursor - field.w).clamp(0.0, (width - field.w).max(0.0));
        self.spare.set(spare);
        self.query.paint(a.w, a.h, k, |p| {
            let r = p.area();
            p.fill(r, r.h / 2.0, self.amb.ink().alpha(0.13));
            p.stroke(r, r.h / 2.0, 1.0, self.amb.soft(0.22));
            p.icon('\u{e721}', rect(14.0, 0.0, 20.0, r.h), 15.0, self.amb.soft(0.78));
            if m.query.text.is_empty() {
                p.text(t("Buscar"), field.offset(5.0, 0.0), text(15.0, 400, Align::Left, self.amb.soft(0.66)));
            } else {
                p.clip(field);
                if !marked.is_empty() {
                    let x = until(marked.start);
                    p.fill(rect(field.x - spare + x, 8.0, until(marked.end) - x, r.h - 16.0), 4.0, self.amb.ink().alpha(0.28));
                }
                p.text(&m.query.text, rect(field.x - spare, 0.0, width + 8.0, r.h), text(15.0, 400, Align::Left, self.amb.ink()));
                p.unclip();
            }
        })?;
        self.query.visual.SetOffset(v3(self.px(a.x), self.px(a.y)))?;
        self.cursor_at(Some(a.x + field.x + cursor - spare + 1.0))
    }
    /// Where the text sits inside the search box.
    fn field(&self) -> Rect {
        let a = self.grid.query();
        rect(42.0, 0.0, a.w - 58.0, a.h)
    }
    /// The position in the search text nearest to `x`, in logical screen pixels.
    pub fn letter_at(&self, m: &Model, x: f32) -> usize {
        let x = x - self.grid.query().x - self.field().x + self.spare.get();
        let n = self.gfx.shared.char_at(&m.query.text, 15.0, 400, x);
        m.query.text.char_indices().nth(n).map_or(m.query.text.len(), |(i, _)| i)
    }
    /// `None` leaves it where it is and just restarts the blink.
    fn cursor_at(&self, x: Option<f32>) -> Result<()> {
        let k = self.amb.scale;
        let a = self.grid.query();
        let x = match x {
            Some(x) => x * k,
            None => self.cursor.visual.Offset()?.X,
        };
        self.cursor.place(rect(x, (a.cy() - 9.0) * k, 1.6 * k, 18.0 * k))
    }

    /// With results, the grid makes room.
    pub fn measure(&mut self, m: &Model) {
        self.grid = self.grid.with_hits(!m.hits.is_empty());
    }
    fn icon_of(&self, id: &str) -> Option<&Layer> {
        self.strip.icon(id).or_else(|| self.inside.strip.icon(id)).or_else(|| self.cards.get(id).map(|c| &c.icon))
    }

    /// `new_listing` if what there is to show changed, not just the page or the selection.
    pub fn arrange_all(&mut self, m: &Model, new_listing: bool, animate_it: bool) -> Result<()> {
        self.measure(m);
        let v = View::new_one(self.grid, m.list.len(), m.page, m.chosen, |p| m.thing(p));
        self.strip.arrange_all(&v, self.loose.app.as_deref(), new_listing, animate_it)?;
        self.arrange_folder(m, new_listing, animate_it)?;
        self.arrange_hits(m, animate_it)?;
        self.with_nothing(m, animate_it)
    }

    fn arrange_folder(&mut self, m: &Model, new_listing: bool, animate_it: bool) -> Result<()> {
        let motion = self.amb.movement;
        let k = self.amb.scale;
        let before = std::mem::replace(&mut self.inside.opened, m.opened.as_ref().map(|a| a.id.clone()));
        let (Some(a), Some(folder)) = (&m.opened, m.opened.as_ref().and_then(|a| m.folders.a_single(&a.id))) else {
            return before.map_or(Ok(()), |id| self.close_folder(&id, animate_it));
        };
        let same = before.as_deref() == Some(a.id.as_str());
        let apps: Vec<_> = m.installed(&a.id).collect();
        let (r, g) = self.grid.folder(apps.len());
        let (x, y) = (self.px(r.x), self.px(r.y));
        let where_to = std::mem::replace(&mut self.inside.where_to, r);
        let d = &mut self.inside;
        if (where_to.w, where_to.h) != (r.w, r.h) {
            d.pane.paint(r.w, r.h, k, |p| {
                let (white, amb) = (|a| self.amb.ink().alpha(a), self.amb);
                if amb.contrast.is_some() {
                    p.fill(p.area(), 30.0, amb.night(1.0));
                }
                p.fill_gradient(p.area(), 30.0, &[(0.0, white(0.17)), (1.0, white(0.10))], false);
                p.stroke(p.area(), 30.0, 1.0, amb.soft(0.24));
            })?;
            for v in [&d.root, &d.strip.root] {
                v.SetSize(Vector2 { X: r.w * k, Y: r.h * k })?;
            }
            d.root.SetCenterPoint(v3(r.w * k / 2.0, r.h * k / 2.0))?;
        }
        d.paint_name(&self.gfx, self.amb, r.w, &folder.info_data.name, &a.text_edit)?;
        let v = View::new_one(g, apps.len(), a.page, a.chosen, |p| apps.get(p).map(|i| Thing::app(i)));
        d.strip.arrange_all(&v, self.loose.app.as_deref(), new_listing || !same, animate_it && same)?;
        if same {
            return if where_to != r { glide(&d.root, x, y, motion.follow().filter(|_| animate_it)) } else { Ok(()) };
        }
        // Grows from the folder's frame to the center, while the grid recedes.
        let de = self.folder_quad(&a.id).filter(|_| animate_it);
        let spring = motion.panel().filter(|_| de.is_some());
        let t = if animate_it { motion.content_in() } else { Duration::ZERO };
        let root = &self.inside.root;
        root.SetIsVisible(true)?;
        go(root, h!("Offset.X"), de.map(|d| d.0), x, spring, Duration::ZERO)?;
        go(root, h!("Offset.Y"), de.map(|d| d.1), y, spring, Duration::ZERO)?;
        scale(root, de.map(|d| d.2), 1.0, spring, Duration::ZERO)?;
        fade(root, (!t.is_zero()).then_some(0.0), 1.0, t, Duration::ZERO)?;
        self.step_back(true, t)
    }
    /// Where to put the card, and at what size, so it covers the folder's icon.
    fn folder_quad(&self, id: &str) -> Option<(f32, f32, f32)> {
        let (x, y) = self.strip.icon_place(id)?;
        let (r, k) = (self.inside.where_to, self.amb.scale);
        let middle = ICON * k / 2.0;
        Some((x + middle - r.w * k / 2.0, y + middle - r.h * k / 2.0, ICON / r.w))
    }
    fn close_folder(&mut self, id: &str, animate_it: bool) -> Result<()> {
        let motion = self.amb.movement;
        let root = &self.inside.root;
        self.inside.cursor.visual.SetIsVisible(false)?;
        if !animate_it || motion.reduced {
            root.SetIsVisible(false)?;
            return self.step_back(false, Duration::ZERO);
        }
        // Dissolved, there's nowhere to return to: it fades in place.
        if let Some((x, y, t)) = self.folder_quad(id) {
            glide(root, x, y, motion.retreat())?;
            scale(root, None, t, motion.retreat(), Duration::ZERO)?;
        }
        fade(root, None, 0.0, motion.content_in(), Duration::ZERO)?;
        self.step_back(false, motion.content_in() * 3 / 2)
    }
    fn step_back(&self, sim: bool, t: Duration) -> Result<()> {
        fade(&self.behind, None, if sim { 0.0 } else { 1.0 }, t, Duration::ZERO)?;
        zoom(&self.behind, None, if sim && !self.amb.movement.reduced { 0.94 } else { 1.0 }, t)
    }

    /// Lifts the app's icon from its place and puts it under the pointer, without a jump.
    pub fn take_hold(&mut self, app: &Thing, pointer: (f32, f32)) -> Result<()> {
        self.point_to(None)?;
        self.press(None)?;
        let Some((x, y)) = self.app_place(app.id) else { return Ok(()) };
        let v = &self.loose.layer_view;
        v.paint(ICON, ICON, self.amb.scale, |p| paint_icon(p, app, self.amb.ink()))?;
        self.loose.grabbed = (x - pointer.0, y - pointer.1);
        self.loose.app = Some(app.id.into());
        glide(&v.visual, x, y, None)?;
        fade(&v.visual, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&v.visual, Some(0.96), 1.12, self.amb.movement.follow(), Duration::ZERO)?;
        self.hide_icon(app.id, true)
    }
    pub fn carry(&self, pointer: (f32, f32)) -> Result<()> {
        let (dx, dy) = self.loose.grabbed;
        glide(&self.loose.layer_view.visual, pointer.0 + dx, pointer.1 + dy, None)
    }
    /// Shows that dropping now joins the app with `id`.
    pub fn aim(&mut self, id: Option<&str>) -> Result<()> {
        if self.aimed.as_deref() == id {
            return Ok(());
        }
        let spring = self.amb.movement.follow();
        let m = &self.frame.visual;
        if let Some(before) = std::mem::replace(&mut self.aimed, id.map(Into::into)) {
            fade(m, None, 0.0, self.amb.movement.content_out(), Duration::ZERO)?;
            if let Some(i) = self.strip.icon(&before) {
                scale(&i.visual, None, 1.0, spring, Duration::ZERO)?;
            }
        }
        let target = id.and_then(|id| Some((self.strip.icon(id)?, self.strip.icon_place(id)?, id.starts_with('\0'))));
        let Some((icon, (x, y), folder)) = target else { return scale(&self.loose.layer_view.visual, None, 1.12, spring, Duration::ZERO) };
        if !folder {
            let spare = self.px((FRAME - ICON) / 2.0);
            m.SetOffset(v3(x - spare, y - spare))?;
            fade(m, None, 1.0, self.amb.movement.content_in(), Duration::ZERO)?;
            scale(m, Some(0.8), 1.0, spring, Duration::ZERO)?;
        }
        scale(&icon.visual, None, if folder { 1.18 } else { 0.72 }, spring, Duration::ZERO)?;
        scale(&self.loose.layer_view.visual, None, 0.62, spring, Duration::ZERO)
    }
    /// Outside the card, the folder shows it's about to lose the app.
    pub fn leave_card(&self, sim: bool) -> Result<()> {
        fade(&self.inside.root, None, if sim { 0.45 } else { 1.0 }, self.amb.movement.content_in(), Duration::ZERO)
    }
    /// Takes the dropped app to its place. `land` still has to be called when it arrives.
    pub fn give_back(&self) -> Result<()> {
        let v = &self.loose.layer_view.visual;
        let spring = self.amb.movement.follow();
        match self.loose.app.as_deref().and_then(|id| self.app_place(id)) {
            Some((x, y)) => {
                glide(v, x, y, spring)?;
                scale(v, None, 1.0, spring, Duration::ZERO)
            }
            None => fade(v, None, 0.0, self.amb.movement.content_in(), Duration::ZERO),
        }
    }
    /// The dropped app goes into the folder and disappears.
    pub fn swallow(&mut self, folder: &str) -> Result<()> {
        let motion = self.amb.movement;
        let v = &self.loose.layer_view.visual;
        if let Some((x, y)) = self.strip.icon_place(folder) {
            glide(v, x, y, motion.retreat())?;
        }
        scale(v, None, 0.22, motion.retreat(), Duration::ZERO)?;
        fade(v, None, 0.0, motion.content_in() * 3 / 2, Duration::ZERO)?;
        self.loose.app.take().map_or(Ok(()), |id| self.hide_icon(&id, false))
    }
    /// The real icon takes the place of the dragged one.
    pub fn land(&mut self) -> Result<()> {
        let Some(id) = self.loose.app.take() else { return Ok(()) };
        self.hide_icon(&id, false)?;
        fade(&self.loose.layer_view.visual, None, 0.0, Duration::ZERO, Duration::ZERO)
    }
    fn hide_icon(&self, id: &str, sim: bool) -> Result<()> {
        self.strip.hide_icon(id, sim)?;
        self.inside.strip.hide_icon(id, sim)
    }
    /// The corner of an app's icon on screen, in pixels.
    fn app_place(&self, id: &str) -> Option<(f32, f32)> {
        if self.inside.opened.is_none() {
            return self.strip.icon_place(id);
        }
        let (x, y) = self.inside.strip.icon_place(id)?;
        Some((x + self.px(self.inside.where_to.x), y + self.px(self.inside.where_to.y)))
    }

    fn arrange_hits(&mut self, m: &Model, animate_it: bool) -> Result<()> {
        let motion = self.amb.movement;
        let k = self.amb.scale;
        let outside: Vec<String> = self.cards.keys().filter(|id| !m.hits.iter().any(|a| a.id == **id)).cloned().collect();
        for c in outside.iter().filter_map(|id| self.cards.remove(id)) {
            if animate_it {
                fade(&c.root, None, 0.0, motion.content_out(), Duration::ZERO)?;
                self.leaving.push(c.root);
            } else {
                self.list.Children()?.Remove(&c.root)?;
            }
        }
        let where_to = m.cards(&self.grid);
        // They slide together up or down; if the order changed, they would cross over one another.
        let together = m.hits.iter().zip(&where_to).all(|(a, r)| self.cards.get(&a.id).is_none_or(|c| c.where_to.x == r.x));
        for (a, &r) in m.hits.iter().zip(&where_to) {
            let (x, y) = (self.px(r.x), self.px(r.y));
            if let Some(c) = self.cards.get_mut(&a.id) {
                if c.painted != *a || (c.where_to.w, c.where_to.h) != (r.w, r.h) {
                    c.paint(self.amb, r, a)?;
                }
                if c.where_to != r {
                    c.where_to = r;
                    glide(&c.root, x, y, motion.follow().filter(|_| animate_it && together))?;
                }
            } else {
                let mut c = CardView { root: self.gfx.compositor.CreateContainerVisual()?, pane: self.gfx.layer()?, icon: self.gfx.layer()?, where_to: r, painted: a.clone() };
                c.root.Children()?.InsertAtTop(&c.pane.visual)?;
                c.root.Children()?.InsertAtTop(&c.icon.visual)?;
                c.paint(self.amb, r, a)?;
                c.root.SetOffset(v3(x, y))?;
                self.list.Children()?.InsertAtTop(&c.root)?;
                if animate_it {
                    fade(&c.root, Some(0.0), 1.0, motion.content_in(), Duration::ZERO)?;
                }
                self.cards.insert(a.id.clone(), c);
            }
        }
        let v = &self.hit_highlighter.visual;
        let Some(r) = m.hit.and_then(|a| where_to.get(a)) else {
            if self.highlighted_hit.take().is_some() {
                fade(v, None, 0.0, motion.content_out(), Duration::ZERO)?;
            }
            return Ok(());
        };
        let same_as = self.highlighted_hit == Some((r.w, r.h));
        if !same_as {
            let color = self.amb.highlight_text.mix(self.amb.ink(), 0.7);
            self.hit_highlighter.paint(r.w, r.h, k, |p| {
                p.fill(p.area(), CORNER, color.alpha(0.10));
                p.stroke(p.area(), CORNER, 2.0, color.alpha(0.70));
            })?;
        }
        glide(v, self.px(r.x), self.px(r.y), motion.follow().filter(|_| animate_it && same_as))?;
        if self.highlighted_hit.replace((r.w, r.h)).is_none() {
            fade(v, None, 1.0, motion.content_in(), Duration::ZERO)?;
        }
        Ok(())
    }

    fn with_nothing(&mut self, m: &Model, animate_it: bool) -> Result<()> {
        let v = &self.blank.visual;
        if std::mem::replace(&mut self.telling_empty, m.nothing) == m.nothing {
            return Ok(());
        }
        if !m.nothing {
            return fade(v, None, 0.0, Duration::ZERO, Duration::ZERO);
        }
        let k = self.amb.scale;
        self.blank.paint(520.0, 40.0, k, |p| p.text(t("Nada encontrado"), p.area(), text(22.0, 400, Align::Center, self.amb.soft(0.82))))?;
        v.SetOffset(v3(self.px((self.grid.w - 520.0) / 2.0), self.px(self.grid.h * 0.42)))?;
        fade(v, Some(0.0), 1.0, self.amb.movement.content_in(), if animate_it { BEFORE_NOTHING } else { Duration::ZERO })
    }

    /// Releases what is no longer visible or adjacent.
    pub fn sweep(&mut self) -> Result<()> {
        for v in self.leaving.drain(..) {
            v.Parent()?.Children()?.Remove(&v)?;
        }
        self.strip.sweep(false)?;
        let closed_one = self.inside.opened.is_none();
        if closed_one {
            self.inside.root.SetIsVisible(false)?;
        }
        self.inside.strip.sweep(closed_one)
    }

    pub fn point_to(&mut self, id: Option<&str>) -> Result<()> {
        if self.below_pointer.as_deref() == id {
            return Ok(());
        }
        let before = std::mem::replace(&mut self.below_pointer, id.map(Into::into));
        self.size(before)?;
        self.size(self.below_pointer.clone())
    }
    pub fn press(&mut self, id: Option<&str>) -> Result<()> {
        let before = std::mem::replace(&mut self.pressed, id.map(Into::into));
        self.size(before)?;
        self.size(self.pressed.clone())
    }
    fn size(&self, id: Option<String>) -> Result<()> {
        let Some(icon) = id.as_ref().and_then(|id| self.icon_of(id)) else { return Ok(()) };
        let t = match (self.pressed == id, self.below_pointer == id) {
            (true, _) => 0.92,
            (_, true) => 1.08,
            _ => 1.0,
        };
        scale(&icon.visual, None, t, self.amb.movement.follow(), Duration::ZERO)
    }

    pub fn yield_to(&self, forward: bool) -> Result<()> {
        if self.inside.opened.is_some() { &self.inside.strip } else { &self.strip }.yield_to(forward)
    }
}

impl Inside {
    fn fresh(gfx: &Rc<Gfx>, amb: Ambience, grid: Grid) -> Result<Inside> {
        let c = &gfx.compositor;
        let (root, pane, name) = (c.CreateContainerVisual()?, gfx.layer()?, gfx.layer()?);
        let strip = Strip::new_one(gfx, amb, grid.folder(1).1)?;
        // Neighbor pages stay outside the card.
        strip.root.SetClip(&c.CreateInsetClip()?)?;
        let cursor = Caret::new(gfx, amb.highlight_text.mix(amb.ink(), 0.35))?;
        cursor.visual.SetIsVisible(false)?;
        for v in [&pane.visual, &name.visual, &cursor.visual] {
            root.Children()?.InsertAtTop(v)?;
        }
        root.Children()?.InsertAtTop(&strip.root)?;
        root.SetIsVisible(false)?;
        Ok(Inside { root, pane, name, painted: None, cursor, strip, opened: None, where_to: Rect::default() })
    }
    fn paint_name(&mut self, gfx: &Gfx, amb: Ambience, width: f32, name: &str, text_edit: &Option<TextEdit>) -> Result<()> {
        let (a, k) = (Grid::title(width), amb.scale);
        self.name.visual.SetOffset(v3((a.x * k).round(), (a.y * k).round()))?;
        let wants = (name.to_string(), text_edit.clone());
        if self.painted.as_ref() == Some(&wants) {
            return Ok(());
        }
        let field = rect(16.0, 0.0, a.w - 32.0, a.h);
        let written = text_edit.as_ref().map_or(name, |e| &e.text);
        let until = |i: usize| gfx.shared.measure(&written[..i], 22.0, 600, None).0;
        let w = until(written.len());
        let cursor = text_edit.as_ref().map_or(w, |e| until(e.cursor));
        // If long, shows the end, unless the cursor is before it.
        let x = if w > field.w { (field.right() - w).max(field.x - cursor) } else { field.cx() - w / 2.0 };
        self.name.paint(a.w, a.h, k, |p| {
            let Some(e) = text_edit else {
                return p.text(name, field, text(22.0, 600, Align::Center, amb.ink()));
            };
            p.fill(p.area(), 12.0, amb.ink().alpha(0.13));
            p.stroke(p.area(), 12.0, 1.0, amb.soft(0.26));
            p.clip(field.inset(-4.0, 0.0));
            let s = e.selection();
            if !s.is_empty() {
                p.fill(rect(x + until(s.start) - 3.0, 5.0, until(s.end) - until(s.start) + 6.0, a.h - 10.0), 6.0, amb.ink().alpha(0.28));
            }
            p.text(written, rect(x, 0.0, w + 8.0, a.h), text(22.0, 600, Align::Left, amb.ink()));
            p.unclip();
        })?;
        let writes = text_edit.as_ref().is_some_and(|e| e.selection().is_empty());
        self.cursor.visual.SetIsVisible(writes)?;
        if writes {
            self.cursor.place(rect((a.x + x + cursor + 1.0) * k, (a.cy() - 12.0) * k, 1.6 * k, 24.0 * k))?;
        }
        self.painted = Some(wants);
        Ok(())
    }
}

pub fn text(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl CardView {
    fn paint(&mut self, amb: Ambience, r: Rect, a: &Hit) -> Result<()> {
        let k = amb.scale;
        let large = matches!(a.kind, HitKind::Calc | HitKind::Timer);
        let side = if large { 48.0 } else { HIT_ICON };
        let margin = if large { 24.0 } else { 14.0 };
        let x = margin + side + if large { 20.0 } else { 12.0 };
        self.pane.paint(r.w, r.h, k, |p| {
            p.fill(p.area(), CORNER, amb.ink().alpha(0.08));
            p.stroke(p.area(), CORNER, 1.0, amb.soft(0.16));
            let w = r.w - x - 14.0;
            if large {
                let upper = if a.kind == HitKind::Calc { format!("{} =", a.detail) } else { a.detail.clone() };
                let hint = if a.kind == HitKind::Calc { t("Copiar o resultado") } else { t("Iniciar timer") };
                p.text(&upper, rect(x, 14.0, w, 20.0), text(14.0, 400, Align::Left, amb.soft(0.78)));
                // A spelled-out date on a narrow screen shrinks instead of losing the end.
                let size = 34.0 * ((w - 120.0) / p.measure(&a.title, 34.0, 600).max(1.0)).clamp(0.5, 1.0);
                p.text(&a.title, rect(x, 34.0, w - 120.0, 46.0), text(size, 600, Align::Left, amb.ink()));
                p.text(hint, rect(r.w - 164.0, 0.0, 140.0, r.h), text(12.0, 400, Align::Right, amb.soft(0.60)));
            } else {
                let mut title = a.title.clone();
                if a.kind == HitKind::File {
                    let mut short_ones = (12..=120).rev().map(|n| doca_types::file_label(&a.title, n));
                    title = short_ones.find(|t| p.measure(t, 14.0, 600) <= w).unwrap_or_else(|| doca_types::file_label(&a.title, 12));
                }
                p.text(&title, rect(x, 10.0, w, 20.0), text(14.0, 600, Align::Left, amb.ink()));
                p.text(&detail(a), rect(x, 30.0, w, 18.0), text(12.0, 400, Align::Left, amb.soft(0.78)));
            }
        })?;
        self.icon.paint(side, side, k, |p| match (a.icon.as_deref().and_then(bitmap), a.kind) {
            (Some(b), _) => p.image_fit(&b, p.area(), 1.0),
            (None, t) => {
                let (glyph, de, until) = match t {
                    HitKind::Calc => ('\u{e8ef}', rgb(0xffb340), rgb(0xf07f13)),
                    HitKind::Timer => ('\u{e916}', rgb(0x38bdf8), rgb(0x0284c7)),
                    HitKind::Store => ('\u{e74c}', rgb(0xa78bfa), rgb(0x6d4fe0)),
                    HitKind::SettingPage => ('\u{e713}', rgb(0x9aa3b2), rgb(0x5d6677)),
                    HitKind::File => ('\u{e8a5}', rgb(0x6fb1ff), rgb(0x2f6fe0)),
                };
                p.fill_gradient(p.area(), side * 0.24, &[(0.0, de), (1.0, until)], false);
                p.icon(glyph, p.area(), side * 0.54, Color::WHITE);
            }
        })?;
        self.icon.visual.SetOffset(v3((margin * k).round(), ((r.h - side) / 2.0 * k).round()))?;
        self.icon.visual.SetCenterPoint(v3(side * k / 2.0, side * k / 2.0))?;
        self.painted = a.clone();
        Ok(())
    }
}

/// For a file, only the folder: the name is already above.
fn detail(a: &Hit) -> String {
    let folder = std::path::Path::new(&a.detail).parent().filter(|_| a.kind == HitKind::File);
    folder.map_or_else(|| a.detail.clone(), |p| p.to_string_lossy().into_owned())
}

/// `None` when the pixels don't match the size.
pub fn bitmap(i: &Image) -> Option<Rc<Bitmap>> {
    let correct = i.width > 0 && i.height > 0 && i.bgra.len() as u64 == i.width as u64 * i.height as u64 * 4;
    correct.then(|| Bitmap::new(i.width, i.height, i.bgra.clone()))
}

pub fn initial(p: &mut Painter, a: Rect, name: &str) {
    let r = a.inset(a.w / 24.0, a.w / 24.0);
    let radius = a.w * 0.22;
    let tone = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color = |h: u32, s, l| Color::from_hsl(h as f32, s, l);
    p.fill_gradient(r, radius, &[(0.0, color(tone, 0.62, 0.60)), (1.0, color(tone + 16, 0.66, 0.42))], false);
    p.stroke(r, radius, 1.0, Color::WHITE.alpha(0.16));
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect());
    p.text(&letter, r, text(a.w * 0.47, 600, Align::Center, Color::WHITE));
}
