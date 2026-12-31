//! Little glass box to type a timer with any duration or the name of a space.
use crate::scene::Ambience;
use crate::Dpi;
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use doca_types::{format_time, read_time, App, DockAction, SpaceRequest, TimerRequest};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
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
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

pub const WIDTH: f32 = 252.0;
pub const HEIGHT: f32 = 90.0;
const MARGIN: f32 = 36.0;
const FIELD: Rect = rect(12.0, 42.0, WIDTH - 24.0, 36.0);
const BUTTON: Rect = rect(WIDTH - 44.0, 46.0, 28.0, 28.0);
const JA: Duration = Duration::ZERO;

pub struct AskTime {
    d: Rc<Internal>,
}

struct Internal {
    gfx: Rc<Gfx>,
    on_request: Rc<dyn Fn(DockAction)>,
    window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    is_open: Cell<bool>,
    before: Cell<HWND>,
    /// The first half of an emoji, which arrives in two messages.
    half: Cell<u16>,
    st: RefCell<State>,
}

struct State {
    scale: f32,
    p: Palette,
    motion: Motion,
    stage: Option<ContainerVisual>,
    layer_view: Option<Layer>,
    cursor: Option<Caret>,
    _style_of: Option<GlassStyle>,
    _pane: Option<Glass>,
    text: String,
    /// The space being named; `None` is the timer.
    space: Option<App>,
    /// The old name is fully selected: the first letter replaces it.
    marked: bool,
    over_button: bool,
}

impl AskTime {
    pub fn fresh(gfx: &Rc<Gfx>, on_request: Rc<dyn Fn(DockAction)>) -> Result<AskTime> {
        let _dpi = Dpi::fresh();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaTempo");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class_name, w!("Timer da Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let assembles = || -> Result<AskTime> {
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let st = State {
                    scale: 1.0,
                    p: Palette::new(true, Color::WHITE, 0.7),
                    motion: Motion::default(),
                    stage: None,
                    layer_view: None,
                    cursor: None,
                    _style_of: None,
                    _pane: None,
                    text: String::new(),
                    space: None,
                    marked: false,
                    over_button: false,
                };
                Ok(AskTime {
                    d: Rc::new(Internal {
                        gfx: gfx.clone(),
                        on_request,
                        window,
                        root,
                        _target: target,
                        is_open: Cell::new(false),
                        before: Cell::new(HWND::default()),
                        half: Cell::new(0),
                        st: RefCell::new(st),
                    }),
                })
            };
            let pt = assembles().inspect_err(|_| {
                let _ = DestroyWindow(window);
            })?;
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&pt.d) as isize);
            let d = Rc::downgrade(&pt.d);
            doca_access::attach(window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            Ok(pt)
        }
    }

    pub fn is_open(&self) -> bool {
        self.d.is_open.get()
    }

    /// Opens above `corner` (right and top of the status island), in physical pixels.
    pub fn open(&self, amb: Ambience, corner: (i32, i32), p: Palette, space: Option<App>) -> Result<()> {
        let k = amb.scale;
        let area = (((WIDTH + 2.0 * MARGIN) * k).round(), ((HEIGHT + 2.0 * MARGIN) * k).round());
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let c = &self.d.gfx.compositor;
        let stage = c.CreateContainerVisual()?;
        stage.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        stage.SetCenterPoint(Vector3 { X: (MARGIN + WIDTH) * k, Y: (MARGIN + HEIGHT) * k, Z: 0.0 })?;
        let background = if amb.transparent { Backdrop::Live } else { Backdrop::Solid };
        let strength = if amb.is_dark { 0.85 } else { 0.5 };
        let style_of = GlassStyle::new(&self.d.gfx, background, k, strength)?;
        let pane = Glass::new(&self.d.gfx, area)?;
        pane.style(&style_of, &p)?;
        pane.show()?;
        pane.move_to(Shape { rect: rect(MARGIN, MARGIN, WIDTH, HEIGHT).scale(k), radius: amb.corner(18.0, HEIGHT) }, None)?;
        let inside = c.CreateContainerVisual()?;
        inside.SetOffset(Vector3 { X: (MARGIN * k).round(), Y: (MARGIN * k).round(), Z: 0.0 })?;
        let layer_view = self.d.gfx.layer()?;
        let cursor = Caret::new(&self.d.gfx, p.text)?;
        inside.Children()?.InsertAtTop(&layer_view.visual)?;
        inside.Children()?.InsertAtTop(&cursor.visual)?;
        pane.content.Children()?.InsertAtTop(&inside)?;
        stage.Children()?.InsertAtTop(&pane.root)?;
        let children = self.d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&stage)?;

        {
            let e = &mut *self.d.st.borrow_mut();
            e.scale = k;
            e.p = p;
            e.motion = motion;
            e.stage = Some(stage.clone());
            e.layer_view = Some(layer_view);
            e.cursor = Some(cursor);
            e._style_of = Some(style_of);
            e._pane = Some(pane);
            e.text = space.as_ref().map_or_else(String::new, |a| a.name.clone());
            e.marked = space.is_some();
            e.space = space;
            e.over_button = false;
            e.paint(&self.d.gfx)?;
        }

        let _dpi = Dpi::fresh();
        let m = (MARGIN * k).round() as i32;
        let (lw, lh) = ((WIDTH * k).round() as i32, (HEIGHT * k).round() as i32);
        let x = (corner.0 - lw).clamp(amb.x + 8, (amb.x + amb.width - lw - 8).max(amb.x)) - m;
        let monitor_top = amb.background - amb.height;
        let y = (corner.1 - (10.0 * k).round() as i32 - lh).clamp(monitor_top + 8, (amb.background - lh - 8).max(monitor_top)) - m;
        self.d.is_open.set(true);
        unsafe {
            let _ = SetWindowTextW(self.d.window, &HSTRING::from(if self.d.st.borrow().space.is_some() { t("Renomear espaço") } else { t("Timer") }));
            self.d.before.set(GetForegroundWindow());
            let _ = SetWindowPos(self.d.window, Some(HWND_TOPMOST), x, y, area.0 as i32, area.1 as i32, SWP_NOOWNERZORDER);
            let _ = ShowWindow(self.d.window, SW_SHOW);
            let _ = SetForegroundWindow(self.d.window);
            let _ = SetFocus(Some(self.d.window));
        }
        if self.d.is_open.get() {
            let spring = motion.panel();
            let _ = go(&stage, h!("Offset.Y"), Some(16.0 * k), 0.0, spring, JA);
            let _ = scale(&stage, Some(0.94), 1.0, spring, JA);
            let _ = fade(&stage, Some(0.0), 1.0, motion.popover(), JA);
        }
        Ok(())
    }
}

impl Drop for AskTime {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

impl State {
    /// What the current text asks for, if valid.
    fn request(&self) -> Option<DockAction> {
        match &self.space {
            Some(a) => Some(self.text.trim()).filter(|n| !n.is_empty()).map(|n| DockAction::Space(SpaceRequest::Rename(a.id.clone(), n.into()))),
            None => read_time(&self.text).map(|s| DockAction::Timer(TimerRequest::Begin(s))),
        }
    }

    fn paint(&self, gfx: &Gfx) -> Result<()> {
        let Some(layer_view) = &self.layer_view else { return Ok(()) };
        let (p, k) = (self.p, self.scale);
        let counts = self.request().is_some();
        let gives_name = self.space.is_some();
        let blank = self.text.trim().is_empty();
        let style_of = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        let text_x = FIELD.x + 11.0;
        let text_max = BUTTON.x - text_x - 8.0;
        let w_text = gfx.shared.measure(&self.text, 15.0, 500, None).0;
        let shifts = (w_text - text_max).max(0.0);
        layer_view.paint(WIDTH, HEIGHT, k, |q| {
            q.icon(if gives_name { '\u{E8AC}' } else { '\u{E916}' }, rect(12.0, 11.0, 20.0, 20.0), 14.0, p.text);
            q.text(if gives_name { t("Renomear espaço") } else { t("Timer") }, rect(35.0, 11.0, if gives_name { WIDTH - 47.0 } else { 64.0 }, 20.0), style_of(13.0, 600, Align::Left, p.text));
            let (hint, hint_color, load) = match read_time(&self.text) {
                _ if gives_name => (String::new(), p.faint, 400),
                Some(s) => (format_time(s), p.accent, 600),
                None if blank => ("min · 1h30 · 90s".into(), p.faint, 400),
                None => (t("Formato inválido").into(), p.bad, 500),
            };
            q.text(&hint, rect(96.0, 11.0, WIDTH - 108.0, 20.0), style_of(11.5, load, Align::Right, hint_color));

            q.fill(FIELD, 10.0, p.well);
            let border = if !blank && !counts { p.bad.alpha(0.75) } else { p.accent.alpha(0.65) };
            q.stroke(FIELD, 10.0, 1.3, border);
            q.clip(rect(text_x, FIELD.y, text_max, FIELD.h));
            if blank {
                q.text(if gives_name { t("Nome do espaço") } else { t("Ex: 12, 1h30, 90s") }, rect(text_x, FIELD.y, text_max, FIELD.h), style_of(13.5, 400, Align::Left, p.faint));
            } else {
                if self.marked {
                    q.fill(rect(text_x - shifts - 1.0, FIELD.cy() - 10.0, w_text + 2.0, 20.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&self.text, rect(text_x - shifts, FIELD.y - 0.5, w_text + 6.0, FIELD.h), style_of(15.0, 500, Align::Left, p.text));
            }
            q.unclip();

            let (background_btn, color_btn) = match (counts, self.over_button) {
                (true, true) => (p.accent.mix(Color::WHITE, 0.14), p.on_accent),
                (true, false) => (p.accent, p.on_accent),
                (false, _) => (p.track, p.faint),
            };
            q.fill(BUTTON, 8.0, background_btn);
            q.icon(if gives_name { '\u{E73E}' } else { '\u{E768}' }, BUTTON.offset(0.5, 0.0), 11.5, color_btn);
        })?;
        if let Some(cursor) = &self.cursor {
            let cx = (text_x + (w_text - shifts).max(0.0) + 1.0).min(BUTTON.x - 6.0);
            cursor.place(rect(cx * k, (FIELD.cy() - 9.0) * k, 1.5 * k, 18.0 * k))?;
        }
        Ok(())
    }
}

impl Internal {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let e = self.st.try_borrow().ok()?;
        let (title, hint, button) = if e.space.is_some() { (t("Renomear espaço"), t("Nome do espaço"), t("Renomear espaço")) } else { (t("Timer"), t("Ex: 12, 1h30, 90s"), t("Iniciar timer")) };
        let mut parts = vec![Part::new(Heard::Field(e.text.clone()), hint, FIELD), Part::new(Heard::Button, button, BUTTON)];
        parts.iter_mut().for_each(|p| p.area = p.area.offset(MARGIN, MARGIN).scale(e.scale));
        Some(Hears { title: title.into(), parts, focus: Some(0) })
    }
    fn close(&self, request: Option<DockAction>) {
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
        if let Some(a) = request {
            (self.on_request)(a);
        }
    }

    fn logical(&self, lp: LPARAM) -> (f32, f32) {
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32, (lp.0 >> 16 & 0xffff) as i16 as f32);
        let k = self.st.borrow().scale;
        (x / k - MARGIN, y / k - MARGIN)
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_CLOSE => self.close(None),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.before.take();
                self.close(None);
            }
            _ if !self.is_open.get() => return None,
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => self.close(None),
                VK_RETURN => {
                    let request = self.st.borrow().request();
                    if request.is_some() {
                        self.close(request);
                    }
                }
                VK_BACK => {
                    let all_things = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                    let e = &mut *self.st.borrow_mut();
                    let changed = if std::mem::take(&mut e.marked) || all_things {
                        let had = !e.text.is_empty();
                        e.text.clear();
                        had
                    } else {
                        e.text.pop().is_some()
                    };
                    if changed {
                        let _ = e.paint(&self.gfx);
                    }
                }
                VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                    let e = &mut *self.st.borrow_mut();
                    if std::mem::take(&mut e.marked) {
                        let _ = e.paint(&self.gfx);
                    }
                }
                _ => return None,
            },
            WM_CHAR => {
                let unit = wp.0 as u16;
                if (0xD800..=0xDBFF).contains(&unit) {
                    self.half.set(unit);
                    return Some(LRESULT(0));
                }
                // Ctrl+A, and the backspace right after it.
                if unit == 1 || unit == 8 {
                    let e = &mut *self.st.borrow_mut();
                    if unit == 1 {
                        e.marked = true;
                    } else if std::mem::take(&mut e.marked) {
                        e.text.clear();
                    }
                    let _ = e.paint(&self.gfx);
                    return Some(LRESULT(0));
                }
                let before = self.half.take();
                let c = char::decode_utf16([before, unit].into_iter().skip((before == 0) as usize)).next();
                let Some(c) = c.and_then(|c| c.ok()).filter(|c| !c.is_control()) else { return Some(LRESULT(0)) };
                let e = &mut *self.st.borrow_mut();
                if std::mem::take(&mut e.marked) {
                    e.text.clear();
                }
                if e.text.chars().count() < if e.space.is_some() { 40 } else { 24 } {
                    e.text.push(c);
                    let _ = e.paint(&self.gfx);
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.logical(lp);
                let e = &mut *self.st.borrow_mut();
                let over = BUTTON.contains(x, y);
                if std::mem::replace(&mut e.over_button, over) != over {
                    let _ = e.paint(&self.gfx);
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = self.logical(lp);
                if !rect(0.0, 0.0, WIDTH, HEIGHT).contains(x, y) {
                    self.close(None);
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = self.logical(lp);
                if BUTTON.contains(x, y) {
                    let request = self.st.borrow().request();
                    if request.is_some() {
                        self.close(request);
                    }
                }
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
