//! Alt+Tab: live windows, from most recently used back. The `doca_hotkeys` hook is what sees the keyboard; all that
//! comes out of here is which window the person picked.
use crate::scene::Ambience;
use crate::{painting, size, Dpi};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use doca_types::{DockAction, Opened, Window};
use smooth_compose::glass::fade;
use smooth_compose::parts::Frame;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle, Thumbs};
use smooth_motion::Motion;
use smooth_shapes::color::Palette;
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

/// Around the glass, for the shadow.
const MARGIN: f32 = 36.0;
const INSIDE: f32 = 18.0;
const NAME: f32 = 30.0;
const BREATH: f32 = 8.0;
const FILTER_TEXT: f32 = 38.0;
/// On a quick tap the switch ends before this, and nothing flashes on screen.
const DELAY: u32 = 70;
const SHOWS: usize = 1;

/// Where each window goes, from their proportions, and the size of everything. Rows are centered, and the thumbnail
/// height shrinks until it fits.
fn grid(aspects: &[f32], (width, height): (f32, f32)) -> (Vec<Rect>, (f32, f32)) {
    let assembles = |h: f32| {
        let mut rows: Vec<Vec<f32>> = vec![vec![]];
        let mut used_one = 0.0;
        for p in aspects {
            let w = (h * p).clamp(110.0, h * 1.9) + 2.0 * BREATH;
            if used_one + w > width && used_one > 0.0 {
                rows.push(vec![]);
                used_one = 0.0;
            }
            used_one += w;
            rows.last_mut().expect("starts with one line").push(w);
        }
        rows
    };
    let high = |h: f32| h + NAME + 2.0 * BREATH;
    let heights = [190.0, 165.0, 140.0, 118.0, 98.0, 80.0];
    let (h, rows) = heights.into_iter().map(|h| (h, assembles(h))).find(|(h, l)| l.len() as f32 * high(*h) <= height).unwrap_or_else(|| (80.0, assembles(80.0)));
    let w = rows.iter().map(|l| l.iter().sum::<f32>()).fold(0.0, f32::max);
    // The ones that don't fit even then are the least recently used; search reaches them.
    let fit_in = ((height / high(h)) as usize).max(1).min(rows.len());
    let mut v = vec![];
    for (i, l) in rows[..fit_in].iter().enumerate() {
        let mut x = (w - l.iter().sum::<f32>()) / 2.0;
        for c in l {
            v.push(rect(x, i as f32 * high(h), *c, high(h)));
            x += c;
        }
    }
    (v, (w, fit_in as f32 * high(h)))
}

/// No accents and lowercase, for search.
pub fn smooth(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'î' | 'ì' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'ü' | 'ù' | 'û' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Whether all the words of `filter_text` are in `where_to`.
pub fn finds(where_to: &str, filter_text: &str) -> bool {
    let where_to = smooth(where_to);
    smooth(filter_text).split_whitespace().all(|p| where_to.contains(p))
}

fn home(a: &Opened, filter_text: &str) -> bool {
    finds(&format!("{} {}", a.title, a.app.name), filter_text)
}

pub struct Switcher {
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
    /// Never borrowed while calling Windows in a way that returns messages.
    st: RefCell<State>,
}

struct State {
    amb: Option<Ambience>,
    p: Option<Palette>,
    all_of: Vec<Opened>,
    filter_text: String,
    /// Positions in `all_of` that passed the filter and fit, and the place of each.
    seen_ones: Vec<usize>,
    placements: Vec<Rect>,
    chosen_one: usize,
    /// The pointer's spot at opening: resting there, it selects nothing.
    pointer: Option<(i32, i32)>,
    on_display: bool,
    thumbnails: Thumbs,
    layer_view: Option<Layer>,
    highlighter: Option<Frame>,
    _pane: Option<(GlassStyle, Glass)>,
}

impl Switcher {
    pub fn fresh(gfx: &Rc<Gfx>, action: Rc<dyn Fn(DockAction)>) -> Result<Switcher> {
        let _dpi = Dpi::fresh();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaTrocador");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class_name, w!("Trocar de janela"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let assembles = || -> Result<Switcher> {
                // Below: the window's top layer belongs to the thumbnails.
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let st = State {
                    amb: None,
                    p: None,
                    all_of: vec![],
                    filter_text: String::new(),
                    seen_ones: vec![],
                    placements: vec![],
                    chosen_one: 0,
                    pointer: None,
                    on_display: false,
                    thumbnails: Thumbs::new(window.0 as isize),
                    layer_view: None,
                    highlighter: None,
                    _pane: None,
                };
                Ok(Switcher { d: Rc::new(Internal { gfx: gfx.clone(), action, window, root, _target: target, is_open: Cell::new(false), before: Cell::new(HWND::default()), st: RefCell::new(st) }) })
            };
            let t = assembles().inspect_err(|_| {
                let _ = DestroyWindow(window);
            })?;
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&t.d) as isize);
            let d = Rc::downgrade(&t.d);
            doca_access::attach(window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            Ok(t)
        }
    }

    pub fn is_open(&self) -> bool {
        self.d.is_open.get()
    }

    /// `start` is the initial selection.
    pub fn open(&self, amb: Ambience, p: Palette, all_of: Vec<Opened>, start: usize) {
        let d = &self.d;
        if all_of.is_empty() {
            return;
        }
        {
            let mut point = POINT::default();
            let _ = unsafe { GetCursorPos(&mut point) };
            let e = &mut *d.st.borrow_mut();
            (e.amb, e.p) = (Some(amb), Some(p));
            e.chosen_one = start.min(all_of.len() - 1);
            (e.all_of, e.pointer, e.on_display) = (all_of, Some((point.x, point.y)), false);
            e.filter_text.clear();
        }
        d.is_open.set(true);
        let _ = d.root.SetOpacity(0.0);
        d.arrange();
        unsafe {
            d.before.set(GetForegroundWindow());
            let _ = ShowWindow(d.window, SW_SHOWNA);
            let _ = SetForegroundWindow(d.window);
            SetTimer(Some(d.window), SHOWS, DELAY, None);
        }
    }

    pub fn key(&self, vk: u16, shift: bool) {
        self.d.key(VIRTUAL_KEY(vk), shift);
    }
    pub fn chosen_one(&self) -> Option<Window> {
        self.d.st.borrow().window()
    }
    /// Without switching. To switch, the selected one comes to the front first: being in front is what grants the
    /// right to activate it.
    pub fn close(&self) {
        self.d.close();
    }
}

impl Drop for Switcher {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

impl State {
    fn window(&self) -> Option<Window> {
        self.seen_ones.get(self.chosen_one).map(|&i| self.all_of[i].window)
    }
    /// The card at the window's point, in pixels.
    fn at_place(&self, x: i32, y: i32) -> Option<usize> {
        let k = self.amb?.scale;
        self.placements.iter().position(|r| r.contains(x as f32 / k - MARGIN, y as f32 / k - MARGIN))
    }
    fn highlight(&self, animate: bool) {
        let (Some(f), Some(amb)) = (&self.highlighter, &self.amb) else { return };
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let _ = match self.placements.get(self.chosen_one) {
            Some(r) => f.go(r.inset(1.0, 1.0).scale(amb.scale), amb.corner(13.0, r.h), motion.follow().filter(|_| animate), motion.content_in()),
            None => f.hide(Duration::ZERO),
        };
    }
    fn photo(&self, r: &Rect) -> Rect {
        rect(r.x + BREATH, r.y + BREATH + NAME, r.w - 2.0 * BREATH, r.h - 2.0 * BREATH - NAME)
    }
    fn shows_thumbnails(&mut self) {
        let Some(amb) = self.amb.filter(|_| self.on_display) else { return };
        let v: Vec<_> = self
            .seen_ones
            .iter()
            .zip(&self.placements)
            .map(|(&i, r)| (&self.all_of[i], self.photo(r)))
            .filter(|(a, _)| !a.minimized)
            .map(|(a, r)| (a.window, r.offset(MARGIN, MARGIN).scale(amb.scale)))
            .collect();
        self.thumbnails.show(&v, 7.0 * amb.scale);
    }
}

impl Internal {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let e = self.st.try_borrow().ok()?;
        let k = e.amb?.scale;
        // Closing empties the list and leaves the places of the last time.
        let parts = e.seen_ones.iter().zip(&e.placements).filter_map(|(i, r)| {
            let o = e.all_of.get(*i)?;
            Some(Part::new(Heard::Button, format!("{}, {}", o.title, o.app.name), r.offset(MARGIN, MARGIN).scale(k)))
        });
        Some(Hears { title: t("Trocar de janela").into(), parts: parts.collect(), focus: Some(e.chosen_one) })
    }
    /// The filter or the list changed: redo the glass, the names and the thumbnails, at the size they ask for.
    fn arrange(&self) {
        let placement = {
            let e = &mut *self.st.borrow_mut();
            self.assembles(e).ok().flatten()
        };
        if let Some((x, y, w, h)) = placement {
            let _dpi = Dpi::fresh();
            unsafe {
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
        self.st.borrow_mut().shows_thumbnails();
    }

    fn assembles(&self, e: &mut State) -> Result<Option<(i32, i32, i32, i32)>> {
        let (Some(amb), Some(p)) = (e.amb, e.p) else { return Ok(None) };
        let k = amb.scale;
        let went_by: Vec<usize> = (0..e.all_of.len()).filter(|&i| home(&e.all_of[i], &e.filter_text)).collect();
        let aspects: Vec<f32> = went_by.iter().map(|&i| size(self.window, e.all_of[i].window).map_or(1.3, |(w, h)| w / h)).collect();
        let top_y = if e.filter_text.is_empty() { 0.0 } else { FILTER_TEXT };
        let maximum = (amb.width as f32 / k * 0.86 - 2.0 * INSIDE, amb.height as f32 / k * 0.8 - 2.0 * INSIDE - top_y);
        let (placements, (w, h)) = if went_by.is_empty() { (vec![], (320.0, 60.0)) } else { grid(&aspects, maximum) };
        let (w, h) = (w.max(260.0), h);
        // A single one, or a few narrow ones, sit centered in the minimum size.
        let spare = (w - placements.iter().map(Rect::right).fold(0.0, f32::max)) / 2.0;
        e.placements = placements.into_iter().map(|r| r.offset(INSIDE + spare, INSIDE + top_y)).collect();
        e.seen_ones = went_by[..e.placements.len()].to_vec();
        e.chosen_one = e.chosen_one.min(e.seen_ones.len().saturating_sub(1));
        let (lw, lh) = (w + 2.0 * INSIDE, h + 2.0 * INSIDE + top_y);
        let area = (((lw + 2.0 * MARGIN) * k).round(), ((lh + 2.0 * MARGIN) * k).round());

        let c = &self.gfx.compositor;
        let style_of = GlassStyle::new(&self.gfx, if amb.transparent { Backdrop::Live } else { Backdrop::Solid }, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&self.gfx, area)?;
        pane.style(&style_of, &p)?;
        pane.show()?;
        pane.move_to(Shape { rect: rect(MARGIN, MARGIN, lw, lh).scale(k), radius: amb.corner(24.0, lh) }, None)?;
        let inside = c.CreateContainerVisual()?;
        inside.SetOffset(Vector3 { X: (MARGIN * k).round(), Y: (MARGIN * k).round(), Z: 0.0 })?;
        let highlighter = Frame::new(&self.gfx, (lw * k, lh * k), (2.5 * k).round(), p.accent)?;
        let layer_view = self.gfx.layer()?;
        let letter = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        layer_view.paint(lw, lh, k, |q| {
            if top_y > 0.0 {
                q.icon('\u{E721}', rect(INSIDE, INSIDE - 4.0, 30.0, 30.0), 14.0, p.dim);
                q.text(&e.filter_text, rect(INSIDE + 34.0, INSIDE - 4.0, lw - 2.0 * INSIDE - 34.0, 30.0), letter(15.0, 500, Align::Left, p.text));
            }
            if e.seen_ones.is_empty() {
                q.text(doca_i18n::t("Nenhuma janela com isso"), rect(0.0, INSIDE + top_y, lw, h), letter(14.0, 400, Align::Center, p.dim));
            }
            for (&i, r) in e.seen_ones.iter().zip(&e.placements) {
                let a = &e.all_of[i];
                q.fill(r.inset(2.0, 2.0), 12.0, p.card);
                let icon = |q: &mut smooth_compose::Painter, r: Rect| q.inner(r, |q| painting::icon(q, &a.app, a.icon.as_deref(), p.dark));
                icon(q, rect(r.x + BREATH + 1.0, r.y + 9.0, 20.0, 20.0));
                q.text(&a.title, rect(r.x + BREATH + 28.0, r.y + 8.0, r.w - 2.0 * BREATH - 30.0, 22.0), letter(12.0, 500, Align::Left, p.text));
                if a.minimized {
                    let f = e.photo(r);
                    q.fill(f, 7.0, p.well);
                    let side = (f.h * 0.42).min(64.0);
                    icon(q, f.center(side, side));
                }
            }
        })?;
        inside.Children()?.InsertAtTop(&layer_view.visual)?;
        inside.Children()?.InsertAtTop(&highlighter.visual)?;
        pane.content.Children()?.InsertAtTop(&inside)?;
        self.root.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        let children = self.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&pane.root)?;
        (e.layer_view, e.highlighter, e._pane) = (Some(layer_view), Some(highlighter), Some((style_of, pane)));
        e.highlight(false);
        let (w, h) = (area.0 as i32, area.1 as i32);
        Ok(Some((amb.x + (amb.width - w) / 2, amb.background - amb.height + (amb.height - h) / 2, w, h)))
    }

    fn close(&self) {
        if !self.is_open.replace(false) {
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.window), SHOWS);
            let before = self.before.take();
            if GetForegroundWindow() == self.window && !before.is_invalid() {
                let _ = SetForegroundWindow(before);
            }
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        let e = &mut *self.st.borrow_mut();
        e.thumbnails.clear();
        // Titles aren't kept while it's closed.
        e.all_of.clear();
        (e.layer_view, e.highlighter, e._pane) = (None, None, None);
        let _ = self.root.Children().and_then(|f| f.RemoveAll());
    }

    fn chooses(&self, i: usize) {
        let e = &mut *self.st.borrow_mut();
        if i < e.seen_ones.len() && std::mem::replace(&mut e.chosen_one, i) != i {
            e.highlight(true);
        }
    }
    fn walks(&self, step: isize) {
        let (i, n) = {
            let e = self.st.borrow();
            (e.chosen_one as isize, e.seen_ones.len() as isize)
        };
        if n > 0 {
            self.chooses((i + step).rem_euclid(n) as usize);
        }
    }
    /// The nearest in the row above or below.
    fn rises(&self, signal: f32) {
        let goes = {
            let e = self.st.borrow();
            let Some(r) = e.placements.get(e.chosen_one) else { return };
            let far = |o: &Rect| (o.cy() - r.cy()).abs() * 10.0 + (o.cx() - r.cx()).abs();
            e.placements.iter().enumerate().filter(|(_, o)| (o.cy() - r.cy()) * signal > 1.0).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|a| a.0)
        };
        if let Some(i) = goes {
            self.chooses(i);
        }
    }
    fn confirm(&self) {
        let j = self.st.borrow().window();
        match j {
            Some(j) => (self.action)(DockAction::SwitchTo(j)),
            None => self.close(),
        }
    }
    fn close_window(&self, i: usize) {
        let j = {
            let e = &mut *self.st.borrow_mut();
            let Some(&i) = e.seen_ones.get(i) else { return };
            e.all_of.remove(i).window
        };
        (self.action)(DockAction::CloseOneWindow(j));
        if self.st.borrow().all_of.is_empty() {
            self.close();
        } else {
            self.arrange();
        }
    }

    fn key(&self, vk: VIRTUAL_KEY, shift: bool) {
        if !self.is_open.get() {
            return;
        }
        match vk {
            VK_TAB => self.walks(if shift { -1 } else { 1 }),
            VK_RIGHT => self.walks(1),
            VK_LEFT => self.walks(-1),
            VK_UP => self.rises(-1.0),
            VK_DOWN => self.rises(1.0),
            VK_ESCAPE => self.close(),
            VK_RETURN => self.confirm(),
            VK_DELETE => {
                let i = self.st.borrow().chosen_one;
                self.close_window(i);
            }
            _ => {
                let letter = char::from_u32(unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_CHAR) } & 0x7fff).filter(|c| c.is_alphanumeric() || *c == ' ');
                {
                    let e = &mut *self.st.borrow_mut();
                    match letter {
                        _ if vk == VK_BACK => drop(e.filter_text.pop()),
                        Some(c) if e.filter_text.len() < 40 && !(c == ' ' && e.filter_text.is_empty()) => e.filter_text.extend(c.to_lowercase()),
                        _ => return,
                    }
                    e.chosen_one = 0;
                }
                self.arrange();
            }
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let point = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        match m {
            WM_CLOSE => self.close(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.before.take();
                self.close();
            }
            // Releasing Alt here would open the window's menu.
            WM_SYSCOMMAND if wp.0 as u32 & 0xfff0 == SC_KEYMENU => {}
            WM_SYSKEYUP | WM_SYSCHAR => {}
            _ if !self.is_open.get() => return None,
            WM_TIMER => {
                unsafe {
                    let _ = KillTimer(Some(self.window), SHOWS);
                }
                let e = &mut *self.st.borrow_mut();
                e.on_display = true;
                e.shows_thumbnails();
                let is_calm = e.amb.is_some_and(|a| a.is_calm);
                let _ = fade(&self.root, Some(0.0), 1.0, Duration::from_millis(if is_calm { 0 } else { 90 }), Duration::ZERO);
            }
            // They only get here if the hook let them through.
            WM_KEYDOWN | WM_SYSKEYDOWN => self.key(VIRTUAL_KEY(wp.0 as u16), unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            WM_MOUSEMOVE => {
                let mut screen = POINT::default();
                let _ = unsafe { GetCursorPos(&mut screen) };
                let under_pointer = {
                    let e = &mut *self.st.borrow_mut();
                    if e.pointer == Some((screen.x, screen.y)) {
                        return Some(LRESULT(0));
                    }
                    e.pointer = None;
                    e.at_place(point.0, point.1)
                };
                if let Some(i) = under_pointer {
                    self.chooses(i);
                }
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let under_pointer = self.st.borrow().at_place(point.0, point.1);
                match under_pointer {
                    Some(i) if m == WM_MBUTTONUP => self.close_window(i),
                    Some(i) => {
                        self.chooses(i);
                        self.confirm();
                    }
                    None => self.close(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_fits_and_does_not_overlap() {
        for n in [1, 2, 5, 12, 40, 200] {
            let p: Vec<f32> = (0..n).map(|i| [1.78, 0.6, 1.3, 2.6][i % 4]).collect();
            let (v, (w, h)) = grid(&p, (1300.0, 640.0));
            assert!(!v.is_empty() && v.len() <= n && w <= 1300.0 && h <= 640.0, "{n}: {w}x{h}");
            for (i, a) in v.iter().enumerate() {
                assert!(a.x >= -0.01 && a.right() <= w + 0.01 && a.bottom() <= h + 0.01);
                assert!(v[i + 1..].iter().all(|b| b.x >= a.right() - 0.01 || b.y >= a.bottom() - 0.01));
            }
        }
        assert_eq!(grid(&[1.5; 12], (1300.0, 640.0)).0.len(), 12);
    }

    #[test]
    fn search_by_fragments_and_without_accents() {
        let a = Opened { window: 1, title: "Relatório de março - Editor".into(), minimized: false, app: doca_types::App { id: "e".into(), name: "Word".into(), exe: None }, icon: None };
        assert!(home(&a, "") && home(&a, "marco rel") && home(&a, "WORD") && !home(&a, "abril"));
    }
}
