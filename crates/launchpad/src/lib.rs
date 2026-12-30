//! The full screen of apps, with search.
mod ambience;
mod background;
mod folders;
mod grid;
mod model;
mod scene;
mod strip;
mod wheel;

use ambience::{in_pixels, Ambience};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::{t, tf};
use doca_types::{Hit, ItemLaunchpad, LaunchpadAction, LaunchpadFolder, TextEdit};
use folders::Folders;
use model::{Arrow, Model, Thing};
use scene::Scene;
use smooth_compose::Gfx;
use smooth_shapes::Rect;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const CLASS_NAME: PCWSTR = w!("DocaLaunchpad");
const HIDE: usize = 1;
const SWEEP: usize = 2;
const STOPPED: usize = 3;
const LAND: usize = 4;
/// Holding an app over another, or at the screen edge, in ms.
const HOLD: u32 = 350;
const TURN_OVER: u32 = 600;
/// In logical pixels: the hand shakes on a click, and shakes while still.
const DRAG_STARTS: f32 = 10.0;
const JITTER: f32 = 6.0;
const EDGE: f32 = 28.0;
const WARN: u32 = WM_APP + 1;

pub struct Launchpad {
    inside: Rc<Inside>,
}

/// What is under the pointer.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    App(String),
    Folder(String),
    Hit(String),
    Page(usize),
    /// The open folder's name, the rest of its card, and outside it.
    Name,
    CardView,
    Outside,
    Query,
    Blank,
}

/// An app with the button pressed on it, and then dragged.
struct DragState {
    id: String,
    start: (i32, i32),
    pointer: (i32, i32),
    moving: bool,
    over: Option<Over>,
    /// Where the pointer stopped, and whether it has stayed there long enough.
    has_stopped: (i32, i32),
    ready: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Over {
    /// Another app or a folder.
    Thing(String),
    /// An edge that turns the page; true means forward.
    Edge(bool),
    OutsideCard,
}

struct Inside {
    dock: Cell<(i32, i32)>,
    gfx: Rc<Gfx>,
    action: Rc<dyn Fn(LaunchpadAction)>,
    window: Cell<HWND>,
    target: RefCell<Option<DesktopWindowTarget>>,
    /// Never borrowed while calling Windows or `action`: both can come back here.
    scene: RefCell<Scene>,
    model: RefCell<Model>,
    is_open: Cell<bool>,
    /// The `DidClose` still has to be sent.
    warn: Cell<bool>,
    pressed: RefCell<Option<Target>>,
    drag_state: RefCell<Option<DragState>>,
    /// The pointer went down on the search and, until it comes up, stretches the selection.
    marking: Cell<bool>,
    /// The first half of a character that arrives in two messages.
    half: Cell<u16>,
    wheel: Cell<wheel::Wheel>,
    /// Enter before the results arrive: opens the first as soon as they come.
    enter: Cell<bool>,
}

impl Launchpad {
    /// On the UI thread. Actions go out through `action`, which can't call the launchpad back right away.
    pub fn fresh(gfx: &Rc<Gfx>, action: Rc<dyn Fn(LaunchpadAction)>) -> Result<Launchpad> {
        let amb = Ambience::read(gfx.generation(), (0, 0));
        let window = create_window(&amb)?;
        let made = (|| -> Result<_> {
            let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)? };
            let scene = Scene::new_one(gfx, &target, amb)?;
            scene.paint_query(&Model::default())?;
            Ok((target, scene))
        })();
        let (target, mut scene) = made.inspect_err(|_| unsafe {
            let _ = DestroyWindow(window);
        })?;
        scene.stop()?;
        let inside = Rc::new(Inside {
            gfx: gfx.clone(),
            action,
            window: Cell::new(window),
            target: RefCell::new(Some(target)),
            scene: RefCell::new(scene),
            model: Default::default(),
            is_open: Cell::new(false),
            warn: Cell::new(false),
            pressed: Default::default(),
            drag_state: Default::default(),
            marking: Cell::new(false),
            half: Cell::new(0),
            wheel: Default::default(),
            enter: Cell::new(false),
            dock: Cell::default(),
        });
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&inside) as isize) };
        let d = Rc::downgrade(&inside);
        doca_access::attach(window, doca_access::Finger::Pages, move || d.upgrade()?.heard());
        Ok(Launchpad { inside })
    }
    /// Can arrive with it open, for example when the icons finish loading.
    pub fn items(&self, items: &[ItemLaunchpad]) {
        let d = &self.inside;
        let mut scene = d.scene.borrow_mut();
        d.model.borrow_mut().replace_items(items, &scene.grid);
        let _ = scene.arrange_all(&d.model.borrow(), true, d.is_open.get());
        drop(scene);
        d.sweep_soon();
    }
    /// The saved folders, before the items. Emits no action, and the same ones again change nothing.
    pub fn folders(&self, folders: &[LaunchpadFolder]) {
        let d = &self.inside;
        {
            let (mut m, mut c) = (d.model.borrow_mut(), d.scene.borrow_mut());
            if !m.change_folders(&c.grid, |p| p.switch(folders)) {
                return;
            }
            let _ = c.arrange_all(&m, true, d.is_open.get());
        }
        d.sweep_soon();
    }
    /// The results for `text`; ignored if the search is already different.
    pub fn hits(&self, text: &str, hits: &[Hit]) {
        let d = &self.inside;
        {
            let (mut m, mut c) = (d.model.borrow_mut(), d.scene.borrow_mut());
            if !d.is_open.get() || !m.receive(text, hits, &c.grid) {
                return;
            }
            let _ = c.arrange_all(&m, true, true);
        }
        d.sweep_soon();
        // A file only opens after it has been shown: whoever pressed Enter didn't know yet which it would be.
        let file = {
            let m = d.model.borrow();
            m.hit.and_then(|a| m.hits.get(a)).is_some_and(|a| a.kind == doca_types::HitKind::File)
        };
        if d.enter.take() && !file {
            d.open_chosen();
        }
    }
    /// Leaves these pixels free for the dock, at the bottom and top.
    pub fn open(&self, dock: (i32, i32)) {
        let d = &self.inside;
        if d.is_open.get() {
            return;
        }
        d.dock.set(dock);
        if d.scene.borrow().amb != Ambience::read(d.gfx.generation(), d.dock.get()) {
            self.rebuild();
        }
        d.zero_out();
        d.warn.set(false);
        d.half.set(0);
        d.is_open.set(true);
        let h = d.window.get();
        // While still fading out, it would show up in the shot itself; the one already there will do.
        if !unsafe { IsWindowVisible(h) }.as_bool() {
            let mut c = d.scene.borrow_mut();
            let photo = background::take_photo(&c.amb);
            let _ = c.paint_background(photo);
        }
        unsafe {
            let _ = KillTimer(Some(h), HIDE);
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        // If focus escaped while the window was appearing, it is already closing.
        if d.is_open.get() {
            let _ = d.scene.borrow().go_in();
        }
    }
    pub fn close(&self) {
        self.inside.close(None);
    }
    pub fn is_open(&self) -> bool {
        self.inside.is_open.get()
    }
    pub fn rebuild(&self) {
        let _ = self.inside.rebuild();
    }
}

impl Drop for Launchpad {
    fn drop(&mut self) {
        let h = self.inside.window.get();
        self.inside.target.take();
        unsafe {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            let _ = DestroyWindow(h);
        }
    }
}

fn create_window(a: &Ambience) -> Result<HWND> {
    unsafe {
        let module = HINSTANCE::from(GetModuleHandleW(None)?);
        let class_name = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(process_it),
            hInstance: module,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // Zero the second time, when the class already exists; if it is another error, creating the window fails.
        RegisterClassExW(&class_name);
        let h =
            in_pixels(|| CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS_NAME, w!("Aplicativos"), WS_POPUP, a.x, a.y, a.w, a.h, None, None, Some(module), None))?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Inside {
    fn rebuild(&self) -> Result<()> {
        self.let_go();
        let amb = Ambience::read(self.gfx.generation(), self.dock.get());
        {
            let target = self.target.borrow();
            let Some(target) = target.as_ref() else { return Ok(()) };
            let mut new_one = Scene::new_one(&self.gfx, target, amb)?;
            let mut m = self.model.borrow_mut();
            new_one.measure(&m);
            let page = m.page.min(new_one.grid.pages(m.list.len()) - 1);
            m.page = page;
            new_one.paint_background(self.scene.borrow_mut().photo.take())?;
            new_one.paint_query(&m)?;
            new_one.arrange_all(&m, true, false)?;
            if self.is_open.get() {
                new_one.go_in()?;
            } else {
                new_one.stop()?;
            }
            *self.scene.borrow_mut() = new_one;
        }
        unsafe { SetWindowPos(self.window.get(), None, amb.x, amb.y, amb.w, amb.h, SWP_NOZORDER | SWP_NOACTIVATE) }
    }
    /// Empty search and first page.
    fn zero_out(&self) {
        let mut m = self.model.borrow_mut();
        if m.query.text.is_empty() && m.page == 0 && m.chosen.is_none() && m.opened.is_none() {
            return;
        }
        m.clear();
        let mut c = self.scene.borrow_mut();
        let _ = c.paint_query(&m).and_then(|_| c.arrange_all(&m, true, false));
    }
    fn close(&self, did_open: Option<&str>) {
        if !self.is_open.replace(false) {
            return;
        }
        self.warn.set(true);
        self.pressed.take();
        self.stop_marking();
        self.let_go();
        self.enter.set(false);
        let time = self.scene.borrow().quit(did_open).unwrap_or_default();
        let h = self.window.get();
        unsafe {
            // A few extra frames, so the window doesn't vanish before the end.
            SetTimer(Some(h), HIDE, time.as_millis() as u32 + 20, None);
            // Posted: whoever called `close` may have their own state borrowed.
            let _ = PostMessageW(Some(h), WARN, WPARAM(0), LPARAM(0));
        }
    }
    fn hide(&self) {
        let h = self.window.get();
        unsafe {
            let _ = KillTimer(Some(h), HIDE);
            if self.is_open.get() {
                return;
            }
            let _ = ShowWindow(h, SW_HIDE);
        }
        let searching = self.model.borrow().searching();
        self.zero_out();
        if searching {
            self.act(LaunchpadAction::Search(String::new()));
        }
        {
            let mut c = self.scene.borrow_mut();
            let _ = c.sweep().and_then(|_| c.stop());
        }
        self.gfx.trim();
    }
    fn sweep_soon(&self) {
        unsafe { SetTimer(Some(self.window.get()), SWEEP, 700, None) };
    }
    fn act(&self, a: LaunchpadAction) {
        (self.action)(a)
    }
    fn open_app(&self, id: String) {
        self.act(LaunchpadAction::Open(id.clone()));
        self.close(Some(&id));
    }
    fn open_hit(&self, a: Hit) {
        let id = a.id.clone();
        self.act(LaunchpadAction::OpenHit(a));
        self.close(Some(&id));
    }
    fn open_chosen(&self) {
        let m = self.model.borrow();
        let app = match &m.opened {
            Some(a) => a.chosen.and_then(|e| m.installed(&a.id).nth(e)).map(|i| i.app.id.clone()),
            None => m.chosen.and_then(|e| m.id(e)).map(Into::into),
        };
        let folder = app.clone().filter(|id| m.folders.a_single(id).is_some());
        // A result from the previous text may be a different calculation; wait for the right one.
        let hit = m.hit.filter(|_| m.up_to_date).and_then(|a| m.hits.get(a)).cloned();
        let wait_until = m.searching() && !m.up_to_date;
        drop(m);
        if let Some(id) = folder {
            return self.open_folder(&id, true, false);
        }
        match (app, hit) {
            (Some(id), _) => self.open_app(id),
            (_, Some(a)) => self.open_hit(a),
            _ => self.enter.set(wait_until),
        }
    }
    /// After changing the page or the selection.
    fn show(&self) {
        let mut c = self.scene.borrow_mut();
        let _ = c.point_to(None).and_then(|_| c.arrange_all(&self.model.borrow(), false, true));
        drop(c);
        self.sweep_soon();
    }
    fn switch_to(&self, page: Option<usize>) {
        let current = self.model.borrow().current_page();
        let went = page.is_some_and(|p| self.model.borrow_mut().switch_to(p, &self.scene.borrow().grid));
        if went {
            self.show();
            self.follow_pointer();
        } else if page != Some(current) {
            let _ = self.scene.borrow().yield_to(page.is_some());
        }
    }
    fn turn_page(&self, front: bool) {
        let p = self.model.borrow().current_page();
        self.switch_to(if front { Some(p + 1) } else { p.checked_sub(1) });
    }

    fn open_folder(&self, id: &str, choose: bool, rename: bool) {
        let did_open = self.model.borrow_mut().open_folder(id, choose);
        if did_open {
            self.show();
        }
        if did_open && rename {
            self.rename();
        }
    }
    fn close_folder(&self) {
        self.model.borrow_mut().opened = None;
        self.show();
    }
    fn rename(&self) {
        {
            let mut m = self.model.borrow_mut();
            let name = m.opened.as_ref().and_then(|a| m.folders.a_single(&a.id)).map(|p| p.info_data.name.clone());
            let (Some(a), Some(text)) = (&mut m.opened, name) else { return };
            a.text_edit.get_or_insert_with(|| {
                let mut e = TextEdit::new_one(text);
                e.select_all();
                e
            });
        }
        self.show();
    }
    fn renaming(&self) -> bool {
        self.model.borrow().opened.as_ref().is_some_and(|a| a.text_edit.is_some())
    }
    fn finish_name(&self, counts: bool) {
        let made = self.model.borrow_mut().opened.as_mut().and_then(|a| Some((a.id.clone(), a.text_edit.take()?.text.clone())));
        let Some((id, name)) = made else { return };
        if !counts || !self.change_folders(|p| p.rename(&id, &name)) {
            self.show();
        }
    }
    /// Changes the folders, shows it and notifies.
    fn change_folders(&self, f: impl FnOnce(&mut Folders) -> bool) -> bool {
        let set_of = {
            let (mut m, mut c) = (self.model.borrow_mut(), self.scene.borrow_mut());
            if !m.change_folders(&c.grid, f) {
                return false;
            }
            let _ = c.arrange_all(&m, true, true);
            m.folders.set_of()
        };
        self.sweep_soon();
        self.act(LaunchpadAction::Folders(set_of));
        true
    }

    /// The order is alphabetical: whatever changed places may have ended up far away. Go there and highlight it.
    fn go_until(&self, id: &str) {
        self.model.borrow_mut().show(id, &self.scene.borrow().grid);
        self.show();
    }

    /// True while an app follows the pointer.
    fn dragging(&self) -> bool {
        self.drag_state.borrow().as_ref().is_some_and(|a| a.moving)
    }
    fn far(&self, a: (i32, i32), b: (i32, i32), limit: f32) -> bool {
        ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32) > limit * self.scene.borrow().amb.scale
    }
    fn take_hold(&self, id: &str, start: (i32, i32)) {
        self.land();
        self.pressed.take();
        {
            let m = self.model.borrow();
            let Some(item) = m.items.iter().find(|i| i.app.id == id) else { return };
            let _ = self.scene.borrow_mut().take_hold(&Thing::app(item), (start.0 as f32, start.1 as f32));
        }
        // So that releasing outside the window, on another monitor, also gets here.
        unsafe { SetCapture(self.window.get()) };
    }
    fn over(&self, id: &str, p: (i32, i32)) -> Option<Over> {
        let target = self.at_place(p);
        let (c, m) = (self.scene.borrow(), self.model.borrow());
        if m.opened.is_some() {
            return (target == Target::Outside).then_some(Over::OutsideCard);
        }
        let x = p.0 as f32 / c.amb.scale;
        match target {
            _ if x < EDGE => (m.page > 0).then_some(Over::Edge(false)),
            _ if x > c.grid.w - EDGE => (m.page + 1 < c.grid.pages(m.list.len())).then_some(Over::Edge(true)),
            Target::App(other) | Target::Folder(other) if other != id => Some(Over::Thing(other)),
            _ => None,
        }
    }
    fn carry(&self, p: (i32, i32)) {
        let Some((id, before, has_stopped, ready)) = self.drag_state.borrow_mut().as_mut().map(|a| {
            a.pointer = p;
            (a.id.clone(), a.over.clone(), a.has_stopped, a.ready)
        }) else {
            return;
        };
        let _ = self.scene.borrow().carry((p.0 as f32, p.1 as f32));
        let over = self.over(&id, p);
        let changed = over != before;
        if !changed && (ready || !self.far(has_stopped, p, JITTER)) {
            return;
        }
        if changed {
            let mut c = self.scene.borrow_mut();
            let _ = c.aim(None);
            let outside = Some(Over::OutsideCard);
            if over == outside || before == outside {
                let _ = c.leave_card(over == outside);
            }
        }
        let delay = match over {
            Some(Over::Thing(_)) => Some(HOLD),
            Some(Over::Edge(_)) => Some(TURN_OVER),
            _ => None,
        };
        if let Some(a) = self.drag_state.borrow_mut().as_mut() {
            (a.over, a.has_stopped, a.ready) = (over, p, false);
        }
        unsafe {
            match delay {
                Some(ms) => _ = SetTimer(Some(self.window.get()), STOPPED, ms, None),
                None => _ = KillTimer(Some(self.window.get()), STOPPED),
            }
        }
    }
    /// The page turned under the dragged app: there's something else under the pointer.
    fn follow_pointer(&self) {
        let p = self.drag_state.borrow_mut().as_mut().filter(|a| a.moving).map(|a| {
            a.over = None;
            a.pointer
        });
        if let Some(p) = p {
            let _ = self.scene.borrow_mut().aim(None);
            self.carry(p);
        }
    }
    fn stopped(&self) {
        unsafe {
            let _ = KillTimer(Some(self.window.get()), STOPPED);
        }
        let over = self.drag_state.borrow_mut().as_mut().and_then(|a| {
            a.ready = true;
            a.over.clone()
        });
        match over {
            Some(Over::Thing(id)) => _ = self.scene.borrow_mut().aim(Some(&id)),
            Some(Over::Edge(front)) => self.turn_page(front),
            _ => {}
        }
    }
    fn drop_on(&self, p: (i32, i32)) {
        self.carry(p);
        let Some(a) = self.stop_drag() else { return };
        match a.over {
            Some(Over::Thing(target)) if a.ready => {
                let mut folder = None;
                self.change_folders(|p| {
                    folder = p.join_up(&a.id, &target);
                    folder.is_some()
                });
                let Some(folder) = folder else { return self.give_back() };
                self.go_until(&folder);
                let _ = self.scene.borrow_mut().swallow(&folder);
            }
            Some(Over::OutsideCard) => {
                self.model.borrow_mut().opened = None;
                self.change_folders(|p| p.remove(&a.id));
                self.go_until(&a.id);
                self.give_back();
            }
            _ => self.give_back(),
        }
    }
    /// Cancels the drag; the dropped app stays where it was.
    fn stop_drag(&self) -> Option<DragState> {
        // Before releasing the pointer, which notifies with `WM_CAPTURECHANGED` right away.
        let a = self.drag_state.take().filter(|a| a.moving)?;
        unsafe {
            let _ = KillTimer(Some(self.window.get()), STOPPED);
            let _ = ReleaseCapture();
        }
        let _ = self.scene.borrow_mut().aim(None);
        Some(a)
    }
    fn give_back(&self) {
        let c = self.scene.borrow();
        let _ = c.give_back();
        let stopped = c.amb.movement.reduced;
        drop(c);
        if stopped {
            self.land();
        } else {
            unsafe { SetTimer(Some(self.window.get()), LAND, 320, None) };
        }
    }
    fn land(&self) {
        unsafe {
            let _ = KillTimer(Some(self.window.get()), LAND);
        }
        let _ = self.scene.borrow_mut().land();
    }
    fn give_up(&self) {
        if self.stop_drag().is_some() {
            let _ = self.scene.borrow().leave_card(false);
            self.give_back();
        }
    }
    /// Gives up without animating.
    fn let_go(&self) {
        self.stop_drag();
        self.land();
    }

    /// Edits the folder name, if it's being typed, or the search. `f` also gets the maximum number of letters.
    fn edit(&self, f: impl FnOnce(&mut TextEdit, usize) -> bool) {
        let renaming = self.renaming();
        let mut m = self.model.borrow_mut();
        let before = m.query.text.clone();
        let changed = match m.opened.as_mut().and_then(|a| a.text_edit.as_mut()) {
            Some(e) => f(e, 40),
            // 64 letters no longer fit in any name.
            None => m.edit(|e| f(e, 64)),
        };
        if !changed {
            return;
        }
        if renaming {
            drop(m);
            return self.show();
        }
        let mut c = self.scene.borrow_mut();
        let _ = c.paint_query(&m);
        if m.query.text == before {
            return;
        }
        let _ = c.point_to(None).and_then(|_| c.arrange_all(&m, true, true));
        let text = m.text().to_string();
        drop((m, c));
        self.sweep_soon();
        self.enter.set(false);
        if text != before.trim() {
            self.act(LaunchpadAction::Search(text));
        }
    }
    /// The text being typed.
    fn written<T>(&self, f: impl FnOnce(&TextEdit) -> T) -> T {
        let m = self.model.borrow();
        f(m.opened.as_ref().and_then(|a| a.text_edit.as_ref()).unwrap_or(&m.query))
    }
    fn write_out(&self, unit: u16) {
        // Windows already translates Ctrl+letter, and AltGr isn't confused with it.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const ERASE: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const ERASE_WORD: u16 = 127;
        if self.dragging() {
            return;
        }
        match unit {
            CTRL_A => self.edit(|e, _| e.select_all()),
            CTRL_Z => self.edit(|e, _| e.undo()),
            CTRL_C | CTRL_X => {
                let s = self.written(|e| e.selected().to_string());
                if !s.is_empty() && doca_search::copy_out(&s).is_ok() && unit == CTRL_X {
                    self.edit(|e, _| e.erase(false, false));
                }
            }
            CTRL_V => {
                if let Some(s) = doca_search::clip_item() {
                    self.edit(|e, maximum| e.paste(s, maximum));
                }
            }
            ERASE | ERASE_WORD => self.edit(|e, _| e.erase(false, unit == ERASE_WORD)),
            0xD800..=0xDBFF => self.half.set(unit),
            _ => {
                let before = self.half.take();
                let pair = [before, unit];
                let c = char::decode_utf16(pair.into_iter().skip((before == 0) as usize)).next();
                if let Some(Ok(c)) = c {
                    self.edit(|e, maximum| e.insert(c.encode_utf8(&mut [0; 4]), maximum));
                }
            }
        }
    }
    /// The keys that move through the text. False leaves the key to the grid.
    fn text_key(&self, vk: VIRTUAL_KEY) -> bool {
        let pressed_one = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, mark_it) = (pressed_one(VK_CONTROL), pressed_one(VK_SHIFT));
        let (blank, at_the_end) = self.written(|e| (e.text.is_empty(), e.at_the_end()));
        match vk {
            _ if blank => return false,
            // With the cursor at the end of the search, left and right select in the grid.
            VK_LEFT | VK_RIGHT if at_the_end && !ctrl && !mark_it && !self.renaming() => return false,
            VK_LEFT | VK_RIGHT => self.edit(|e, _| e.step(vk == VK_RIGHT, ctrl, mark_it)),
            VK_HOME => self.edit(|e, _| e.go_to(0, mark_it)),
            VK_END => self.edit(|e, _| e.go_to(e.text.len(), mark_it)),
            VK_DELETE => self.edit(|e, _| e.erase(true, ctrl)),
            _ => return false,
        }
        true
    }
    /// Puts the search cursor under the pointer.
    fn cursor_at(&self, p: (i32, i32), mark_it: bool) {
        let i = {
            let c = self.scene.borrow();
            c.letter_at(&self.model.borrow(), p.0 as f32 / c.amb.scale)
        };
        self.edit(|e, _| e.go_to(i, mark_it));
    }
    fn key(&self, vk: VIRTUAL_KEY) -> bool {
        if self.dragging() {
            if vk == VK_ESCAPE {
                self.give_up();
            }
            return true;
        }
        if self.renaming() {
            match vk {
                VK_ESCAPE | VK_RETURN => self.finish_name(vk == VK_RETURN),
                _ => return self.text_key(vk),
            }
            return true;
        }
        if self.text_key(vk) {
            return true;
        }
        let arrow = match vk {
            VK_LEFT => Arrow::Left,
            VK_RIGHT => Arrow::Right,
            VK_UP => Arrow::Top,
            VK_DOWN => Arrow::Low,
            VK_ESCAPE => {
                let folder = self.model.borrow().opened.is_some();
                if folder {
                    self.close_folder();
                } else {
                    self.close(None);
                }
                return true;
            }
            VK_RETURN => {
                self.open_chosen();
                return true;
            }
            VK_PRIOR | VK_NEXT => {
                self.turn_page(vk == VK_NEXT);
                return true;
            }
            _ => return false,
        };
        self.enter.set(false);
        // Whoever moved into the grid stays in it with the left and right arrows.
        self.edit(|e, _| e.go_to(e.text.len(), false));
        self.model.borrow_mut().move_by(arrow, &self.scene.borrow().grid);
        self.show();
        true
    }
    fn scroll_by(&self, delta: i32) {
        let mut wheel = self.wheel.get();
        // The message's time, not the current one: turning the page can delay the following ones.
        let turns_into = wheel.spin(delta, unsafe { GetMessageTime() } as u32);
        self.wheel.set(wheel);
        if let Some(side) = turns_into {
            self.turn_page(side > 0);
        }
    }
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let (c, m) = (self.scene.try_borrow().ok()?, self.model.try_borrow().ok()?);
        let mut parts = vec![];
        let mut focus = Some(0);
        let dots = |g: &grid::Grid, n: usize, page: usize, r: Rect, parts: &mut Vec<Part>| {
            let pages = g.pages(n);
            parts.extend((0..pages).filter(|_| pages > 1).map(|i| Part::new(Heard::Tab(i == page), tf("Página {}", &[&(i + 1)]), g.point(i, pages).offset(r.x, r.y))));
        };
        if let Some(a) = &m.opened {
            let n = m.installed(&a.id).count();
            let (r, g) = c.grid.folder(n);
            let title = grid::Grid::title(r.w).offset(r.x, r.y);
            let name = m.list.iter().enumerate().find_map(|(i, _)| m.thing(i).filter(|t| t.id == a.id)).map_or(String::new(), |t| t.name.into());
            parts.push(match &a.text_edit {
                Some(e) => Part::new(Heard::Field(e.text.clone()), t("Nome da pasta"), title),
                None => Part::new(Heard::Button, name, title),
            });
            for (l, i) in m.installed(&a.id).skip(a.page * g.per_page()).take(g.per_page()).enumerate() {
                if a.text_edit.is_none() && a.chosen == Some(a.page * g.per_page() + l) {
                    focus = Some(parts.len());
                }
                parts.push(Part::new(Heard::Button, i.app.name.as_str(), g.box_rect(l).offset(r.x, r.y)));
            }
            dots(&g, n, a.page, r, &mut parts);
        } else {
            parts.push(Part::new(Heard::Field(m.query.text.clone()), t("Buscar"), c.grid.query()));
            let first = m.page * c.grid.per_page();
            for l in 0..c.grid.per_page() {
                let Some(i) = m.thing(first + l) else { break };
                if m.chosen == Some(first + l) {
                    focus = Some(parts.len());
                }
                parts.push(Part::new(Heard::Button, if i.folder { format!("{}, {}", i.name, t("Pasta")) } else { i.name.into() }, c.grid.box_rect(l)));
            }
            for (i, (h, r)) in m.hits.iter().zip(m.cards(&c.grid)).enumerate() {
                if m.hit == Some(i) {
                    focus = Some(parts.len());
                }
                parts.push(Part::new(Heard::Button, if h.detail.is_empty() { h.title.clone() } else { format!("{}, {}", h.title, h.detail) }, r));
            }
            dots(&c.grid, m.list.len(), m.page, Rect::default(), &mut parts);
        }
        parts.iter_mut().for_each(|p| p.area = p.area.scale(c.amb.scale));
        Some(Hears { title: "Launchpad".into(), parts, focus })
    }
    fn at_place(&self, p: (i32, i32)) -> Target {
        let (c, m) = (self.scene.borrow(), self.model.borrow());
        let (x, y) = (p.0 as f32 / c.amb.scale, p.1 as f32 / c.amb.scale);
        if let Some(a) = &m.opened {
            let apps = m.installed(&a.id).count();
            let (r, g) = c.grid.folder(apps);
            if !r.contains(x, y) {
                return Target::Outside;
            }
            let (x, y) = (x - r.x, y - r.y);
            let app = g.place_at(x, y).and_then(|l| m.installed(&a.id).nth(a.page * g.per_page() + l));
            return if let Some(i) = app {
                Target::App(i.app.id.clone())
            } else if let Some(p) = g.point_at_px(x, y, g.pages(apps)) {
                Target::Page(p)
            } else if grid::Grid::title(r.w).contains(x, y) {
                Target::Name
            } else {
                Target::CardView
            };
        }
        if let Some(i) = c.grid.place_at(x, y).and_then(|l| m.thing(m.page * c.grid.per_page() + l)) {
            if i.folder {
                Target::Folder(i.id.into())
            } else {
                Target::App(i.id.into())
            }
        } else if let Some(i) = m.cards(&c.grid).iter().position(|r| r.contains(x, y)) {
            Target::Hit(m.hits[i].id.clone())
        } else if let Some(p) = c.grid.point_at_px(x, y, c.grid.pages(m.list.len())) {
            Target::Page(p)
        } else if c.grid.query().contains(x, y) {
            Target::Query
        } else {
            Target::Blank
        }
    }
    fn point_to(&self, target: &Target) {
        let id = match target {
            Target::App(id) | Target::Folder(id) | Target::Hit(id) => Some(id.as_str()),
            _ => None,
        };
        let _ = self.scene.borrow_mut().point_to(id);
    }
    fn stop_marking(&self) {
        if self.marking.replace(false) {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }
    fn move_pointer(&self, p: (i32, i32)) {
        if self.marking.get() {
            return self.cursor_at(p, true);
        }
        let ready = self.drag_state.borrow().as_ref().filter(|a| !a.moving).map(|a| (a.id.clone(), a.start));
        if let Some((id, start)) = ready.filter(|(_, start)| self.far(*start, p, DRAG_STARTS)) {
            if let Some(a) = self.drag_state.borrow_mut().as_mut() {
                a.moving = true;
            }
            self.take_hold(&id, start);
        }
        if self.dragging() {
            return self.carry(p);
        }
        self.point_to(&self.at_place(p));
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window.get(), dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn go_down(&self, p: (i32, i32)) {
        let target = self.at_place(p);
        if target != Target::Name {
            self.finish_name(true);
        }
        if let Target::App(id) | Target::Folder(id) | Target::Hit(id) = &target {
            let _ = self.scene.borrow_mut().press(Some(id));
        }
        if let Target::App(id) = &target {
            // During a search there are no folders to drop into.
            let can = !self.model.borrow().searching();
            self.drag_state.replace(can.then(|| DragState { id: id.clone(), start: p, pointer: p, moving: false, over: None, has_stopped: p, ready: false }));
        }
        if target == Target::Query {
            self.cursor_at(p, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
            self.marking.set(true);
            unsafe { SetCapture(self.window.get()) };
        }
        self.pressed.replace(Some(target));
    }
    fn go_up(&self, p: (i32, i32)) {
        self.stop_marking();
        if self.dragging() {
            return self.drop_on(p);
        }
        self.drag_state.take();
        let _ = self.scene.borrow_mut().press(None);
        let before = self.pressed.take();
        let target = self.at_place(p);
        if before.as_ref() != Some(&target) {
            return;
        }
        match target {
            Target::App(id) => self.open_app(id),
            Target::Folder(id) => self.open_folder(&id, false, false),
            Target::Outside => self.close_folder(),
            Target::Name => self.rename(),
            Target::Hit(id) => {
                let hit = self.model.borrow().hits.iter().find(|a| a.id == id).cloned();
                if let Some(a) = hit {
                    self.open_hit(a);
                }
            }
            Target::Page(p) => self.switch_to(Some(p)),
            Target::Blank => self.close(None),
            Target::Query | Target::CardView => {}
        }
    }
    fn menu(&self, p: (i32, i32)) -> Result<()> {
        const OPEN: usize = 1;
        const PIN_APP: usize = 2;
        const ADMINISTRATOR: usize = 3;
        const FOLDER: usize = 4;
        const UNINSTALL: usize = 5;
        const REMOVE: usize = 6;
        if self.dragging() {
            return Ok(());
        }
        let id = match self.at_place(p) {
            Target::App(id) => id,
            Target::Folder(id) => return self.folder_menu(&id, p),
            _ => return Ok(()),
        };
        self.finish_name(true);
        let in_a_folder = self.model.borrow().opened.is_some();
        let (pinned, has_exe, of_windows_ui) = self.model.borrow().items.iter().find(|i| i.app.id == id).map_or((false, false, true), |i| (i.pinned, i.app.exe.is_some(), i.app.of_windows_ui()));
        // Zero is a separator.
        let mut options = vec![(OPEN, t("Abrir")), (PIN_APP, if pinned { t("Tirar da Doca") } else { t("Fixar na Doca") })];
        if in_a_folder {
            options.push((REMOVE, t("Tirar da pasta")));
        }
        if has_exe {
            options.extend([(0, ""), (ADMINISTRATOR, t("Executar como administrador")), (FOLDER, t("Mostrar na pasta"))]);
        }
        if !of_windows_ui {
            options.extend([(0, ""), (UNINSTALL, t("Desinstalar…"))]);
        }
        let choice = self.choose(p, &options)?;
        match choice {
            OPEN => self.open_app(id),
            PIN_APP if pinned => self.act(LaunchpadAction::Unpin(id)),
            PIN_APP => self.act(LaunchpadAction::PinApp(id)),
            // The full screen would sit in front of the Windows prompt and the folder.
            ADMINISTRATOR => {
                self.act(LaunchpadAction::AsAdmin(id.clone()));
                self.close(Some(&id));
            }
            FOLDER => {
                self.act(LaunchpadAction::ShowFolder(id));
                self.close(None);
            }
            UNINSTALL => {
                self.act(LaunchpadAction::Uninstall(id));
                self.close(None);
            }
            REMOVE => _ = self.change_folders(|p| p.remove(&id)),
            _ => {}
        }
        Ok(())
    }
    fn folder_menu(&self, id: &str, p: (i32, i32)) -> Result<()> {
        match self.choose(p, &[(1, t("Abrir")), (2, t("Renomear")), (4, t("Fixar na Doca")), (0, ""), (3, t("Desfazer pasta"))])? {
            1 => self.open_folder(id, false, false),
            2 => self.open_folder(id, false, true),
            3 => _ = self.change_folders(|p| p.undo(id)),
            4 => {
                let name = self.model.borrow().folders.a_single(id).map(|p| p.info_data.name.clone());
                if let Some(n) = name {
                    self.act(LaunchpadAction::PinGroup(n));
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// A menu with the first option in bold. Zero if nothing was chosen.
    fn choose(&self, p: (i32, i32), options: &[(usize, &str)]) -> Result<usize> {
        unsafe {
            let m = CreatePopupMenu()?;
            let assembled = options.iter().try_for_each(|&(id, name)| if id == 0 { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, MF_STRING, id, &HSTRING::from(name)) });
            let _ = SetMenuDefaultItem(m, 0, 1);
            let mut t = POINT { x: p.0, y: p.1 };
            let _ = ClientToScreen(self.window.get(), &mut t);
            let e = if assembled.is_ok() { TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, t.x, t.y, None, self.window.get(), None).0 } else { 0 };
            let _ = DestroyMenu(m);
            Ok(e as usize)
        }
    }

    fn message(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let point = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        match msg {
            WM_TIMER if w.0 == HIDE => self.hide(),
            WM_TIMER if w.0 == SWEEP => {
                unsafe {
                    let _ = KillTimer(Some(self.window.get()), SWEEP);
                }
                let _ = self.scene.borrow_mut().sweep();
            }
            WM_TIMER if w.0 == STOPPED => self.stopped(),
            WM_TIMER if w.0 == LAND => self.land(),
            WM_CAPTURECHANGED => {
                self.marking.set(false);
                self.give_up();
            }
            WARN => {
                if self.warn.replace(false) {
                    self.act(LaunchpadAction::DidClose);
                }
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CLOSE => self.close(None),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => self.close(None),
            // While fading out, it no longer reacts to anything.
            _ if !self.is_open.get() => return None,
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
            WM_CHAR => self.write_out(w.0 as u16),
            WM_MOUSEMOVE => self.move_pointer(point),
            WM_MOUSELEAVE => self.point_to(&Target::Blank),
            WM_LBUTTONDOWN => self.go_down(point),
            WM_LBUTTONDBLCLK => {
                self.go_down(point);
                // Without stretching: the pointer's next tremor would undo the selection.
                if self.marking.get() {
                    self.stop_marking();
                    self.edit(|e, _| e.select_all());
                }
            }
            WM_LBUTTONUP => self.go_up(point),
            WM_RBUTTONUP => {
                let _ = self.menu(point);
            }
            WM_MOUSEWHEEL => self.scroll_by((w.0 >> 16) as i16 as i32),
            // Horizontally, positive is to the right.
            WM_MOUSEHWHEEL => self.scroll_by(-((w.0 >> 16) as i16 as i32)),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn process_it(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        // A copy, so the content lasts to the end even if the launchpad is dropped along the way.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(msg, w, l) {
            return r;
        }
    }
    DefWindowProcW(h, msg, w, l)
}
