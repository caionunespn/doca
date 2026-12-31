//! The card of who is weighing on the computer, opened by the bar's usage ring.
use crate::scene::Ambience;
use crate::{painting, Dock, Dpi, Internal as FromDock};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::{t, tf};
use doca_types::{App, DockAction, Load, LoadRequest};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const HOW_MANY_OF: usize = 6;
const WIDTH: f32 = 340.0;
const TOP_Y: f32 = 42.0;
const ROW: f32 = 46.0;
const FOOT: f32 = 42.0;
const HEIGHT: f32 = TOP_Y + ROW * HOW_MANY_OF as f32 + FOOT;
const MARGIN: f32 = 36.0;
const MANAGER_APP: Rect = rect(8.0, HEIGHT - FOOT + 5.0, WIDTH - 16.0, FOOT - 12.0);
const JA: Duration = Duration::ZERO;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    load: Load,
    /// No longer running; the row stays so the others don't move under the pointer.
    left_already: bool,
}

/// Heaviest first. `stopped_one`: with the pointer over it, only the numbers change.
fn joins(before: Vec<Row>, mut fresh_ones: Vec<Load>, stopped_one: bool) -> Vec<Row> {
    if stopped_one && !before.is_empty() {
        return before
            .into_iter()
            .map(|l| match fresh_ones.iter().find(|n| n.id == l.load.id) {
                Some(n) => Row { load: n.clone(), left_already: false },
                None => Row { left_already: true, ..l },
            })
            .collect();
    }
    // An idle gigabyte weighs about as much as three percent of the processor.
    let how_much = |p: &Load| p.processor + p.memory as f32 / (1u64 << 30) as f32 * 0.03;
    fresh_ones.sort_by(|a, b| how_much(b).total_cmp(&how_much(a)));
    fresh_ones.into_iter().take(HOW_MANY_OF).map(|load| Row { load, left_already: false }).collect()
}

fn memory(bytes: u64) -> String {
    let mb = bytes as f64 / (1u64 << 20) as f64;
    if mb < 1000.0 {
        return format!("{mb:.0} MB");
    }
    let s = format!("{:.1} GB", mb / 1024.0);
    if doca_i18n::comma() {
        s.replace('.', ",")
    } else {
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece {
    Row(usize),
    CalmDown(usize),
    Close(usize),
    ManagerApp,
}

pub(crate) struct CardView {
    d: Rc<Internal>,
}

struct Internal {
    gfx: Rc<Gfx>,
    action: Rc<dyn Fn(DockAction)>,
    window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    is_open: Cell<bool>,
    before: Cell<HWND>,
    st: RefCell<Option<State>>,
}

struct State {
    k: f32,
    p: Palette,
    is_dark: bool,
    layer_view: Layer,
    _style_of: GlassStyle,
    _pane: Glass,
    rows: Vec<Row>,
    under_pointer: Option<Piece>,
    hearing_leave: bool,
}

impl CardView {
    fn fresh(gfx: &Rc<Gfx>, action: Rc<dyn Fn(DockAction)>) -> Result<CardView> {
        let _dpi = Dpi::fresh();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaPesos");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class_name, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let assembles = || -> Result<CardView> {
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                Ok(CardView { d: Rc::new(Internal { gfx: gfx.clone(), action, window, root, _target: target, is_open: Cell::new(false), before: Cell::new(HWND::default()), st: RefCell::new(None) }) })
            };
            let c = assembles().inspect_err(|_| {
                let _ = DestroyWindow(window);
            })?;
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&c.d) as isize);
            let d = Rc::downgrade(&c.d);
            doca_access::attach(window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            Ok(c)
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.d.is_open.get()
    }

    /// Above `corner` (right and top of the bar), or below it with `goes_down`, in physical pixels.
    fn open(&self, amb: Ambience, (right_side, border, goes_down): (i32, i32, bool), p: Palette) -> Result<()> {
        let d = &self.d;
        let k = amb.scale;
        let area = (((WIDTH + 2.0 * MARGIN) * k).round(), ((HEIGHT + 2.0 * MARGIN) * k).round());
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let stage = d.gfx.compositor.CreateContainerVisual()?;
        stage.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        stage.SetCenterPoint(Vector3 { X: (MARGIN + WIDTH) * k, Y: if goes_down { MARGIN * k } else { (MARGIN + HEIGHT) * k }, Z: 0.0 })?;
        let style_of = GlassStyle::new(&d.gfx, if amb.transparent { Backdrop::Live } else { Backdrop::Solid }, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&d.gfx, area)?;
        pane.style(&style_of, &p)?;
        pane.show()?;
        pane.move_to(Shape { rect: rect(MARGIN, MARGIN, WIDTH, HEIGHT).scale(k), radius: amb.corner(18.0, 100.0) }, None)?;
        let layer_view = d.gfx.layer()?;
        layer_view.visual.SetOffset(Vector3 { X: (MARGIN * k).round(), Y: (MARGIN * k).round(), Z: 0.0 })?;
        pane.content.Children()?.InsertAtTop(&layer_view.visual)?;
        stage.Children()?.InsertAtTop(&pane.root)?;
        let children = d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&stage)?;
        let e = State { k, p, is_dark: amb.is_dark, layer_view, _style_of: style_of, _pane: pane, rows: vec![], under_pointer: None, hearing_leave: false };
        e.paint(&d.gfx)?;
        d.st.replace(Some(e));

        let _dpi = Dpi::fresh();
        let m = (MARGIN * k).round() as i32;
        let (lw, lh, spacing) = ((WIDTH * k).round() as i32, (HEIGHT * k).round() as i32, (10.0 * k).round() as i32);
        let (tx, ty, tw, th) = amb.screen;
        let x = (right_side - lw).min(tx + tw - lw - 8).max(tx + 8) - m;
        let y = if goes_down { border + spacing } else { border - spacing - lh };
        let y = y.min(ty + th - lh - 8).max(ty + 8) - m;
        d.is_open.set(true);
        unsafe {
            let _ = SetWindowTextW(d.window, &HSTRING::from(t("Quem está pesando")));
            d.before.set(GetForegroundWindow());
            let _ = SetWindowPos(d.window, Some(HWND_TOPMOST), x, y, area.0 as i32, area.1 as i32, SWP_NOOWNERZORDER);
            let _ = ShowWindow(d.window, SW_SHOW);
            let _ = SetForegroundWindow(d.window);
            let _ = SetFocus(Some(d.window));
        }
        if d.is_open.get() {
            let spring = motion.panel();
            let _ = go(&stage, h!("Offset.Y"), Some(if goes_down { -16.0 } else { 16.0 } * k), 0.0, spring, JA);
            let _ = scale(&stage, Some(0.94), 1.0, spring, JA);
            let _ = fade(&stage, Some(0.0), 1.0, motion.popover(), JA);
        }
        Ok(())
    }
}

impl Drop for CardView {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

impl State {
    fn buttons(&self, gfx: &Gfx, i: usize) -> [(Rect, &'static str); 2] {
        let is_calm = self.rows.get(i).is_some_and(|l| l.load.is_calm);
        let (a, f) = (if is_calm { t("Soltar") } else { t("Acalmar") }, t("Fechar"));
        let width_px = |s: &str| gfx.shared.measure(s, 11.5, 500, None).0.ceil() + 18.0;
        let (wa, wf) = (width_px(a), width_px(f));
        let y = TOP_Y + ROW * i as f32 + (ROW - 26.0) / 2.0;
        let xf = WIDTH - 16.0 - wf;
        [(rect(xf - 6.0 - wa, y, wa, 26.0), a), (rect(xf, y, wf, 26.0), f)]
    }

    fn stirs(&self, i: usize) -> bool {
        self.rows.get(i).is_some_and(|l| !l.left_already && !l.load.of_windows_ui)
    }

    fn at_place(&self, gfx: &Gfx, x: f32, y: f32) -> Option<Piece> {
        if MANAGER_APP.contains(x, y) {
            return Some(Piece::ManagerApp);
        }
        let i = ((y - TOP_Y) / ROW).floor();
        if !(0.0..self.rows.len() as f32).contains(&i) || !(8.0..WIDTH - 8.0).contains(&x) {
            return None;
        }
        let i = i as usize;
        if self.stirs(i) {
            let [a, f] = self.buttons(gfx, i);
            if a.0.contains(x, y) {
                return Some(Piece::CalmDown(i));
            }
            if f.0.contains(x, y) {
                return Some(Piece::Close(i));
            }
        }
        Some(Piece::Row(i))
    }

    fn paint(&self, gfx: &Gfx) -> Result<()> {
        let p = self.p;
        let style_of = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        self.layer_view.paint(WIDTH, HEIGHT, self.k, |q: &mut Painter| {
            q.icon('\u{E9D9}', rect(14.0, 11.0, 20.0, 20.0), 14.0, p.text);
            q.text(t("Quem está pesando"), rect(40.0, 11.0, WIDTH - 56.0, 20.0), style_of(13.0, 600, Align::Left, p.text));
            if self.rows.is_empty() {
                q.text(t("Medindo…"), rect(0.0, TOP_Y, WIDTH, ROW * HOW_MANY_OF as f32), style_of(12.5, 400, Align::Center, p.dim));
            }
            for (i, l) in self.rows.iter().enumerate() {
                let a = rect(8.0, TOP_Y + ROW * i as f32, WIDTH - 16.0, ROW);
                let over = matches!(self.under_pointer, Some(Piece::Row(n) | Piece::CalmDown(n) | Piece::Close(n)) if n == i);
                if over {
                    q.fill(a.inset(0.0, 1.0), 10.0, p.text.alpha(0.07));
                }
                let strong = if l.left_already { p.faint } else { p.text };
                let app = App { id: l.load.id.clone(), name: l.load.name.clone(), exe: None };
                q.inner(rect(a.x + 9.0, a.cy() - 13.0, 26.0, 26.0), |q| painting::icon(q, &app, l.load.icon.as_deref(), self.is_dark));
                let buttons = (over && self.stirs(i)).then(|| self.buttons(gfx, i));
                let end = buttons.map_or(WIDTH - 72.0, |b| b[0].0.x - 8.0);
                let x = a.x + 45.0;
                q.text(&l.load.name, rect(x, a.y + 6.0, end - x, 18.0), style_of(13.0, 500, Align::Left, strong));
                let bottom_side = match l {
                    Row { left_already: true, .. } => t("Fechado").to_string(),
                    Row { load: Load { is_calm: true, memory: m, .. }, .. } => format!("{} · {}", memory(*m), t("Acalmado")),
                    l => memory(l.load.memory),
                };
                q.text(&bottom_side, rect(x, a.y + 23.0, end - x, 16.0), style_of(11.0, 400, Align::Left, if l.load.is_calm && !l.left_already { p.good } else { p.dim }));
                let Some(buttons) = buttons else {
                    if !l.left_already {
                        q.text(&format!("{:.0}%", l.load.processor * 100.0), rect(WIDTH - 72.0, a.y, 54.0, a.h), style_of(13.0, 600, Align::Right, p.text));
                    }
                    continue;
                };
                for (n, (r, text)) in buttons.into_iter().enumerate() {
                    let no = self.under_pointer == Some(if n == 0 { Piece::CalmDown(i) } else { Piece::Close(i) });
                    q.fill(r, 8.0, if no && n == 1 { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { p.text.alpha(if no { 0.20 } else { 0.10 }) });
                    q.text(text, r, style_of(11.5, 500, Align::Center, if no && n == 1 { Color::WHITE } else { p.text }));
                }
            }
            if self.under_pointer == Some(Piece::ManagerApp) {
                q.fill(MANAGER_APP, 9.0, p.text.alpha(0.07));
            }
            q.text(t("Gerenciador de Tarefas"), MANAGER_APP.inset(12.0, 0.0), style_of(12.0, 500, Align::Left, p.dim));
            q.icon('\u{E76C}', rect(MANAGER_APP.right() - 26.0, MANAGER_APP.y, 16.0, MANAGER_APP.h), 9.0, p.dim);
        })
    }
}

impl Internal {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let e = self.st.try_borrow().ok()?;
        let e = e.as_ref()?;
        let mut parts = vec![Part::new(Heard::Button, t("Gerenciador de Tarefas"), MANAGER_APP)];
        // What the arrows chose.
        let mut focus = (e.under_pointer == Some(Piece::ManagerApp)).then_some(0);
        for (i, l) in e.rows.iter().enumerate() {
            let l = &l.load;
            let first = parts.len();
            focus = focus.or(match e.under_pointer {
                Some(Piece::Row(r)) if r == i => Some(first),
                Some(Piece::CalmDown(r)) if r == i && e.stirs(i) => Some(first + 1),
                Some(Piece::Close(r)) if r == i && e.stirs(i) => Some(first + 2),
                _ => None,
            });
            let use_of = tf("Processador {}%, memória {}", &[&(l.processor * 100.0).round(), &format!("{} MB", l.memory >> 20)]);
            parts.push(Part::new(Heard::Text, format!("{}. {use_of}", l.name), rect(8.0, TOP_Y + ROW * i as f32, WIDTH - 16.0, ROW)));
            if e.stirs(i) {
                parts.extend(e.buttons(&self.gfx, i).map(|(r, name)| Part::new(Heard::Button, format!("{name}: {}", l.name), r)));
            }
        }
        parts.iter_mut().for_each(|p| p.area = p.area.offset(MARGIN, MARGIN).scale(e.k));
        Some(Hears { title: t("Quem está pesando").into(), parts, focus })
    }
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
        let _ = self.root.Children().and_then(|f| f.RemoveAll());
        self.st.take();
        (self.action)(DockAction::Loads(LoadRequest::DidClose));
        self.gfx.trim();
    }

    fn shows(&self, fresh_ones: Vec<Load>) {
        if let Some(e) = self.st.borrow_mut().as_mut() {
            let stopped_one = e.under_pointer.is_some_and(|s| s != Piece::ManagerApp);
            e.rows = joins(std::mem::take(&mut e.rows), fresh_ones, stopped_one);
            let _ = e.paint(&self.gfx);
        }
    }

    fn point_at(&self, fresh: impl FnOnce(&State) -> Option<Piece>) {
        if let Some(e) = self.st.borrow_mut().as_mut() {
            let under_pointer = fresh(e);
            if std::mem::replace(&mut e.under_pointer, under_pointer) != under_pointer {
                let _ = e.paint(&self.gfx);
            }
        }
    }

    /// With the keyboard: through the rows and, within them, the buttons.
    fn walks(&self, key: VIRTUAL_KEY) {
        self.point_at(|e| {
            let n = e.rows.len();
            let row = |i: usize| if e.stirs(i) { Piece::CalmDown(i) } else { Piece::Row(i) };
            let i = match e.under_pointer {
                Some(Piece::Row(i) | Piece::CalmDown(i) | Piece::Close(i)) => Some(i),
                _ => None,
            };
            match (key, i) {
                (VK_DOWN, None) if n > 0 && e.under_pointer.is_none() => Some(row(0)),
                (VK_DOWN, Some(i)) if i + 1 < n => Some(row(i + 1)),
                (VK_DOWN, _) => Some(Piece::ManagerApp),
                (VK_UP, None) if n > 0 => Some(row(n - 1)),
                (VK_UP, Some(i)) if i > 0 => Some(row(i - 1)),
                (VK_RIGHT, Some(i)) if e.stirs(i) => Some(Piece::Close(i)),
                (VK_LEFT, Some(i)) if e.stirs(i) => Some(Piece::CalmDown(i)),
                _ => e.under_pointer,
            }
        });
    }

    fn chooses(&self) {
        let request = {
            let e = self.st.borrow();
            let Some(e) = e.as_ref() else { return };
            match e.under_pointer {
                // What exited may have come back with another process.
                Some(Piece::CalmDown(i) | Piece::Close(i)) if !e.stirs(i) => return,
                Some(Piece::CalmDown(i)) => e.rows.get(i).map(|l| LoadRequest::CalmDown(l.load.id.clone(), !l.load.is_calm)),
                Some(Piece::Close(i)) => e.rows.get(i).map(|l| LoadRequest::Close(l.load.id.clone())),
                Some(Piece::ManagerApp) => None,
                _ => return,
            }
        };
        match request {
            Some(p) => (self.action)(DockAction::Loads(p)),
            None => {
                self.close();
                (self.action)(DockAction::OpenTaskManager);
            }
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let point = || {
            let k = self.st.borrow().as_ref().map_or(1.0, |e| e.k);
            ((lp.0 & 0xffff) as i16 as f32 / k - MARGIN, (lp.0 >> 16 & 0xffff) as i16 as f32 / k - MARGIN)
        };
        match m {
            WM_CLOSE => self.close(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.before.take();
                self.close();
            }
            _ if !self.is_open.get() => return None,
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => self.close(),
                VK_RETURN | VK_SPACE => self.chooses(),
                v @ (VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) => self.walks(v),
                _ => return None,
            },
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let gfx = self.gfx.clone();
                self.point_at(|e| e.at_place(&gfx, x, y));
                if let Some(e) = self.st.borrow_mut().as_mut() {
                    if !std::mem::replace(&mut e.hearing_leave, true) {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                        let _ = unsafe { TrackMouseEvent(&mut t) };
                    }
                }
            }
            WM_MOUSELEAVE => {
                self.point_at(|_| None);
                if let Some(e) = self.st.borrow_mut().as_mut() {
                    e.hearing_leave = false;
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                if !rect(0.0, 0.0, WIDTH, HEIGHT).contains(x, y) {
                    self.close();
                }
            }
            WM_LBUTTONUP => self.chooses(),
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

impl Dock {
    /// A new reading of the programs; only matters with the card open.
    pub fn loads(&self, loads: &[Load]) {
        if let Some(b) = &*self.bar.borrow() {
            b.loads(loads);
        }
        if let Some(c) = self.d.loads.borrow().as_ref().filter(|c| c.is_open()) {
            c.d.shows(loads.to_vec());
        }
    }
    /// Only for the example.
    #[doc(hidden)]
    pub fn open_loads(&self) {
        self.d.toggle_loads();
    }
}

impl FromDock {
    pub(crate) fn toggle_loads(&self) {
        if self.loads.borrow().is_none() {
            *self.loads.borrow_mut() = CardView::fresh(&self.gfx, self.action.clone()).ok();
        }
        let corner = self.corner(WIDTH);
        let (amb, p) = self.for_small_window();
        if let Some(c) = self.loads.borrow().as_ref() {
            if c.is_open() {
                return c.d.close();
            }
            if c.open(amb, corner, p).is_ok() {
                (self.action)(DockAction::Loads(LoadRequest::DidOpen));
            }
        }
        self.place_it(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(id: &str, processor: f32, gb: u64) -> Load {
        Load { id: id.into(), processor, memory: gb << 30, ..Default::default() }
    }
    fn names(v: &[Row]) -> Vec<(&str, bool)> {
        v.iter().map(|l| (l.load.id.as_str(), l.left_already)).collect()
    }

    #[test]
    fn the_heaviest_and_still_under_the_pointer() {
        let v = joins(vec![], vec![load("a", 0.01, 0), load("b", 0.3, 0), load("c", 0.0, 4)], false);
        assert_eq!(names(&v), [("b", false), ("c", false), ("a", false)]);
        let v = joins(v, vec![load("a", 0.9, 0), load("c", 0.0, 4), load("d", 1.0, 0)], true);
        assert_eq!(names(&v), [("b", true), ("c", false), ("a", false)]);
        assert_eq!(v[2].load.processor, 0.9);
        assert_eq!(joins(vec![], (0..9).map(|i| load(&i.to_string(), 0.1, 0)).collect(), true).len(), HOW_MANY_OF);
    }

    #[test]
    fn short_memory() {
        assert_eq!([300 << 20, 1 << 30, 5 << 29].map(memory), ["300 MB", "1,0 GB", "2,5 GB"]);
    }
}
