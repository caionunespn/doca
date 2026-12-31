//! The windows of the widgets. Each group of attached widgets has two: one that shows, which the pointer goes
//! through, and one with the exact outline, which takes it.
use crate::data::Data;
use crate::draw::{paint, Style};
use crate::editor::Editor;
use crate::layer::{holds, keep_below, Layer as Behind};
use crate::layout::{place, spoken, Placing, What};
use crate::menu::{self, Row};
use crate::notes::Notes;
use crate::plan::{duties, seams, settle, starts_leaving, together, Duties, Item, Screen, DOCK_GAP};
use doca_access::{Finger, Kind as Heard, Part, View as Hears};
use doca_i18n::t;
use doca_types::*;
use smooth_compose::glass::fade;
use smooth_compose::parts::glide;
use smooth_compose::{contrast, energy::is_saving, wallpaper, Backdrop, Gfx, GlassStyle, Layer, Sheet};
use smooth_motion::Motion;
use smooth_shapes::color::{rgb, vivid, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

/// Around the glass, for the shadow and for it to arrive from where it was dropped.
const MARGIN: f32 = 44.0;
const RADIUS: f32 = 22.0;
/// How far the pointer goes before a click becomes a drag, in pixels.
const SLIP: i32 = 5;
const TICK: usize = 1;
/// From how far the edges of the screen pull what is in the hand, in logical pixels, and what is moved with the keys.
const PULL: i32 = 28;
const PULL_KEYS: i32 = 12;

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetAction {
    /// Something changed place, layer or direction: see `Desk::board`.
    Blocks,
    Form(u32, bool),
    Leaves(u32, bool),
    Option(u32, String, bool),
    Removed(u32),
    Music(PieceAction),
}

/// How it is dressed, from the options and from the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manner {
    pub appearance: Appearance,
    pub texture: Texture,
}

struct Widget {
    item: Item,
    /// In logical pixels of the group's screen.
    area: Area,
    upright: bool,
    layer: Layer,
    places: Vec<Placing>,
    over: Option<usize>,
}

struct Group {
    screen: usize,
    /// In logical pixels of the screen.
    bounds: Area,
    view: HWND,
    hand: HWND,
    _target: DesktopWindowTarget,
    sheet: Sheet,
    widgets: Vec<Widget>,
    below: bool,
    /// Another group took a widget from it: its window no longer has its shape.
    torn: bool,
}

impl Drop for Group {
    fn drop(&mut self) {
        unsafe {
            for h in [self.hand, self.view] {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// A window of something still being built: an error on the way takes it along.
struct Unfinished(HWND);
impl Drop for Unfinished {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.0);
        }
    }
}

/// What is being moved, with the pointer or with the arrows.
struct Carry {
    keys: Vec<u32>,
    /// How everything was, to give up or when there is no room.
    before: Board,
    /// The pointer when it all started, and how far it went, in pixels.
    from: (i32, i32),
    gone: (i32, i32),
    hook: Option<Hook>,
    screen: usize,
    /// With the arrows, which pull less and only at the end: each press has to be seen.
    by_keys: bool,
    /// Whether an edge holds it, across and down.
    stuck: (bool, bool),
}

/// The outline of where it will attach.
struct Hint {
    window: HWND,
    _target: DesktopWindowTarget,
    layer: Layer,
    /// The size it was painted with, in pixels.
    size: (i32, i32),
}

struct Look {
    p: Palette,
    texture: Texture,
    round: f32,
    transparent: bool,
    calm: bool,
}

/// In the order of `Board::strips`.
const EDGES: [Side; 4] = [Side::Left, Side::Top, Side::Right, Side::Bottom];

struct State {
    items: Vec<Item>,
    board: Board,
    screens: Vec<Screen>,
    /// The dock and the bar.
    fixed: Vec<(usize, u32, Area)>,
    spots: Vec<Spots>,
    groups: Vec<Group>,
    manner: Manner,
    look: Option<Look>,
    /// The blurred wallpaper of each screen, only without Windows' transparency effects.
    walls: Vec<Option<Layer>>,
    /// The glass of each screen.
    styles: Vec<GlassStyle>,
    data: Data,
    notes: Notes,
    behind: Option<Behind>,
    paused: bool,
    resting: bool,
    /// Pressed, and not yet moving: where, on which widget and on which piece.
    pressed: Option<((i32, i32), u32, Option<usize>)>,
    carry: Option<Carry>,
    hint: Option<Hint>,
    strips: Vec<(isize, usize, i32, HWND)>,
    editor: Option<(u32, Editor)>,
    generation: u64,
    /// Until the widgets arrive, nothing is known about the board, and settling it would throw their places away.
    shown: bool,
}

struct Inside {
    gfx: Rc<Gfx>,
    act: Rc<dyn Fn(WidgetAction)>,
    /// Never shows; takes the pointer while something is being dragged, and the clock.
    center: HWND,
    st: RefCell<State>,
    me: RefCell<std::rc::Weak<Inside>>,
    /// The menu is open: what arrives waits.
    busy: Cell<bool>,
}

/// On the interface's thread.
pub struct Desk(Rc<Inside>);

struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    fn fresh() -> Dpi {
        Dpi(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

fn number(key: &HSTRING, name: &HSTRING) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

/// The connected ones, the primary first.
fn screens() -> Vec<Screen> {
    unsafe extern "system" fn joins(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        (*(v.0 as *mut Vec<HMONITOR>)).push(m);
        TRUE
    }
    let _dpi = Dpi::fresh();
    let mut v: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(joins), LPARAM(&mut v as *mut _ as isize));
        let first = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        v.sort_by_key(|m| *m != first);
        let read = |m: &HMONITOR| {
            let mut i = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
            GetMonitorInfoW(*m, &mut i as *mut _ as _).ok().ok()?;
            let (mut dpi, mut y) = (96, 96);
            let _ = GetDpiForMonitor(*m, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            let k = dpi as f32 / 96.0;
            let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
            // Which monitor it is, and not which socket it is in.
            let known = EnumDisplayDevicesW(PCWSTR(i.szDevice.as_ptr()), 0, &mut d, EDD_GET_DEVICE_INTERFACE_NAME).as_bool();
            let id = Some(text(&d.DeviceID)).filter(|s| known && !s.is_empty()).unwrap_or_else(|| text(&i.szDevice));
            let r = i.monitorInfo.rcMonitor;
            let whole = |px: i32| (px as f32 / k).round() as i32;
            Some(Screen { id, handle: m.0 as isize, at: (r.left, r.top), size: (whole(r.right - r.left), whole(r.bottom - r.top)), scale: k })
        };
        let mut out: Vec<Screen> = vec![];
        for mut s in v.iter().filter_map(read) {
            // Two equal monitors without a serial number.
            if out.iter().any(|o| o.id == s.id) {
                s.id += &format!("#{}", out.len());
            }
            out.push(s);
        }
        out
    }
}

/// From logical pixels of a screen to pixels, each edge rounded on its own, so that neighbors still touch.
fn pixels(s: &Screen, a: Area) -> RECT {
    let e = |v: i32| (v as f32 * s.scale).round() as i32;
    RECT { left: s.at.0 + e(a.x), top: s.at.1 + e(a.y), right: s.at.0 + e(a.x + a.w), bottom: s.at.1 + e(a.y + a.h) }
}

/// `held`, moved `gone` pixels from one screen to another. Only the corner of the group comes from the pixels: at another
/// scale each widget keeps its logical size, and so must the distance between them.
fn carried(from: &Screen, to: &Screen, held: &[(u32, Area)], gone: (i32, i32)) -> Spots {
    let whole = Area::around(held.iter().map(|p| p.1));
    let r = pixels(from, whole);
    let e = |px: i32, at: i32| ((px - at) as f32 / to.scale).round() as i32;
    let (dx, dy) = (e(r.left + gone.0, to.at.0) - whole.x, e(r.top + gone.1, to.at.1) - whole.y);
    held.iter().map(|(k, a)| (*k, a.moved(dx, dy))).collect()
}

fn window(style: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = w!("DocaWidget");
        let c = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        CreateWindowExW(style | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class_name, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)
    }
}

impl Desk {
    /// `file` is where the notes are kept.
    /// `board` is what was saved: who asks for it before the widgets arrive gets it back whole.
    pub fn new(gfx: &Rc<Gfx>, manner: Manner, status: Status, file: Option<PathBuf>, board: Board, act: Rc<dyn Fn(WidgetAction)>) -> Result<Desk> {
        let _dpi = Dpi::fresh();
        let st = State {
            items: vec![],
            board,
            screens: vec![],
            fixed: vec![],
            spots: vec![],
            groups: vec![],
            manner,
            look: None,
            walls: vec![],
            styles: vec![],
            data: Data::now(status),
            notes: Notes::open(file),
            behind: None,
            paused: false,
            resting: false,
            pressed: None,
            carry: None,
            hint: None,
            strips: vec![],
            editor: None,
            generation: 0,
            shown: false,
        };
        let d = Rc::new(Inside { gfx: gfx.clone(), act, center: window(WINDOW_EX_STYLE(0))?, st: RefCell::new(st), me: Default::default(), busy: Cell::new(false) });
        d.me.replace(Rc::downgrade(&d));
        unsafe { SetWindowLongPtrW(d.center, GWLP_USERDATA, Rc::as_ptr(&d) as isize) };
        Ok(Desk(d))
    }

    /// Which widgets there are and how. New ones find a place by themselves. `board` is where they are, when it comes
    /// from a file.
    pub fn show(&self, items: Vec<Item>, board: Option<&Board>) {
        {
            let s = &mut *self.0.st.borrow_mut();
            // Another widget may have gotten the number of notes that left.
            let keys: Vec<u32> = items.iter().map(|i| i.key).collect();
            for i in items.iter().filter(|i| i.has_notes()) {
                s.notes.adopt(i.key, &keys);
            }
            if let Some(b) = board {
                s.board = b.clone();
            } else {
                // While it is still known where they were: whoever was attached to one stays in place.
                for (q, spots) in s.screens.iter().zip(&s.spots) {
                    for (k, _) in spots.iter().filter(|p| p.0 > BAR && items.iter().all(|i| i.key != p.0)) {
                        s.board.remove(*k, &q.id, q.size, spots);
                    }
                }
            }
            s.items = items;
            s.shown = true;
        }
        self.0.arrange(None);
    }
    /// Where the dock and the bar are, in pixels, with their monitor.
    pub fn around(&self, v: &[(isize, u32, RECT)]) {
        let changed = {
            let s = &mut *self.0.st.borrow_mut();
            if s.screens.is_empty() {
                s.screens = screens();
            }
            let fixed: Vec<_> = v
                .iter()
                .filter_map(|(m, key, r)| {
                    let i = s.screens.iter().position(|s| s.handle == *m)?;
                    let q = &s.screens[i];
                    let e = |v: i32| (v as f32 / q.scale).round() as i32;
                    let g = DOCK_GAP;
                    Some((i, *key, Area { x: e(r.left - q.at.0) - g, y: e(r.top - q.at.1) - g, w: e(r.right - r.left) + 2 * g, h: e(r.bottom - r.top) + 2 * g }))
                })
                .collect();
            std::mem::replace(&mut s.fixed, fixed.clone()) != fixed
        };
        if changed && !self.0.st.borrow().items.is_empty() {
            self.0.arrange(None);
        }
    }
    /// What the widgets show changed.
    pub fn data(&self, change: impl FnOnce(&mut Data)) {
        change(&mut self.0.st.borrow_mut().data);
        self.0.refresh();
    }
    /// Another theme, screen, scale or language.
    pub fn rebuild(&self, manner: Manner) {
        {
            let s = &mut *self.0.st.borrow_mut();
            let now = screens();
            if now != s.screens {
                // Of monitors that may be gone: the docks tell again.
                s.fixed.clear();
            }
            (s.manner, s.look, s.screens, s.carry) = (manner, None, now, None);
            s.walls.clear();
            s.styles.clear();
            if let Some(h) = s.hint.take() {
                let _ = unsafe { DestroyWindow(h.window) };
            }
            s.generation += 1;
        }
        self.0.arrange(None);
    }
    /// In full screen nobody sees them: nothing is painted, and the ones in front leave.
    pub fn pause(&self, on: bool) {
        {
            let s = &mut *self.0.st.borrow_mut();
            if std::mem::replace(&mut s.paused, on) == on {
                return;
            }
            for g in s.groups.iter().filter(|g| !g.below) {
                for h in [g.view, g.hand] {
                    let _ = unsafe { ShowWindow(h, if on { SW_HIDE } else { SW_SHOWNA }) };
                }
            }
        }
        self.0.reserve();
        self.0.refresh();
    }
    /// With the screen off or locked nothing is painted either, but every window stays where it is.
    pub fn rest(&self, on: bool) {
        self.0.st.borrow_mut().resting = on;
        self.0.refresh();
        beat(self.0.center, &self.0.st.borrow());
    }
    /// Explorer may have restarted, and forgotten the strips.
    pub fn reserve_again(&self) {
        let _dpi = Dpi::fresh();
        let v: Vec<_> = self.0.st.borrow().strips.iter().map(|s| (s.1, s.2, s.3)).collect();
        for (i, px, h) in v {
            doca_taskbar::reserve(h.0 as Window, EDGES[i], px);
        }
    }
    pub fn board(&self) -> Board {
        self.0.st.borrow().board.clone()
    }
    pub fn duties(&self) -> Duties {
        let s = self.0.st.borrow();
        duties(s.groups.iter().flat_map(|g| g.widgets.iter().map(|w| (&w.item, w.upright))))
    }
    /// Some widget lists the Bluetooth devices.
    pub fn wants_devices(&self) -> bool {
        self.0.st.borrow().items.iter().any(Item::has_devices)
    }
    /// Whether one more this big would fit somewhere.
    pub fn has_room(&self, size: (i32, i32)) -> bool {
        let s = &mut *self.0.st.borrow_mut();
        if s.screens.is_empty() {
            s.screens = screens();
        }
        s.screens.iter().enumerate().any(|(i, q)| {
            let taken: Vec<Area> = s.spots.get(i).into_iter().flatten().map(|p| p.1).chain(s.fixed.iter().filter(|f| f.0 == i).map(|f| f.2)).collect();
            free_place(size, q.size, &taken).is_some()
        })
    }
    /// Only for the examples and the tests: the window that takes the pointer and its area on the screen.
    #[doc(hidden)]
    pub fn windows(&self) -> Vec<(HWND, RECT, Vec<u32>)> {
        let s = self.0.st.borrow();
        s.groups.iter().map(|g| (g.hand, pixels(&s.screens[g.screen], g.bounds), g.widgets.iter().map(|w| w.item.key).collect())).collect()
    }
    #[doc(hidden)]
    pub fn center(&self) -> HWND {
        self.0.center
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let mut s = self.0.st.borrow_mut();
        s.behind = None;
        s.groups.clear();
        if let Some(h) = s.hint.take() {
            let _ = unsafe { DestroyWindow(h.window) };
        }
        for (.., h) in s.strips.drain(..) {
            doca_taskbar::release(h.0 as Window);
            let _ = unsafe { DestroyWindow(h) };
        }
        let editor = s.editor.take();
        drop(s);
        drop(editor);
        unsafe {
            SetWindowLongPtrW(self.0.center, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.0.center);
        }
    }
}

impl State {
    fn dress(&mut self) {
        if self.look.is_some() {
            return;
        }
        let a = self.manner.appearance;
        let personal = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let contrast = contrast();
        let dark = match a.theme {
            _ if contrast.is_some() => contrast.is_some_and(|c| c.is_dark()),
            Theme::Automatic => number(personal, h!("SystemUsesLightTheme")) == Some(0),
            t => t == Theme::IsDark,
        };
        let strength = match a.pane {
            Pane::Transparent => 0.3,
            Pane::Normal => 0.44,
            Pane::Frosted => 0.82,
        } + if dark { 0.02 } else { -0.02 };
        // ABGR.
        let c = number(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
        let accent = vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff)));
        let mut animate = BOOL(1);
        let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animate as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        self.look = Some(Look {
            p: Palette::under(contrast, dark, accent, strength),
            texture: self.manner.texture,
            round: match a.corners {
                Corners::Square => 0.3,
                Corners::Regular => 1.0,
                Corners::Rounded => 1.6,
            },
            transparent: number(personal, h!("EnableTransparency")) != Some(0) && !is_saving() && contrast.is_none(),
            calm: !animate.as_bool() || is_saving(),
        });
    }
    fn motion(&self) -> Motion {
        Motion { reduced: self.look.as_ref().is_some_and(|l| l.calm), ..Default::default() }
    }
    fn widget(&self, key: u32) -> Option<(&Group, &Widget)> {
        self.groups.iter().find_map(|g| Some((g, g.widgets.iter().find(|w| w.item.key == key)?)))
    }
    fn placing(&self, i: &Item, upright: bool, gfx: &Gfx) -> Vec<Placing> {
        let measure = |s: &str, size: f32, weight: u16| gfx.shared.measure(s, size, weight, None);
        place(&i.asks(upright, self.notes.get(i.key)), &self.data, &measure)
    }
    /// Whether it still is what the person chose, and lies the same way.
    fn wears(&self, w: &Widget) -> bool {
        let upright = self.board.get(w.item.key).is_some_and(|b| b.upright) && w.item.turns();
        w.upright == upright && self.items.contains(&w.item)
    }
    fn size_of(&self, b: &Block) -> (i32, i32) {
        let widget = self.items.iter().find(|i| i.key == b.key).map(|i| i.size(b.upright));
        widget.or_else(|| self.fixed.iter().find(|f| f.1 == b.key).map(|f| (f.2.w, f.2.h))).unwrap_or_default()
    }
}

impl Inside {
    /// Settles everyone and redoes the windows of the groups that changed. `from` is some widgets, and where, in
    /// pixels, the first one comes from.
    fn arrange(&self, from: Option<(&[u32], (i32, i32))>) {
        if !self.st.borrow().shown {
            return;
        }
        let _dpi = Dpi::fresh();
        let mut say = vec![];
        {
            let s = &mut *self.st.borrow_mut();
            if s.screens.is_empty() {
                s.screens = screens();
            }
            s.dress();
            if s.walls.len() != s.screens.len() {
                let flat = s.look.as_ref().is_some_and(|l| !l.transparent && !l.p.is_contrast);
                s.walls = s.screens.iter().map(|q| if flat && !s.items.is_empty() { self.wall(q).ok() } else { None }).collect();
            }
            if s.styles.len() != s.screens.len() {
                match self.styles(s) {
                    Ok(v) => s.styles = v,
                    Err(e) => eprintln!("doca: {}", e.message()),
                }
            }
            let before = s.board.clone();
            let (spots, _) = settle(&mut s.board, &s.items, &s.screens, &s.fixed);
            s.spots = spots;
            if s.board != before {
                say.push(WidgetAction::Blocks);
            }
            let mut old = std::mem::take(&mut s.groups);
            let mut groups = vec![];
            for (n, spots) in s.spots.iter().enumerate() {
                for g in together(&s.board, spots) {
                    let below = s.board.get(s.board.lead(g[0].0)).is_some_and(|b| b.below);
                    let mut g: Spots = g;
                    g.sort_by_key(|p| p.0);
                    let bounds = Area::around(g.iter().map(|p| p.1));
                    // In pixels a side may be one longer or shorter in another place, and then what is attached to the
                    // dock, which has its own window, would show a gap.
                    let exact = s.board.root(g[0].0) <= BAR;
                    let same = |o: &Group| {
                        let (dx, dy) = (bounds.x - o.bounds.x, bounds.y - o.bounds.y);
                        !o.torn
                            && o.screen == n
                            && o.below == below
                            && o.widgets.len() == g.len()
                            && (!exact || (dx, dy) == (0, 0))
                            && o.widgets.iter().zip(&g).all(|(w, p)| w.item.key == p.0 && w.area.moved(dx, dy) == p.1 && s.wears(w))
                    };
                    let kept = old.iter().position(same).filter(|i| self.is_fresh(s, &old[*i]));
                    let came = from.and_then(|(keys, at)| {
                        let r = pixels(&s.screens[n], spot(&g, *keys.first()?)?);
                        Some((at.0 - r.left, at.1 - r.top))
                    });
                    if let Some(i) = kept {
                        let mut o = old.swap_remove(i);
                        o.bounds = bounds;
                        o.widgets.iter_mut().zip(&g).for_each(|(w, p)| w.area = p.1);
                        let g = o;
                        // It may have been let go on the way.
                        stands(&g, &s.screens[n]);
                        let _ = enters(&g, false, came, &s.motion(), s.screens[n].scale);
                        groups.push(g);
                        continue;
                    }
                    let new = g.iter().all(|p| old.iter().all(|o| o.widgets.iter().all(|w| w.item.key != p.0)));
                    match self.build(s, n, &g, below, &mut old) {
                        Ok(b) => {
                            let _ = enters(&b, new, came, &s.motion(), s.screens[n].scale);
                            groups.push(b);
                        }
                        Err(e) => eprintln!("doca: {}", e.message()),
                    }
                }
            }
            s.groups = groups;
            // Only now, so that the new one is already there.
            s.behind = None;
            drop(old);
            let v: Vec<HWND> = s.groups.iter().filter(|g| g.below).flat_map(|g| [g.hand, g.view]).collect();
            if !v.is_empty() {
                s.behind = Behind::new(v).map_err(|e| eprintln!("doca: {}", e.message())).ok();
            }
            if s.paused {
                for g in s.groups.iter().filter(|g| !g.below) {
                    let _ = unsafe { (ShowWindow(g.view, SW_HIDE), ShowWindow(g.hand, SW_HIDE)) };
                }
            }
        }
        self.reserve();
        beat(self.center, &self.st.borrow());
        say.into_iter().for_each(|a| (self.act)(a));
    }

    fn wall(&self, q: &Screen) -> Result<Layer> {
        let l = wallpaper::blurred(&self.gfx, q.size.0 as f32 * q.scale, q.size.1 as f32 * q.scale)?;
        l.brush().SetScale(Vector2 { X: wallpaper::ENLARGE, Y: wallpaper::ENLARGE })?;
        Ok(l)
    }

    fn styles(&self, s: &State) -> Result<Vec<GlassStyle>> {
        let l = s.look.as_ref().ok_or_else(Error::empty)?;
        let each = s.screens.iter().zip(&s.walls).map(|(q, wall)| {
            let backdrop = match wall {
                _ if l.transparent => Backdrop::Live,
                Some(w) => Backdrop::Wallpaper(w.brush().cast()?),
                None => Backdrop::Solid,
            };
            GlassStyle::new(&self.gfx, backdrop, q.scale, if l.p.dark { 0.85 } else { 0.5 })
        });
        each.collect()
    }

    /// Made with the look of now.
    fn is_fresh(&self, s: &State, g: &Group) -> bool {
        unsafe { GetPropW(g.view, w!("DocaVez")) }.0 as u64 == s.generation + 1
    }

    /// What is already painted in `old` is taken from there.
    fn build(&self, s: &State, n: usize, g: &Spots, below: bool, old: &mut [Group]) -> Result<Group> {
        let (q, l) = (&s.screens[n], s.look.as_ref().ok_or_else(Error::empty)?);
        let k = q.scale;
        let bounds = Area::around(g.iter().map(|p| p.1));
        let r = pixels(q, bounds);
        let m = (MARGIN * k).round() as i32;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // In pixels of the window.
        let inside = |a: Area| {
            let b = pixels(q, a);
            rect((b.left - r.left + m) as f32, (b.top - r.top + m) as f32, (b.right - b.left) as f32, (b.bottom - b.top) as f32)
        };
        let point = |p: (i32, i32)| {
            let b = inside(Area { x: p.0, y: p.1, w: 0, h: 0 });
            (b.x, b.y)
        };
        let loops: Vec<Vec<(f32, f32)>> = outline(&g.iter().map(|p| p.1).collect::<Vec<_>>()).into_iter().map(|l| l.into_iter().map(point).collect()).collect();
        let blocks: Vec<Rect> = g.iter().map(|p| inside(p.1)).collect();
        let thin = k.round().max(1.0);
        let lines: Vec<Rect> = seams(g)
            .into_iter()
            .map(|(x0, y0, x1, y1)| {
                let ((a, b), (c, d)) = (point((x0, y0)), point((x1, y1)));
                rect(a, b, (c - a).max(thin), (d - b).max(thin))
            })
            .collect();
        let style = s.styles.get(n).ok_or_else(Error::empty)?;
        let size = ((w + 2 * m) as f32, (h + 2 * m) as f32);
        let sheet = Sheet::new(&self.gfx, style, &l.p, size, &blocks, &loops, (RADIUS * l.round * k).round(), &lines)?;
        sheet.at((r.left - m - q.at.0) as f32, (r.top - m - q.at.1) as f32)?;

        let owned = (Unfinished(window(WS_EX_LAYERED | WS_EX_TRANSPARENT)?), Unfinished(window(WINDOW_EX_STYLE(0))?));
        let (view, hand) = (owned.0 .0, owned.1 .0);
        let target = unsafe {
            let _ = DwmSetWindowAttribute(view, DWMWA_USE_HOSTBACKDROPBRUSH, &BOOL(1) as *const _ as _, 4);
            // Remembers with which look it was made.
            let _ = SetPropW(view, w!("DocaVez"), Some(HANDLE((s.generation + 1) as _)));
            let target = self.gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(view, false)?;
            target.SetRoot(&sheet.root)?;
            if loops.len() > 1 || loops.iter().any(|l| l.len() > 4) {
                let each: Vec<i32> = loops.iter().map(|l| l.len() as i32).collect();
                let all: Vec<POINT> = loops.iter().flatten().map(|p| POINT { x: p.0 as i32 - m, y: p.1 as i32 - m }).collect();
                let _ = SetWindowRgn(hand, Some(CreatePolyPolygonRgn(all.as_ptr(), &each, WINDING)), false);
            }
            SetWindowLongPtrW(hand, GWLP_USERDATA, self as *const Inside as isize);
            let me = self.me.borrow().clone();
            let id = hand.0 as isize;
            doca_access::attach(hand, Finger::Drags, move || me.upgrade()?.heard(HWND(id as _)));
            target
        };
        let mut widgets = vec![];
        for (key, area) in g {
            let Some(item) = s.items.iter().find(|i| i.key == *key) else { continue };
            let upright = s.board.get(*key).is_some_and(|b| b.upright) && item.turns();
            let at = inside(*area);
            let fits = |w: &Widget| w.item.key == *key && (w.area.w, w.area.h) == (area.w, area.h) && w.over.is_none() && !w.layer.stale() && s.wears(w);
            let painted = old.iter_mut().filter(|o| self.is_fresh(s, o) && s.screens[o.screen].scale == k).find_map(|o| {
                let w = o.widgets.remove(o.widgets.iter().position(fits)?);
                o.torn = true;
                o.sheet.content.Children().and_then(|c| c.Remove(&w.layer.visual)).ok().map(|_| w)
            });
            let (layer, shows) = match painted {
                Some(w) => (w.layer, w.places),
                None => (self.gfx.layer()?, vec![]),
            };
            layer.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
            sheet.content.Children()?.InsertAtTop(&layer.visual)?;
            let w = Widget { places: s.placing(item, upright, &self.gfx), item: item.clone(), area: *area, upright, layer, over: None };
            if w.places != shows || w.layer.stale() {
                draws(&w, l, k)?;
            }
            widgets.push(w);
        }
        let after = if below { HWND_BOTTOM } else { HWND_TOPMOST };
        unsafe {
            SetWindowPos(view, Some(after), r.left - m, r.top - m, w + 2 * m, h + 2 * m, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            SetWindowPos(hand, Some(after), r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
        }
        std::mem::forget(owned);
        Ok(Group { screen: n, bounds, view, hand, _target: target, sheet, widgets, below, torn: false })
    }

    /// Paints only the widgets where something changed, and says how many.
    fn refresh(&self) -> usize {
        let s = &mut *self.st.borrow_mut();
        let mut painted = 0;
        if s.paused || s.resting || s.look.is_none() {
            return painted;
        }
        let mut groups = std::mem::take(&mut s.groups);
        for g in &mut groups {
            for w in &mut g.widgets {
                let v = s.placing(&w.item, w.upright, &self.gfx);
                if v != w.places || w.layer.stale() {
                    w.places = v;
                    painted += 1;
                    if s.look.as_ref().is_some_and(|l| draws(w, l, s.screens[g.screen].scale).is_err()) {
                        // Different from anything, so that it is painted again next time.
                        w.places.clear();
                    }
                }
            }
        }
        s.groups = groups;
        beat(self.center, s);
        painted
    }
    /// The strips of the screen where maximized windows don't go. The dock takes care of its own.
    fn reserve(&self) {
        let _dpi = Dpi::fresh();
        let s = &mut *self.st.borrow_mut();
        let mut wanted = vec![];
        if !s.paused {
            let mut b = s.board.clone();
            b.0.iter_mut().filter(|b| b.key <= BAR).for_each(|b| b.reserves = false);
            for (q, spots) in s.screens.iter().zip(&s.spots) {
                let v = b.strips(q.size, spots);
                wanted.extend((0..4).filter(|i| v[*i] > 0).map(|i| (q.handle, i, (v[i] as f32 * q.scale).round() as i32, q.at)));
            }
        }
        s.strips.retain(|(m, i, px, h)| {
            let stays = wanted.iter().any(|w| (w.0, w.1, w.2) == (*m, *i, *px));
            if !stays {
                doca_taskbar::release(h.0 as Window);
                let _ = unsafe { DestroyWindow(*h) };
            }
            stays
        });
        for (m, i, px, at) in wanted {
            if s.strips.iter().any(|o| (o.0, o.1) == (m, i)) {
                continue;
            }
            let Ok(h) = window(WS_EX_TRANSPARENT) else { continue };
            let _ = unsafe { SetWindowPos(h, None, at.0, at.1, 1, 1, SWP_NOACTIVATE | SWP_NOZORDER) };
            doca_taskbar::reserve(h.0 as Window, EDGES[i], px);
            s.strips.push((m, i, px, h));
        }
    }

    /// For the screen reader.
    fn heard(&self, hand: HWND) -> Option<Hears> {
        let s = self.st.try_borrow().ok()?;
        let g = s.groups.iter().find(|g| g.hand == hand)?;
        let k = s.screens[g.screen].scale;
        let mut parts = vec![];
        for w in &g.widgets {
            let at = rect((w.area.x - g.bounds.x) as f32, (w.area.y - g.bounds.y) as f32, w.area.w as f32, w.area.h as f32);
            let said = spoken(&w.places);
            parts.push(Part::new(Heard::Picture, if said.is_empty() { translated(&w.item.name) } else { format!("{}: {said}", translated(&w.item.name)) }, at.scale(k)));
            for p in &w.places {
                let name = match &p.what {
                    What::Button { action: PieceAction::Play, playing: true, .. } => t("Pausar"),
                    What::Button { action: PieceAction::Play, .. } => t("Tocar"),
                    What::Button { action: PieceAction::Back, .. } => t("Anterior"),
                    What::Button { action: PieceAction::Forward, .. } => t("Próxima"),
                    What::Notes(_) => t("Escrever"),
                    _ => continue,
                };
                parts.push(Part::new(Heard::Button, name, p.at.offset(at.x, at.y).scale(k)));
            }
        }
        Some(Hears { title: "Doca".into(), parts, focus: None })
    }

    /// The widget at a point of the window, and the piece that answers to a click.
    fn at(&self, hand: HWND, x: i32, y: i32) -> Option<(u32, Option<usize>)> {
        let s = self.st.borrow();
        let g = s.groups.iter().find(|g| g.hand == hand)?;
        let k = s.screens[g.screen].scale;
        let (x, y) = (x as f32 / k + g.bounds.x as f32, y as f32 / k + g.bounds.y as f32);
        let w = g.widgets.iter().find(|w| rect(w.area.x as f32, w.area.y as f32, w.area.w as f32, w.area.h as f32).contains(x, y))?;
        let (x, y) = (x - w.area.x as f32, y - w.area.y as f32);
        let i = w.places.iter().position(|p| matches!(p.what, What::Button { works: true, .. } | What::Notes(_)) && p.at.contains(x, y));
        Some((w.item.key, i))
    }

    fn hover(&self, hand: HWND, over: Option<(u32, Option<usize>)>) {
        let s = &mut *self.st.borrow_mut();
        let Some(l) = &s.look else { return };
        for g in s.groups.iter_mut().filter(|g| g.hand == hand) {
            for w in &mut g.widgets {
                let now = over.filter(|o| o.0 == w.item.key).and_then(|o| o.1);
                if std::mem::replace(&mut w.over, now) != now {
                    let _ = draws(w, l, s.screens[g.screen].scale);
                }
            }
        }
    }

    fn click(&self, key: u32, piece: usize) {
        let what = self.st.borrow().widget(key).and_then(|(_, w)| w.places.get(piece).map(|p| p.what.clone()));
        match what {
            Some(What::Button { action, .. }) => (self.act)(WidgetAction::Music(action)),
            Some(What::Notes(_)) => self.write(key),
            _ => {}
        }
    }

    fn write(&self, key: u32) {
        let _dpi = Dpi::fresh();
        // The one already open, if any, saves what it has.
        let other = self.st.borrow_mut().editor.take();
        drop(other);
        let (at, k, p, name, text) = {
            let s = self.st.borrow();
            let Some((g, w)) = s.widget(key) else { return };
            let Some(l) = &s.look else { return };
            let q = &s.screens[g.screen];
            let inset = 8;
            let a = Area { x: w.area.x + inset, y: w.area.y + inset, w: w.area.w - 2 * inset, h: w.area.h - 2 * inset };
            (pixels(q, a), q.scale, l.p, translated(&w.item.name), s.notes.get(key).to_string())
        };
        let me = self.me.borrow().clone();
        let said = Rc::new(move |text: String, last: bool| {
            let Some(d) = me.upgrade() else { return };
            if let Err(e) = d.st.borrow_mut().notes.set(key, &text) {
                eprintln!("doca: {e}");
            }
            d.refresh();
            if last {
                // It destroys itself.
                std::mem::forget(d.st.borrow_mut().editor.take());
            }
        });
        let face = self.gfx.shared.face().text;
        match Editor::open(at, k, face, &p, &name, &text, said) {
            Ok(e) => self.st.borrow_mut().editor = Some((key, e)),
            Err(e) => eprintln!("doca: {}", e.message()),
        }
    }

    // Moving.

    /// The leader takes the group along; the others leave it.
    fn pick_up(&self, key: u32, from: (i32, i32)) {
        let keys = {
            let s = &mut *self.st.borrow_mut();
            let Some(n) = s.widget(key).map(|(g, _)| g.screen) else { return };
            let before = s.board.clone();
            let all = s.board.lead(key) == key;
            let keys = if all { s.board.group(key) } else { vec![key] };
            if !all {
                let q = &s.screens[n];
                s.board.pull(key, &q.id, q.size, &s.spots[n]);
            }
            s.carry = Some(Carry { keys: keys.clone(), before, from, gone: (0, 0), hook: None, screen: n, by_keys: false, stuck: (false, false) });
            keys
        };
        self.arrange(None);
        let s = self.st.borrow();
        // In the hand it is in front of the others. The ones behind the windows stay as they are: with the desktop in
        // front (Win+D), the back is behind it.
        for g in s.groups.iter().filter(|g| !g.below && g.widgets.iter().any(|w| keys.contains(&w.item.key))) {
            for h in [g.view, g.hand] {
                let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
    }

    /// Where each one in the hand is, in logical pixels of the screen under it.
    fn in_hand(s: &State, c: &Carry) -> Spots {
        let (from, to) = (&s.screens[c.screen], &s.screens[Self::screen_under(s, c)]);
        let held: Spots = s.spots[c.screen].iter().filter(|p| c.keys.contains(&p.0)).copied().collect();
        carried(from, to, &held, c.gone)
    }
    /// The screen with the middle of what is in the hand.
    fn screen_under(s: &State, c: &Carry) -> usize {
        let r = pixels(&s.screens[c.screen], Area::around(s.spots[c.screen].iter().filter(|p| c.keys.contains(&p.0)).map(|p| p.1)));
        let (x, y) = ((r.left + r.right) / 2 + c.gone.0, (r.top + r.bottom) / 2 + c.gone.1);
        let has = |q: &Screen| {
            let a = pixels(q, Area { x: 0, y: 0, w: q.size.0, h: q.size.1 });
            x >= a.left && x < a.right && y >= a.top && y < a.bottom
        };
        s.screens.iter().position(has).unwrap_or(c.screen)
    }

    /// How far the edges of screen `n` pull the hand, in logical pixels. `None` when it would cover someone.
    fn pulled(s: &State, c: &Carry, n: usize, hand: &Spots) -> Option<(i32, i32)> {
        let whole = Area::around(hand.iter().map(|p| p.1));
        let free = |d: &(i32, i32)| !hand.iter().any(|a| s.spots[n].iter().any(|b| !c.keys.contains(&b.0) && overlap(a.1.moved(d.0, d.1), b.1)));
        let to = |pull: i32| {
            let a = snapped(whole, s.screens[n].size, pull);
            (a.x - whole.x, a.y - whole.y)
        };
        [to(if c.by_keys { PULL_KEYS } else { PULL }), to(0)].into_iter().find(free)
    }

    fn carry_to(&self, gone: (i32, i32)) {
        let _dpi = Dpi::fresh();
        let s = &mut *self.st.borrow_mut();
        let Some(mut c) = s.carry.take() else { return };
        c.gone = gone;
        let n = Self::screen_under(s, &c);
        let hand = Self::in_hand(s, &c);
        let q = &s.screens[n];
        let all: Spots = s.spots[n].iter().filter(|p| !c.keys.contains(&p.0)).copied().chain(hand.iter().copied()).collect();
        c.hook = s.board.hook(&c.keys, q.size, &all);
        // Another widget comes before the edges.
        let pulled = if c.hook.is_some() || c.by_keys { None } else { Self::pulled(s, &c, n, &hand) }.unwrap_or_default();
        let whole = Area::around(hand.iter().map(|p| p.1));
        let (at, to) = (pixels(&s.screens[c.screen], Area::around(s.spots[c.screen].iter().filter(|p| c.keys.contains(&p.0)).map(|p| p.1))), pixels(q, whole.moved(pulled.0, pulled.1)));
        let was = std::mem::replace(&mut c.stuck, (pulled.0 != 0, pulled.1 != 0));
        let gone = (if c.stuck.0 { to.left - at.left } else { gone.0 }, if c.stuck.1 { to.top - at.top } else { gone.1 });
        for g in s.groups.iter().filter(|g| g.widgets.iter().any(|w| c.keys.contains(&w.item.key))) {
            let r = pixels(&s.screens[g.screen], g.bounds);
            let m = (MARGIN * s.screens[g.screen].scale).round() as i32;
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let mut old = RECT::default();
            unsafe {
                let _ = GetWindowRect(g.hand, &mut old);
                let at = &s.screens[g.screen].at;
                let _ = g.sheet.at((r.left - m + gone.0 - at.0) as f32, (r.top - m + gone.1 - at.1) as f32);
                let _ = SetWindowPos(g.view, None, r.left - m + gone.0, r.top - m + gone.1, 0, 0, flags);
                let _ = SetWindowPos(g.hand, None, r.left + gone.0, r.top + gone.1, 0, 0, flags);
            }
            // Caught or let go: it gets there quickly, instead of jumping.
            if was != c.stuck {
                let _ = enters(g, false, Some((old.left - r.left - gone.0, old.top - r.top - gone.1)), &s.motion(), s.screens[g.screen].scale);
            }
        }
        let hint = c.hook.map(|h| pixels(q, h.area));
        s.carry = Some(c);
        let _ = self.hint(s, hint, n);
    }

    fn hint(&self, s: &mut State, at: Option<RECT>, n: usize) -> Result<()> {
        let Some(r) = at else {
            if let Some(h) = &s.hint {
                let _ = unsafe { ShowWindow(h.window, SW_HIDE) };
            }
            return Ok(());
        };
        let Some(l) = &s.look else { return Ok(()) };
        if s.hint.is_none() {
            let owned = Unfinished(window(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST)?);
            let h = owned.0;
            let target = unsafe { self.gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, true)? };
            let layer = self.gfx.layer()?;
            target.SetRoot(&layer.visual)?;
            std::mem::forget(owned);
            s.hint = Some(Hint { window: h, _target: target, layer, size: (0, 0) });
        }
        let Some(h) = &mut s.hint else { return Ok(()) };
        let k = s.screens[n].scale;
        let (w, t) = ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k);
        let size = (r.right - r.left, r.bottom - r.top);
        if h.size != size || h.layer.stale() {
            h.layer.paint(w, t, k, |q| {
                let radius = (RADIUS * l.round).min(t / 2.0);
                q.fill(q.area(), radius, l.p.accent.alpha(0.18));
                q.stroke(q.area(), radius, 2.0, l.p.accent);
            })?;
            h.size = size;
        }
        unsafe { SetWindowPos(h.window, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER) }
    }

    /// `keeps` is false when the person gave up.
    fn put_down(&self, keeps: bool) {
        let (keys, gone, changed) = {
            let s = &mut *self.st.borrow_mut();
            let Some(c) = s.carry.take() else { return };
            let n = Self::screen_under(s, &c);
            let _ = self.hint(s, None, n);
            let hand = Self::in_hand(s, &c);
            let q = s.screens[n].clone();
            let all: Spots = s.spots[n].iter().filter(|p| !c.keys.contains(&p.0)).copied().chain(hand.iter().copied()).collect();
            let before = s.board.clone();
            let corner = |r: RECT| (r.left, r.top);
            let mut from = spot(&hand, c.keys[0]).map(|a| corner(pixels(&q, a)));
            if !keeps {
                s.board = c.before;
            } else if let Some(h) = c.hook {
                // The root goes to this screen, even though the hook is what counts.
                s.board.attach(h, &all);
            } else {
                let root = s.board.root(c.keys[0]);
                match (Self::pulled(s, &c, n, &hand), spot(&hand, root)) {
                    (Some((dx, dy)), Some(a)) => {
                        if !c.by_keys {
                            // The edge already had it.
                            from = spot(&hand, c.keys[0]).map(|a| corner(pixels(&q, a.moved(dx, dy))));
                        }
                        s.board.loosen(root, &q.id, q.size, a.moved(dx, dy));
                    }
                    (None, _) => s.board = c.before,
                    _ => {}
                }
            }
            (c.keys, from, s.board != before || !keeps)
        };
        self.arrange(gone.map(|g| (keys.as_slice(), g)));
        if changed {
            (self.act)(WidgetAction::Blocks);
        }
    }

    // The menu.

    fn menu(&self, key: u32, at: (i32, i32)) {
        #[derive(Clone)]
        enum M {
            Form(bool),
            Turn,
            Below(bool),
            Reserve(bool),
            Leaves(bool),
            Option(String, bool),
            Write,
            Loosen,
            Move,
            Remove,
        }
        let Some((rows, owner, dark)) = (|| {
            let s = self.st.borrow();
            let (g, w) = s.widget(key)?;
            let q = &s.screens[g.screen];
            let block = s.board.get(key)?;
            let lead = s.board.get(s.board.lead(key))?;
            let size = |b: &Block| s.size_of(b);
            let mut v = vec![Row::Title(translated(&w.item.name))];
            if w.item.has_notes() {
                v.push(Row::MenuOption(t("Escrever").into(), M::Write));
            }
            if w.item.spec.compact != w.item.spec.full {
                v.push(Row::Mark(t("Compacto").into(), !w.item.full, M::Form(false)));
                v.push(Row::Mark(t("Completo").into(), w.item.full, M::Form(true)));
            }
            for o in &w.item.spec.options {
                let on = w.item.options.get(&o.id).copied().unwrap_or(o.on);
                v.push(Row::Mark(translated(&o.name), on, M::Option(o.id.clone(), !on)));
            }
            let mut lies = vec![];
            let turns = w.item.turns() || s.board.lead(key) == key && g.widgets.iter().any(|w| w.item.turns());
            if turns {
                if s.board.clone().turn(key, &q.id, q.size, &size) {
                    lies.push(Row::Mark(t("Em pé").into(), block.upright, M::Turn));
                } else {
                    lies.push(Row::Title(t("Em pé: não cabe na tela").into()));
                }
            }
            lies.push(Row::Mark(t("Atrás das janelas").into(), lead.below, M::Below(!lead.below)));
            if lead.key > BAR {
                let mut b = s.board.clone();
                b.0.iter_mut().for_each(|b| b.reserves = b.key == lead.key);
                let strip = b.strips(q.size, &s.spots[g.screen]);
                let long = [q.size.0, q.size.1, q.size.0, q.size.1];
                match strip.iter().zip(long).find(|p| *p.0 > 0) {
                    Some((px, long)) if px * 5 > long * 2 && !lead.reserves => lies.push(Row::Title(t("Reservar espaço: grande demais").into())),
                    None if !lead.reserves => lies.push(Row::Title(t("Reservar espaço: longe da borda").into())),
                    _ => lies.push(Row::Mark(t("Reservar espaço na tela").into(), lead.reserves, M::Reserve(!lead.reserves))),
                }
            }
            if w.item.repeats(w.upright) != Duties::default() {
                v.push(Row::Mark(t("Mostrar só aqui, e não na Doca").into(), w.item.leaves_doca, M::Leaves(!w.item.leaves_doca)));
            }
            let mut moves = vec![Row::MenuOption(t("Mover com o teclado").into(), M::Move)];
            if s.board.group(key).len() > 1 {
                moves.push(Row::MenuOption(t("Soltar do grupo").into(), M::Loosen));
            }
            let place = Row::Sub(t("Posição").into(), menu::grouped([lies, moves]));
            let v = menu::grouped([v, vec![place], vec![Row::MenuOption(t("Remover").into(), M::Remove)]]);
            Some((v, g.hand, s.look.as_ref().is_some_and(|l| l.p.dark)))
        })() else {
            return;
        };
        self.busy.set(true);
        let choice = menu::open(owner, rows, at, Side::Top, dark);
        self.busy.set(false);
        let Some(choice) = choice else { return };
        let act = |a| (self.act)(a);
        match choice {
            M::Form(full) => act(WidgetAction::Form(key, full)),
            M::Leaves(on) => act(WidgetAction::Leaves(key, on)),
            M::Option(id, on) => act(WidgetAction::Option(key, id, on)),
            M::Remove => act(WidgetAction::Removed(key)),
            M::Write => self.write(key),
            M::Move => {
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p) };
                self.pick_up(key, (p.x, p.y));
                self.st.borrow_mut().carry.iter_mut().for_each(|c| c.by_keys = true);
                let hand = self.st.borrow().widget(key).map(|(g, _)| g.hand);
                if let Some(h) = hand {
                    // The keys only arrive at the window in front.
                    let _ = unsafe { (SetForegroundWindow(h), SetFocus(Some(h))) };
                }
            }
            M::Turn | M::Below(_) | M::Reserve(_) | M::Loosen => {
                let mut leaves = None;
                {
                    let s = &mut *self.st.borrow_mut();
                    let Some(n) = s.widget(key).map(|(g, _)| g.screen) else { return };
                    let q = s.screens[n].clone();
                    let lead = s.board.lead(key);
                    match choice {
                        M::Turn => {
                            let mut b = s.board.clone();
                            b.turn(key, &q.id, q.size, &|b| s.size_of(b));
                            s.board = b;
                        }
                        M::Below(on) => _ = s.board.get_mut(lead).map(|b| b.below = on),
                        M::Reserve(on) => {
                            let _ = s.board.get_mut(lead).map(|b| b.reserves = on);
                            // No window covers it anymore, so it can take over the time and the battery too.
                            leaves = s.widget(key).filter(|(_, w)| on && !w.item.leaves_doca && !starts_leaving(&w.item) && w.item.repeats(w.upright) != Duties::default()).map(|_| key);
                        }
                        _ => {
                            s.board.pull(key, &q.id, q.size, &s.spots[n]);
                            // Away from the ones it left.
                            if let Some(a) = s.spots[n].iter().find(|p| p.0 == key).map(|p| p.1) {
                                let taken: Vec<Area> = s.spots[n].iter().filter(|p| p.0 != key).map(|p| p.1).collect();
                                if let Some(to) = free_place((a.w, a.h), q.size, &taken) {
                                    s.board.loosen(key, &q.id, q.size, to);
                                }
                            }
                        }
                    }
                }
                self.arrange(None);
                act(WidgetAction::Blocks);
                if let Some(k) = leaves {
                    act(WidgetAction::Leaves(k, true));
                }
            }
        }
    }

    fn message(&self, h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        let on_screen = || {
            let mut p = POINT { x, y };
            let _ = unsafe { ClientToScreen(h, &mut p) };
            (p.x, p.y)
        };
        if h == self.center {
            match m {
                WM_TIMER if wp.0 == TICK => _ = self.refresh(),
                WM_MOUSEMOVE => {
                    let from = self.st.borrow().carry.as_ref().map(|c| c.from);
                    if let Some(f) = from {
                        let p = on_screen();
                        self.carry_to((p.0 - f.0, p.1 - f.1));
                    }
                }
                WM_LBUTTONUP => {
                    let _ = unsafe { ReleaseCapture() };
                }
                WM_CAPTURECHANGED => self.put_down(true),
                _ => return None,
            }
            return Some(LRESULT(0));
        }
        match m {
            WM_MOUSEMOVE => {
                let pressed = self.st.borrow().pressed;
                let p = on_screen();
                match pressed {
                    Some((from, key, _)) if (p.0 - from.0).abs().max((p.1 - from.1).abs()) > SLIP => {
                        self.st.borrow_mut().pressed = None;
                        self.pick_up(key, from);
                        unsafe { SetCapture(self.center) };
                        self.carry_to((p.0 - from.0, p.1 - from.1));
                    }
                    Some(_) => {}
                    None => {
                        self.hover(h, self.at(h, x, y));
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                        let _ = unsafe { TrackMouseEvent(&mut t) };
                    }
                }
            }
            WM_MOUSELEAVE => self.hover(h, None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if self.st.borrow().carry.is_some() {
                    self.put_down(true);
                    return Some(LRESULT(0));
                }
                let at = self.at(h, x, y);
                self.st.borrow_mut().pressed = at.map(|(k, i)| (on_screen(), k, i));
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                let was = self.st.borrow_mut().pressed.take();
                let _ = unsafe { ReleaseCapture() };
                if let (Some((_, key, Some(i))), Some((k, Some(j)))) = (was, self.at(h, x, y)) {
                    if (key, i) == (k, j) {
                        self.click(key, i);
                    }
                }
            }
            WM_CAPTURECHANGED => self.st.borrow_mut().pressed = None,
            WM_RBUTTONUP => {
                if let Some((key, _)) = self.at(h, x, y).filter(|_| !self.busy.get()) {
                    self.menu(key, on_screen());
                }
            }
            WM_KEYDOWN => {
                let gone = self.st.borrow().carry.as_ref().map(|c| c.gone)?;
                let step = if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { 1 } else { 16 };
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_LEFT => self.carry_to((gone.0 - step, gone.1)),
                    VK_RIGHT => self.carry_to((gone.0 + step, gone.1)),
                    VK_UP => self.carry_to((gone.0, gone.1 - step)),
                    VK_DOWN => self.carry_to((gone.0, gone.1 + step)),
                    VK_RETURN => self.put_down(true),
                    VK_ESCAPE => self.put_down(false),
                    _ => return None,
                }
            }
            // Moving with the keys ends when the person goes somewhere else.
            WM_KILLFOCUS => {
                let mine = HWND(wp.0 as _);
                let still = self.st.borrow().groups.iter().any(|g| g.hand == mine);
                if !still {
                    self.put_down(true);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// The items of Doca come with their texts in Portuguese; the ones from the community, in whatever their author wrote.
pub fn translated(s: &str) -> String {
    match s {
        "Relógio" => t("Relógio"),
        "Calendário" => t("Calendário"),
        "Música" => t("Música"),
        "Bateria" => t("Bateria"),
        "Uso do PC" => t("Uso do PC"),
        "Notas" => t("Notas"),
        "Mostrar a data" => t("Mostrar a data"),
        "Semana começa na segunda" => t("Semana começa na segunda"),
        "Mostrar a capa" => t("Mostrar a capa"),
        "Mostrar os aparelhos" => t("Mostrar os aparelhos"),
        "Mostrar o gráfico" => t("Mostrar o gráfico"),
        "A carga do computador e dos aparelhos" => t("A carga do computador e dos aparelhos"),
        "O dia de hoje ou o mês inteiro" => t("O dia de hoje ou o mês inteiro"),
        "O que está tocando, com os botões" => t("O que está tocando, com os botões"),
        "Um papel para escrever qualquer coisa" => t("Um papel para escrever qualquer coisa"),
        "A hora grande, com a data embaixo" => t("A hora grande, com a data embaixo"),
        "Processador e memória agora e nos últimos minutos" => t("Processador e memória agora e nos últimos minutos"),
        _ => return s.into(),
    }
    .into()
}

/// The clock only runs while a song plays in some widget that shows how far it is.
fn beat(center: HWND, s: &State) {
    let runs = !s.paused && !s.resting && s.data.music.as_ref().is_some_and(|m| m.playing) && s.items.iter().any(Item::follows_song);
    unsafe {
        if runs {
            SetTimer(Some(center), TICK, 1000, None);
        } else {
            let _ = KillTimer(Some(center), TICK);
        }
    }
}

fn draws(w: &Widget, l: &Look, k: f32) -> Result<()> {
    let style = Style { p: &l.p, texture: l.texture, round: if l.round < 1.0 { 0.0 } else { l.round } };
    w.layer.paint(w.area.w as f32, w.area.h as f32, k, |q| paint(q, &w.places, &style, w.over))
}

fn stands(g: &Group, q: &Screen) {
    let r = pixels(q, g.bounds);
    let m = (MARGIN * q.scale).round() as i32;
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe {
        let _ = g.sheet.at((r.left - m - q.at.0) as f32, (r.top - m - q.at.1) as f32);
        let _ = SetWindowPos(g.view, None, r.left - m, r.top - m, 0, 0, flags);
        let _ = SetWindowPos(g.hand, None, r.left, r.top, 0, 0, flags);
    }
}

/// New ones appear; the ones that were dropped go to their place, `from` pixels away.
fn enters(g: &Group, new: bool, from: Option<(i32, i32)>, m: &Motion, k: f32) -> Result<()> {
    if new {
        return fade(&g.sheet.root, Some(0.0), 1.0, if m.reduced { Duration::ZERO } else { Duration::from_millis(180) }, Duration::ZERO);
    }
    let (Some(from), Some(spring)) = (from, m.panel()) else { return Ok(()) };
    let reach = MARGIN * k;
    let (dx, dy) = (from.0 as f32, from.1 as f32);
    if dx.abs() > reach || dy.abs() > reach {
        return Ok(());
    }
    glide(&g.sheet.root, dx, dy, None)?;
    glide(&g.sheet.root, 0.0, 0.0, Some(spring))
}

unsafe extern "system" fn receives(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING && holds(h) {
        keep_below(&mut *(lp.0 as *mut WINDOWPOS));
        return LRESULT(0);
    }
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(h, m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(h, m, wp, lp)
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
