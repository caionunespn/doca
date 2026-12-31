//! The store window. It exists only while open: closing it lets go of the previews and of what was being tried.
use crate::scene::Ambience;
use crate::store_scene::*;
use crate::Dpi;
use crate::{menu, menu::Row};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use doca_types::{hex_color, Content, Image, Side, StoreRequest, TextEdit, ThemeSpec, WidgetSpec};
use doca_widgets::{draw, layout, Data};
use smooth_compose::glass::{fade, go, scale, single, span};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::{Animated, Motion, Spring};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell as Slot, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const MARGIN: f32 = 36.0;
/// Letters in the search and in a name.
const MAXIMUM: usize = 40;
/// How much a notch of the wheel moves the list.
const NOTCH: f32 = 96.0;
/// Around the list and each card, for the focus ring.
const ROOM: f32 = 6.0;

pub struct Store {
    d: Rc<Internal>,
}

struct Internal {
    gfx: Rc<Gfx>,
    ask: Rc<dyn Fn(StoreRequest)>,
    window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    is_open: Slot<bool>,
    /// For the examples and the tests: doesn't take the keyboard from whoever is using the computer.
    discreet: bool,
    /// Another window of ours, or of Windows on our behalf, is coming to the front.
    holds: Slot<bool>,
    before: Slot<HWND>,
    /// The first half of a letter that comes in two.
    half: Slot<u16>,
    /// Never borrowed while calling Windows or `ask`.
    st: RefCell<State>,
}

/// What it wears, redone when the look changes.
struct Dressed {
    front: Layer,
    /// What scrolls: a layer per card, only for those in sight or nearly, and one for what comes instead of them.
    list: ContainerVisual,
    cells: Vec<Option<Layer>>,
    extra: Option<Layer>,
    frame: ContainerVisual,
    cursor: Caret,
    _style: GlassStyle,
    _pane: Glass,
}

struct State {
    scale: f32,
    p: Palette,
    /// 1 for the usual corners.
    round: f32,
    motion: Motion,
    wears: Option<Dressed>,
    view: StoreView,
    plan: Plan,
    tab: Tab,
    query: TextEdit,
    /// Naming a theme: its name and who made it.
    naming: Option<[TextEdit; 2]>,
    scroll: Animated,
    focus: Spot,
    /// The keyboard moved it, so it shows.
    ring: bool,
    over: Option<Spot>,
    /// The card under the pointer, wherever it is on it.
    over_cell: Option<usize>,
    pressed: Option<Spot>,
    pictures: HashMap<String, (Arc<Image>, Rc<Bitmap>)>,
    sample: Data,
}

impl Store {
    pub fn open(gfx: &Rc<Gfx>, amb: Ambience, p: Palette, top_y: i32, view: StoreView, ask: Rc<dyn Fn(StoreRequest)>) -> Result<Store> {
        Store::with(gfx, amb, p, top_y, view, false, ask)
    }

    /// In the middle of the monitor, above `top_y`, the top of the dock in physical pixels.
    pub(crate) fn with(gfx: &Rc<Gfx>, amb: Ambience, p: Palette, top_y: i32, view: StoreView, discreet: bool, ask: Rc<dyn Fn(StoreRequest)>) -> Result<Store> {
        let _dpi = Dpi::fresh();
        let ceiling = amb.background - amb.height;
        // On a short screen the whole thing shrinks.
        let k = amb.scale.min((top_y - ceiling) as f32 / (HEIGHT + 24.0)).min(amb.width as f32 / (WIDTH + 24.0));
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaLoja");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let window =
                CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class_name, &HSTRING::from(t("Loja da Doca")), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let yes = BOOL(1);
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &yes as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &yes as *const BOOL as _, 4);
            let assembles = || -> Result<Store> {
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let mut sample = Data::sample();
                // The month and the date in the person's language.
                let now = Data::now(sample.status.clone());
                (sample.month, sample.written) = (now.month, now.written);
                let st = State {
                    scale: k,
                    p,
                    round: 1.0,
                    motion: Motion::default(),
                    wears: None,
                    view: StoreView::default(),
                    plan: Plan::default(),
                    tab: Tab::Themes,
                    query: TextEdit::default(),
                    naming: None,
                    scroll: Animated::new(0.0),
                    focus: Spot::Query,
                    ring: false,
                    over: None,
                    over_cell: None,
                    pressed: None,
                    pictures: HashMap::new(),
                    sample,
                };
                let d = Internal {
                    gfx: gfx.clone(),
                    ask,
                    window,
                    root,
                    _target: target,
                    is_open: Slot::new(true),
                    discreet,
                    holds: Slot::new(false),
                    before: Slot::new(HWND::default()),
                    half: Slot::new(0),
                    st: RefCell::new(st),
                };
                Ok(Store { d: Rc::new(d) })
            };
            let s = assembles().inspect_err(|_| {
                let _ = DestroyWindow(window);
            })?;
            let d = &s.d;
            {
                let e = &mut *d.st.borrow_mut();
                e.take(gfx, view);
                e.dress(d, amb, p)?;
            }
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(d) as isize);
            let weak = Rc::downgrade(d);
            doca_access::attach(window, doca_access::Finger::Scrolls { notch: NOTCH, whole: false }, move || weak.upgrade()?.heard());
            let (w, h) = d.size(k);
            d.before.set(GetForegroundWindow());
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), amb.x + (amb.width - w) / 2, ceiling + (top_y - ceiling - h) / 2, w, h, SWP_NOOWNERZORDER | SWP_NOACTIVATE);
            let _ = ShowWindow(window, if discreet { SW_SHOWNOACTIVATE } else { SW_SHOW });
            if !discreet {
                s.to_front();
            }
            let motion = Motion { reduced: amb.is_calm, ..Default::default() };
            d.root.SetCenterPoint(Vector3 { X: w as f32 / 2.0, Y: h as f32, Z: 0.0 })?;
            go(&d.root, h!("Offset.Y"), Some(16.0 * k), 0.0, motion.panel(), Duration::ZERO)?;
            scale(&d.root, Some(0.96), 1.0, motion.panel(), Duration::ZERO)?;
            fade(&d.root, Some(0.0), 1.0, motion.popover(), Duration::ZERO)?;
            Ok(s)
        }
    }

    /// Before another window of ours opens.
    pub fn wait(&self) {
        self.d.hold(true);
    }
    pub fn to_front(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.d.window);
            let _ = SetFocus(Some(self.d.window));
        }
    }

    pub fn view(&self, v: StoreView) {
        let e = &mut *self.d.st.borrow_mut();
        e.take(&self.d.gfx, v);
        let _ = e.paint(None);
    }
    /// Goes to the tab where an item that just came in is.
    pub fn tab(&self, tab: Tab) {
        let _ = self.d.st.borrow_mut().go_to(tab);
    }
    /// The look changed, maybe because of what was clicked here.
    pub fn dress(&self, amb: Ambience, p: Palette) {
        let _ = self.d.st.borrow_mut().dress(&self.d, amb, p);
    }
    pub fn close(&self) {
        self.d.close();
    }
    pub fn window(&self) -> isize {
        self.d.window.0 as isize
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.d.is_open.set(false);
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

fn letter(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl State {
    fn take(&mut self, gfx: &Gfx, v: StoreView) {
        self.pictures.retain(|id, _| v.cards.iter().any(|c| c.info.id == *id));
        for c in &v.cards {
            let Some(i) = &c.thumb else { continue };
            if self.pictures.get(&c.info.id).is_some_and(|p| Arc::ptr_eq(&p.0, i)) || i.bgra.len() != (i.width * i.height * 4) as usize {
                continue;
            }
            self.pictures.insert(c.info.id.clone(), (i.clone(), Bitmap::new(i.width, i.height, i.bgra.clone())));
        }
        // The focus follows the item, wherever it goes.
        let held = match self.focus {
            Spot::Cell(i, _) | Spot::Form(i, _) => self.plan.cells.get(i).and_then(|c| Some(self.view.cards.get(c.card?)?.info.id.clone())),
            _ => None,
        };
        self.view = v;
        self.settle(gfx);
        if let Some(id) = held {
            let there = self.plan.cells.iter().position(|c| c.card.is_some_and(|c| self.view.cards[c].info.id == id));
            self.focus = match (self.focus, there) {
                (Spot::Cell(_, b), Some(i)) => Spot::Cell(i, b.min(self.plan.cells[i].buttons.len().saturating_sub(1))),
                (Spot::Form(_, f), Some(i)) => Spot::Form(i, f),
                _ => Spot::Query,
            };
        }
        if !self.spots().iter().any(|s| s.0 == self.focus) {
            self.focus = Spot::Query;
        }
    }
    /// Where everything goes, and the list no further than its end.
    fn settle(&mut self, gfx: &Gfx) {
        self.plan = arrange(&self.view, self.tab, &self.query.text, &|s| gfx.shared.measure(s, 12.0, 600, None).0);
        let to = self.scroll.target().clamp(0.0, self.furthest());
        if to != self.scroll.target() {
            self.scroll.set(to);
        }
    }
    fn furthest(&self) -> f32 {
        // On whole pixels, or the text would blur at rest.
        ((self.plan.height - self.list().h).max(0.0) * self.scale).ceil() / self.scale
    }
    fn has_bar(&self) -> bool {
        self.naming.is_some() || self.view.bar.is_some()
    }
    fn list(&self) -> Rect {
        list_area(self.has_bar())
    }
    /// The buttons at the foot.
    fn at_foot(&self) -> Vec<Button> {
        match (&self.naming, &self.view.bar) {
            (Some([name, author]), _) => {
                let ready = !name.text.trim().is_empty() && !author.text.trim().is_empty();
                let save = Button { strong: ready, ..Button::ask(t("Salvar"), StoreRequest::SaveLook(name.text.trim().into(), author.text.trim().into())) };
                vec![Button { text: t("Cancelar").into(), does: Does::ClearSearch, strong: false }, if ready { save } else { Button { does: Does::Nothing, ..save } }]
            }
            (_, Some(b)) => b.buttons.clone(),
            _ => vec![],
        }
    }
    fn foot(&self, gfx: &Gfx) -> Vec<(Rect, Button)> {
        let v = self.at_foot();
        bar_buttons(&v, &|s| gfx.shared.measure(s, 12.0, 600, None).0).into_iter().zip(v).collect()
    }
    fn spots(&self) -> Vec<(Spot, Rect)> {
        let Some(w) = &self.wears else { return vec![(Spot::Query, QUERY)] };
        let foot: Vec<Rect> = self.foot(w.front.gfx()).into_iter().map(|b| b.0).collect();
        spots(&self.plan, &foot, if self.naming.is_some() { &FIELDS } else { &[] }, self.scroll.target())
    }
    fn at(&self, x: f32, y: f32) -> Option<Spot> {
        let on_list = self.list().contains(x, y);
        self.spots().into_iter().find(|(s, a)| a.contains(x, y) && (!s.scrolls() || on_list)).map(|s| s.0)
    }
    fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        let l = self.list();
        let (x, y) = (x - l.x, y - l.y + self.scroll.target());
        self.plan.cells.iter().position(|c| c.card.is_some() && c.area.contains(x, y)).filter(|_| y >= self.scroll.target() && y <= self.scroll.target() + l.h)
    }

    fn dress(&mut self, d: &Internal, amb: Ambience, p: Palette) -> Result<()> {
        let k = self.scale;
        let (w, h) = d.size(k);
        let style = GlassStyle::new(&d.gfx, if amb.transparent { Backdrop::Live } else { Backdrop::Solid }, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&d.gfx, (w as f32, h as f32))?;
        pane.style(&style, &p)?;
        pane.show()?;
        let amb = Ambience { scale: k, ..amb };
        pane.move_to(Shape { rect: rect(MARGIN, MARGIN, WIDTH, HEIGHT).scale(k), radius: amb.corner(22.0, HEIGHT) }, None)?;
        self.round = amb.corner(10.0, 100.0) / (10.0 * k);
        self.motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let (front, list, frame, cursor) = (d.gfx.layer()?, d.gfx.compositor.CreateContainerVisual()?, d.gfx.compositor.CreateContainerVisual()?, Caret::new(&d.gfx, p.text)?);
        front.visual.SetOffset(Vector3 { X: (MARGIN * k).round(), Y: (MARGIN * k).round(), Z: 0.0 })?;
        frame.SetClip(&d.gfx.compositor.CreateInsetClip()?)?;
        frame.Children()?.InsertAtTop(&list)?;
        front.visual.Children()?.InsertAtTop(&cursor.visual)?;
        front.visual.Children()?.InsertAtBottom(&frame)?;
        pane.content.Children()?.InsertAtTop(&front.visual)?;
        d.root.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        let children = d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&pane.root)?;
        self.p = p;
        self.wears = Some(Dressed { front, list, cells: vec![], extra: None, frame, cursor, _style: style, _pane: pane });
        // Another font has other widths.
        self.settle(&d.gfx);
        self.paint(None)
    }

    fn go_to(&mut self, tab: Tab) -> Result<()> {
        (self.tab, self.over, self.over_cell) = (tab, None, None);
        self.query = TextEdit::default();
        self.scroll.set(0.0);
        self.focus = Spot::Query;
        if let Some(gfx) = self.wears.as_ref().map(|w| w.front.gfx().clone()) {
            self.settle(&gfx);
        }
        self.paint(None)
    }
    /// The text being written, if the focus is on one.
    fn field(&self) -> Option<&TextEdit> {
        match self.focus {
            Spot::Query => Some(&self.query),
            Spot::Field(i) => self.naming.as_ref().map(|n| &n[i]),
            _ => None,
        }
    }
    fn write(&mut self, fresh: TextEdit) {
        match self.focus {
            Spot::Field(i) => _ = self.naming.as_mut().map(|n| n[i] = fresh),
            _ if self.query.text == fresh.text => self.query = fresh,
            _ => {
                self.query = fresh;
                self.scroll.set(0.0);
                if let Some(gfx) = self.wears.as_ref().map(|w| w.front.gfx().clone()) {
                    self.settle(&gfx);
                }
            }
        }
        let _ = self.paint(None);
    }

    /// Paints only the cards that come into sight, and says how many.
    fn scroll_to(&mut self, y: f32) -> usize {
        let to = self.stop(y);
        self.lay(Some(to), false).unwrap_or(0)
    }
    /// The nearest place where the list can stop.
    fn stop(&self, y: f32) -> f32 {
        (y.clamp(0.0, self.furthest()) * self.scale).round() / self.scale
    }
    /// The focus somewhere, in sight.
    fn focus_on(&mut self, s: Spot) {
        (self.focus, self.ring) = (s, true);
        let l = self.list();
        let area = match s {
            Spot::Cell(i, _) | Spot::Form(i, _) => self.plan.cells.get(i).map(|c| c.area),
            Spot::Note => Some(rect(0.0, 0.0, 1.0, 40.0)),
            _ => None,
        };
        let now = self.scroll.target();
        match area {
            Some(a) if a.y - 8.0 < now => _ = self.paint(Some(self.stop(a.y - 8.0))),
            Some(a) if a.bottom() + 8.0 > now + l.h => _ = self.paint(Some(self.stop(a.bottom() + 8.0 - l.h))),
            _ => _ = self.paint(None),
        }
    }

    /// What the pointer is on. Repaints only what that changes, and says how many cards.
    fn point_at(&mut self, over: Option<Spot>, cell: Option<usize>) -> Result<usize> {
        let old = (std::mem::replace(&mut self.over, over), std::mem::replace(&mut self.over_cell, cell));
        let (mut cells, mut extra, mut front) = (vec![], false, false);
        if old.1 != cell {
            cells.extend(old.1.into_iter().chain(cell));
        }
        if old.0 != over {
            for s in old.0.into_iter().chain(over) {
                match s {
                    Spot::Cell(i, _) | Spot::Form(i, _) => cells.push(i),
                    Spot::Note | Spot::Empty => extra = true,
                    _ => front = true,
                }
            }
        }
        cells.sort_unstable();
        cells.dedup();
        let Some(w) = &self.wears else { return Ok(0) };
        let mut painted = 0;
        for i in cells {
            if let (Some(Some(l)), Some(c)) = (w.cells.get(i), self.plan.cells.get(i)) {
                self.draw_cell(l, i, c)?;
                painted += 1;
            }
        }
        if let Some(l) = w.extra.as_ref().filter(|_| extra) {
            self.draw_extra(l)?;
        }
        if front {
            self.draw_front()?;
        }
        Ok(painted)
    }

    /// Paints everything; `scrolls` also takes the list somewhere else.
    fn paint(&mut self, scrolls: Option<f32>) -> Result<()> {
        self.lay(scrolls, true)?;
        self.draw_front()
    }

    /// Puts the list in its place, with every card that shows now, on the way or at the end of it. The ones already
    /// painted stay as they are, unless `all`. Says how many were painted.
    fn lay(&mut self, scrolls: Option<f32>, all: bool) -> Result<usize> {
        let Some(mut w) = self.wears.take() else { return Ok(0) };
        let r = self.lay_on(&mut w, scrolls, all);
        self.wears = Some(w);
        r
    }
    fn lay_on(&mut self, w: &mut Dressed, scrolls: Option<f32>, all: bool) -> Result<usize> {
        let k = self.scale;
        let l = self.list();
        let now = Instant::now();
        let (from, _) = self.scroll.at(now);
        let to = scrolls.unwrap_or(self.scroll.target());
        // Too far to see it all go by.
        let from = if (from - to).abs() > 2.0 * l.h { to + 2.0 * l.h * (from - to).signum() } else { from };
        w.frame.SetOffset(Vector3 { X: ((l.x - ROOM) * k).round(), Y: (l.y * k).round(), Z: 0.0 })?;
        w.frame.SetSize(Vector2 { X: ((l.w + 2.0 * ROOM) * k).round(), Y: (l.h * k).round() })?;

        let children = w.list.Children()?;
        let mut painted = 0;
        let (top, end) = (from.min(to) - ROOM, from.max(to) + l.h + ROOM);
        for gone in w.cells.drain(self.plan.cells.len().min(w.cells.len())..).flatten() {
            children.Remove(&gone.visual)?;
        }
        w.cells.resize_with(self.plan.cells.len(), || None);
        for (i, (c, slot)) in self.plan.cells.iter().zip(&mut w.cells).enumerate() {
            let shows = c.area.y < end && c.area.bottom() > top;
            // Painted before something changed, or too far to be worth keeping.
            if !shows && (all || c.area.y > end + l.h || c.area.bottom() < top - l.h) {
                if let Some(gone) = slot.take() {
                    children.Remove(&gone.visual)?;
                }
            }
            if !shows || !all && slot.as_ref().is_some_and(|l| !l.stale()) {
                continue;
            }
            if slot.is_none() {
                let l = w.front.gfx().layer()?;
                children.InsertAtTop(&l.visual)?;
                *slot = Some(l);
            }
            if let Some(l) = slot {
                self.draw_cell(l, i, c)?;
                painted += 1;
            }
        }
        if self.plan.note.is_none() && self.plan.empty.is_none() {
            if let Some(gone) = w.extra.take() {
                children.Remove(&gone.visual)?;
            }
        } else if all || w.extra.as_ref().is_none_or(Layer::stale) {
            if w.extra.is_none() {
                let l = w.front.gfx().layer()?;
                children.InsertAtTop(&l.visual)?;
                w.extra = Some(l);
            }
            if let Some(l) = &w.extra {
                self.draw_extra(l)?;
            }
        }

        if let Some(to) = scrolls {
            self.scroll.glide(now, to, (!self.motion.reduced).then_some(Spring::new(24.0, 1.0)));
        }
        let (_, speed) = self.scroll.at(now);
        let v = &w.list;
        let (y0, y1) = (-from * k, (-to * k).round());
        if self.scroll.settled(now) {
            v.StopAnimation(h!("Offset.Y"))?;
            v.SetOffset(Vector3 { X: 0.0, Y: y1, Z: 0.0 })?;
        } else {
            let s = Spring::new(24.0, 1.0);
            let x = v.Compositor()?.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(y0)?)?;
            x.SetInitialVelocity(-speed * k)?;
            x.SetFinalValue(&single(y1)?)?;
            v.StartAnimation(h!("Offset.Y"), &x)?;
        }
        Ok(painted)
    }

    /// `a`, in the list, on a layer of its own that starts on a whole pixel, so that nothing blurs.
    fn draw_part(&self, on: &Layer, a: Rect, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let k = self.scale;
        let (x, y) = (((a.x + ROOM) * k).floor(), (a.y * k).floor());
        on.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        let (x, y) = (x / k - ROOM, y / k);
        on.paint(a.right() - x, a.bottom() - y, k, |q| q.inner(rect(-x, -y, self.list().w, self.plan.height), draw))
    }
    fn draw_cell(&self, on: &Layer, i: usize, c: &Cell) -> Result<()> {
        self.draw_part(on, c.area.inset(-ROOM, -ROOM), |q| self.paint_cell(q, i, c))
    }
    fn draw_extra(&self, on: &Layer) -> Result<()> {
        self.draw_part(on, rect(-ROOM, -ROOM, self.list().w + 2.0 * ROOM, self.list().h), |q| self.paint_extra(q))
    }

    fn draw_front(&self) -> Result<()> {
        let Some(w) = &self.wears else { return Ok(()) };
        let k = self.scale;
        let mut caret = None;
        w.front.paint(WIDTH, HEIGHT, k, |q| caret = self.paint_front(q))?;
        w.cursor.visual.SetIsVisible(caret.is_some())?;
        if let Some(r) = caret {
            w.cursor.place(r.scale(k))?;
        }
        Ok(())
    }

    fn corner(&self, r: f32) -> f32 {
        r * self.round
    }
    fn ring_at(&self, q: &Painter, s: Spot, a: Rect, radius: f32) {
        if self.ring && self.focus == s {
            q.stroke(a.inset(-3.0, -3.0), radius + 3.0, 1.5, self.p.accent);
        }
    }
    fn paint_button(&self, q: &Painter, s: Spot, a: Rect, b: &Button) {
        let p = &self.p;
        if b.does == Does::Nothing {
            q.text(&b.text, a, letter(12.0, 600, Align::Center, p.dim));
        } else {
            let r = self.corner(8.0);
            q.fill(a, r, if b.strong { p.accent } else { p.track });
            if self.over == Some(s) {
                q.fill(a, r, p.glow);
            }
            q.text(&b.text, a, letter(12.0, 600, Align::Center, if b.strong { p.on_accent } else { p.text }));
        }
        self.ring_at(q, s, a, self.corner(8.0));
    }

    /// The back of a text field. A contrast theme gives it the color of the window, so there the edge is what shows it.
    fn paint_well(&self, q: &Painter, s: Spot, a: Rect, radius: f32) {
        let (p, radius) = (&self.p, self.corner(radius));
        q.fill(a, radius, p.well);
        match (self.focus == s, p.is_contrast) {
            (true, true) => q.stroke(a, radius, 2.0, p.accent),
            (true, false) => q.stroke(a, radius, 1.2, p.accent.alpha(0.6)),
            (false, true) => q.stroke(a, radius, 1.0, p.text),
            _ => {}
        }
    }

    /// Answers where the caret goes, if this one is being written.
    fn paint_field(&self, q: &mut Painter, s: Spot, a: Rect, b: &TextEdit, hint: &str) -> Option<Rect> {
        let p = &self.p;
        let mine = self.focus == s;
        q.text(if b.text.is_empty() { hint } else { "" }, rect(a.x + 2.0, a.y, a.w, a.h - 1.0), letter(13.0, 400, Align::Left, p.faint));
        let until = |q: &Painter, i: usize| q.measure(&b.text[..i], 13.0, 400);
        let cursor = until(q, b.cursor);
        let spare = (cursor - a.w).max(0.0);
        let marked = b.selection();
        q.clip(a);
        if mine && !marked.is_empty() {
            let x = until(q, marked.start);
            q.fill(rect(a.x - spare + x, a.y + 7.0, until(q, marked.end) - x, a.h - 14.0), 4.0, p.accent.alpha(0.35));
        }
        let wide = until(q, b.text.len());
        q.text(&b.text, rect(a.x - spare, a.y, wide + 8.0, a.h - 1.0), letter(13.0, 400, Align::Left, p.text));
        q.unclip();
        mine.then(|| rect(a.x + cursor - spare, a.cy() - 8.5, 1.5, 17.0))
    }

    fn paint_front(&self, q: &mut Painter) -> Option<Rect> {
        let p = &self.p;
        q.fill(rect(LATERAL, 0.0, 1.0, HEIGHT), 0.0, p.line);
        q.text(t("Loja"), rect(18.0, 16.0, LATERAL - 18.0, 30.0), letter(16.0, 600, Align::Left, p.text));
        let newer = self.view.cards.iter().filter(|c| c.mine && c.state == CardState::Newer).count();
        for (i, (tab, icon)) in TABS.into_iter().enumerate() {
            let (a, this_one, s) = (tab_area(i), tab == self.tab, Spot::Tab(i));
            if this_one || self.over == Some(s) {
                q.fill(a, self.corner(10.0), if this_one { p.raised } else { p.glow });
            }
            q.icon(icon, rect(a.x + 6.0, a.y, 26.0, a.h), 15.0, if this_one { p.accent } else { p.text });
            q.text(tab.name(), rect(a.x + 38.0, a.y, a.w - 42.0, a.h - 1.0), letter(12.5, if this_one { 600 } else { 400 }, Align::Left, p.text));
            if tab == Tab::Mine && newer > 0 {
                let c = rect(a.right() - 28.0, a.cy() - 9.0, 18.0, 18.0);
                q.circle(c.cx(), c.cy(), 9.0, p.accent);
                q.text(&newer.min(99).to_string(), c, letter(11.0, 600, Align::Center, p.on_accent));
            }
            self.ring_at(q, s, a.inset(3.0, 3.0), self.corner(8.0));
        }
        if self.over == Some(Spot::Create) {
            q.fill(CREATE, self.corner(10.0), p.glow);
        }
        q.icon('\u{E710}', rect(CREATE.x + 6.0, CREATE.y, 26.0, CREATE.h), 14.0, p.text);
        q.text(t("Criar"), rect(CREATE.x + 38.0, CREATE.y, CREATE.w - 42.0, CREATE.h - 1.0), letter(12.5, 400, Align::Left, p.text));
        self.ring_at(q, Spot::Create, CREATE.inset(3.0, 3.0), self.corner(8.0));
        if self.over == Some(Spot::Close) {
            q.fill(X, 9.0, p.track);
        }
        q.icon('\u{E711}', X, 11.0, p.dim);
        self.ring_at(q, Spot::Close, X.inset(3.0, 3.0), 6.0);

        self.paint_well(q, Spot::Query, QUERY, 10.0);
        q.icon('\u{E721}', rect(QUERY.x + 4.0, QUERY.y, 26.0, QUERY.h), 12.5, p.dim);
        let hint = t(match self.tab {
            Tab::Themes => "Buscar um tema",
            Tab::Widgets => "Buscar um widget",
            Tab::Mine => "Buscar nos instalados",
        });
        let field = rect(QUERY.x + 32.0, QUERY.y, QUERY.w - 42.0, QUERY.h);
        let mut caret = self.paint_field(q, Spot::Query, field, &self.query, hint);

        if !self.has_bar() {
            return caret;
        }
        let b = bar_area();
        q.fill(b, self.corner(12.0), p.raised);
        let foot: Vec<(Rect, Button)> = self.foot(self.wears.as_ref()?.front.gfx());
        for (i, (a, b)) in foot.iter().enumerate() {
            self.paint_button(q, Spot::Bar(i), *a, b);
        }
        match (&self.naming, &self.view.bar) {
            (Some(n), _) => {
                for (i, (a, hint)) in FIELDS.into_iter().zip([t("Nome do tema"), t("Seu nome ou apelido")]).enumerate() {
                    self.paint_well(q, Spot::Field(i), a, 8.0);
                    caret = caret.or(self.paint_field(q, Spot::Field(i), a.inset(10.0, 0.0), &n[i], hint));
                }
            }
            (_, Some(bar)) => {
                let w = foot.first().map_or(b.right(), |f| f.0.x) - b.x - 28.0;
                if bar.line.is_empty() {
                    q.text(&bar.title, rect(b.x + 16.0, b.y, w, b.h - 1.0), letter(13.0, 600, Align::Left, p.text));
                } else {
                    q.text(&bar.title, rect(b.x + 16.0, b.y + 6.0, w, 18.0), letter(13.0, 600, Align::Left, p.text));
                    q.text(&bar.line, rect(b.x + 16.0, b.y + 24.0, w, 16.0), letter(11.0, 400, Align::Left, p.dim));
                }
            }
            _ => {}
        }
        caret
    }

    /// What comes instead of the cards, or before them.
    fn paint_extra(&self, q: &mut Painter) {
        let p = &self.p;
        if let Some((a, at, b)) = &self.plan.note {
            q.fill(*a, self.corner(10.0), p.well);
            let words = rect(a.x + 14.0, a.y, at.x - a.x - 24.0, a.h - 1.0);
            q.text(t("Sem contato com a loja. Estes são os itens que a Doca já conhece."), words, letter(12.0, 400, Align::Left, p.dim));
            self.paint_button(q, Spot::Note, *at, b);
        }
        if let Some((text, b)) = &self.plan.empty {
            q.text(text, rect(0.0, 110.0, self.list().w, 24.0), letter(14.0, 400, Align::Center, p.dim));
            if let Some((a, b)) = b {
                self.paint_button(q, Spot::Empty, *a, b);
            }
        }
    }

    fn paint_cell(&self, q: &mut Painter, i: usize, c: &Cell) {
        let p = &self.p;
        let r = self.corner(if c.area.h < SMALL { 8.0 } else { 12.0 });
        let Some(card) = c.card.map(|i| &self.view.cards[i]) else {
            q.fill(c.shot, r, p.well);
            q.fill(rect(c.words.x, c.words.y + 3.0, c.words.w * 0.55, 11.0), 5.0, p.well);
            q.fill(rect(c.words.x, c.words.y + 21.0, c.words.w * 0.35, 9.0), 4.5, p.well);
            return;
        };
        match &card.content {
            Content::Theme(s) => self.paint_theme(q, c.shot, r, s, self.pictures.get(&card.info.id).map(|p| &*p.1)),
            Content::Widget(s) => {
                q.fill(c.shot, r, p.well);
                self.paint_widget(q, c.shot, s, card.full);
            }
        }
        let used = matches!(card.state, CardState::Trying | CardState::InUse);
        if used || self.over_cell == Some(i) {
            q.stroke(c.shot.inset(-1.0, -1.0), r + 1.0, 2.0, if used { p.accent } else { p.track });
        }
        // What it is, over its picture, for whoever stops on it.
        let held = matches!(self.focus, Spot::Cell(n, _) | Spot::Form(n, _) if n == i) && self.ring;
        if (held || self.over_cell == Some(i)) && c.area.h > SMALL {
            let style = TextStyle { wrap: true, ..letter(11.0, 400, Align::Left, Color::WHITE) };
            let h = q.height(&card.info.description, 11.0, 400, c.shot.w - 20.0).min(48.0) + 14.0;
            let a = rect(c.shot.x, c.shot.bottom() - h, c.shot.w, h);
            q.clip(a);
            q.fill(c.shot, r, Color::BLACK.alpha(0.72));
            q.text(&card.info.description, a.inset(10.0, 6.0), style);
            q.unclip();
        }
        q.text(&card.info.name, rect(c.words.x, c.words.y, c.words.w, 18.0), letter(13.0, 600, Align::Left, p.text));
        let color = if matches!(card.state, CardState::Failed(_)) { p.bad } else { p.dim };
        q.text(&small_line(card, self.tab), rect(c.words.x, c.words.y + 17.0, c.words.w, 16.0), letter(11.0, 400, Align::Left, color));
        for (n, (a, b)) in c.buttons.iter().enumerate() {
            self.paint_button(q, Spot::Cell(i, n), *a, b);
        }
        if let Some(f) = &c.forms {
            let whole = rect(f[0].x, f[0].y, f[1].right() - f[0].x, f[0].h);
            q.fill(whole, self.corner(8.0), p.well);
            for (full, (a, name)) in f.iter().zip([t("Compacto"), t("Completo")]).enumerate() {
                let (full, s) = (full == 1, Spot::Form(i, full == 1));
                let inside = a.inset(2.0, 2.0);
                if card.full == full || self.over == Some(s) {
                    q.fill(inside, self.corner(6.0), if card.full == full { p.raised } else { p.glow });
                }
                let (weight, color) = if card.full == full { (600, p.text) } else { (400, p.dim) };
                q.text(name, inside, letter(11.5, weight, Align::Center, color));
                self.ring_at(q, s, a.inset(3.0, 3.0), self.corner(5.0));
            }
        }
    }

    fn paint_theme(&self, q: &Painter, a: Rect, r: f32, s: &ThemeSpec, picture: Option<&Bitmap>) {
        let color = |s: &String| hex_color(s).map(rgb);
        let accent = color(&s.accent).unwrap_or(self.p.accent);
        let light = s.theme == doca_types::Theme::Light;
        let tint = s.tint.first().and_then(color).unwrap_or(if light { rgb(0xf2f2f5) } else { rgb(0x17171c) });
        match picture {
            Some(b) => q.image(b, a, r, 1.0),
            None => q.fill_gradient(a, r, &[(0.0, tint.mix(accent, 0.30)), (1.0, tint)], false),
        }
        // A small dock in its colors.
        let k = a.h / 105.0;
        let round = match s.corners {
            doca_types::Corners::Square => 0.3,
            doca_types::Corners::Regular => 1.0,
            doca_types::Corners::Rounded => 1.6,
        };
        let dock = rect(a.cx() - 38.0 * k, a.bottom() - 31.0 * k, 76.0 * k, 22.0 * k);
        q.fill(dock.offset(0.0, 1.5 * k), 7.0 * round * k, Color::BLACK.alpha(0.25));
        q.fill(dock, 7.0 * round * k, tint.alpha(0.86));
        q.stroke(dock, 7.0 * round * k, 1.0, if light { Color::BLACK } else { Color::WHITE }.alpha(0.12));
        let soft = tint.mix(if light { Color::BLACK } else { Color::WHITE }, 0.28);
        for (i, c) in [accent, soft, accent.mix(tint, 0.45), soft].into_iter().enumerate() {
            q.fill(rect(dock.x + (6.0 + i as f32 * 17.0) * k, dock.y + 4.5 * k, 13.0 * k, 13.0 * k), 4.0 * round.min(1.4) * k, c);
        }
    }

    fn paint_widget(&self, q: &mut Painter, a: Rect, s: &WidgetSpec, full: bool) {
        let form = if full { &s.full } else { &s.compact };
        let (w, h) = form.size.area();
        let k = ((a.w - 16.0) / w).min((a.h - 12.0) / h).min(1.0);
        let chosen = Default::default();
        let asks = layout::Asks { form, options: &s.options, chosen: &chosen, upright: false, notes: "" };
        let shared = q.shared();
        let v = layout::place(&asks, &self.sample, &|s, size, weight| shared.measure(s, size, weight, None));
        let style = draw::Style { p: &self.p, texture: self.view.texture, round: self.round };
        q.inner_at(a.center(w * k, h * k), k, |q| draw::paint(q, &v, &style, None));
    }

    /// For the screen reader.
    fn heard(&self) -> Hears {
        let l = self.list();
        let mut parts = vec![];
        let mut focus = None;
        for (s, a) in self.spots() {
            if s.scrolls() && (a.bottom() <= l.y || a.y >= l.bottom()) {
                continue;
            }
            if s == self.focus {
                focus = Some(parts.len());
            }
            let name_of = |i: usize| self.plan.cells[i].card.map(|c| &self.view.cards[c]);
            parts.push(match s {
                Spot::Query => Part::new(Heard::Field(self.query.text.clone()), t("Buscar na loja"), a),
                Spot::Field(i) => {
                    let text = self.naming.as_ref().map(|n| n[i].text.clone()).unwrap_or_default();
                    Part::new(Heard::Field(text), [t("Nome do tema"), t("Seu nome ou apelido")][i], a)
                }
                Spot::Tab(i) => Part::new(Heard::Tab(TABS[i].0 == self.tab), TABS[i].0.name(), a),
                Spot::Note => Part::new(Heard::Button, format!("{} {}", t("Sem contato com a loja. Estes são os itens que a Doca já conhece."), t("Tentar de novo")), a),
                Spot::Cell(i, n) => {
                    let c = name_of(i);
                    let what = c.map(|c| format!("{}. {}. {}", c.info.name, small_line(c, self.tab), c.info.description)).unwrap_or_default();
                    Part::new(Heard::Button, format!("{}: {what}", self.plan.cells[i].buttons[n].1.text), a)
                }
                Spot::Form(i, full) => {
                    let c = name_of(i);
                    let name = c.map(|c| c.info.name.clone()).unwrap_or_default();
                    Part::new(Heard::Choice(c.is_some_and(|c| c.full == full)), format!("{name}: {}", t(if full { "Completo" } else { "Compacto" })), a)
                }
                Spot::Empty => Part::new(Heard::Button, t("Limpar busca"), a),
                Spot::Bar(i) => {
                    let title = self.view.bar.as_ref().filter(|_| self.naming.is_none()).map(|b| format!(": {}. {}", b.title, b.line)).unwrap_or_default();
                    Part::new(Heard::Button, format!("{}{title}", self.at_foot()[i].text), a)
                }
                Spot::Create => Part::new(Heard::Button, t("Criar"), a),
                Spot::Close => Part::new(Heard::Button, t("Fechar"), a),
            });
        }
        parts.iter_mut().for_each(|p| p.area = p.area.offset(MARGIN, MARGIN).scale(self.scale));
        Hears { title: t("Loja da Doca").into(), parts, focus }
    }
}

/// Below this the card is a line of the installed ones.
const SMALL: f32 = 100.0;
const FIELDS: [Rect; 2] = {
    let b = bar_area();
    [rect(b.x + 8.0, b.y + 8.0, 190.0, 32.0), rect(b.x + 206.0, b.y + 8.0, 170.0, 32.0)]
};

/// What the click or the key does, with the state already free.
enum Then {
    Nothing,
    Ask(StoreRequest),
    Close,
    Menu,
}

impl Internal {
    fn heard(&self) -> Option<Hears> {
        self.st.try_borrow().ok().map(|e| e.heard())
    }
    fn size(&self, k: f32) -> (i32, i32) {
        (((WIDTH + 2.0 * MARGIN) * k).round() as i32, ((HEIGHT + 2.0 * MARGIN) * k).round() as i32)
    }
    /// Only says it's closing: whoever has the window lets go of it.
    fn close(&self) {
        if !self.is_open.replace(false) {
            return;
        }
        unsafe {
            let before = self.before.take();
            if GetForegroundWindow() == self.window && !before.is_invalid() {
                let _ = SetForegroundWindow(before);
            }
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        (self.ask)(StoreRequest::Closed);
    }

    fn activate(&self, s: Spot) {
        let then = {
            let e = &mut *self.st.borrow_mut();
            let b = match s {
                Spot::Cell(i, n) => e.plan.cells.get(i).and_then(|c| c.buttons.get(n)).map(|b| b.1.clone()),
                Spot::Note => e.plan.note.as_ref().map(|n| n.2.clone()),
                Spot::Empty => e.plan.empty.as_ref().and_then(|x| Some(x.1.as_ref()?.1.clone())),
                Spot::Bar(i) => e.at_foot().get(i).cloned(),
                _ => None,
            };
            match (s, b.map(|b| b.does)) {
                (_, Some(Does::Ask(r))) => {
                    let busy = match &r {
                        StoreRequest::Try(id) | StoreRequest::Add(id, _) | StoreRequest::Update(id) => Some(id.clone()),
                        _ => None,
                    };
                    // From here until the answer, a second click asks for nothing.
                    if let Some(c) = busy.and_then(|id| e.view.cards.iter_mut().find(|c| c.info.id == id)) {
                        c.state = CardState::Busy;
                        let gfx = self.gfx.clone();
                        e.settle(&gfx);
                    }
                    if let StoreRequest::SaveLook(..) = r {
                        (e.naming, e.focus) = (None, Spot::Query);
                    }
                    let _ = e.paint(None);
                    Then::Ask(r)
                }
                (Spot::Bar(_), Some(Does::ClearSearch)) => {
                    (e.naming, e.focus) = (None, Spot::Query);
                    let gfx = self.gfx.clone();
                    e.settle(&gfx);
                    let _ = e.paint(None);
                    Then::Nothing
                }
                (_, Some(Does::ClearSearch)) => {
                    e.focus = Spot::Query;
                    e.write(TextEdit::default());
                    Then::Nothing
                }
                (Spot::Form(i, full), _) => {
                    let id = e.plan.cells.get(i).and_then(|c| c.card);
                    match id.and_then(|c| e.view.cards.get_mut(c)) {
                        Some(c) if c.full != full => {
                            c.full = full;
                            let id = c.info.id.clone();
                            let gfx = self.gfx.clone();
                            e.settle(&gfx);
                            let _ = e.paint(None);
                            Then::Ask(StoreRequest::Form(id, full))
                        }
                        _ => Then::Nothing,
                    }
                }
                (Spot::Tab(i), _) => {
                    let _ = e.go_to(TABS[i].0);
                    Then::Nothing
                }
                (Spot::Create, _) => Then::Menu,
                (Spot::Close, _) => Then::Close,
                _ => Then::Nothing,
            }
        };
        match then {
            Then::Nothing => {}
            Then::Close => self.close(),
            Then::Menu => self.create_menu(),
            Then::Ask(r) => self.request(r),
        }
    }
    fn request(&self, r: StoreRequest) {
        // These open a window of Windows. The ones that ask something first say so themselves.
        self.hold(matches!(r, StoreRequest::Export(_) | StoreRequest::Send(_) | StoreRequest::Import | StoreRequest::NewWidget));
        (self.ask)(r);
    }
    /// The store waits behind another window, instead of closing or covering it.
    fn hold(&self, on: bool) {
        if self.holds.replace(on) != on {
            let place = if on { HWND_NOTOPMOST } else { HWND_TOPMOST };
            let _ = unsafe { SetWindowPos(self.window, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
        }
    }

    fn create_menu(&self) {
        #[derive(Clone, Copy)]
        enum Make {
            Look,
            Widget,
            Open,
            Send,
        }
        let (k, is_dark) = {
            let e = self.st.borrow();
            (e.scale, e.p.dark)
        };
        let mut at = POINT { x: ((CREATE.cx() + MARGIN) * k) as i32, y: ((CREATE.y + MARGIN - 4.0) * k) as i32 };
        let _dpi = Dpi::fresh();
        unsafe {
            let _ = ClientToScreen(self.window, &mut at);
        }
        let rows = vec![
            Row::MenuOption(t("Salvar meu visual como tema…").into(), Make::Look),
            Row::MenuOption(t("Novo widget").into(), Make::Widget),
            Row::MenuOption(t("Abrir arquivo…").into(), Make::Open),
            Row::Dash,
            Row::MenuOption(t("Como enviar para a loja").into(), Make::Send),
        ];
        match menu::open(self.window, rows, (at.x, at.y), Side::Bottom, is_dark) {
            Some(Make::Look) => {
                let e = &mut *self.st.borrow_mut();
                (e.naming, e.focus) = (Some(Default::default()), Spot::Field(0));
                e.settle(&self.gfx);
                let _ = e.paint(None);
            }
            Some(Make::Widget) => self.request(StoreRequest::NewWidget),
            Some(Make::Open) => self.request(StoreRequest::Import),
            Some(Make::Send) => self.request(StoreRequest::Send(String::new())),
            None => {}
        }
    }

    fn key(&self, vk: VIRTUAL_KEY) -> bool {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (shift, ctrl) = (down(VK_SHIFT), down(VK_CONTROL));
        let (focus, writing) = {
            let e = self.st.borrow();
            (e.focus, e.field().is_some())
        };
        match vk {
            VK_ESCAPE => {
                let undo = {
                    let e = &mut *self.st.borrow_mut();
                    if e.naming.take().is_some() {
                        e.focus = Spot::Query;
                        e.settle(&self.gfx);
                        let _ = e.paint(None);
                        return true;
                    }
                    if !e.query.text.is_empty() {
                        e.focus = Spot::Query;
                        e.write(TextEdit::default());
                        return true;
                    }
                    e.view.bar.iter().flat_map(|b| &b.buttons).any(|b| b.does == Does::Ask(StoreRequest::Undo))
                };
                if undo {
                    (self.ask)(StoreRequest::Undo);
                } else {
                    self.close();
                }
            }
            VK_TAB if ctrl => {
                let n = TABS.len();
                let i = TABS.iter().position(|x| x.0 == self.st.borrow().tab).unwrap_or(0);
                let _ = self.st.borrow_mut().go_to(TABS[(i + if shift { n - 1 } else { 1 }) % n].0);
            }
            VK_LEFT | VK_RIGHT if writing => self.edit(|b| b.step(vk == VK_RIGHT, ctrl, shift)),
            VK_HOME if writing => self.edit(|b| b.go_to(0, shift)),
            VK_END if writing => self.edit(|b| b.go_to(b.text.len(), shift)),
            VK_DELETE if writing => self.edit(|b| b.erase(true, ctrl)),
            VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let to = match vk {
                    VK_TAB if shift => Step::Back,
                    VK_TAB => Step::Next,
                    VK_LEFT => Step::Left,
                    VK_RIGHT => Step::Right,
                    VK_UP => Step::Up,
                    _ => Step::Down,
                };
                let e = &mut *self.st.borrow_mut();
                let s = step(&e.spots(), focus, to);
                e.focus_on(s);
            }
            VK_PRIOR | VK_NEXT => {
                let e = &mut *self.st.borrow_mut();
                let page = e.list().h - 40.0;
                let y = e.scroll.target() + if vk == VK_NEXT { page } else { -page };
                e.scroll_to(y);
            }
            // In the two fields, Enter goes on to the next and then saves.
            VK_RETURN if focus == Spot::Field(0) => self.st.borrow_mut().focus_on(Spot::Field(1)),
            VK_RETURN if focus == Spot::Field(1) => self.activate(Spot::Bar(1)),
            VK_RETURN | VK_SPACE if !writing => self.activate(focus),
            _ => return false,
        }
        true
    }
    fn edit(&self, f: impl FnOnce(&mut TextEdit) -> bool) {
        // The clipboard may call windows of ours, so nothing is borrowed meanwhile.
        let (text, search) = {
            let e = self.st.borrow();
            (e.field().cloned(), e.focus == Spot::Query)
        };
        let Some(mut b) = text else { return };
        if search {
            b.in_a_search(f);
        } else {
            f(&mut b);
        }
        self.st.borrow_mut().write(b);
    }
    fn write_out(&self, unit: u16) {
        // Windows already translates Ctrl+letter.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const ERASE: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const ERASE_WORD: u16 = 127;
        if self.st.borrow().field().is_none() {
            // Typing always searches; space already acted on the button.
            if unit <= 32 || unit == ERASE_WORD {
                return;
            }
            self.st.borrow_mut().focus = Spot::Query;
        }
        match unit {
            CTRL_A => self.edit(TextEdit::select_all),
            CTRL_Z => self.edit(TextEdit::undo),
            CTRL_C | CTRL_X => self.edit(|b| {
                let s = b.selected().to_string();
                !s.is_empty() && doca_search::copy_out(&s).is_ok() && unit == CTRL_X && b.erase(false, false)
            }),
            CTRL_V => {
                if let Some(s) = doca_search::clip_item() {
                    self.edit(|b| b.paste(s, MAXIMUM));
                }
            }
            ERASE | ERASE_WORD => self.edit(|b| b.erase(false, unit == ERASE_WORD)),
            _ => {
                // Letters outside the basic plane come in two halves.
                let first = self.half.replace(if (0xd800..0xdc00).contains(&unit) { unit } else { 0 });
                let c = char::from_u32(unit.into()).or_else(|| char::decode_utf16([first, unit]).next()?.ok());
                if let Some(c) = c.filter(|c| !c.is_control()) {
                    self.edit(|b| b.insert(c.encode_utf8(&mut [0; 4]), MAXIMUM));
                }
            }
        }
    }

    fn move_by(&self, x: f32, y: f32) {
        {
            let e = &mut *self.st.borrow_mut();
            let (over, cell) = (e.at(x, y), e.cell_at(x, y));
            let _ = e.point_at(over, cell);
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    /// The position in the text nearest to `x`.
    fn cursor_at(&self, s: Spot, x: f32, mark_it: bool) {
        let e = &mut *self.st.borrow_mut();
        let from = match s {
            Spot::Field(i) => FIELDS[i].x + 10.0,
            _ => QUERY.x + 32.0,
        };
        e.focus = s;
        let Some(mut b) = e.field().cloned() else { return };
        let wide = match s {
            Spot::Field(i) => FIELDS[i].w - 20.0,
            _ => QUERY.w - 42.0,
        };
        // The same slide as in `paint_field`.
        let spare = (self.gfx.shared.measure(&b.text[..b.cursor], 13.0, 400, None).0 - wide).max(0.0);
        let n = self.gfx.shared.char_at(&b.text, 13.0, 400, x - from + spare);
        let i = b.text.char_indices().nth(n).map_or(b.text.len(), |(i, _)| i);
        b.go_to(i, mark_it);
        e.write(b);
    }
    fn go_down(&self, x: f32, y: f32) {
        let s = {
            let e = &mut *self.st.borrow_mut();
            e.pressed = e.at(x, y);
            e.ring = false;
            if let Some(s) = e.pressed {
                e.focus = s;
            }
            let _ = e.paint(None);
            e.pressed
        };
        match s {
            Some(s @ (Spot::Query | Spot::Field(_))) => self.cursor_at(s, x, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            Some(_) => _ = unsafe { SetCapture(self.window) },
            // By the title, the window goes with the hand, to see what is behind it.
            None if GRIP.contains(x, y) => unsafe {
                let _ = ReleaseCapture();
                SendMessageW(self.window, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            },
            None => {}
        }
    }
    fn go_up(&self, x: f32, y: f32) {
        let (was, now) = {
            let e = &mut *self.st.borrow_mut();
            (e.pressed.take(), e.at(x, y))
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if let Some(s) = was.filter(|s| now == Some(*s)) {
            self.activate(s);
        }
        if self.is_open.get() {
            self.move_by(x, y);
        }
    }

    /// Something is going on that ends with the window.
    fn is_busy(&self) -> bool {
        let e = self.st.borrow();
        self.holds.get() || e.has_bar() || e.view.cards.iter().any(|c| c.state == CardState::Busy)
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let point = || {
            let k = self.st.borrow().scale;
            (lp.0 as i16 as f32 / k - MARGIN, (lp.0 >> 16) as i16 as f32 / k - MARGIN)
        };
        if !self.is_open.get() {
            return None;
        }
        match m {
            WM_CLOSE => self.close(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                // Trying a theme is looking at the rest of the screen: it only goes away when the person says so.
                if !self.discreet && !self.is_busy() {
                    self.before.take();
                    self.close();
                }
            }
            WM_ACTIVATE => {
                self.hold(false);
                return None;
            }
            // The shadow lets clicks through to what is below.
            WM_NCHITTEST => {
                let k = self.st.borrow().scale;
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.window, &mut r);
                }
                let (x, y) = ((lp.0 as i16 as i32 - r.left) as f32 / k - MARGIN, ((lp.0 >> 16) as i16 as i32 - r.top) as f32 / k - MARGIN);
                let inside = rect(0.0, 0.0, WIDTH, HEIGHT).contains(x, y);
                return Some(LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize }));
            }
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_CHAR => self.write_out(wp.0 as u16),
            WM_MOUSEWHEEL => {
                let e = &mut *self.st.borrow_mut();
                let y = e.scroll.target() - f32::from((wp.0 >> 16) as i16) / WHEEL_DELTA as f32 * NOTCH;
                let _ = e.point_at(None, None);
                e.scroll_to(y);
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                self.move_by(x, y);
            }
            WM_MOUSELEAVE => {
                let e = &mut *self.st.borrow_mut();
                let _ = e.point_at(None, None);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                self.go_down(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.go_up(x, y);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Internal;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

#[cfg(test)]
mod tests {
    //! With a real window and made-up messages, which don't touch the person's pointer.
    use super::*;
    use crate::store_scene::tests::view;
    use doca_types::Appearance;
    use windows::Win32::System::WinRT::*;

    struct Table {
        store: Store,
        said: Rc<RefCell<Vec<StoreRequest>>>,
        _queue: windows::System::DispatcherQueueController,
    }

    fn table(v: StoreView) -> Table {
        std::mem::forget(Dpi::fresh());
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options) }.unwrap();
        let gfx = Gfx::new().unwrap();
        let said = Rc::new(RefCell::new(vec![]));
        let s = said.clone();
        // Far from any monitor.
        let amb = Ambience {
            x: -9000,
            background: 1080,
            width: 1920,
            height: 1080,
            scale: 1.0,
            is_dark: true,
            transparent: false,
            highlight_text: Color::WHITE,
            contrast: None,
            is_calm: true,
            grips: true,
            rises: 0,
            manner: Appearance::default(),
            side: Side::Bottom,
            screen: (-9000, 0, 1920, 1080),
        };
        let store = Store::with(&gfx, amb, Palette::new(true, Color::WHITE, 0.7), 1000, v, true, Rc::new(move |r| s.borrow_mut().push(r))).unwrap();
        Table { store, said, _queue }
    }
    impl Table {
        fn send(&self, m: u32, w: usize, at: (f32, f32)) {
            let k = self.store.d.st.borrow().scale;
            let [x, y] = [at.0, at.1].map(|v| ((v + MARGIN) * k) as isize);
            unsafe { SendMessageW(self.store.d.window, m, Some(WPARAM(w)), Some(LPARAM(x & 0xffff | y << 16))) };
        }
        fn click(&self, at: (f32, f32)) {
            self.send(WM_LBUTTONDOWN, 0, at);
            self.send(WM_LBUTTONUP, 0, at);
        }
        fn escape(&self) {
            unsafe { SendMessageW(self.store.d.window, WM_KEYDOWN, Some(WPARAM(VK_ESCAPE.0 as usize)), None) };
        }
        fn of(&self, s: Spot) -> (f32, f32) {
            let a = self.store.d.st.borrow().spots().into_iter().find(|x| x.0 == s).unwrap().1;
            (a.cx(), a.cy())
        }
        fn said(&self) -> Vec<StoreRequest> {
            self.said.take()
        }
    }
    fn trying() -> StoreView {
        let mut v = view();
        v.cards[0].state = CardState::Trying;
        v.bar = Some(Bar { title: "Tema 0".into(), line: String::new(), buttons: vec![Button::ask("Voltar", StoreRequest::Undo), Button::strong("Manter", StoreRequest::Keep)] });
        v
    }

    #[test]
    #[ignore = "a measure: run in release"]
    fn how_long_a_hover_takes() {
        let mut v = view();
        for c in v.cards.iter_mut().filter(|_| std::env::var_os("BARE").is_none()) {
            let (w, h) = (320u32, 180u32);
            let bgra: Vec<u8> = (0..w * h).flat_map(|i| [i as u8, (i / w) as u8, 90, 255]).collect();
            c.thumb = Some(Arc::new(Image { width: w, height: h, bgra }));
        }
        let t = table(v);
        let time = |what: &str, f: &mut dyn FnMut(usize)| {
            let mut all: Vec<f32> = (0..60)
                .map(|i| {
                    let s = Instant::now();
                    f(i);
                    t.store.d.gfx.offscreen(1, 1, 1.0, |_| {}).unwrap();
                    s.elapsed().as_secs_f32() * 1000.0
                })
                .collect();
            all.sort_by(f32::total_cmp);
            println!("{what}: median {:.1} ms, worst {:.1} ms", all[30], all[59]);
        };
        let (a, b) = (t.of(Spot::Cell(0, 0)), t.of(Spot::Cell(1, 0)));
        time("hover", &mut |i| t.send(WM_MOUSEMOVE, 0, [a, b][i % 2]));
        let turn = |i: usize| ((if (i / 3).is_multiple_of(2) { -120i16 } else { 120 }) as u16 as usize) << 16;
        time("wheel", &mut |i| t.send(WM_MOUSEWHEEL, turn(i), a));
    }

    #[test]
    fn pointing_and_scrolling_repaint_only_the_cards_involved() {
        let mut v = view();
        let more: Vec<_> = (0..12).flat_map(|_| v.cards.clone()).collect();
        v.cards = more;
        let t = table(v);
        let e = &mut *t.store.d.st.borrow_mut();
        assert!(e.furthest() > 2.0 * NOTCH, "{}", e.furthest());
        assert_eq!([e.point_at(None, Some(0)), e.point_at(None, Some(0)), e.point_at(None, Some(1)), e.point_at(None, None)].map(|r| r.unwrap()), [1, 0, 2, 1]);
        let far = |e: &State| e.wears.as_ref().unwrap().cells.iter().filter(|c| c.is_some()).count();
        let all = e.plan.cells.len();
        assert!(far(e) < all, "{all}");
        // Down to the end, each card is painted once; the first ones are let go of on the way.
        let (mut painted, before) = (0, far(e));
        while e.scroll.target() < e.furthest() {
            painted += e.scroll_to(e.scroll.target() + NOTCH);
        }
        assert_eq!(painted, all - before);
        assert!(e.wears.as_ref().unwrap().cells.last().unwrap().is_some());
        assert_eq!(e.scroll_to(e.scroll.target() - NOTCH), 0);
    }

    #[test]
    fn second_click_while_busy_does_nothing() {
        let t = table(view());
        let at = t.of(Spot::Cell(0, 0));
        t.click(at);
        t.click(at);
        assert_eq!(t.said(), [StoreRequest::Try("tema-0".into())]);
        // The answer came, and it failed: now it can be asked again.
        let mut v = view();
        v.cards[0].state = CardState::Failed("x".into());
        t.store.view(v);
        t.click(at);
        assert_eq!(t.said(), [StoreRequest::Try("tema-0".into())]);
    }

    #[test]
    fn a_press_that_ends_somewhere_else_is_not_a_click() {
        let t = table(view());
        t.send(WM_LBUTTONDOWN, 0, t.of(Spot::Cell(0, 0)));
        t.send(WM_LBUTTONUP, 0, t.of(Spot::Cell(1, 0)));
        assert!(t.said().is_empty());
    }

    #[test]
    fn closing_says_it_once_whichever_way() {
        for v in [view(), trying()] {
            let t = table(v);
            unsafe {
                SendMessageW(t.store.d.window, WM_CLOSE, None, None);
                SendMessageW(t.store.d.window, WM_CLOSE, None, None);
            }
            t.store.close();
            assert_eq!(t.said(), [StoreRequest::Closed]);
        }
        let t = table(view());
        t.click(t.of(Spot::Close));
        t.escape();
        assert_eq!(t.said(), [StoreRequest::Closed]);
    }

    #[test]
    fn escape_goes_back_one_step_at_a_time() {
        let t = table(trying());
        t.escape();
        assert_eq!(t.said(), [StoreRequest::Undo]);
        t.store.view(view());
        for c in "mare".encode_utf16() {
            unsafe { SendMessageW(t.store.d.window, WM_CHAR, Some(WPARAM(c.into())), None) };
        }
        assert_eq!(t.store.d.st.borrow().query.text, "mare");
        assert_eq!(t.store.d.st.borrow().plan.cells.len(), 1);
        for c in "🌊".encode_utf16() {
            unsafe { SendMessageW(t.store.d.window, WM_CHAR, Some(WPARAM(c.into())), None) };
        }
        assert_eq!(t.store.d.st.borrow().query.text, "mare🌊");
        t.escape();
        assert!(t.said().is_empty() && t.store.d.st.borrow().query.text.is_empty());
        t.escape();
        assert_eq!(t.said(), [StoreRequest::Closed]);
    }

    #[test]
    fn it_waits_behind_the_window_it_opened() {
        let t = table(view());
        let over = || unsafe { GetWindowLongPtrW(t.store.d.window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 };
        assert!(over() && !t.store.d.is_busy());
        for opens in [&(|| t.store.d.request(StoreRequest::Import)) as &dyn Fn(), &|| t.store.wait()] {
            opens();
            assert!(!over() && t.store.d.is_busy());
            unsafe { SendMessageW(t.store.d.window, WM_ACTIVATE, Some(WPARAM(WA_ACTIVE as usize)), None) };
            assert!(over() && !t.store.d.is_busy());
        }
        t.store.d.request(StoreRequest::Reload);
        assert!(over() && !t.store.d.is_busy());
    }
}
