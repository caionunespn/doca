//! The history of what was copied, in memory only, and the window to paste it again. Nothing here goes to disk, log or
//! window name, or shows up in screen recordings.
mod ambience;
mod area;
mod background;
mod capture;
mod drag_state;
mod gist;
mod history;
mod image;
mod paste;
mod scene;
mod secret;

use ambience::{in_pixels, Ambience};
use area::{Names, Wants, Watcher};
pub use capture::{copy, copy_text, Capture, ReadResult};
use doca_types::TextEdit;
use history::Model;
use paste::PasteState;
use scene::{Scene, Target};
pub use secret::zero_out;
use smooth_compose::Gfx;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const CLASS_NAME: PCWSTR = w!("DocaCopiados");
const HIDE: usize = 1;
const EXPIRE: usize = 2;
const CLOCK: usize = 3;
const PASTE: usize = 4;
/// Letters in a search.
const MAXIMUM: usize = 64;
const ARRIVED: u32 = WM_APP + 1;

pub struct Clips {
    inside: Rc<Inside>,
}

/// A made-up item, for the example.
#[doc(hidden)]
pub enum Fictitious {
    Text(&'static str),
    Image(doca_types::Image),
    Files(&'static [&'static str]),
}

struct Inside {
    gfx: Rc<Gfx>,
    window: HWND,
    target: RefCell<Option<DesktopWindowTarget>>,
    names: Names,
    /// None of these stays borrowed while calling into Windows in a way that may come back here.
    scene: RefCell<Option<Scene>>,
    model: RefCell<Model>,
    watcher: RefCell<Option<Watcher>>,
    wants: Arc<Wants>,
    on_link: RefCell<Option<Rc<dyn Fn(String)>>>,
    on_capture: RefCell<Option<Rc<dyn Fn(Capture)>>>,
    paste_state: RefCell<Option<PasteState>>,
    qr_waits: Cell<bool>,
    is_open: Cell<bool>,
    background: Cell<i32>,
    /// Who was in front when it opened.
    owner: Cell<Option<paste::Target>>,
    under_pointer: Cell<Option<Target>>,
    pressed: Cell<Option<Target>>,
    /// Windows repeats the move when the screen changes under a still pointer.
    pointer: Cell<(i32, i32)>,
    /// The first half of a character that arrives in two messages.
    half: Cell<u16>,
    /// Example only: made-up items, forced theme and the clipboard untouched. It means "on".
    demonstrates: Cell<Option<bool>>,
    theme: Cell<Option<bool>>,
}

impl Clips {
    /// On the UI thread. Only keeps while `guardar(true)`; starts off.
    pub fn fresh(gfx: &Rc<Gfx>) -> Result<Clips> {
        let window = create_window()?;
        // Without protection against screen recording the window doesn't exist.
        let target = unsafe { SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) }
            .and_then(|_| unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true) })
            .inspect_err(|_| unsafe {
                let _ = DestroyWindow(window);
            })?;
        let inside = Rc::new(Inside {
            gfx: gfx.clone(),
            window,
            target: RefCell::new(Some(target)),
            names: Names::fresh_ones(),
            scene: Default::default(),
            model: Default::default(),
            watcher: Default::default(),
            wants: Default::default(),
            on_link: Default::default(),
            on_capture: Default::default(),
            paste_state: Default::default(),
            qr_waits: Default::default(),
            is_open: Default::default(),
            background: Default::default(),
            owner: Default::default(),
            under_pointer: Default::default(),
            pressed: Default::default(),
            pointer: Default::default(),
            half: Default::default(),
            demonstrates: Default::default(),
            theme: Default::default(),
        });
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&inside) as isize) };
        let d = Rc::downgrade(&inside);
        doca_access::attach(window, doca_access::Finger::Scrolls { notch: 96.0, whole: false }, move || d.upgrade()?.heard());
        Ok(Clips { inside })
    }
    /// Turning it off erases everything.
    pub fn keep(&self, sim: bool) {
        let d = &self.inside;
        if d.demonstrates.get().is_some() {
            return;
        }
        let was = d.enabled();
        d.wants.keep.store(sim, Ordering::Relaxed);
        d.watch_or_not();
        if !sim {
            // What was already on its way.
            d.arrived();
            d.model.borrow_mut().erase_all();
        } else if was {
            return;
        }
        d.changed();
    }
    /// Who receives each screen capture, on the UI thread; `None` to not look. Doesn't depend on `keep`.
    pub fn take_capture(&self, on_capture: Option<Rc<dyn Fn(Capture)>>) {
        let d = &self.inside;
        if d.demonstrates.get().is_some() {
            return;
        }
        d.wants.take_capture.store(on_capture.is_some(), Ordering::Relaxed);
        d.on_capture.replace(on_capture);
        d.watch_or_not();
    }
    /// Opens centered, at the bottom, with the bottom at this point of the screen in physical pixels.
    /// Where a link goes when the person asks for its QR code.
    pub fn on_link(&self, on_link: Rc<dyn Fn(String)>) {
        self.inside.on_link.replace(Some(on_link));
    }
    pub fn open(&self, background: i32) {
        let _ = self.inside.open(background);
    }
    pub fn close(&self) {
        self.inside.close(true);
    }
    pub fn is_open(&self) -> bool {
        self.inside.is_open.get()
    }
    /// Rereads theme, monitor and scale.
    pub fn rebuild(&self) {
        let _ = self.inside.rebuild();
    }
    /// Example only: erases everything, stops watching the clipboard for good, shows these items (with each one's
    /// minutes and whether it is pinned) and lets the window show up in screenshots.
    #[doc(hidden)]
    pub fn demonstrate(&self, is_dark: bool, enabled: bool, items: Vec<(Fictitious, u64, bool)>) -> Result<()> {
        let d = &self.inside;
        self.keep(false);
        d.demonstrates.set(Some(enabled));
        d.theme.set(Some(is_dark));
        let now = Instant::now();
        for (i, minutes, pinned) in items.into_iter().rev() {
            let Some(fresh) = fictitious(i) else { continue };
            let mut m = d.model.borrow_mut();
            m.keep(fresh, now);
            m.items[0].pinned = pinned;
            m.items[0].when = now.checked_sub(Duration::from_secs(minutes * 60)).unwrap_or(now);
        }
        unsafe { SetWindowDisplayAffinity(d.window, WDA_NONE) }
    }
}

fn fictitious(f: Fictitious) -> Option<history::Fresh> {
    use history::Kind;
    let (kind, info_data) = match f {
        Fictitious::Text(s) => (Kind::Text, s.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        Fictitious::Files(v) => {
            let mut b: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
            v.iter().for_each(|c| b.extend(c.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)));
            b.extend([0, 0]);
            (Kind::Files, b)
        }
        Fictitious::Image(i) => {
            let mut b = vec![0; image::HEADER];
            // Negative height: the first row is the top one.
            for n in [40, i.width, (i.height as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
                b.extend(n.to_le_bytes());
            }
            b.extend(i.bgra);
            image::header(&mut b)?;
            (Kind::Bmp, b)
        }
    };
    area::prepare(kind, secret::Secret::fresh(info_data))
}

impl Drop for Clips {
    fn drop(&mut self) {
        let d = &self.inside;
        d.watcher.take();
        d.paste_state.take();
        d.scene.take();
        d.target.take();
        let mut m = d.model.borrow_mut();
        m.erase_all();
        m.clear_query();
        drop(m);
        unsafe {
            SetWindowLongPtrW(d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(d.window);
        }
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let module = HINSTANCE::from(GetModuleHandleW(None)?);
        let class_name = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(process_it), hInstance: module, hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS_NAME, ..Default::default() };
        // Zero the second time, when the class already exists; if it is another error, creating the window fails.
        RegisterClassW(&class_name);
        let h = in_pixels(|| CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS_NAME, w!("Copiados"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None))?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Inside {
    fn enabled(&self) -> bool {
        self.demonstrates.get().unwrap_or_else(|| self.wants.keep.load(Ordering::Relaxed) && self.watcher.borrow().is_some())
    }
    /// With nobody wanting it, the clipboard is not watched.
    fn watch_or_not(&self) {
        if !self.wants.keep.load(Ordering::Relaxed) && !self.wants.take_capture.load(Ordering::Relaxed) {
            self.watcher.take();
        } else if self.watcher.borrow().is_none() {
            let v = Watcher::fresh(self.window, ARRIVED, self.wants.clone()).ok();
            self.watcher.replace(v);
        }
    }
    fn clock(&self, which: usize, from_here: Option<Duration>) {
        unsafe {
            let _ = match from_here {
                Some(t) => SetTimer(Some(self.window), which, t.as_millis() as u32, None) != 0,
                None => KillTimer(Some(self.window), which).is_ok(),
            };
        }
    }

    fn open(&self, background: i32) -> Result<()> {
        if self.is_open.get() {
            return Ok(());
        }
        self.paste_state.take();
        self.clock(PASTE, None);
        self.owner.set(paste::Target::in_front(self.window));
        self.background.set(background);
        self.half.set(0);
        self.under_pointer.set(None);
        self.pressed.set(None);
        {
            let mut m = self.model.borrow_mut();
            m.expire(Instant::now());
            m.clear_query();
        }
        self.assemble()?;
        self.clock(HIDE, None);
        self.clock(CLOCK, Some(Duration::from_secs(30)));
        self.is_open.set(true);
        let h = self.window;
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            self.pointer.set((p.x, p.y));
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        // If focus escaped while the window was appearing, it is already closing.
        match &*self.scene.borrow() {
            Some(c) if self.is_open.get() => c.go_in(),
            _ => Ok(()),
        }
    }
    /// The new scene, in place, painted and still invisible. The window may be open: it doesn't show up in the shot.
    fn assemble(&self) -> Result<()> {
        let amb = Ambience::read(self.background.get(), self.theme.get());
        let scene = {
            let target = self.target.borrow();
            let Some(target) = target.as_ref() else { return Ok(()) };
            let c = Scene::new_one(&self.gfx, target, amb, self.background.get())?;
            c.dress(background::take_photo(c.placement))?;
            c.paint(&self.model.borrow(), self.enabled(), None)?;
            c
        };
        let (x, y, w, h) = scene.placement;
        self.scene.replace(Some(scene));
        in_pixels(|| unsafe { SetWindowPos(self.window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) })
    }
    fn rebuild(&self) -> Result<()> {
        if !self.is_open.get() {
            return Ok(());
        }
        self.assemble()?;
        self.scene.borrow().as_ref().map_or(Ok(()), |c| c.go_in())
    }
    /// `give_back`: the user didn't go to another window, so the previous one comes back to the front.
    fn close(&self, give_back: bool) {
        if !self.is_open.replace(false) {
            return;
        }
        self.qr_waits.set(false);
        self.clock(CLOCK, None);
        let time = self.scene.borrow().as_ref().and_then(|c| c.quit().ok()).unwrap_or_default();
        // A few extra frames, so the window doesn't vanish before the end.
        self.clock(HIDE, Some(time + Duration::from_millis(20)));
        if let Some(a) = self.owner.get().filter(|_| give_back && unsafe { GetForegroundWindow() } == self.window) {
            a.give_back();
        }
    }
    fn hide(&self) {
        // Vanishing with a key still down would send its repeats to another window.
        if self.paste_state.borrow().as_ref().is_some_and(|c| !c.returned) {
            return;
        }
        self.clock(HIDE, None);
        if self.is_open.get() {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        if let Some(a) = &*self.target.borrow() {
            let _ = a.SetRoot(None);
        }
        self.scene.take();
        self.model.borrow_mut().clear_query();
        self.gfx.trim();
    }

    /// After changing the items.
    fn changed(&self) {
        let end = self.model.borrow().next_end(Instant::now());
        self.clock(EXPIRE, end.map(|t| t + Duration::from_millis(50)));
        self.show(false);
    }
    fn show(&self, to_the_chosen: bool) {
        if !self.is_open.get() {
            return;
        }
        let (mut c, m) = (self.scene.borrow_mut(), self.model.borrow());
        if let Some(c) = c.as_mut() {
            let _ = if to_the_chosen { c.show_chosen(&m) } else { c.scroll_by(&m, 0.0) };
            let _ = c.paint(&m, self.enabled(), self.under_pointer.get());
        }
    }
    fn arrived(&self) {
        let now = Instant::now();
        let mut any_of = false;
        if let Some(v) = &*self.watcher.borrow() {
            while let Ok(n) = v.arrive.try_recv() {
                // It may have been turned off while this one was coming.
                any_of |= self.wants.keep.load(Ordering::Relaxed) && self.model.borrow_mut().keep(n, now);
            }
            let on_capture = self.on_capture.borrow().clone();
            while let Ok(c) = v.captures.try_recv() {
                if let Some(f) = &on_capture {
                    f(c);
                }
            }
        }
        if any_of {
            self.changed();
        }
    }
    fn expire(&self) {
        self.clock(EXPIRE, None);
        self.model.borrow_mut().expire(Instant::now());
        self.changed();
    }

    fn paste(&self, id: u64) {
        let clip_item = self.model.borrow().item(id).is_some_and(|i| self.demonstrates.get().is_some() || area::put(self.window, &self.names, i));
        if !clip_item {
            // Stays open: another program is holding the clipboard.
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONWARNING);
            }
            return;
        }
        if let Some(a) = self.owner.get() {
            self.paste_state.replace(Some(PasteState::new_one(a)));
            self.clock(PASTE, Some(Duration::from_millis(10)));
        }
        self.close(false);
    }
    fn show_qr(&self, id: u64) {
        let link = self.model.borrow().item(id).and_then(history::Item::link);
        let on_link = self.on_link.borrow().clone();
        if let (Some(l), Some(f)) = (link, on_link) {
            self.close(true);
            f(l);
        }
    }
    fn advance_paste(&self) {
        // Out of its place while in use: changing focus brings messages here.
        let Some(mut c) = self.paste_state.take() else { return self.clock(PASTE, None) };
        if c.step(self.window) {
            self.paste_state.replace(Some(c));
        } else {
            self.clock(PASTE, None);
        }
    }

    /// Changes the search and shows what changed.
    fn edit(&self, f: impl FnOnce(&mut TextEdit) -> bool) {
        let before = self.model.borrow().query.clone();
        if !self.model.borrow_mut().edit(f) {
            return;
        }
        if self.model.borrow().query.text != before.text {
            let _ = self.scene.borrow_mut().as_mut().map(Scene::jump_to_top);
        }
        self.show(false);
    }
    fn write_out(&self, unit: u16) {
        // Windows already translates Ctrl+letter, and AltGr isn't confused with it.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const ERASE: u16 = 8;
        const CTRL_P: u16 = 16;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const ERASE_WORD: u16 = 127;
        match unit {
            CTRL_P => {
                let id = self.model.borrow().chosen;
                self.pin_app(id);
            }
            CTRL_A => self.edit(TextEdit::select_all),
            CTRL_Z => self.edit(TextEdit::undo),
            CTRL_C | CTRL_X => {
                let s = self.model.borrow().query.selected().to_string();
                if !s.is_empty() && doca_search::copy_out(&s).is_ok() && unit == CTRL_X {
                    self.edit(|e| e.erase(false, false));
                }
                secret::zero_text(s);
            }
            CTRL_V => {
                if let Some(s) = doca_search::clip_item() {
                    self.edit(|e| e.paste(s, MAXIMUM));
                }
            }
            ERASE | ERASE_WORD => self.edit(|e| e.erase(false, unit == ERASE_WORD)),
            0xD800..=0xDBFF => self.half.set(unit),
            _ => {
                let before = self.half.take();
                let c = char::decode_utf16([before, unit].into_iter().skip((before == 0) as usize)).next();
                if let Some(Ok(c)) = c {
                    self.edit(|e| e.insert(c.encode_utf8(&mut [0; 4]), MAXIMUM));
                }
            }
        }
    }
    /// Puts the search cursor under the pointer.
    fn cursor_at(&self, p: (i32, i32), mark_it: bool) {
        let i = self.scene.borrow().as_ref().map_or(0, |c| c.letter_at(&self.model.borrow(), p.0));
        self.edit(|e| e.go_to(i, mark_it));
    }
    fn pin_app(&self, id: Option<u64>) {
        if id.is_some_and(|id| self.model.borrow_mut().toggle_pinned(id)) {
            // Releasing one that is past its time is letting it go.
            self.expire();
        }
    }
    fn key(&self, vk: VIRTUAL_KEY, repeated: bool) -> bool {
        let pressed_one = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, mark_it) = (pressed_one(VK_CONTROL), pressed_one(VK_SHIFT));
        let at_the_end = self.model.borrow().query.at_the_end();
        match vk {
            VK_LEFT | VK_RIGHT => self.edit(|e| e.step(vk == VK_RIGHT, ctrl, mark_it)),
            VK_HOME => self.edit(|e| e.go_to(0, mark_it)),
            VK_END => self.edit(|e| e.go_to(e.text.len(), mark_it)),
            // At the end of the search there is nothing to delete in it: it applies to the selected item.
            VK_DELETE if !at_the_end => self.edit(|e| e.erase(true, ctrl)),
            // Shown when the key goes up: giving the focus back with it down would send Ctrl+Q to the other window.
            VK_Q if ctrl => self.qr_waits.set(true),
            VK_ESCAPE => self.close(true),
            VK_UP | VK_DOWN => {
                self.model.borrow_mut().move_by(if vk == VK_UP { -1 } else { 1 });
                self.show(true);
            }
            // Holding the key doesn't paste or delete several.
            VK_RETURN | VK_DELETE if repeated => {}
            VK_RETURN => {
                let id = self.model.borrow().chosen;
                if let Some(id) = id {
                    self.paste(id);
                }
            }
            VK_DELETE => {
                let id = self.model.borrow().chosen;
                if id.is_some_and(|id| self.model.borrow_mut().erase(id)) {
                    self.changed();
                    self.show(true);
                }
            }
            _ => return false,
        }
        true
    }

    /// For the screen reader.
    fn heard(&self) -> Option<doca_access::View> {
        Some(self.scene.try_borrow().ok()?.as_ref()?.heard(&*self.model.try_borrow().ok()?))
    }
    fn at_place(&self, p: (i32, i32)) -> Target {
        self.scene.borrow().as_ref().map_or(Target::Outside, |c| c.at_place(&self.model.borrow(), p.0, p.1))
    }
    fn point_to(&self, target: Option<Target>) {
        if self.under_pointer.replace(target) == target {
            return;
        }
        if let Some(Target::Item(id) | Target::Qr(id)) = target {
            self.model.borrow_mut().chosen = Some(id);
        }
        self.show(false);
    }
    fn move_pointer(&self, p: (i32, i32)) {
        if self.pointer.replace(p) == p {
            return;
        }
        if self.pressed.get() == Some(Target::Query) {
            return self.cursor_at(p, true);
        }
        self.point_to(Some(self.at_place(p)));
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn go_down(&self, p: (i32, i32)) {
        let target = self.at_place(p);
        self.pressed.set(Some(target));
        if target == Target::Outside {
            self.close(true);
        }
        if target == Target::Query {
            self.cursor_at(p, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
            unsafe { SetCapture(self.window) };
        }
    }
    fn go_up(&self, p: (i32, i32)) {
        let target = self.at_place(p);
        let pressed = self.pressed.take();
        if pressed == Some(Target::Query) {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if pressed != Some(target) {
            return;
        }
        let went = match target {
            Target::Item(id) => return self.paste(id),
            Target::Qr(id) => return self.show_qr(id),
            Target::Clear => self.model.borrow_mut().clear(),
            Target::Erase => self.model.borrow_mut().erase_all(),
            Target::Query | Target::Pane | Target::Outside => false,
        };
        if went {
            self.changed();
        }
    }
    fn run(&self, delta: i32) {
        if let Some(c) = self.scene.borrow_mut().as_mut() {
            let _ = c.scroll_by(&self.model.borrow(), -delta as f32 / WHEEL_DELTA as f32 * 96.0);
        }
        self.show(false);
    }

    fn message(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let point = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        match msg {
            ARRIVED => self.arrived(),
            WM_TIMER => match w.0 {
                HIDE => self.hide(),
                EXPIRE => self.expire(),
                CLOCK => self.show(false),
                PASTE => self.advance_paste(),
                _ => return None,
            },
            // The expiry clock doesn't run while the computer sleeps.
            WM_POWERBROADCAST => {
                self.expire();
                return None;
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CLOSE => self.close(true),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => self.close(false),
            // While fading out, it no longer reacts to anything.
            _ if !self.is_open.get() => return None,
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(w.0 as u16), l.0 >> 30 & 1 == 1).then_some(LRESULT(0)),
            WM_KEYUP if w.0 as u16 == VK_Q.0 && self.qr_waits.take() => {
                let id = self.model.borrow().chosen;
                if let Some(id) = id {
                    self.show_qr(id);
                }
            }
            WM_CHAR => self.write_out(w.0 as u16),
            WM_MOUSEMOVE => self.move_pointer(point),
            WM_MOUSELEAVE => self.point_to(None),
            WM_LBUTTONDOWN => self.go_down(point),
            WM_LBUTTONDBLCLK => {
                self.go_down(point);
                if self.pressed.get() == Some(Target::Query) {
                    // Without stretching: the pointer's next tremor would undo the selection.
                    self.go_up(point);
                    self.edit(TextEdit::select_all);
                }
            }
            WM_LBUTTONUP => self.go_up(point),
            WM_CAPTURECHANGED => self.pressed.set(None),
            WM_RBUTTONUP => match self.at_place(point) {
                Target::Item(id) | Target::Qr(id) => self.pin_app(Some(id)),
                Target::Outside => self.close(true),
                _ => {}
            },
            WM_MOUSEWHEEL => self.run((w.0 >> 16) as i16 as i32),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn process_it(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        // A copy, so the content lasts to the end even if the window is dropped along the way.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(msg, w, l) {
            return r;
        }
    }
    DefWindowProcW(h, msg, w, l)
}
