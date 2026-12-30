//! A small live window on top of everything: the one that stays in the screen corner and the one that follows the
//! pointer while dragging a preview out. Two windows, like the dock: the one that shows has the shadow around it and
//! the one that takes the pointer doesn't.
use crate::preview::Spot;
use crate::scene::Ambience;
use crate::{default_one, window, Dock, Dpi, Internal, Target};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use doca_types::{DockAction, Window};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle, Thumbs};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::Vector3;

const MARGIN: f32 = 36.0;
const BORDER: f32 = 7.0;
const TITLE: f32 = 30.0;
const CLOSE_BOX: f32 = 22.0;
/// The width the thumbnail starts with, the smallest and the largest.
const WIDTH: f32 = 340.0;
const SMALLER: f32 = 170.0;
const LARGER: f32 = 1100.0;
/// For a tall window, it's the initial height that is capped.
const HEIGHT: f32 = 380.0;
/// How much of each corner is used for resizing.
const TIP: f32 = 16.0;
const GAP: f32 = 12.0;
const CHECK: usize = 1;

/// The card and the thumbnail inside it, from the thumbnail's width.
fn metrics(width_px: f32, prop: f32) -> ((f32, f32), Rect) {
    let photo = rect(BORDER, TITLE, width_px, width_px * prop);
    ((width_px + 2.0 * BORDER, TITLE + photo.h + BORDER), photo)
}

/// The free corner closest to the right and bottom of the area: moves up and, when out of room, goes left.
fn free(area: Rect, (w, h): (f32, f32), gap: f32, taken: &[Rect]) -> (f32, f32) {
    let de = (area.right() - w - gap, area.bottom() - h - gap);
    let beats = |x: f32, y: f32| taken.iter().find(|o| x < o.right() && o.x < x + w && y < o.bottom() && o.y < y + h);
    let (mut x, mut y) = de;
    while let Some(o) = beats(x, y) {
        y = o.y - h - gap;
        if y < area.y {
            (x, y) = (x - w - gap, de.1);
        }
        if x < area.x {
            return de;
        }
    }
    (x, y)
}

/// How much the thumbnail grows as the hand moves `(dx, dy)` from a corner that grows toward `way`.
fn grows((dx, dy): (f32, f32), way: (f32, f32), prop: f32) -> f32 {
    let (a, b) = (dx * way.0, dy * way.1 / prop);
    if a.abs() > b.abs() {
        a
    } else {
        b
    }
}

/// The window that only shows.
struct View {
    h: HWND,
    gfx: Rc<Gfx>,
    k: f32,
    p: Palette,
    radius: f32,
    pane: Glass,
    layer_view: Layer,
    image: Thumbs,
    _style_of: GlassStyle,
    _target: DesktopWindowTarget,
}

impl View {
    fn new_one(gfx: &Rc<Gfx>, amb: Ambience, p: Palette) -> Result<View> {
        let _dpi = Dpi::fresh();
        unsafe {
            // With the name of the Windows taskbar preview, Chrome and its relatives keep drawing the window that is
            // covered; with any other, their thumbnail would freeze.
            let h = window(w!("TaskListThumbnailWnd"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let assembles = || -> Result<View> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                // Below: the window's top layer belongs to the thumbnail.
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let k = amb.scale;
                let root: ContainerVisual = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let style_of = GlassStyle::new(gfx, if amb.transparent { Backdrop::Live } else { Backdrop::Solid }, k, if amb.is_dark { 0.85 } else { 0.5 })?;
                let pane = Glass::new(gfx, (1.0, 1.0))?;
                pane.style(&style_of, &p)?;
                let layer_view = gfx.layer()?;
                let m = (MARGIN * k).round();
                layer_view.visual.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
                pane.content.Children()?.InsertAtTop(&layer_view.visual)?;
                root.Children()?.InsertAtTop(&pane.root)?;
                pane.show()?;
                Ok(View { h, gfx: gfx.clone(), k, p, radius: amb.corner(14.0, 100.0), pane, layer_view, image: Thumbs::new(h.0 as isize), _style_of: style_of, _target: target })
            };
            assembles().inspect_err(|_| {
                let _ = DestroyWindow(h);
            })
        }
    }

    /// The card size in pixels.
    fn size(&self, width_px: f32, prop: f32) -> (i32, i32) {
        let (w, h) = metrics(width_px, prop).0;
        ((w * self.k).round() as i32, (h * self.k).round() as i32)
    }

    /// With `None` in place of the window, says it is minimized.
    fn paints(&mut self, who: Option<Window>, title: &str, width_px: f32, prop: f32, on_close: bool) -> Result<()> {
        let (k, p) = (self.k, self.p);
        let ((w, h), photo) = metrics(width_px, prop);
        self.layer_view.paint(w, h, k, |q| {
            q.text(title, rect(BORDER + 6.0, 0.0, w - 2.0 * BORDER - CLOSE_BOX - 12.0, TITLE), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: p.text, wrap: false });
            let x = close_box(w);
            q.circle(x.cx(), x.cy(), CLOSE_BOX / 2.0 - 1.0, if on_close { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { p.text.alpha(0.12) });
            q.icon('\u{E711}', x, 8.5, if on_close { Color::WHITE } else { p.text });
            if who.is_none() {
                q.fill(photo, 8.0, p.text.alpha(0.07));
                q.text(t("Minimizada. Clique para abrir"), photo.inset(10.0, 0.0), TextStyle { size: 12.5, weight: 400, align: Align::Center, color: p.dim, wrap: false });
            }
        })?;
        let m = (MARGIN * k).round();
        let (cw, ch) = self.size(width_px, prop);
        self.pane.resize_overlay(cw as f32 + 2.0 * m, ch as f32 + 2.0 * m)?;
        self.pane.move_to(Shape { rect: rect(m, m, cw as f32, ch as f32), radius: self.radius }, None)?;
        let placement = photo.scale(k).offset(m, m);
        match who {
            None => self.image.clear(),
            // Restarting on every pointer step would make the thumbnail flicker.
            Some(_) if self.image.any() && self.image.healthy() => self.image.stretch(placement, 8.0 * k),
            Some(j) => {
                // Without a picture, the last try failed: asking for the same again would do nothing.
                self.image.clear();
                self.image.show(&[(j, placement)], 8.0 * k);
            }
        }
        Ok(())
    }

    fn put(&self, (x, y): (i32, i32), (w, h): (i32, i32)) {
        let _dpi = Dpi::fresh();
        let m = (MARGIN * self.k).round() as i32;
        unsafe {
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), x - m, y - m, w + 2 * m, h + 2 * m, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.image.clear();
        unsafe {
            let _ = DestroyWindow(self.h);
        }
        self.gfx.trim();
    }
}

fn close_box(w: f32) -> Rect {
    rect(w - BORDER - CLOSE_BOX, (TITLE - CLOSE_BOX) / 2.0, CLOSE_BOX, CLOSE_BOX)
}

/// Height over width.
fn aspect((w, h): (f32, f32)) -> f32 {
    (h / w).clamp(0.1, 4.0)
}

/// The width the thumbnail starts with, without the card going past `high`.
fn from_start(prop: f32, high: f32) -> f32 {
    WIDTH.min(HEIGHT / prop).max(SMALLER).min(((high - TITLE - BORDER) / prop).max(CLOSE_BOX * 2.0))
}

fn title(j: Window) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(j as _), &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

pub struct Floater {
    d: Rc<Inside>,
}

struct Inside {
    action: Rc<dyn Fn(DockAction)>,
    window: Window,
    input_window: HWND,
    st: RefCell<State>,
}

#[derive(Clone, Copy, PartialEq)]
enum Piece {
    CloseBox,
    /// A corner, and where it grows toward.
    Tip(f32, f32),
    Rest,
}

struct Hand {
    piece: Piece,
    /// Where it started, on screen, with the position and width at the time.
    de: (i32, i32),
    corner: (i32, i32),
    width_px: f32,
    has_moved: bool,
}

struct State {
    view: View,
    title: String,
    /// The last known one, so the card doesn't change shape on minimize.
    prop: f32,
    /// The real window size; `None` if it is minimized or has no thumbnail.
    source: Option<(f32, f32)>,
    width_px: f32,
    corner: (i32, i32),
    on_close: bool,
    hand: Option<Hand>,
    hearing_leave: bool,
}

impl State {
    fn paints(&mut self, j: Window) {
        let _ = self.view.paints(self.source.map(|_| j), &self.title, self.width_px, self.prop, self.on_close);
    }
}

impl Floater {
    fn new_one(gfx: &Rc<Gfx>, action: Rc<dyn Fn(DockAction)>, j: Window, amb: Ambience, p: Palette, area: Rect, taken: &[Rect]) -> Result<Floater> {
        let view = View::new_one(gfx, amb, p)?;
        let source = crate::size(view.h, j);
        let prop = source.map_or(0.6, aspect);
        let width_px = from_start(prop, area.h / view.k - 2.0 * GAP);
        let (w, h) = view.size(width_px, prop);
        let (x, y) = free(area, (w as f32, h as f32), (GAP * view.k).round(), taken);
        let _dpi = Dpi::fresh();
        let input_window = window(w!("DocaFlutuante"), Some(receives), WINDOW_EX_STYLE(0))?;
        let mut st = State { view, title: title(j), prop, source, width_px, corner: (x as i32, y as i32), on_close: false, hand: None, hearing_leave: false };
        st.paints(j);
        let f = Floater { d: Rc::new(Inside { action, window: j, input_window, st: RefCell::new(st) }) };
        unsafe {
            SetWindowLongPtrW(input_window, GWLP_USERDATA, Rc::as_ptr(&f.d) as isize);
            let d = Rc::downgrade(&f.d);
            doca_access::attach(input_window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            SetTimer(Some(input_window), CHECK, 400, None);
        }
        f.d.situate();
        Ok(f)
    }

    pub fn window(&self) -> Window {
        self.d.window
    }
    /// Its position on screen, in physical pixels.
    pub fn placement(&self) -> Rect {
        let e = self.d.st.borrow();
        let (w, h) = e.view.size(e.width_px, e.prop);
        rect(e.corner.0 as f32, e.corner.1 as f32, w as f32, h as f32)
    }
    /// Moves back inside the screen, if the monitor it was on is gone.
    pub fn settle_in(&self) {
        self.d.pull_inside();
    }
    /// Only for the example: the one that takes the pointer.
    #[doc(hidden)]
    pub fn input_window(&self) -> isize {
        self.d.input_window.0 as isize
    }
}

impl Drop for Floater {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.input_window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.input_window);
        }
    }
}

impl Inside {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let e = self.st.try_borrow().ok()?;
        let (w, h) = metrics(e.width_px, e.prop).0;
        let k = e.view.k;
        let title = if e.title.is_empty() { t("Sem título") } else { &e.title };
        let parts = vec![Part::new(Heard::Button, title, rect(0.0, 0.0, w, h).scale(k)), Part::new(Heard::Button, t("Fechar"), close_box(w).scale(k))];
        Some(Hears { title: title.into(), parts, focus: None })
    }
    fn situate(&self) {
        let _dpi = Dpi::fresh();
        let e = self.st.borrow();
        let ((x, y), (w, h)) = (e.corner, e.view.size(e.width_px, e.prop));
        e.view.put(e.corner, (w, h));
        unsafe {
            let _ = SetWindowPos(self.input_window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
    }

    fn pull_inside(&self) {
        let _dpi = Dpi::fresh();
        {
            let e = &mut *self.st.borrow_mut();
            let (w, h) = e.view.size(e.width_px, e.prop);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let middle = POINT { x: e.corner.0 + w / 2, y: e.corner.1 + h / 2 };
            if !unsafe { GetMonitorInfoW(MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST), &mut i) }.as_bool() {
                return;
            }
            let a = i.rcMonitor;
            e.corner = (e.corner.0.min(a.right - w).max(a.left), e.corner.1.min(a.bottom - h).max(a.top));
        }
        self.situate();
    }

    /// The window may have closed, changed size or title, or been minimized.
    fn check(&self) {
        if !unsafe { IsWindow(Some(HWND(self.window as _))) }.as_bool() {
            return (self.action)(DockAction::StopFloating(self.window));
        }
        let changed = {
            let e = &mut *self.st.borrow_mut();
            if e.hand.is_some() {
                return;
            }
            let (source, title) = (crate::size(e.view.h, self.window), title(self.window));
            let changed = e.source != source;
            if !changed && e.title == title {
                return;
            }
            (e.source, e.prop, e.title) = (source, source.map_or(e.prop, aspect), title);
            if changed {
                // At a different size, the thumbnail restarts.
                e.view.image.clear();
            }
            e.paints(self.window);
            changed
        };
        if changed {
            self.pull_inside();
        }
    }

    fn at_place(&self, x: f32, y: f32) -> Piece {
        let e = self.st.borrow();
        let (w, h) = metrics(e.width_px, e.prop).0;
        if close_box(w).contains(x, y) {
            return Piece::CloseBox;
        }
        let tip = |v: f32, until: f32| if v < TIP { -1.0 } else { f32::from(v > until - TIP) };
        match (tip(x, w), tip(y, h)) {
            (a, b) if a != 0.0 && b != 0.0 => Piece::Tip(a, b),
            _ => Piece::Rest,
        }
    }

    fn pointer_moves(&self, x: f32, y: f32) {
        let _dpi = Dpi::fresh();
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let on_close = self.at_place(x, y) == Piece::CloseBox;
        {
            let e = &mut *self.st.borrow_mut();
            if !std::mem::replace(&mut e.hearing_leave, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input_window, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            let Some(m) = &mut e.hand else {
                if std::mem::replace(&mut e.on_close, on_close) != on_close {
                    e.paints(self.window);
                }
                return;
            };
            let has_moved = (p.x - m.de.0, p.y - m.de.1);
            m.has_moved |= f64::from(has_moved.0).hypot(f64::from(has_moved.1)) > f64::from(5.0 * e.view.k);
            if !m.has_moved || m.piece == Piece::CloseBox {
                return;
            }
            if let Piece::Tip(sx, sy) = m.piece {
                let k = e.view.k;
                let was = e.view.size(m.width_px, e.prop);
                e.width_px = (m.width_px + grows((has_moved.0 as f32 / k, has_moved.1 as f32 / k), (sx, sy), e.prop)).clamp(SMALLER, LARGER);
                let (w, h) = e.view.size(e.width_px, e.prop);
                // The opposite corner stays put.
                e.corner = (if sx < 0.0 { m.corner.0 + was.0 - w } else { m.corner.0 }, if sy < 0.0 { m.corner.1 + was.1 - h } else { m.corner.1 });
                e.paints(self.window);
            } else {
                e.corner = (m.corner.0 + has_moved.0, m.corner.1 + has_moved.1);
            }
        }
        self.situate();
    }

    fn press_down(&self, x: f32, y: f32) {
        let _dpi = Dpi::fresh();
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let piece = self.at_place(x, y);
        let e = &mut *self.st.borrow_mut();
        e.hand = Some(Hand { piece, de: (p.x, p.y), corner: e.corner, width_px: e.width_px, has_moved: false });
        unsafe { SetCapture(self.input_window) };
    }

    fn lets_go(&self, x: f32, y: f32) {
        let hand = self.st.borrow_mut().hand.take();
        let _ = unsafe { ReleaseCapture() };
        let j = self.window;
        match hand {
            Some(Hand { piece: Piece::CloseBox, .. }) if self.at_place(x, y) == Piece::CloseBox => (self.action)(DockAction::StopFloating(j)),
            Some(Hand { piece: Piece::CloseBox, .. }) | None => {}
            Some(m) if m.has_moved => {
                if let Piece::Tip(..) = m.piece {
                    let e = &mut *self.st.borrow_mut();
                    e.view.image.sharpen(8.0 * e.view.k);
                }
                self.pull_inside()
            }
            Some(_) => {
                (self.action)(DockAction::StopFloating(j));
                (self.action)(DockAction::SwitchTo(j));
            }
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let k = self.st.try_borrow().ok()?.view.k;
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32 / k, (lp.0 >> 16 & 0xffff) as i16 as f32 / k);
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_SETCURSOR => {
                let _dpi = Dpi::fresh();
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p).map(|()| ScreenToClient(self.input_window, &mut p)) };
                let which = match self.at_place(p.x as f32 / k, p.y as f32 / k) {
                    Piece::Tip(a, b) if a == b => IDC_SIZENWSE,
                    Piece::Tip(..) => IDC_SIZENESW,
                    _ => IDC_ARROW,
                };
                let _ = unsafe { LoadCursorW(None, which).map(|c| SetCursor(Some(c))) };
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => self.pointer_moves(x, y),
            WM_LBUTTONDOWN => self.press_down(x, y),
            WM_LBUTTONUP => self.lets_go(x, y),
            WM_CAPTURECHANGED => self.st.borrow_mut().hand = None,
            WM_MOUSELEAVE => {
                let e = &mut *self.st.borrow_mut();
                e.hearing_leave = false;
                if std::mem::take(&mut e.on_close) {
                    e.paints(self.window);
                }
            }
            WM_TIMER if wp.0 == CHECK => self.check(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

/// The thumbnail in hand.
pub(crate) struct Carried {
    window: Window,
    view: View,
    size: (i32, i32),
}

impl Carried {
    fn follows(&self) {
        let _dpi = Dpi::fresh();
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_ok() {
            let (w, h) = self.size;
            self.view.put((p.x - w / 2, p.y - h / 2), self.size);
        }
    }
}

impl Dock {
    /// Puts the live window in the screen corner, outside the spots already `taken` by others.
    pub fn float_window(&self, j: Window, taken: &[Rect]) -> Option<Floater> {
        let d = &self.d;
        let (amb, p) = d.for_small_window();
        let (x, y, w, h) = amb.screen;
        let background = self.top_y().min(y + h);
        let area = rect(x as f32, y as f32, w as f32, (background - y) as f32);
        Floater::new_one(&d.gfx, d.action.clone(), j, amb, p, area, taken).ok()
    }
}

impl Internal {
    /// Moves the window of the thumbnail being held; `false` if none is in hand.
    pub(crate) fn carries(&self, x: f32, y: f32) -> bool {
        if let Some(l) = self.carried.borrow().as_ref() {
            l.follows();
            return true;
        }
        let j = {
            let e = &mut *self.st.borrow_mut();
            let Some((Target::Thumbnail(j, Spot::Window), (x0, y0), WM_LBUTTONDOWN)) = e.pressed else { return false };
            if (x - x0).hypot(y - y0) <= 6.0 * e.scene.amb.scale {
                return false;
            }
            let _ = e.press_down(&Target::Thumbnail(j, Spot::Window), false);
            let _ = e.close_preview();
            let _ = e.point_at(None, 0.0);
            j
        };
        self.peek_at(None);
        self.region();
        let (amb, p) = self.for_small_window();
        let carried = View::new_one(&self.gfx, amb, p).and_then(|mut view| {
            let prop = crate::size(view.h, j).map(aspect);
            let (width_px, title) = ((240.0f32).min(200.0 / prop.unwrap_or(0.6)), title(j));
            view.paints(prop.map(|_| j), &title, width_px, prop.unwrap_or(0.6), false)?;
            let size = view.size(width_px, prop.unwrap_or(0.6));
            Ok(Carried { window: j, view, size })
        });
        if let Ok(l) = carried {
            l.follows();
            self.carried.replace(Some(l));
        }
        true
    }

    /// Drops the window where the pointer is; over the dock, gives up.
    pub(crate) fn delivers(&self, x: f32, y: f32) {
        let _dpi = Dpi::fresh();
        let j = self.carried.borrow().as_ref().map(|l| l.window);
        let on_dock = self.st.borrow().target_at(x, y).is_some();
        let mut p = POINT::default();
        let knows = unsafe { GetCursorPos(&mut p) }.is_ok();
        self.let_go();
        if let Some(j) = j.filter(|_| knows && !on_dock) {
            (self.action)(DockAction::CarryWindow(j, p.x, p.y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_born_whole_on_screen() {
        assert_eq!(from_start(0.6, 1000.0), WIDTH);
        for (prop, high) in [(4.0, 640.0), (4.0, 300.0), (1.5, 400.0)] {
            assert!(metrics(from_start(prop, high), prop).0 .1 <= high, "{prop} at {high}");
        }
    }

    #[test]
    fn stacks_without_covering() {
        let area = rect(0.0, 0.0, 1000.0, 500.0);
        let one = free(area, (200.0, 200.0), 10.0, &[]);
        assert_eq!(one, (790.0, 290.0));
        let r1 = rect(one.0, one.1, 200.0, 200.0);
        let two = free(area, (200.0, 200.0), 10.0, &[r1]);
        assert_eq!(two, (790.0, 80.0));
        let r2 = rect(two.0, two.1, 200.0, 200.0);
        assert_eq!(free(area, (200.0, 200.0), 10.0, &[r1, r2]), (580.0, 290.0));
        // With no free spot, right in the corner.
        assert_eq!(free(area, (200.0, 200.0), 10.0, &[area]), (790.0, 290.0));
    }

    #[test]
    fn grows_outward() {
        assert_eq!(grows((30.0, 2.0), (1.0, 1.0), 0.5), 30.0);
        assert_eq!(grows((-30.0, 2.0), (-1.0, 1.0), 0.5), 30.0);
        assert_eq!(grows((1.0, -20.0), (1.0, -1.0), 0.5), 40.0);
    }
}
