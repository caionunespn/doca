//! The glass dock and the status island of one monitor.
mod calc;
mod capture;
mod drop_on;
mod floating;
mod loads;
use doca_widgets::{layer, menu, Duties};
mod painting;
mod pane;
mod peeker;
mod picker;
mod preview;
mod scene;
mod settings;
mod side;
mod spaces;
mod store;
mod store_scene;
mod switcher;
mod time;
mod wheel;

use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::{t, tf};
use doca_types::{
    App, Appearance, Collapse, ControlCommand, DesktopRequest, DockAction, ItemDock, Joint, Music, OfApp, Opened, Options, PowerAction, Recent, Side, Snap, Status, StoreRequest, Theme, Timer,
    TimerRequest, TipAction, Update, Volume, Window, SIZES,
};
pub use floating::Floater;
use menu::Row;
use painting::{Corner, Piece};
use peeker::Peeker;
use preview::{Mini, Spot};
pub use scene::Ambience;
use scene::{same_icon, Kind, Scene, WhereTo};
use settings::Settings;
use smooth_compose::{contrast, energy::is_saving};
use smooth_compose::{Gfx, Thumbs};
use smooth_motion::Spring;
use smooth_shapes::color::{rgb, vivid, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
pub use store::Store;
pub use store_scene::{Bar, Button, Card, CardState, Net, StoreView, Tab};
use switcher::Switcher;
use time::AskTime;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, RegisterDragDrop, RevokeDragDrop};
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const CLEANUP: usize = 1;
const SKIP_BY: usize = 2;
const HIDE: usize = 3;
const OPEN_PREVIEW: usize = 4;
const CLOSE_PREVIEW: usize = 5;
const COLLAPSES: usize = 6;
/// The two bars, where there is a value for each.
const ICONS: usize = 0;
const CLOCK: usize = 1;
/// The strip that calls the collapsed dock back, in physical pixels.
const STRIP: f32 = 2.0;
const BETWEEN_SKIPS: u32 = 640;
const GRIP: i8 = 2;
/// The grab area of the clock bar.
const CLOCK_GRIP: i8 = 3;
/// Time to repaint at the new size, with the dock already settled at it.
const REPAINT: usize = 7;
/// Holding a file over an app brings up its window.
const BRINGS: usize = 8;
/// Resting on a thumbnail shows the window in its own place and size.
const PEEKER: usize = 9;
/// Closes the bar's volume after the pointer leaves.
const CLOSE_LEVEL: usize = 10;
/// Opens the collapsed bar, if the pointer wasn't just on its way to the grip dots.
const OPENS: usize = 11;
/// Removes the program volume from the label.
const VOLUME_VANISHES: usize = 20;
const GIVES_UP: Duration = Duration::from_secs(8);

pub struct Dock {
    d: Rc<Internal>,
    /// The clock bar, when it stands another way or in another layer.
    bar: RefCell<Option<Box<Dock>>>,
}

/// An app's recent files and tasks, or what's in a folder.
type WhoSays = Rc<dyn Fn(&App) -> OfApp>;

struct Internal {
    gfx: Rc<Gfx>,
    action: Rc<dyn Fn(DockAction)>,
    /// For who deals with the options of both bars.
    whole_action: Rc<dyn Fn(DockAction)>,
    whole: Rc<Cell<Options>>,
    only: Rc<Cell<Option<usize>>>,
    /// In the clock bar's own drawing, the one with the icons.
    icons: RefCell<Option<Weak<Internal>>>,
    /// Keeps it behind the windows.
    layer: RefCell<Option<layer::Layer>>,
    /// The one that shows and the one that takes the pointer.
    view: HWND,
    input_window: HWND,
    /// `None` is the primary one, whichever it is at the time.
    monitor: Option<isize>,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    theme: Cell<Option<bool>>,
    of_app: RefCell<Option<WhoSays>>,
    /// Only exists once used, and the window it is showing.
    peeker: RefCell<Option<Peeker>>,
    peeked: Cell<Option<Window>>,
    /// The timer's free time box, created on first use.
    time: RefCell<Option<AskTime>>,
    /// The settings window, also only when asked for.
    settings: RefCell<Option<Settings>>,
    loads: RefCell<Option<loads::CardView>>,
    /// The thumbnail that follows the pointer to somewhere else on screen.
    carried: RefCell<Option<floating::Carried>>,
    switcher: RefCell<Option<Switcher>>,
    capture: RefCell<Option<capture::CardView>>,
    tip: RefCell<Option<capture::CardView>>,
    picker: RefCell<Option<picker::Picker>>,
    /// Already has a time to disappear; later moves don't postpone it.
    vanishing: Cell<bool>,
    /// Same for the collapsed bar to open.
    opening: Cell<bool>,
    /// Where the scene's math starts in the window that takes the pointer: the top of the icon bar.
    origin: Cell<i32>,
    amb: Cell<Ambience>,
    st: RefCell<State>,
}

enum Choice {
    Action(DockAction),
    OtherTime,
    /// The space with this icon.
    Rename(App),
    Settings,
    Over,
    /// With the result showing, in About.
    FindAll,
}

#[derive(Clone, PartialEq, Debug)]
enum Target {
    Elem(String),
    Piece(Piece),
    /// The glass between the icons.
    Background,
    /// What is being pulled: -1 and 1 are the ends of the island and 0 the separator, which change the size; `GRIP` and
    /// `CLOCK_GRIP` move each bar.
    Border(i8),
    /// A window in the preview, and what of it.
    Thumbnail(Window, Spot),
    /// The glass around the thumbnails.
    CardView,
}

struct SkipBy {
    key_id: String,
    windows: usize,
    until: Instant,
}

struct DragState {
    key_id: String,
    /// From the pointer to the middle of the icon.
    grip: f32,
    /// The order of the pinned items when it started, to cancel or to know if it changed.
    before: Vec<ItemDock>,
}

/// Files coming from another program, still in hand.
struct Brought {
    files: Vec<PathBuf>,
    /// They are all folders, which can also stay in the dock.
    folders: bool,
}

/// The dock being resized or moved by hand.
struct Pull {
    side: i8,
    /// Where it started, on screen.
    x: f32,
    y: f32,
    before: Options,
    /// The middle of the island and the dock height when it started, in pixels.
    placement: (f32, i32),
    /// The width, or the height for the separator, when it started.
    measurement: f32,
}

struct State {
    /// Free pixels requested below the dock.
    gap: i32,
    pull: Option<Pull>,
    /// The size the scene was painted at; until it is rebuilt, the current one is a scale on top of it.
    painted_one: u8,
    scene: Scene,
    /// Outside the scene because the window only accepts one thumbnail owner at a time.
    thumbnails: Thumbs,
    /// Clicked the app: the preview only comes back when the pointer leaves it and returns.
    dismissed: bool,
    options: Options,
    /// Off screen, waiting for the pointer at the edge: the icon bar and the clock bar.
    is_hidden: [bool; 2],
    /// This one is in another drawing, and never shows here.
    gone: [bool; 2],
    /// The pointer's last position.
    point: (f32, f32),
    items: Vec<ItemDock>,
    /// Arrived in the middle of a drag.
    delay: Option<Vec<ItemDock>>,
    received: bool,
    titles: Vec<(Window, String)>,
    /// All of them, including those not in the dock.
    spaces: Vec<App>,
    status: Status,
    music: Option<Music>,
    timer: Option<Timer>,
    /// What a widget shows in place of the bar.
    left: Duties,
    update: Update,
    brought: Option<Brought>,
    visible: bool,
    under_pointer: Option<Target>,
    pressed: Option<(Target, (f32, f32), u32)>,
    drag_state: Option<DragState>,
    skips: Vec<SkipBy>,
    in_menu: bool,
    hearing_leave: bool,
    /// The level already requested, while the status hasn't confirmed it.
    volume: Option<f32>,
    /// What the wheel turned over the desktops and isn't a whole step yet.
    turned: f32,
    /// The volume of a program that the wheel just changed, in its label.
    volume_app: Option<(String, Volume)>,
    /// The volume is open in the bar, to be dragged.
    level: bool,
}

/// The math is in real pixels, whatever the program manifest says.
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

fn number(key_id: &HSTRING, name: &HSTRING) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key_id, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

/// The connected monitors, primary first.
pub fn monitors() -> Vec<isize> {
    unsafe extern "system" fn joins(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        (*(v.0 as *mut Vec<isize>)).push(m.0 as isize);
        TRUE
    }
    let mut v: Vec<isize> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(joins), LPARAM(&mut v as *mut _ as isize));
        let main_one = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY).0 as isize;
        v.sort_by_key(|m| *m != main_one);
    }
    v
}

fn ambience(theme: Option<bool>, manner: Appearance, side: Side, grips: bool, monitor: Option<isize>) -> Result<Ambience> {
    let _dpi = Dpi::fresh();
    let palette_colors = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe {
        let mon = monitor.map_or_else(|| MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), |m| HMONITOR(m as _));
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(mon, &mut i).ok()?;
        let (mut dpi, mut y) = (96, 96);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
        let mut animate = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animate as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        // ABGR.
        let c = number(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
        let contrast = contrast();
        let r = i.rcMonitor;
        let screen = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        let (x, background, width, height) = if side.upright() { (0, screen.2, screen.3, screen.2) } else { (r.left, r.bottom, screen.2, screen.3) };
        Ok(Ambience {
            x,
            background,
            width,
            height,
            side,
            screen,
            scale: dpi as f32 / 96.0,
            is_dark: match (theme, manner.theme) {
                (Some(t), _) => t,
                _ if contrast.is_some() => contrast.is_some_and(|c| c.is_dark()),
                (_, Theme::Automatic) => number(palette_colors, h!("SystemUsesLightTheme")) == Some(0),
                (_, t) => t == Theme::IsDark,
            },
            transparent: number(palette_colors, h!("EnableTransparency")) != Some(0) && !is_saving() && contrast.is_none(),
            highlight_text: vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))),
            contrast,
            // With the screen off Windows stops the animations, and a photo would catch their first frame.
            is_calm: !animate.as_bool() || is_saving() || cfg!(debug_assertions) && std::env::var_os("DOCA_CALM").is_some(),
            grips,
            rises: 0,
            manner,
        })
    }
}

fn window(class_name: PCWSTR, proc: WNDPROC, style_of: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW { lpfnWndProc: proc, hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        let style_of = style_of | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        CreateWindowExW(style_of, class_name, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)
    }
}

/// What each drawing sends about the options is only about the bars it has.
fn mapped(action: Rc<dyn Fn(DockAction)>, whole: Rc<Cell<Options>>, only: Rc<Cell<Option<usize>>>) -> Rc<dyn Fn(DockAction)> {
    Rc::new(move |a| match (a, only.get()) {
        (DockAction::Options(o), Some(q)) => {
            let mut o = whole.get().from_only(q == CLOCK, o);
            o.touch_edge();
            action(DockAction::Options(o))
        }
        (a, _) => action(a),
    })
}

impl Dock {
    /// On the primary monitor, on the UI thread. Actions go out through `action`, which can't call the dock back right
    /// away.
    pub fn new_one(gfx: &Rc<Gfx>, action: Rc<dyn Fn(DockAction)>) -> Result<Dock> {
        Dock::at_place(gfx, None, action)
    }
    /// Like `new_one`, on one of the `monitors`.
    pub fn on_monitor(gfx: &Rc<Gfx>, monitor: isize, action: Rc<dyn Fn(DockAction)>) -> Result<Dock> {
        Dock::at_place(gfx, Some(monitor), action)
    }
    fn at_place(gfx: &Rc<Gfx>, monitor: Option<isize>, action: Rc<dyn Fn(DockAction)>) -> Result<Dock> {
        let amb = ambience(None, Appearance::default(), Side::Bottom, true, monitor)?;
        let _dpi = Dpi::fresh();
        unsafe {
            // WS_EX_LAYERED is what lets the click pass through to other programs' windows too.
            let view = window(w!("DocaVista"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let input_window = window(w!("DocaEntrada"), Some(receives), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(view);
            })?;
            let assembles = || -> Result<Dock> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(view, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                // Below: the window's top layer belongs to the thumbnails.
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(view, false)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let mut scene = Scene::new_one(gfx, amb, None)?;
                let (whole, only) = (Rc::new(Cell::new(Options::default())), Rc::new(Cell::new(None)));
                let status = Status::default();
                scene.status(Corner { s: &status, music: None, timer: None, level: false, new_one: false, left: Duties::default() }, None)?;
                scene.items(&[], &[], false)?;
                scene.outside()?;
                root.Children()?.InsertAtTop(&scene.screen)?;
                let st = State {
                    gap: 0,
                    pull: None,
                    painted_one: 100,
                    scene,
                    thumbnails: Thumbs::new(view.0 as isize),
                    dismissed: false,
                    options: Options::default(),
                    is_hidden: [false; 2],
                    gone: [false; 2],
                    point: (0.0, 0.0),
                    items: vec![],
                    delay: None,
                    received: false,
                    titles: vec![],
                    spaces: vec![],
                    status,
                    music: None,
                    timer: None,
                    left: Duties::default(),
                    update: Update::default(),
                    level: false,
                    brought: None,
                    visible: false,
                    under_pointer: None,
                    pressed: None,
                    drag_state: None,
                    skips: vec![],
                    in_menu: false,
                    hearing_leave: false,
                    volume: None,
                    turned: 0.0,
                    volume_app: None,
                };
                Ok(Dock {
                    bar: RefCell::new(None),
                    d: Rc::new(Internal {
                        gfx: gfx.clone(),
                        action: mapped(action.clone(), whole.clone(), only.clone()),
                        whole_action: action.clone(),
                        whole,
                        only,
                        icons: RefCell::new(None),
                        layer: RefCell::new(None),
                        view,
                        input_window,
                        monitor,
                        root,
                        _target: target,
                        theme: Cell::new(None),
                        of_app: RefCell::new(None),
                        loads: RefCell::new(None),
                        carried: RefCell::new(None),
                        peeker: RefCell::new(None),
                        peeked: Cell::new(None),
                        time: RefCell::new(None),
                        settings: RefCell::new(None),
                        switcher: RefCell::new(None),
                        capture: RefCell::new(None),
                        tip: RefCell::new(None),
                        picker: RefCell::new(None),
                        vanishing: Cell::new(false),
                        opening: Cell::new(false),
                        origin: Cell::new(0),
                        amb: Cell::new(amb),
                        st: RefCell::new(st),
                    }),
                })
            };
            let dock = assembles().inspect_err(|_| {
                let _ = DestroyWindow(view);
                let _ = DestroyWindow(input_window);
            })?;
            SetWindowLongPtrW(input_window, GWLP_USERDATA, Rc::as_ptr(&dock.d) as isize);
            let d = Rc::downgrade(&dock.d);
            doca_access::attach(input_window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            // Without this the dock just doesn't receive files.
            let _ = OleInitialize(None).and_then(|_| RegisterDragDrop(input_window, &drop_on::Receives::fresh(&dock.d)));
            // At the size of the monitor, it would look like a full-screen program, and Windows would silence
            // notifications.
            for w in [view, input_window] {
                let _ = SetPropW(w, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            }
            dock.d.place_it(false);
            dock.d.region();
            dock.show(true);
            Ok(dock)
        }
    }

    pub fn items(&self, items: &[ItemDock]) {
        let d = &self.d;
        {
            let e = &mut *d.st.borrow_mut();
            if e.drag_state.is_some() {
                e.delay = Some(items.to_vec());
                return;
            }
            if e.received && equal(&e.items, items) {
                return;
            }
            let _ = e.swaps(items.to_vec(), d.view);
        }
        d.after_switch();
    }

    /// The window titles, for each app's menu and preview.
    pub fn titles(&self, titles: &[(Window, String)]) {
        {
            let e = &mut *self.d.st.borrow_mut();
            e.titles = titles.to_vec();
            if e.scene.preview.owner_window.is_none() {
                return;
            }
            let _ = e.preview_again(self.d.view);
        }
        self.d.region();
    }

    /// The icons of the saved spaces, for the background menu.
    pub fn spaces(&self, spaces: Vec<App>) {
        self.d.st.borrow_mut().spaces = spaces;
    }

    pub fn status(&self, s: &Status) {
        if let Some(b) = &*self.bar.borrow() {
            b.status(s);
        }
        {
            let e = &mut *self.d.st.borrow_mut();
            if e.status == *s {
                e.volume = None;
                return;
            }
            // Usage changes all the time, also in the middle of a wheel spin.
            if e.status.volume != s.volume {
                e.volume = None;
            }
            // With a hand on the volume, the hand wins: what arrives now is still the echo of where it was.
            let in_hand = e.status.volume.filter(|_| e.on_level());
            e.status = Status { volume: in_hand.or(s.volume), ..s.clone() };
            let _ = e.paint_corner();
            let _ = e.label_it();
        }
        self.d.region();
    }

    /// What is playing, for the right island.
    pub fn music(&self, m: Option<&Music>) {
        if let Some(b) = &*self.bar.borrow() {
            b.music(m);
        }
        self.d.st.borrow_mut().music = m.cloned();
        self.d.new_corner();
    }
    /// What a widget now shows in place of the bar.
    pub fn leave(&self, d: Duties) {
        if let Some(b) = &*self.bar.borrow() {
            b.leave(d);
        }
        if std::mem::replace(&mut self.d.st.borrow_mut().left, d) != d {
            self.d.new_corner();
        }
    }
    /// Each bar as it is at rest and in view, on screen: the icons' and the clock's.
    pub fn bars(&self) -> [RECT; 2] {
        let of_bar = self.bar.borrow().as_ref().map(|b| b.bars()[CLOCK]);
        let e = self.d.st.borrow();
        let c = &e.scene;
        let joined = c.joint != Joint::Absent;
        let [icons, clock] = [c.target(), c.status_rect].map(|r| {
            let r = if joined { c.plate_rect() } else { r };
            let (a, b) = (self.d.on_screen(r.x, r.y), self.d.on_screen(r.right(), r.bottom()));
            RECT { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
        });
        [icons, of_bar.unwrap_or(clock)]
    }
    /// The clock bar's own window, when it isn't with the icons, its side and how much it takes from there.
    pub fn own_bar(&self) -> Option<(Window, Side, i32)> {
        let b = self.bar.borrow();
        let b = b.as_ref()?;
        let e = b.d.st.borrow();
        let (r, a) = (e.scene.status_rect, e.scene.amb);
        let r = side::to_screen(a.side, a.height as f32, r.offset(0.0, b.d.origin.get() as f32));
        let (w, h) = (a.screen.2 as f32, a.screen.3 as f32);
        let takes = match a.side {
            Side::Bottom => h - r.y,
            Side::Top => r.bottom(),
            Side::Left => r.right(),
            Side::Right => w - r.x,
        };
        Some((b.window(), a.side, takes as i32))
    }
    /// The timer that is counting.
    pub fn timer(&self, t: Option<Timer>) {
        if let Some(b) = &*self.bar.borrow() {
            b.timer(t);
        }
        let was = std::mem::replace(&mut self.d.st.borrow_mut().timer, t);
        self.d.new_corner();
        // Whoever collapsed the bar also needs to know it's over.
        if t.is_some_and(|t| t.ended) && !was.is_some_and(|t| t.ended) {
            self.d.opens(CLOCK);
            self.d.schedule_collapse();
        }
    }

    pub fn update(&self, a: &Update) {
        if let Some(b) = &*self.bar.borrow() {
            b.update(a);
        }
        self.d.st.borrow_mut().update = a.clone();
        self.d.new_corner();
        if let Some(j) = self.d.settings.borrow().as_ref() {
            j.update(a);
        }
    }

    /// Who says what an app's menu offers to open. Called when the menu opens, so it has to answer fast.
    pub fn of_app(&self, f: impl Fn(&App) -> OfApp + 'static) {
        *self.d.of_app.borrow_mut() = Some(Rc::new(f));
    }

    /// Gives the icon a little hop while the app opens.
    pub fn opening(&self, id: &str) {
        let e = &mut *self.d.st.borrow_mut();
        let Some(i) = e.items.iter().find(|i| i.app.id == id) else { return };
        let windows = i.windows.len();
        // For these the window is Explorer's: there would be nothing to wait for.
        if i.app.folder().is_some() || i.app.group().is_some() || i.app.space() || i.app.trash() {
            let _ = e.scene.jumps(id);
            return;
        }
        if e.scene.motion.reduced || e.skips.iter().any(|p| p.key_id == id) {
            return;
        }
        e.skips.push(SkipBy { key_id: id.into(), windows, until: Instant::now() + GIVES_UP });
        let _ = e.scene.jumps(id);
        self.d.clock(SKIP_BY, BETWEEN_SKIPS);
    }

    pub fn show(&self, visible: bool) {
        if let Some(b) = &*self.bar.borrow() {
            b.show(visible);
        }
        let d = &self.d;
        {
            let e = &mut *d.st.borrow_mut();
            if e.visible == visible {
                return;
            }
            e.visible = visible;
            // Comes back from full screen already collapsed.
            if visible {
                for q in [ICONS, CLOCK] {
                    if e.mode(q) == Collapse::Hide {
                        e.is_hidden[q] = true;
                        let _ = e.scene.bar_out(q);
                    }
                }
            }
            let _ = e.scene.slide(visible);
        }
        unsafe {
            if visible {
                d.place_it(false);
                d.region();
                if d.st.borrow().is_hidden != [true; 2] {
                    d.show_view();
                }
                let _ = ShowWindow(d.input_window, SW_SHOWNOACTIVATE);
                d.schedule_collapse();
            } else {
                d.let_go();
                let _ = ShowWindow(d.input_window, SW_HIDE);
                // Hidden for good, the window costs nothing and doesn't get in the way of a full-screen game.
                d.clock(HIDE, 400);
            }
        }
    }

    /// The monitor, scale or theme changed: redo measurements, glass and painting.
    pub fn rebuild(&self) {
        if let Some(b) = &*self.bar.borrow() {
            b.rebuild();
        }
        self.d.let_go();
        self.drop_capture();
        self.d.gfx.recover();
        self.d.st.borrow_mut().scene.wallpaper = None;
        self.d.redo();
    }

    /// What is turned on, for the background menu and for the dock to auto-hide.
    pub fn options(&self, o: &Options) {
        self.d.whole.set(*o);
        if o.apart() {
            if let Err(e) = self.splits(o) {
                eprintln!("doca: {}", e.message());
            }
        } else {
            self.bar.take();
        }
        // Without the other window, everything stays here.
        let split = self.bar.borrow().is_some();
        let only = if split { o.only(false) } else { *o };
        self.wears(&only, split.then_some(ICONS));
    }
    /// The clock bar in a drawing of its own.
    fn splits(&self, o: &Options) -> Result<()> {
        if self.bar.borrow().is_none() {
            let d = &self.d;
            let b = Dock::at_place(&d.gfx, d.monitor, d.whole_action.clone())?;
            b.d.icons.replace(Some(Rc::downgrade(d)));
            b.d.theme.set(d.theme.get());
            {
                let e = d.st.borrow();
                b.wears(&o.only(true), Some(CLOCK));
                b.leave(e.left);
                b.status(&e.status);
                b.music(e.music.as_ref());
                b.timer(e.timer);
                b.update(&e.update);
                b.show(e.visible);
            }
            self.bar.replace(Some(Box::new(b)));
        }
        if let Some(b) = &*self.bar.borrow() {
            b.d.whole.set(*o);
            b.wears(&o.only(true), Some(CLOCK));
        }
        Ok(())
    }
    /// `only`: the bar that is here, if the other has its own drawing.
    fn wears(&self, o: &Options, only: Option<usize>) {
        let d = &self.d;
        d.only.set(only);
        let mut comes = false;
        {
            let e = &mut *d.st.borrow_mut();
            let gone = [ICONS, CLOCK].map(|q| only.is_some_and(|o| o != q));
            for q in [ICONS, CLOCK] {
                if gone[q] && !e.gone[q] {
                    e.is_hidden[q] = true;
                    let _ = e.scene.bar_out(q);
                } else if e.gone[q] && !gone[q] {
                    e.is_hidden[q] = false;
                    comes |= e.visible;
                    let _ = e.scene.slide_bar(q, true);
                }
            }
            e.gone = gone;
        }
        if comes {
            // With the other bar hidden, the window may be too.
            d.show_view();
        }
        let behind = o.behind(only == Some(CLOCK));
        if behind != d.layer.borrow().is_some() {
            // Dropped before the new place, or it would still be sent to the back.
            drop(d.layer.take());
            if behind {
                d.layer.replace(layer::Layer::new(vec![d.input_window, d.view]).map_err(|e| eprintln!("doca: {}", e.message())).ok());
            }
        }
        let manner;
        let comes_back = {
            let e = &mut *d.st.borrow_mut();
            manner = (e.options.appearance, e.options.side, e.options.grips) != (o.appearance, o.side, o.grips);
            let was = [e.mode(ICONS), e.mode(CLOCK)];
            e.options = *o;
            let _ = e.scene.placements(o).and_then(|_| e.tidy_corner());
            if e.received {
                let _ = e.stretches(e.scene.motion.panel());
            }
            [ICONS, CLOCK].map(|q| e.mode(q) != was[q])
        };
        // A bar that changed layout opens, and shortly after collapses in the new layout.
        for q in [ICONS, CLOCK] {
            if comes_back[q] {
                d.opens(q);
            }
        }
        if manner {
            d.redo();
        }
        d.check_size();
        d.place_it(true);
        d.region();
        d.schedule_collapse();
        if !o.show_capture {
            self.drop_capture();
        }
        if let Some(a) = d.settings.borrow().as_ref() {
            let (amb, p) = d.for_small_window();
            let maximum = d.st.borrow().maximum();
            a.refresh(amb, p, d.whole.get(), maximum);
        }
    }
    /// Goes back above a window of ours that just opened, so a click on the dock doesn't land on it.
    pub fn bring_on_top(&self) {
        self.d.place_it(false);
    }
    /// For a window of ours in the middle of this monitor: how it looks, and the top of the dock on the screen.
    pub fn for_window(&self) -> (Ambience, Palette, i32) {
        let d = &self.d;
        let (amb, p) = d.for_small_window();
        let top_y = d.above(d.st.borrow().scene.plate_rect().y);
        (amb, p, top_y)
    }
    /// The settings window, the same one as in the background menu.
    pub fn open_settings(&self) {
        self.d.open_settings(false);
    }
    /// Only for the example: the settings, without taking the keyboard.
    #[doc(hidden)]
    pub fn show_settings(&self, over: bool) {
        self.d.prepare_settings();
        if let Some(a) = self.d.settings.borrow().as_ref() {
            a.d.discreet.set(true);
        }
        self.d.open_settings(over);
    }
    /// Starts Alt+Tab with these windows, most recently used first.
    pub fn switch(&self, windows: Vec<Opened>, start: usize) {
        let d = &self.d;
        if d.switcher.borrow().is_none() {
            *d.switcher.borrow_mut() = Switcher::fresh(&d.gfx, d.action.clone()).ok();
        }
        if let Some(t) = d.switcher.borrow().as_ref() {
            let (amb, p) = d.for_small_window();
            t.open(amb, p, windows, start);
        }
    }
    pub fn switching(&self) -> bool {
        self.d.switcher.borrow().as_ref().is_some_and(Switcher::is_open)
    }
    pub fn switch_key(&self, vk: u16, shift: bool) {
        if let Some(t) = self.d.switcher.borrow().as_ref() {
            t.key(vk, shift);
        }
    }
    pub fn switch_choice(&self) -> Option<Window> {
        self.d.switcher.borrow().as_ref().filter(|t| t.is_open()).and_then(Switcher::chosen_one)
    }
    pub fn end_switch(&self) {
        if let Some(t) = self.d.switcher.borrow().as_ref() {
            t.close();
        }
    }

    /// The top of the icon bar, in physical screen pixels, or its bottom if there is no room above.
    pub fn top_y(&self) -> i32 {
        self.d.above(self.d.st.borrow().scene.plate_rect().y)
    }
    /// Where whatever opens from the clock bar docks, in physical screen pixels: the right edge, and the top of the
    /// bar, or its bottom, with `true`, if it is up high and what opens goes downward.
    pub fn corner(&self) -> (i32, i32, bool) {
        self.bar.borrow().as_ref().map_or(&self.d, |b| &b.d).corner(372.0)
    }
    /// The HWND that takes the pointer.
    pub fn window(&self) -> Window {
        self.d.input_window.0 as Window
    }

    /// Physical pixels the dock takes at the bottom, with the breathing room under the island, without the requested
    /// `gap`.
    pub fn height(&self) -> i32 {
        let e = self.d.st.borrow();
        let m = e.scene.m;
        let (below, above) = e.scene.stacks();
        ((m.island + m.gap + (below + above) as f32) * f32::from(e.size()) / f32::from(e.painted_one)) as i32
    }

    /// Physical pixels to leave free below the dock, and below the clock bar when it is in a drawing of its own.
    pub fn gap(&self, px: i32, clock: i32) {
        if let Some(b) = &*self.bar.borrow() {
            b.gap(clock, 0);
        }
        let was = std::mem::replace(&mut self.d.st.borrow_mut().gap, px);
        if was != px {
            self.d.place_it(false);
        }
    }

    /// Only for the example: see both themes without touching the system one.
    #[doc(hidden)]
    pub fn force_theme(&self, is_dark: bool) {
        self.d.theme.set(Some(is_dark));
        self.rebuild();
    }
    /// Only for the example: the middle of a resting icon, or of status part `n`, in the input window.
    #[doc(hidden)]
    pub fn middle(&self, id: &str) -> Option<(i32, i32)> {
        let c = &self.d.st.borrow().scene;
        let in_window = |x: f32, y: f32| {
            let p = side::to_screen(c.amb.side, c.amb.height as f32, rect(x, y + self.d.origin.get() as f32, 0.0, 0.0));
            (p.x as i32, p.y as i32)
        };
        let y = c.m.height - c.m.gap - c.m.island / 2.0;
        // A thumbnail of the open preview, as a fraction of the card.
        if let Some((a, b)) = id.strip_prefix('%').and_then(|n| n.split_once('x')) {
            let (r, a, b) = (c.preview.ret, a.parse::<f32>().ok()?, b.parse::<f32>().ok()?);
            return Some(in_window(r.x + r.w * a, r.y + r.h * b));
        }
        if id == "#pega" {
            return Some(in_window(c.status_rect.right() - c.status_rect.w + 13.0 * c.amb.scale, c.status_rect.cy()));
        }
        if let Some(n) = id.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
            let r = c.pieces.iter().filter(|p| p.0 != Piece::Grip).nth(n)?.1.offset(c.status_rect.x, c.status_rect.y);
            return Some(in_window(r.cx(), r.cy()));
        }
        c.middle_point(if id.is_empty() { scene::LAUNCHER } else { id }).map(|x| in_window(x, y))
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        drop(self.d.layer.take());
        doca_taskbar::release(self.window());
        unsafe {
            SetWindowLongPtrW(self.d.input_window, GWLP_USERDATA, 0);
            let _ = RevokeDragDrop(self.d.input_window);
            let _ = DestroyWindow(self.d.input_window);
            let _ = DestroyWindow(self.d.view);
        }
    }
}

fn equal(a: &[ItemDock], b: &[ItemDock]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| a.app == b.app && a.pinned == b.pinned && a.windows == b.windows && a.is_active == b.is_active && a.mark == b.mark && a.buttons == b.buttons && same_icon(a, b))
}

fn order_of(items: &[ItemDock]) -> Vec<String> {
    items.iter().filter(|i| i.pinned).map(|i| i.app.id.clone()).collect()
}

impl State {
    fn paint_corner(&mut self) -> Result<()> {
        self.scene.status(Corner { s: &self.status, music: self.music.as_ref(), timer: self.timer.as_ref(), level: self.level, new_one: self.has_new_version(), left: self.left }, None)
    }

    fn mode(&self, which: usize) -> Collapse {
        if self.gone[which] {
            return Collapse::Never;
        }
        self.options.mode(which == CLOCK)
    }
    /// The same corner, with or without its grip dots: depends on whether it is snapped.
    fn tidy_corner(&mut self) -> Result<()> {
        let spring = self.scene.motion.panel();
        self.scene.status(Corner { s: &self.status, music: self.music.as_ref(), timer: self.timer.as_ref(), level: self.level, new_one: self.has_new_version(), left: self.left }, spring)
    }
    /// Which bars this point calls. Hidden together, they come back together.
    fn calls(&self, x: f32, y: f32) -> [bool; 2] {
        if self.scene.joint != Joint::Absent && self.mode(ICONS) == Collapse::Hide {
            [true; 2]
        } else {
            self.scene.bars_at(x, y, STRIP)
        }
    }
    /// The volume is in hand.
    fn on_level(&self) -> bool {
        matches!(self.pressed, Some((Target::Piece(Piece::Level), _, WM_LBUTTONDOWN)))
    }
    fn closed_one(&self, which: usize) -> bool {
        self.is_hidden[which] || if which == ICONS { self.scene.compact } else { self.scene.hour_only }
    }
    /// Leaves the bar with just one icon, or opens it again.
    fn shrinks(&mut self, which: usize, sim: bool) -> Result<()> {
        if which == ICONS {
            return if self.scene.compact == sim { Ok(()) } else { self.scene.compact(sim, true) };
        }
        if std::mem::replace(&mut self.scene.hour_only, sim) == sim {
            return Ok(());
        }
        self.level &= !sim;
        let spring = if sim { self.scene.motion.retreat() } else { self.scene.motion.panel() };
        self.scene.status(Corner { s: &self.status, music: self.music.as_ref(), timer: self.timer.as_ref(), level: self.level, new_one: self.has_new_version(), left: self.left }, spring)
    }
    fn press_down(&self, target: &Target, sim: bool) -> Result<()> {
        let c = &self.scene;
        match target {
            Target::Elem(id) => c.press_down(id, sim),
            Target::Piece(_) => c.press_part(sim),
            Target::Thumbnail(..) => c.preview.press_down(sim, c.amb.scale, &c.motion),
            Target::Background | Target::Border(_) | Target::CardView => Ok(()),
        }
    }

    /// The options with the bar in hand dropped where it is now.
    fn would_drop(&self, side: i8) -> Options {
        let (c, mut o) = (&self.scene, self.options);
        if side >= GRIP {
            o.joint = c.near.filter(|_| self.gone == [false; 2]).unwrap_or(c.joint);
        }
        if side == CLOCK_GRIP && c.joint == Joint::Absent {
            (o.clock_column, o.clock_row) = calc::nearest(c.status_rect.cx(), c.raise_clock, c.clock_limits(), c.amb.clock_filled());
        }
        if side == GRIP {
            let (below, above) = c.stacks();
            (o.column, o.row) = calc::nearest(c.island_center, c.amb.rises - below, (c.limits.0, c.normal, c.limits.1), c.amb.filled() - below - above);
        }
        o.touch_edge();
        o
    }
    /// Draws where it would end up.
    fn show_destination(&self, side: i8) {
        let (c, o) = (&self.scene, self.would_drop(side));
        let (tall, top_y) = (c.amb.height as f32, (c.amb.top_y(self.gap, &c.m) - (c.amb.background - c.amb.height)) as f32);
        let r = if side == GRIP {
            let (below, above) = c.stacks();
            let x = calc::column(o.column, c.limits.0, c.normal, c.limits.1) - c.island_center;
            let plate = c.plate_rect();
            // The bottom of the group, counted from the edge it will be on.
            let foot = c.m.gap + (self.gap + calc::row(o.row, c.amb.filled() - below - above)) as f32;
            let y = if o.side == c.amb.side { tall - foot - plate.h } else { foot };
            Rect { x: plate.x + x, y, ..plate }
        } else if o.joint != Joint::Absent {
            c.stuck(o.joint).offset(0.0, top_y)
        } else {
            let r = c.clock_at_column(calc::column_of_clock(o.clock_column, o.row == o.clock_row));
            r.offset(0.0, top_y + (c.raise_clock - c.amb.clock_rise(&o)) as f32)
        };
        let _ = c.destination(Some(r));
    }

    /// The largest size at which the icons fit without shrinking; never below the minimum.
    fn maximum(&self) -> u8 {
        let a = self.scene.amb;
        self.maximum_at(a.width, a.scale * 100.0 / f32::from(self.painted_one))
    }
    fn maximum_at(&self, width: i32, scale: f32) -> u8 {
        self.scene.largest_size(width, scale).clamp(*SIZES.start(), *SIZES.end())
    }
    /// The chosen one, within what fits now.
    fn size(&self) -> u8 {
        self.options.size.clamp(*SIZES.start(), self.maximum())
    }
    fn size_at(&self, width: i32, scale: f32) -> u8 {
        self.options.size.clamp(*SIZES.start(), self.maximum_at(width, scale))
    }

    /// Shows the requested size on top of the scene painted at another.
    fn stretches(&mut self, spring: Option<Spring>) -> Result<()> {
        self.scene.stretches(f32::from(self.size()) / f32::from(self.painted_one), spring)
    }

    /// Opens this app's preview, or moves it over to it.
    fn show_preview(&mut self, key_id: &str, view: HWND) -> Result<()> {
        let item = self.items.iter().find(|i| i.app.id == key_id && !i.windows.is_empty());
        // With the dock near the top of the screen, the preview would end up outside.
        let above = self.scene.stacks().1;
        let fits = self.scene.amb.rises + self.scene.m.height as i32 + above <= self.scene.amb.height;
        let (Some(i), Some(middle_point)) = (item.filter(|_| fits), self.scene.middle_point(key_id)) else { return self.close_preview() };
        let title = |j: Window| self.titles.iter().find(|t| t.0 == j).map(|t| t.1.clone()).unwrap_or_default();
        let mini_views =
            i.windows.iter().map(|j| Mini { window: *j, title: title(*j), size: size(view, *j), buttons: i.buttons.iter().find(|b| b.0 == *j).map(|b| b.1.clone()).unwrap_or_default() }).collect();
        let c = &mut self.scene;
        let base = c.grown_top() - above as f32 - 9.0 * c.amb.scale;
        if let Some(placements) = c.preview.opens(&c.m, &c.amb, &c.motion, (middle_point, base), i, mini_views)? {
            // The scene's math starts at the dock's top, and the showing window's at the monitor's top.
            let top_y = c.amb.top_y(self.gap, &c.m) - (c.amb.background - c.amb.height);
            let placements: Vec<_> = placements.into_iter().map(|(j, r)| (j, side::to_screen(c.amb.side, c.amb.height as f32, r.offset(0.0, top_y as f32)))).collect();
            self.thumbnails.show(&placements, preview::CORNER * c.amb.scale);
        }
        self.label_it()
    }
    fn close_preview(&mut self) -> Result<()> {
        self.thumbnails.clear();
        if self.scene.preview.closes(&self.scene.motion)? {
            self.label_it()?;
        }
        Ok(())
    }
    /// The preview app's windows may have changed.
    fn preview_again(&mut self, view: HWND) -> Result<()> {
        let Some(key_id) = self.scene.preview.owner_window.clone() else { return Ok(()) };
        self.show_preview(&key_id, view)?;
        if matches!(self.under_pointer, Some(Target::Thumbnail(..) | Target::CardView)) {
            // What is under the still pointer may be something else now.
            let under_pointer = self.target_at(self.point.0, self.point.1);
            self.point_at(under_pointer, self.point.0)?;
            self.label_it()?;
        }
        Ok(())
    }

    fn swaps(&mut self, fresh_ones: Vec<ItemDock>, view: HWND) -> Result<()> {
        let animate = std::mem::replace(&mut self.received, true);
        self.skips.retain(|p| fresh_ones.iter().any(|i| i.app.id == p.key_id && i.windows.len() <= p.windows));
        let r = self.scene.items(&self.items, &fresh_ones, animate);
        self.items = fresh_ones;
        // The icon under the label may have gone or moved.
        r.and_then(|_| self.label_it()).and_then(|_| self.preview_again(view))
    }

    fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        let preview = &self.scene.preview;
        if let Some(j) = preview.at_place(x, y, self.scene.amb.scale) {
            return Some(j.map_or(Target::CardView, |(j, on_x)| Target::Thumbnail(j, on_x)));
        }
        // On the way to the card, passing over the tip of a magnified neighbor doesn't switch apps.
        let r = preview.ret;
        if preview.owner_window.is_some() && x >= r.x && x < r.right() && y >= r.y && y < self.scene.island_top() {
            return self.under_pointer.clone();
        }
        // Joined, the resizing ends are those of the group.
        let plate = self.scene.plate_rect();
        if self.scene.joint != Joint::Absent && !self.is_hidden[ICONS] && plate.contains(x, y) {
            let tip = 7.0 * self.scene.amb.scale;
            if x < plate.x + tip || x >= plate.right() - tip {
                return Some(Target::Border(if x < plate.cx() { -1 } else { 1 }));
            }
        }
        if !self.is_hidden[CLOCK] && self.scene.status_rect.contains(x, y) {
            return Some(match self.scene.part_at(x) {
                Some(Piece::Grip) => Target::Border(CLOCK_GRIP),
                p => p.map_or(Target::Background, Target::Piece),
            });
        }
        (!self.is_hidden[ICONS] && self.scene.target().contains(x, y))
            .then(|| match self.scene.elem_at(x) {
                Some(i) if self.scene.elems[i].kind != Kind::Dash => Target::Elem(self.scene.elems[i].key_id.clone()),
                Some(_) => Target::Border(0),
                None if self.scene.on_grip(x) => Target::Border(GRIP),
                None if x < self.scene.middle() => Target::Border(-1),
                None => Target::Border(1),
            })
            .or_else(|| (self.scene.joint != Joint::Absent && !self.is_hidden[ICONS] && self.scene.plate_rect().contains(x, y)).then_some(Target::Background))
    }

    /// Label and highlight according to what is under the pointer.
    fn label_it(&mut self) -> Result<()> {
        let quiet = self.in_menu || self.drag_state.is_some();
        let under_pointer = self.under_pointer.as_ref().filter(|_| !quiet);
        let piece = if let Some(Target::Piece(p)) = under_pointer { Some(*p) } else { None };
        let text = match under_pointer {
            Some(a) if self.brought.is_some() => {
                let x = if let Target::Elem(c) = a { self.scene.middle_point(c) } else { None };
                self.on_drop(a).map(|t| (t, x.unwrap_or(self.point.0), true))
            }
            Some(Target::Elem(c)) => self.scene.middle_point(c).and_then(|x| {
                let name = if c == scene::LAUNCHER { "Launchpad".into() } else { self.items.iter().find(|i| i.app.id == *c)?.app.name.clone() };
                let volume = self.volume_app.as_ref().filter(|v| v.0 == *c).map(|v| wheel::text(&name, v.1));
                Some((volume.unwrap_or(name), x, true))
            }),
            Some(Target::Piece(p)) => {
                painting::hint(*p, Corner { s: &self.status, music: self.music.as_ref(), timer: self.timer.as_ref(), level: self.level, new_one: self.has_new_version(), left: self.left }).and_then(
                    |t| {
                        let r = self.scene.pieces.iter().find(|x| x.0 == *p)?.1;
                        Some((t, self.scene.status_rect.x + r.cx(), false))
                    },
                )
            }
            _ => None,
        };
        let mini = if let Some(Target::Thumbnail(j, on_x)) = under_pointer { Some((*j, *on_x)) } else { None };
        self.scene.preview.point_at(mini, self.scene.amb.scale, &self.scene.motion)?;
        self.scene.highlight(piece)?;
        self.scene.hint(text.filter(|_| self.scene.preview.owner_window.is_none()))
    }

    /// Returns whether the region that takes the pointer changed.
    fn point_at(&mut self, under_pointer: Option<Target>, x: f32) -> Result<bool> {
        // The separator is part of the magnification too: without it, everything shrank and grew again on each pass.
        // Collapsed it doesn't count: only one icon would grow, and the bar would open in the middle of that.
        let on_island = !self.scene.compact && matches!(under_pointer, Some(Target::Elem(_) | Target::Border(0)));
        // With the pointer on the card, its icon stays magnified.
        let changed = if matches!(under_pointer, Some(Target::Thumbnail(..) | Target::CardView)) {
            false
        } else if on_island {
            self.scene.lens(x)?
        } else {
            self.scene.release_lens()?
        };
        if self.under_pointer != under_pointer {
            if !matches!(under_pointer, Some(Target::Thumbnail(..) | Target::CardView)) {
                self.dismissed = false;
            }
            self.under_pointer = under_pointer;
            self.label_it()?;
        }
        Ok(changed)
    }

    fn drag_to(&mut self, x: f32) -> Result<()> {
        let Some(a) = &self.drag_state else { return Ok(()) };
        let x = x - a.grip;
        self.scene.drag_to(&a.key_id, x)?;
        let (start, cell_size) = self.scene.cells();
        let Some(de) = self.items.iter().position(|i| i.app.id == a.key_id) else { return Ok(()) };
        // One that is only open becomes pinned when it moves among the pinned ones, and reverts if it leaves.
        let was_pinned = a.before.iter().any(|i| i.pinned && i.app.id == a.key_id);
        let others = self.items.iter().filter(|i| i.pinned && i.app.id != a.key_id).count();
        let pinned = was_pinned || x < start + cell_size * (others as f32 + 0.5);
        let dest = if pinned {
            calc::destination(x, start, cell_size, others + 1)
        } else {
            let before = a.before.iter().position(|i| i.app.id == a.key_id).unwrap_or(de);
            before.min(self.items.len() - 1)
        };
        if de != dest || self.items[de].pinned != pinned {
            let before = self.items.clone();
            self.items[de].pinned = pinned;
            calc::move_by(&mut self.items, de, dest);
            self.scene.items(&before, &self.items, true)?;
        }
        Ok(())
    }

    /// What happens to the files dropped here, or `None` if nothing.
    fn on_drop(&self, target: &Target) -> Option<String> {
        let brought = self.brought.as_ref()?;
        match target {
            Target::Elem(c) if c != scene::LAUNCHER => {
                let a = &self.items.iter().find(|i| i.app.id == *c)?.app;
                if a.group().is_some() || a.space() {
                    return None;
                }
                Some(match a.folder() {
                    _ if a.trash() => t("Mover para a Lixeira").into(),
                    Some(_) => tf("Mover para {}", &[&a.name]),
                    None => tf("Abrir com {}", &[&a.name]),
                })
            }
            Target::Elem(_) | Target::Border(_) if brought.folders => Some(t("Fixar na dock").into()),
            _ => None,
        }
    }

    fn has_new_version(&self) -> bool {
        matches!(self.update, Update::HasSome(_))
    }

    fn of_timer(&self) -> Vec<Row<Choice>> {
        let op = |name: &str, p| Row::MenuOption(name.into(), Choice::Action(DockAction::Timer(p)));
        let mut v = vec![];
        if let Some(timer) = self.timer {
            if !timer.ended {
                v.push(op(if timer.paused { t("Continuar") } else { t("Pausar") }, TimerRequest::PauseResume));
            }
            v.extend([op(t("Parar"), TimerRequest::Stop), Row::Dash]);
        }
        v.extend([5, 10, 15, 30, 60].map(|m| op(&tf("{} minutos", &[&m]), TimerRequest::Begin(m * 60))));
        v.push(op(t("Pomodoro (25 e 5)"), TimerRequest::Pomodoro));
        v.push(Row::Dash);
        v.push(Row::MenuOption(t("Outro tempo…").into(), Choice::OtherTime));
        v
    }

    /// Which side of the screen, and in front or behind.
    fn of_places(&self, clock: bool) -> Vec<Row<DockAction>> {
        const SIDES: [(Side, &str); 4] = [(Side::Bottom, "Embaixo"), (Side::Top, "Em cima"), (Side::Left, "À esquerda"), (Side::Right, "À direita")];
        let (o, free) = (self.options, self.options.joint == Joint::Absent);
        let mut v = vec![];
        if clock {
            v.push(Row::Mark(t("Junto da dock").into(), o.clock_side.is_none(), DockAction::Options(Options { clock_side: None, clock_column: 2, clock_row: 0, ..o })));
        }
        for (s, name) in SIDES {
            // Standing up, the middle; lying down, the usual corner.
            let there = if clock {
                Options { clock_side: Some(s), clock_column: if s.upright() { 0 } else { 2 }, clock_row: 0, joint: Joint::Absent, ..o }
            } else {
                let mut n = o;
                n.orient(s.upright());
                Options { side: s, ..n }
            };
            let now = if clock { o.clock_side == Some(s) } else { o.side == s };
            v.push(Row::Mark(t(name).into(), now, DockAction::Options(there)));
        }
        v.push(Row::Dash);
        let behind = o.behind(clock);
        let there = if clock && free { Options { clock_behind: !behind, ..o } } else { Options { icons_behind: !behind, clock_behind: if free { o.clock_behind } else { !behind }, ..o } };
        v.push(Row::Mark(t("Atrás das janelas").into(), behind, DockAction::Options(there)));
        v
    }

    fn rows(&self, over: &Target, OfApp { recents, tasks }: OfApp) -> Vec<Row<Choice>> {
        let action = |v: Vec<Row<DockAction>>| v.into_iter().map(|l| l.map(&Choice::Action)).collect();
        let mut v = vec![];
        if let Target::Thumbnail(j, _) = over {
            v = snaps(*j);
            v.push(Row::MenuOption(t("Janela flutuante").into(), DockAction::FloatWindow(*j)));
            v.push(Row::Dash);
            v.push(Row::MenuOption(t("Fechar janela").into(), DockAction::CloseOneWindow(*j)));
            return action(v);
        }
        if let Target::Piece(Piece::Timer | Piece::Clock) = over {
            return self.of_timer();
        }
        if let (Target::Piece(Piece::Keyboard), Some(keyboard)) = (over, &self.status.keyboard) {
            v.extend(keyboard.everything.iter().enumerate().map(|(i, e)| Row::Mark(e.name.clone(), i == keyboard.current, DockAction::UseKeyboard(e.id))));
            v.extend([Row::Dash, Row::MenuOption(t("Idioma e região").into(), DockAction::OpenSetting("ms-settings:regionlanguage"))]);
            return action(v);
        }
        if let Target::Piece(Piece::Desktops) = over {
            return action(self.of_desktops());
        }
        if let Target::Piece(Piece::Drives) = over {
            for d in &self.status.drives {
                let op = |name: &str, a| Row::MenuOption(name.into(), DockAction::Tip(a));
                v.push(Row::Title(painting::drive_name(d)));
                v.extend([op(t("Abrir"), TipAction::OpenDrive(d.letter)), op(t("Ejetar"), TipAction::EjectDrive(d.letter)), Row::Dash]);
            }
            v.pop();
            return action(v);
        }
        let Target::Elem(id) = over else {
            let o = self.options;
            let store = Row::MenuOption(t("Loja…").into(), Choice::Action(DockAction::Store(StoreRequest::Open)));
            let mut out = vec![Row::MenuOption(t("Configurações…").into(), Choice::Settings), store, Row::Sub(t("Timer").into(), self.of_timer()), self.of_spaces()];
            if (o.column, o.row, o.clock_column, o.clock_row, o.joint) != (0, 0, 2, 0, Joint::Absent) {
                v.push(Row::MenuOption(t("Voltar ao lugar normal").into(), DockAction::Options(Options { column: 0, row: 0, clock_column: 2, clock_row: 0, joint: Joint::Absent, ..o })));
            }
            let of_clock = self.gone[ICONS] || matches!(over, Target::Piece(_) | Target::Border(CLOCK_GRIP));
            v.push(Row::Sub(if of_clock { t("Lugar da barra") } else { t("Lugar da dock") }.into(), self.of_places(of_clock)));
            v.push(Row::Dash);
            v.push(Row::MenuOption(t("Mostrar a área de trabalho").into(), DockAction::ShowDesktop));
            v.push(Row::Sub(t("Áreas de trabalho").into(), self.of_desktops()));
            v.push(Row::Mark(t("Lixeira na dock").into(), self.items.iter().any(|i| i.app.trash()), DockAction::ToggleTrash));
            let downloads = self.items.iter().any(|i| i.app.folder().is_some_and(|p| p.ends_with("Downloads")));
            v.push(Row::Mark(t("Downloads na dock").into(), downloads, DockAction::ToggleDownloads));
            v.push(Row::Dash);
            if o.keep_clips {
                v.push(Row::MenuOption(t("Copiados").into(), DockAction::OpenClips));
            }
            v.push(Row::MenuOption(t("Pegar uma cor da tela").into(), DockAction::PickColor));
            v.push(Row::MenuOption(t("Gerenciador de Tarefas").into(), DockAction::OpenTaskManager));
            v.push(Row::Dash);
            out.extend(action(v));
            if let Update::HasSome(version) = &self.update {
                out.push(Row::MenuOption(tf("Atualizar para a {}", &[version]), Choice::Action(DockAction::Refresh)));
            } else {
                out.push(Row::MenuOption(t("Procurar atualização").into(), Choice::FindAll));
            }
            out.push(Row::MenuOption(t("Sobre a Doca").into(), Choice::Over));
            out.push(Row::MenuOption(t("Sair da Doca").into(), Choice::Action(DockAction::Quit)));
            return out;
        };
        let Some(i) = self.items.iter().find(|i| i.app.id == *id) else {
            let op = |name: &str, a| Row::MenuOption(name.into(), a);
            return action(vec![
                op(t("Abrir Launchpad"), DockAction::OpenLaunchpad),
                Row::Dash,
                op(t("Configurações"), DockAction::OpenSetting("ms-settings:")),
                op(t("Aplicativos instalados"), DockAction::OpenSetting("ms-settings:appsfeatures")),
                op(t("Gerenciador de Tarefas"), DockAction::OpenTaskManager),
                Row::Dash,
                op(t("Bloquear"), DockAction::PowerAction(PowerAction::LockScreen)),
                op(t("Suspender"), DockAction::PowerAction(PowerAction::Suspend)),
                op(t("Reiniciar…"), DockAction::PowerAction(PowerAction::Restart)),
                op(t("Desligar…"), DockAction::PowerAction(PowerAction::TurnOff)),
                Row::Dash,
                op(t("Sair da Doca"), DockAction::Quit),
            ]);
        };
        if i.app.space() {
            return spaces::rows(&i.app, true);
        }
        if i.app.group().is_some() {
            v.push(Row::MenuOption(t("Abrir todos").into(), DockAction::Clicked(id.clone())));
            v.push(Row::Dash);
            v.extend(recents.into_iter().map(|r| Row::MenuOption(r.name, DockAction::Clicked(r.target))));
            v.push(Row::Dash);
            v.push(Row::MenuOption(t("Tirar da dock").into(), DockAction::Unpin(id.clone())));
            return action(v);
        }
        let open = |r: Recent| Row::MenuOption(doca_types::file_label(&r.name, 60), DockAction::OpenRecent(id.clone(), r));
        if i.app.folder().is_some() || i.app.trash() {
            v.extend(recents.into_iter().map(open));
            if !v.is_empty() {
                v.push(Row::Dash);
            }
            v.push(Row::MenuOption(t("Abrir").into(), DockAction::Clicked(id.clone())));
            if i.app.trash() {
                v.push(Row::MenuOption(t("Esvaziar Lixeira…").into(), DockAction::EmptyTrash));
            }
            v.push(Row::MenuOption(t("Tirar da dock").into(), DockAction::Unpin(id.clone())));
            return action(v);
        }
        for j in &i.windows {
            let t = self.titles.iter().find(|t| t.0 == *j).map(|t| t.1.trim()).filter(|t| !t.is_empty());
            v.push(Row::MenuOption(t.unwrap_or(&i.app.name).into(), DockAction::SwitchTo(*j)));
        }
        if !v.is_empty() {
            v.push(Row::Dash);
        }
        if !recents.is_empty() {
            v.push(Row::Title(t("Recentes").into()));
            v.extend(recents.into_iter().map(open));
            v.push(Row::Dash);
        }
        // The name is for the program to choose: same as ours, one of the two would be redundant.
        if !tasks.iter().any(|x| x.name == t("Nova janela")) {
            v.push(Row::MenuOption(t("Nova janela").into(), DockAction::NewWindow(id.clone())));
        }
        if !tasks.is_empty() {
            v.extend(tasks.into_iter().map(|t| Row::MenuOption(t.name.clone(), DockAction::OpenTask(t))));
            v.push(Row::Dash);
        }
        v.push(if i.pinned { Row::MenuOption(t("Desafixar").into(), DockAction::Unpin(id.clone())) } else { Row::MenuOption(t("Fixar").into(), DockAction::PinApp(id.clone())) });
        v.push(Row::Dash);
        if i.app.exe.is_some() {
            v.push(Row::MenuOption(t("Executar como administrador").into(), DockAction::AsAdmin(id.clone())));
            v.push(Row::MenuOption(t("Mostrar na pasta").into(), DockAction::ShowFolder(id.clone())));
        }
        if !i.app.of_windows_ui() {
            v.push(Row::MenuOption(t("Desinstalar…").into(), DockAction::Uninstall(id.clone())));
        }
        if !i.windows.is_empty() {
            v.push(Row::Dash);
            if let [j] = i.windows[..] {
                v.push(Row::Sub(t("Encaixar janela").into(), snaps(j)));
                v.push(Row::MenuOption(t("Janela flutuante").into(), DockAction::FloatWindow(j)));
            }
            let close = if i.windows.len() > 1 { t("Fechar janelas") } else { t("Fechar janela") };
            v.push(Row::MenuOption(close.into(), DockAction::CloseWindows(id.clone())));
            if !i.app.of_windows_ui() {
                v.push(Row::MenuOption(t("Forçar fechamento…").into(), DockAction::ForceClose(id.clone())));
            }
        }
        action(v)
    }
}

impl State {
    fn of_desktops(&self) -> Vec<Row<DockAction>> {
        let op = |name: &str, r| Row::MenuOption(name.into(), DockAction::Desktop(r));
        let mut v = vec![];
        if let Some(d) = &self.status.desktops {
            let go = |i: usize| DockAction::Desktop(DesktopRequest::Move(i as i32 - d.current as i32));
            v.extend((0..d.names.len()).map(|i| Row::Mark(painting::desktop_name(d, i), i == d.current, go(i))));
            v.push(Row::Dash);
        }
        v.push(op(t("Nova área de trabalho"), DesktopRequest::Add));
        if self.status.desktops.is_some() {
            v.push(op(t("Fechar esta área de trabalho"), DesktopRequest::Close));
        }
        v.push(op(t("Visão de Tarefas"), DesktopRequest::Overview));
        v
    }
}

fn snaps(j: Window) -> Vec<Row<DockAction>> {
    let op = |name: &str, e| Row::MenuOption(name.into(), DockAction::SnapWindow(j, e));
    let mut v = vec![op(t("Metade esquerda"), Snap::Left), op(t("Metade direita"), Snap::Right), op(t("Maximizar"), Snap::Maximized)];
    if monitors().len() > 1 {
        v.push(op(t("Outro monitor"), Snap::OtherMonitor));
    }
    v
}

/// The thumbnail size Windows has for this window.
fn size(view: HWND, j: Window) -> Option<(f32, f32)> {
    unsafe {
        let j = HWND(j as _);
        // A minimized one would only give the title bar.
        if IsIconic(j).as_bool() {
            return None;
        }
        let id = DwmRegisterThumbnail(view, j).ok()?;
        let t = DwmQueryThumbnailSourceSize(id);
        let _ = DwmUnregisterThumbnail(id);
        t.ok().filter(|t| t.cx > 0 && t.cy > 0).map(|t| (t.cx as f32, t.cy as f32))
    }
}

impl Internal {
    /// The point in the window that takes the pointer, in scene coordinates.
    fn in_scene(&self, x: i32, y: i32) -> (f32, f32) {
        let a = self.amb.get();
        let (x, y) = side::screen_point(a.side, a.height as f32, (x as f32, y as f32));
        (x, y - self.origin.get() as f32)
    }
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let (e, a) = (self.st.try_borrow().ok()?, self.amb.get());
        let c = &e.scene;
        let mut parts = c.preview.heard(c.amb.scale);
        if !e.is_hidden[ICONS] {
            parts.extend(c.elems.iter().enumerate().filter(|(_, el)| el.kind != Kind::Dash).filter_map(|(i, el)| {
                let name = if el.key_id == scene::LAUNCHER { "Launchpad" } else { &e.items.iter().find(|i| i.app.id == el.key_id)?.app.name };
                Some(Part::new(Heard::Button, name, c.elem_area(i)))
            }));
        }
        if !e.is_hidden[CLOCK] {
            let corner = Corner { s: &e.status, music: e.music.as_ref(), timer: e.timer.as_ref(), level: e.level, new_one: e.has_new_version(), left: e.left };
            let r = c.status_rect;
            parts.extend(c.pieces.iter().filter(|p| p.0 != Piece::Level).filter_map(|(p, b)| Some(Part::new(Heard::Button, painting::hint(*p, corner)?, rect(r.x + b.x, r.y, b.w, r.h)))));
        }
        for p in &mut parts {
            p.area = side::to_screen(a.side, a.height as f32, p.area.offset(0.0, self.origin.get() as f32));
        }
        Some(Hears { title: "Doca".into(), parts, focus: None })
    }
    /// The way back: a scene point, in screen pixels.
    fn on_screen(&self, x: f32, y: f32) -> (i32, i32) {
        let a = self.amb.get();
        let p = side::to_screen(a.side, a.height as f32, rect(x, y + self.origin.get() as f32, 0.0, 0.0));
        (a.screen.0 + p.x as i32, a.screen.1 + p.y as i32)
    }

    /// Where the right edge and the bottom of what opens from the clock bar dock, with `width_px` logical pixels.
    fn corner(&self, width_px: f32) -> (i32, i32, bool) {
        let e = self.st.borrow();
        let c = &e.scene;
        let r = if c.joint == Joint::Absent { c.status_rect } else { c.plate_rect() };
        if !c.amb.upright() {
            let right_side = c.amb.x + c.status_rect.right() as i32;
            let (foot, end) = (self.on_screen(0.0, r.y).1, c.amb.screen.1 + c.amb.screen.3);
            let goes_down = c.amb.side == Side::Top && end - foot > (560.0 * c.amb.scale) as i32;
            return (right_side, if goes_down { foot } else { self.above(r.y) }, goes_down);
        }
        // Upright, opens beside it, with the bottoms aligned and away from the top of the screen.
        let k = c.amb.scale * 100.0 / f32::from(e.painted_one);
        let spacing = 10.0 * k;
        let (x, background) = self.on_screen(r.right(), r.y - spacing);
        let x = if c.amb.side == Side::Left { x + (width_px * k) as i32 } else { x };
        let (_, y, _, h) = c.amb.screen;
        (x, (background + spacing as i32).clamp((y + (640.0 * k) as i32).min(y + h), y + h), false)
    }
    /// This scene height, in screen pixels.
    fn above(&self, y: f32) -> i32 {
        let e = self.st.borrow();
        let c = &e.scene;
        if c.amb.side != Side::Bottom {
            return c.amb.screen.1 + c.amb.screen.3;
        }
        let top_y = c.amb.top_y(e.gap, &c.m) + y as i32;
        // With the bar up there, what opens above it wouldn't fit: goes to the bottom corner.
        let fits = top_y - (c.amb.background - c.amb.height) > (560.0 * c.amb.scale) as i32;
        if fits {
            top_y
        } else {
            c.amb.background
        }
    }

    /// What the small windows here use: the monitor's scale, not the shrunken dock's, and the current colors.
    fn for_small_window(&self) -> (Ambience, Palette) {
        let e = self.st.borrow();
        let mut amb = e.scene.amb;
        amb.scale *= 100.0 / f32::from(e.painted_one);
        if amb.scale < 0.5 {
            amb.scale = 1.0;
        }
        (amb.lying(), e.scene.strong_palette())
    }

    fn prepare_settings(&self) {
        if self.settings.borrow().is_none() {
            *self.settings.borrow_mut() = Settings::fresh(&self.gfx, self.whole_action.clone()).ok();
        }
    }
    /// `over`: already on the part that shows the version and who made it.
    fn open_settings(&self, over: bool) {
        if let Some(d) = self.icons.borrow().as_ref().and_then(Weak::upgrade) {
            return d.open_settings(over);
        }
        self.prepare_settings();
        let ((amb, p), o, maximum) = (self.for_small_window(), self.whole.get(), self.st.borrow().maximum());
        if let Some(a) = self.settings.borrow().as_ref() {
            let top_y = self.above(self.st.borrow().scene.plate_rect().y);
            a.update(&self.st.borrow().update);
            let _ = a.open(amb, top_y, p, o, maximum, over);
        }
        self.place_it(false);
    }

    fn ask_time(&self) {
        let (right_side, y, goes_down) = self.corner(252.0);
        // Going down from the bar: the box is 90 tall.
        let goes_down = if goes_down { (110.0 * self.for_small_window().0.scale) as i32 } else { 0 };
        self.open_small_box((right_side, y + goes_down), None);
    }
    /// For the timer or, with a space's icon, for its name.
    fn open_small_box(&self, corner: (i32, i32), space: Option<App>) {
        let (amb, p) = self.for_small_window();
        let mut slot = self.time.borrow_mut();
        if slot.is_none() {
            *slot = AskTime::fresh(&self.gfx, self.action.clone()).ok();
        }
        if let Some(pt) = slot.as_ref() {
            let _ = pt.open(amb, corner, p, space);
        }
        self.place_it(false);
    }

    /// The scene again, with the current measurements, without touching what the pointer is doing.
    fn redo(&self) {
        let d = self;
        {
            let e = &mut *d.st.borrow_mut();
            // If something fails, the old scene stays on screen.
            let new_one = (|| -> Result<(Scene, u8)> {
                let mut amb = ambience(d.theme.get(), e.options.appearance, e.options.side, e.options.grips, d.monitor)?;
                let size = e.size_at(amb.width, amb.scale);
                amb.scale *= f32::from(size) / 100.0;
                amb.rises = calc::row(e.options.row, amb.filled());
                let raise_clock = amb.clock_rise(&e.options);
                let mut c = Scene::new_one(&d.gfx, amb, e.scene.wallpaper.clone())?;
                c.raise_clock = raise_clock;
                c.placements(&e.options)?;
                c.hour_only = e.scene.hour_only;
                c.status(Corner { s: &e.status, music: e.music.as_ref(), timer: e.timer.as_ref(), level: e.level, new_one: e.has_new_version(), left: e.left }, None)?;
                c.items(&[], &e.items, false)?;
                if e.scene.compact {
                    c.compact(true, false)?;
                }
                for q in [ICONS, CLOCK] {
                    if e.is_hidden[q] {
                        c.bar_out(q)?;
                    }
                }
                if !e.visible {
                    c.outside()?;
                }
                let children = d.root.Children()?;
                children.RemoveAll()?;
                children.InsertAtTop(&c.screen)?;
                Ok((c, size))
            })();
            if let Ok((c, size)) = new_one {
                e.scene = c;
                e.painted_one = size;
            }
        }
        d.dest(REPAINT);
        d.place_it(false);
        d.region();
        d.check_size();
    }
    /// With more icons less may fit: the scene stretches right away and is repainted shortly after.
    fn check_size(&self) {
        let missing = {
            let e = &mut *self.st.borrow_mut();
            let missing = e.pull.is_none() && e.size() != e.painted_one;
            if missing {
                let _ = e.stretches(e.scene.motion.panel());
            }
            missing
        };
        if missing {
            self.clock(REPAINT, 500);
        }
    }

    fn dest(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.input_window), id);
        }
    }

    fn show_view(&self) {
        self.dest(HIDE);
        unsafe {
            let _ = ShowWindow(self.view, SW_SHOWNOACTIVATE);
        }
    }

    /// Opens what this point calls.
    fn calls_up(&self, x: f32, y: f32) {
        let (which_ones, in_hand) = {
            let e = self.st.borrow();
            // Collapsed, the grip dots still serve to move it, without opening.
            (e.calls(x, y), matches!(e.target_at(x, y), Some(Target::Border(_))))
        };
        if in_hand {
            return self.does_not_open();
        }
        for q in [ICONS, CLOCK].into_iter().filter(|q| which_ones[*q]) {
            // The one that left the screen comes back right away: there are no grip dots of it in view to go grab.
            let collapsed = {
                let e = self.st.borrow();
                e.closed_one(q) && !e.is_hidden[q]
            };
            if !collapsed {
                self.opens(q);
            } else if !self.opening.replace(true) {
                self.clock(OPENS, 300);
            }
        }
    }
    fn does_not_open(&self) {
        self.opening.set(false);
        self.dest(OPENS);
    }
    /// Brings back the bar that collapsed on its own.
    fn opens(&self, which: usize) {
        {
            let e = &mut *self.st.borrow_mut();
            if !e.visible || !e.closed_one(which) || e.gone[which] {
                return;
            }
            if std::mem::take(&mut e.is_hidden[which]) {
                let _ = e.scene.slide_bar(which, true);
            }
            let _ = e.shrinks(which, false);
        }
        self.show_view();
        self.region();
    }

    fn schedule_collapse(&self) {
        let e = self.st.borrow();
        if !e.visible {
            return;
        }
        let missing = |f: &dyn Fn(usize) -> bool| [ICONS, CLOCK].into_iter().any(|q| e.mode(q) != Collapse::Never && !e.closed_one(q) && f(q));
        // Called from the screen edge, a dock that was moved up leaves time to reach it.
        if missing(&|q| e.mode(q) == Collapse::Hide && e.scene.rises(q) > 0) {
            self.clock(COLLAPSES, 2000);
        } else if missing(&|_| true) {
            self.clock(COLLAPSES, 600);
        }
    }

    fn collapses(&self) {
        let _dpi = Dpi::fresh();
        let mut missing = false;
        {
            let e = &mut *self.st.borrow_mut();
            if !e.visible {
                return;
            }
            let busy_one = e.pull.is_some() || e.in_menu || e.pressed.is_some() || e.drag_state.is_some() || e.brought.is_some();
            let mut p = POINT::default();
            // After a menu the pointer may be resting here without having said so.
            let stopped = unsafe { GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == self.input_window && ScreenToClient(self.input_window, &mut p).as_bool() };
            let under_pointer = match (e.hearing_leave, stopped) {
                (true, _) => e.calls(e.point.0, e.point.1),
                (_, true) => {
                    let (x, y) = self.in_scene(p.x, p.y);
                    e.calls(x, y)
                }
                _ => [false; 2],
            };
            // Each one has the box or preview that comes out of it.
            let held_one = [e.scene.preview.owner_window.is_some(), self.time.borrow().as_ref().is_some_and(AskTime::is_open) || self.loads.borrow().as_ref().is_some_and(loads::CardView::is_open)];
            // Joined, one shrinking would pull the other out from under the pointer.
            let both = e.scene.joint != Joint::Absent && (0..2).any(|q| held_one[q] || under_pointer[q]);
            for q in [ICONS, CLOCK] {
                if e.mode(q) == Collapse::Never || e.closed_one(q) {
                    continue;
                }
                if busy_one || both || held_one[q] || under_pointer[q] {
                    missing = true;
                } else if e.mode(q) == Collapse::Hide {
                    e.is_hidden[q] = true;
                    let _ = e.scene.slide_bar(q, false);
                } else {
                    let _ = e.shrinks(q, true);
                }
            }
        }
        self.region();
        if missing {
            self.clock(COLLAPSES, 600);
        }
        if self.st.borrow().is_hidden == [true; 2] {
            self.clock(HIDE, 400);
        }
    }

    /// Opens, switches or schedules the preview according to what is under the pointer.
    fn follow_preview(&self, changed: bool) {
        let region = {
            let e = &mut *self.st.borrow_mut();
            let opened = e.scene.preview.owner_window.clone();
            match e.under_pointer.clone() {
                Some(Target::Thumbnail(..) | Target::CardView) => {
                    self.dest(CLOSE_PREVIEW);
                    false
                }
                Some(Target::Elem(c)) if !e.dismissed && e.pressed.is_none() && e.items.iter().any(|i| i.app.id == c && !i.windows.is_empty()) => {
                    self.dest(CLOSE_PREVIEW);
                    match opened {
                        Some(a) if a == c => false,
                        Some(_) => {
                            let _ = e.show_preview(&c, self.view);
                            true
                        }
                        // Each move restarts the wait: it is for a still pointer.
                        None => {
                            self.clock(OPEN_PREVIEW, 350);
                            false
                        }
                    }
                }
                Some(Target::Background | Target::Border(_)) | None => {
                    self.dest(OPEN_PREVIEW);
                    if opened.is_some() && changed {
                        self.clock(CLOSE_PREVIEW, 200);
                    }
                    false
                }
                _ => {
                    self.dest(OPEN_PREVIEW);
                    let _ = e.close_preview();
                    opened.is_some()
                }
            }
        };
        if region {
            self.region();
        }
    }

    fn clock(&self, id: usize, ms: u32) {
        unsafe {
            SetTimer(Some(self.input_window), id, ms, None);
        }
    }

    /// Both windows are the whole monitor and never move: what moves is the drawing inside the one that shows, at the
    /// screen's pace, and the region of the one that takes the pointer, all at once.
    fn place_it(&self, animate: bool) {
        let a = {
            let e = &mut *self.st.borrow_mut();
            let mut a = e.scene.amb;
            if e.pull.is_none() {
                // From the size it is heading to, or it would jump when repainted.
                let goes = Ambience { scale: a.scale * f32::from(e.size()) / f32::from(e.painted_one), ..a };
                let k = goes.scale / a.scale;
                let (below, above) = e.scene.stacks();
                let (below, above) = ((below as f32 * k) as i32, (above as f32 * k) as i32);
                a.rises = below + calc::row(e.options.row, goes.filled() - below - above);
                e.scene.amb.rises = a.rises;
                e.scene.raise_clock = goes.clock_rise(&e.options);
            }
            let y = a.top_y(e.gap, &e.scene.m);
            let spring = if animate { e.scene.motion.panel() } else { None };
            let top_y = y - (a.background - a.height);
            let c = &mut e.scene;
            let _ = c.at_top(top_y as f32, spring).and_then(|_| c.situate_clock(spring));
            if e.pull.is_none() {
                self.origin.set(top_y);
            }
            self.amb.set(a);
            a
        };
        let _dpi = Dpi::fresh();
        let behind = self.layer.borrow().is_some();
        for w in [self.view, self.input_window] {
            unsafe {
                let (x, y, width_px, tall) = a.screen;
                let _ = SetWindowPos(w, Some(if behind { HWND_BOTTOM } else { HWND_TOPMOST }), x, y, width_px, tall, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
        // With the desktop in front, the back is behind it.
        if let Some(l) = &*self.layer.borrow() {
            l.check();
        }
    }

    /// Only the glass takes the pointer; the rest of the window doesn't even exist for it.
    fn region(&self) {
        let (pieces, r) = {
            let e = self.st.borrow();
            let c = &e.scene;
            let m = c.m;
            let r = 2.0 * c.amb.corner(22.0, 70.0);
            // Where the pointer at the screen edge calls each bar.
            let strip = |q: usize| {
                let (de, until) = c.edge_span();
                let spans = match q {
                    _ if c.joint != Joint::Absent => [(0.0, m.width), (0.0, 0.0)],
                    CLOCK => [(de, until), (0.0, 0.0)],
                    _ if c.joined => [(0.0, de), (until, m.width)],
                    _ => [(0.0, m.width), (0.0, 0.0)],
                };
                spans.into_iter().filter(|(de, until)| de < until).map(|(de, until)| (rect(de, m.height + c.amb.rises as f32 - STRIP, until - de, STRIP), 0.0))
            };
            let mut pieces = vec![];
            for (q, mut ret) in [(ICONS, c.target()), (CLOCK, c.status_rect)] {
                if e.gone[q] {
                    continue;
                }
                if e.is_hidden[q] {
                    pieces.extend(strip(q));
                    continue;
                }
                if e.mode(q) == Collapse::Hide && c.rises(q) == 0 {
                    // Without this the bar would run from the pointer that called it, still at the edge.
                    ret.h = m.height + c.amb.rises as f32 - ret.y;
                    pieces.extend(strip(q));
                }
                pieces.push((ret, r));
            }
            if c.joint != Joint::Absent && !e.is_hidden[ICONS] {
                pieces.push((c.plate_rect(), r));
            }
            if c.preview.owner_window.is_some() {
                // Up to the island, so the pointer can cross.
                let q = c.preview.ret;
                pieces.push((rect(q.x, q.y, q.w, c.island_top() - q.y), r));
            }
            (pieces, r as i32)
        };
        unsafe {
            let all_things = CreateRectRgn(0, 0, 0, 0);
            let (origin, a) = (self.origin.get() as f32, self.amb.get());
            for (q, corner) in pieces {
                let q = side::to_screen(a.side, a.height as f32, q.offset(0.0, origin));
                let corner = if corner > 0.0 { r } else { 0 };
                let a_single = CreateRoundRectRgn(q.x as i32, q.y as i32, q.right() as i32 + 1, q.bottom() as i32 + 1, corner, corner);
                CombineRgn(Some(all_things), Some(all_things), Some(a_single), RGN_OR);
                let _ = DeleteObject(a_single.into());
            }
            // Once accepted, the region belongs to the system.
            if SetWindowRgn(self.input_window, Some(all_things), false) == 0 {
                let _ = DeleteObject(all_things.into());
            }
        }
    }

    /// The right island changed content, and maybe width.
    fn new_corner(&self) {
        {
            let e = &mut *self.st.borrow_mut();
            let _ = e.paint_corner();
            // What is under the still pointer may have moved.
            if matches!(e.under_pointer, Some(Target::Piece(_))) {
                let _ = e.point_at(e.target_at(e.point.0, e.point.1), e.point.0);
            }
            let _ = e.label_it();
        }
        self.region();
    }

    /// Shows or hides the window of the thumbnail under the pointer, with a delay for those just passing by.
    fn follow_peek(&self) {
        let wants = self.to_peek();
        if wants == self.peeked.get() {
            self.vanishing.set(false);
            self.dest(PEEKER);
        } else if wants.is_some() && self.peeked.get().is_some() {
            self.peek_at(wants);
        } else if wants.is_some() {
            self.clock(PEEKER, 400);
        } else if !self.vanishing.replace(true) {
            // On click, the delay covers the time it takes the real window to reach the front.
            self.clock(PEEKER, 150);
        }
    }
    fn to_peek(&self) -> Option<Window> {
        let e = self.st.borrow();
        match e.under_pointer {
            Some(Target::Thumbnail(j, _)) if e.scene.preview.has(j) => Some(j),
            _ => None,
        }
    }
    fn peek_at(&self, who: Option<Window>) {
        self.vanishing.set(false);
        self.dest(PEEKER);
        let e = &mut *self.peeker.borrow_mut();
        if who.is_some() && e.is_none() {
            *e = Peeker::new_one(&self.gfx).ok();
        }
        let amb = self.st.borrow().scene.amb;
        let (x, y, w, h) = amb.screen;
        let monitor = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let showed = e.as_mut().is_some_and(|e| e.shows(who, monitor, self.view));
        self.peeked.set(who.filter(|_| showed));
    }

    fn after_switch(&self) {
        if self.st.borrow().scene.has_leaving() {
            self.clock(CLEANUP, 550);
        }
        self.follow_peek();
        self.region();
        self.check_size();
    }

    /// Changes size or position right away, following the hand; `false` if nobody is pulling.
    fn pulls(&self, x: f32, y: f32) -> bool {
        let e = &mut *self.st.borrow_mut();
        let Some(p) = &e.pull else { return false };
        if p.side == GRIP || p.side == CLOCK_GRIP {
            // The origin stays put until release, so all the math uses the same ruler.
            let (mut middle, rises) = (p.placement.0 + x - p.x, p.placement.1 + (p.y - y) as i32);
            let c = &mut e.scene;
            if c.joint == Joint::Absent {
                let _ = c.release_both();
            }
            if p.side == CLOCK_GRIP {
                if c.joint != Joint::Absent {
                    // A click on the grip dots doesn't separate.
                    if (x - p.x).hypot(y - p.y) < 6.0 * c.amb.scale {
                        return true;
                    }
                    let _ = c.joins(Joint::Absent).and_then(|_| c.release_both());
                }
                c.clock_where = WhereTo::LetsGo(middle);
                c.raise_clock = rises.clamp(0, c.amb.clock_filled());
                let _ = c.situate_clock(None).and_then(|_| c.dock_edges());
                e.show_destination(CLOCK_GRIP);
                return true;
            }
            if c.only_the_first {
                if !c.compact {
                    if (x - p.x).hypot(y - p.y) < 4.0 {
                        return true;
                    }
                    let _ = c.collapse_by_hand(p.x);
                }
                middle = c.middle_in_hand(x);
            }
            c.where_to = WhereTo::LetsGo(middle);
            let (below, above) = c.stacks();
            c.amb.rises = rises.clamp(below, (c.amb.filled() - above).max(below));
            let top_y = c.amb.top_y(e.gap, &c.m) - (c.amb.background - c.amb.height);
            let _ = c.at_top(top_y as f32, None).and_then(|_| c.situate(None));
            if c.joint == Joint::Absent {
                let _ = c.dock_edges();
            }
            e.show_destination(GRIP);
            return true;
        }
        // The island stays centered: pulling one end moves both.
        let has_moved = if p.side == 0 { p.y - y } else { (x - p.x) * f32::from(p.side) * 2.0 };
        let fresh = calc::pulled(p.before.size, has_moved, p.measurement).min(e.maximum());
        if std::mem::replace(&mut e.options.size, fresh) != fresh {
            let _ = e.stretches(e.scene.motion.feedback());
        }
        true
    }

    /// Takes the dock to the chosen point and size, from where the hand left it.
    fn settles(&self) {
        let repaint = {
            let e = &mut *self.st.borrow_mut();
            let _ = e.scene.destination(None).and_then(|_| e.scene.placements(&e.options)).and_then(|_| e.tidy_corner());
            let _ = e.stretches(e.scene.motion.panel());
            e.painted_one != e.size()
        };
        if repaint {
            self.clock(REPAINT, 500);
        }
        self.place_it(true);
        self.region();
    }

    /// Forgets the pointer: nothing under it, nothing pressed, nothing in hand.
    fn let_go(&self) {
        self.carried.take();
        let gives_up = {
            let e = &mut *self.st.borrow_mut();
            e.pull.take().is_some_and(|p| std::mem::replace(&mut e.options, p.before) != p.before || p.side >= GRIP)
        };
        if gives_up {
            self.settles();
        }
        let (lets_go, delay) = {
            let e = &mut *self.st.borrow_mut();
            let pressed = e.pressed.take();
            if let Some((target, ..)) = &pressed {
                let _ = e.press_down(target, false);
            }
            if let Some(a) = e.drag_state.take() {
                let _ = e.scene.settles(&a.key_id);
                // Interrupted doesn't count: back to the previous order.
                e.delay.get_or_insert(a.before);
            }
            let _ = e.close_preview();
            let _ = e.point_at(None, 0.0);
            (pressed.is_some(), e.delay.take())
        };
        if lets_go {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.dest(OPEN_PREVIEW);
        self.dest(CLOSE_PREVIEW);
        self.does_not_open();
        self.follow_peek();
        self.region();
        if self.st.borrow().level {
            self.clock(CLOSE_LEVEL, 900);
        }
        if let Some(i) = delay {
            let _ = self.st.borrow_mut().swaps(i, self.view);
            self.after_switch();
        }
        self.schedule_collapse();
    }

    fn pointer_moves(&self, x: f32, y: f32) {
        if self.pulls(x, y) || self.levels(x) || self.carries(x, y) {
            return;
        }
        self.calls_up(x, y);
        let (mut region, mut changed) = (false, false);
        {
            let e = &mut *self.st.borrow_mut();
            if e.in_menu {
                return;
            }
            e.point = (x, y);
            if !std::mem::replace(&mut e.hearing_leave, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input_window, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            if let Some((Target::Elem(c), (x0, _), WM_LBUTTONDOWN)) = &e.pressed {
                let far = (x - x0).abs() > 6.0 * e.scene.amb.scale;
                if e.drag_state.is_none() && far && e.items.iter().any(|i| i.app.id == *c) {
                    // The icon may have grown, but the point under the pointer is the same at rest.
                    e.drag_state = e.scene.middle_point(c).map(|m| DragState { key_id: c.clone(), grip: x0 - m, before: e.items.clone() });
                    let c = c.clone();
                    e.scene.loose = Some(c.clone());
                    let _ = e.scene.raises(&c, true);
                    let _ = e.scene.release_lens();
                    let _ = e.label_it();
                }
            }
            if e.drag_state.is_some() {
                let _ = e.drag_to(x);
            } else {
                let under_pointer = e.target_at(x, y);
                changed = e.under_pointer != under_pointer || under_pointer.is_none();
                if e.level && changed && !matches!(under_pointer, Some(Target::Piece(_))) {
                    self.clock(CLOSE_LEVEL, 900);
                }
                region = e.point_at(under_pointer, x).unwrap_or(true);
            }
        }
        if self.st.borrow().scene.has_leaving() {
            self.clock(CLEANUP, 550);
        }
        if region {
            self.region();
        }
        self.follow_preview(changed);
        self.follow_peek();
    }

    /// Files from another program pass over the dock, in screen pixels. Returns whether it wants them there.
    fn hovers(&self, x: i32, y: i32) -> bool {
        let mut p = POINT { x, y };
        unsafe {
            let _dpi = Dpi::fresh();
            let _ = ScreenToClient(self.input_window, &mut p);
        }
        let (x, y) = self.in_scene(p.x, p.y);
        self.calls_up(x, y);
        let (region, wants) = {
            let e = &mut *self.st.borrow_mut();
            e.point = (x, y);
            let under_pointer = e.target_at(x, y);
            if e.under_pointer != under_pointer {
                self.dest(BRINGS);
                if matches!(&under_pointer, Some(Target::Elem(c)) if e.items.iter().any(|i| i.app.id == *c && !i.windows.is_empty())) {
                    self.clock(BRINGS, 700);
                }
            }
            let changed = e.point_at(under_pointer, x).unwrap_or(true);
            (changed, e.under_pointer.as_ref().is_some_and(|a| e.on_drop(a).is_some()))
        };
        if region {
            self.region();
        }
        wants
    }
    fn arrive(&self, files: Vec<PathBuf>) {
        self.let_go();
        self.dest(COLLAPSES);
        let folders = files.iter().all(|a| a.is_dir());
        self.st.borrow_mut().brought = (!files.is_empty()).then_some(Brought { files, folders });
    }
    fn go_away(&self) {
        self.dest(BRINGS);
        self.st.borrow_mut().brought = None;
        self.let_go();
    }
    fn receive_files(&self) {
        let actions = {
            let e = self.st.borrow();
            match (&e.under_pointer, &e.brought) {
                (Some(a), Some(t)) if e.on_drop(a).is_some() => match a {
                    Target::Elem(c) if c != scene::LAUNCHER => vec![DockAction::Released(c.clone(), t.files.clone())],
                    _ => t.files.iter().cloned().map(DockAction::PinFolder).collect(),
                },
                _ => vec![],
            }
        };
        self.go_away();
        actions.into_iter().for_each(|a| (self.action)(a));
    }

    fn press_down(&self, x: f32, y: f32, button: u32) {
        {
            let e = &mut *self.st.borrow_mut();
            if e.pressed.is_some() || e.in_menu {
                return;
            }
            let Some(target) = e.target_at(x, y) else { return };
            if button == WM_LBUTTONDOWN {
                let _ = e.press_down(&target, true);
            }
            if let Target::Elem(_) = &target {
                e.dismissed = true;
                self.dest(OPEN_PREVIEW);
                let _ = e.close_preview();
            }
            if let (Target::Border(side), WM_LBUTTONDOWN) = (&target, button) {
                e.options.size = e.size();
                let _ = e.scene.release_lens();
                let c = &e.scene;
                let measurement = if *side == 0 {
                    c.m.island
                } else if c.joint == Joint::Absent {
                    c.target().w
                } else {
                    c.plate_rect().w
                };
                e.pull = Some(Pull {
                    side: *side,
                    x,
                    y,
                    before: e.options,
                    placement: if *side == CLOCK_GRIP { (c.status_rect.cx(), c.clock_seen()) } else { (c.island_center, c.amb.rises) },
                    measurement,
                });
            }
            e.pressed = Some((target, (x, y), button));
        }
        self.levels(x);
        unsafe {
            SetCapture(self.input_window);
        }
        self.region();
    }

    fn lets_go(self: &Rc<Self>, x: f32, y: f32, button: u32) {
        let did_pull = {
            let e = &mut *self.st.borrow_mut();
            if e.pressed.as_ref().is_none_or(|a| a.2 != button) {
                return;
            }
            e.pull.take().map(|p| {
                e.options = e.would_drop(p.side);
                (p.before != e.options, e.options)
            })
        };
        if let Some((changed, options)) = did_pull {
            // From one edge to another the whole scene turns.
            if self.amb.get().side == options.side {
                self.settles()
            } else {
                self.redo()
            }
            self.let_go();
            if changed {
                (self.action)(DockAction::Options(options));
            }
            return;
        }
        if self.carried.borrow().is_some() {
            return self.delivers(x, y);
        }
        let (target, did_count, order, delay) = {
            let e = &mut *self.st.borrow_mut();
            let Some((target, ..)) = e.pressed.take() else { return };
            let mut order = None;
            if let Some(a) = e.drag_state.take() {
                let _ = e.scene.settles(&a.key_id);
                let new_one = order_of(&e.items);
                order = Some((order_of(&a.before) != new_one, new_one));
            } else if button == WM_LBUTTONDOWN {
                let _ = e.press_down(&target, false);
            }
            let did_count = order.is_none() && e.target_at(x, y).as_ref() == Some(&target);
            (target, did_count, order, e.delay.take())
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if let Some((changed, order)) = order {
            {
                let e = &mut *self.st.borrow_mut();
                if let Some(mut fresh_ones) = delay {
                    // What arrived in the meantime doesn't know the new order yet.
                    fresh_ones.sort_by_key(|i| if i.pinned { order.iter().position(|o| *o == i.app.id).unwrap_or(order.len()) } else { usize::MAX });
                    let _ = e.swaps(fresh_ones, self.view);
                }
            }
            self.after_switch();
            self.pointer_moves(x, y);
            if changed {
                (self.action)(DockAction::Reordered(order));
            }
            return;
        }
        if !did_count {
            return;
        }
        let action = match (button, target) {
            (_, Target::CardView) => return,
            (WM_RBUTTONDOWN, a @ Target::Thumbnail(..)) => return self.menu(a, x),
            (_, Target::Thumbnail(j, Spot::Button(id))) => {
                if button != WM_LBUTTONDOWN {
                    return;
                }
                let closes = self.st.borrow().scene.preview.closes_on(j, id);
                if closes {
                    self.let_go();
                }
                DockAction::ThumbButton(j, id)
            }
            (WM_LBUTTONDOWN, Target::Thumbnail(j, Spot::Window)) => {
                self.let_go();
                DockAction::SwitchTo(j)
            }
            (_, Target::Thumbnail(j, _)) => DockAction::CloseOneWindow(j),
            (WM_RBUTTONDOWN, target) => return self.menu(target, x),
            (WM_LBUTTONDOWN, Target::Elem(c)) if c == scene::LAUNCHER => DockAction::OpenLaunchpad,
            (WM_LBUTTONDOWN, Target::Elem(c)) => DockAction::Clicked(c),
            (WM_MBUTTONDOWN, Target::Elem(c)) if c != scene::LAUNCHER => DockAction::NewWindow(c),
            (WM_MBUTTONDOWN, Target::Piece(Piece::Sound)) => DockAction::ToggleMute,
            (WM_LBUTTONDOWN, Target::Piece(p)) => match p {
                Piece::Grip | Piece::Level => return,
                Piece::Desktops | Piece::Drives => return self.menu(Target::Piece(p), x),
                Piece::Cover => DockAction::OpenPanel,
                Piece::PlayIt => DockAction::Music(ControlCommand::PlayPause),
                Piece::NextOne => DockAction::Music(ControlCommand::NextOne),
                Piece::TableTop => DockAction::ShowDesktop,
                Piece::Timer if self.st.borrow().timer.is_some_and(|t| t.ended) => DockAction::Timer(TimerRequest::Stop),
                Piece::Timer => DockAction::Timer(TimerRequest::PauseResume),
                Piece::NewOne => return self.open_settings(true),
                Piece::Usage => return self.toggle_loads(),
                Piece::Mic => match &self.st.borrow().status.mic {
                    Some(m) => DockAction::SilenceMic(!m.muted),
                    None => return,
                },
                Piece::Camera => DockAction::OpenSetting("ms-settings:privacy-webcam"),
                Piece::Keyboard => match &self.st.borrow().status.keyboard {
                    Some(t) => DockAction::UseKeyboard(t.everything[(t.current + 1) % t.everything.len()].id),
                    None => return,
                },
                Piece::Network => DockAction::OpenNetwork,
                // The first click opens the volume right there; the next one mutes and unmutes.
                Piece::Sound if !std::mem::replace(&mut self.st.borrow_mut().level, true) => return self.new_corner(),
                Piece::Sound => DockAction::ToggleMute,
                Piece::Battery => DockAction::OpenPanel,
                Piece::Clock => DockAction::OpenNotices,
            },
            _ => return,
        };
        (self.action)(action);
    }

    fn menu(&self, target: Target, x: f32) {
        let app = match &target {
            Target::Elem(id) => self.st.borrow().items.iter().find(|i| i.app.id == *id).map(|i| i.app.clone()),
            _ => None,
        };
        let who = self.of_app.borrow().clone();
        let of_app = app.zip(who).map(|(a, f)| f(&a)).unwrap_or_default();
        let (rows, x, y, is_dark) = {
            let e = &mut *self.st.borrow_mut();
            let c = &e.scene;
            let (mx, my) = match &target {
                Target::Elem(id) => c.elems.iter().position(|e| e.key_id == *id).map_or((x, 0.0), |i| c.top_y(i)),
                Target::Thumbnail(..) => (x, c.preview.ret.y - 8.0),
                Target::Piece(_) | Target::Background | Target::Border(CLOCK_GRIP) => (x, c.status_rect.y - 8.0),
                _ => (x, c.target().y - 8.0),
            };
            let (px, py) = self.on_screen(mx, my);
            // The clock bar in a drawing of its own knows nothing about the icons, and the menu does.
            let icons = self.icons.borrow().as_ref().and_then(Weak::upgrade);
            let own = icons.map(|d| {
                let o = d.st.borrow();
                (std::mem::replace(&mut e.items, o.items.clone()), std::mem::replace(&mut e.spaces, o.spaces.clone()))
            });
            let r = (e.rows(&target, of_app), px, py, e.scene.amb.is_dark);
            if let Some(o) = own {
                (e.items, e.spaces) = o;
            }
            e.in_menu = true;
            let _ = e.label_it();
            r
        };
        let choice = menu::open(self.input_window, rows, (x, y), self.amb.get().side, is_dark);
        self.st.borrow_mut().in_menu = false;
        self.let_go();
        match choice {
            Some(Choice::Action(a)) => (self.action)(a),
            Some(Choice::OtherTime) => self.ask_time(),
            Some(Choice::Rename(a)) => self.ask_name(a, (x, y)),
            Some(Choice::Settings) => self.open_settings(false),
            Some(Choice::Over) => self.open_settings(true),
            Some(Choice::FindAll) => {
                self.open_settings(true);
                (self.action)(DockAction::CheckUpdate);
            }
            None => {}
        }
    }

    /// Moves the volume to where the hand is; `false` if it isn't on it.
    fn levels(&self, x: f32) -> bool {
        let level = {
            let e = &mut *self.st.borrow_mut();
            if !e.on_level() {
                return false;
            }
            let Some((_, a)) = e.scene.pieces.iter().find(|p| p.0 == Piece::Level) else { return true };
            let k = e.scene.amb.scale;
            let level = painting::level_at((x - e.scene.status_rect.x) / k, a.scale(1.0 / k), e.scene.amb.upright());
            if e.status.volume.is_some_and(|v| v.level == level && !v.muted) {
                return true;
            }
            e.status.volume = Some(Volume { level, muted: false });
            let _ = e.paint_corner().and_then(|_| e.label_it());
            level
        };
        (self.action)(DockAction::ChangeVolume(level));
        true
    }

    fn wheel(&self, x: f32, y: f32, steps: f32) {
        if self.wheel_on_app(x, y, steps) || self.wheel_on_desktops(x, y, steps) {
            return;
        }
        let level = {
            let e = &mut *self.st.borrow_mut();
            let Some(v) = e.status.volume.filter(|_| matches!(e.target_at(x, y), Some(Target::Piece(Piece::Sound | Piece::Level)))) else { return };
            let level = (e.volume.unwrap_or(v.level) + steps * 0.02).clamp(0.0, 1.0);
            e.volume = Some(level);
            level
        };
        (self.action)(DockAction::ChangeVolume(level));
    }

    /// Up goes to the desktop before, one for each step of the wheel.
    fn wheel_on_desktops(&self, x: f32, y: f32, steps: f32) -> bool {
        let by = {
            let e = &mut *self.st.borrow_mut();
            if !matches!(e.target_at(x, y), Some(Target::Piece(Piece::Desktops))) {
                return false;
            }
            e.turned += steps;
            let whole = e.turned.trunc();
            e.turned -= whole;
            -whole as i32
        };
        if by != 0 {
            (self.action)(DockAction::Desktop(DesktopRequest::Move(by)));
        }
        true
    }

    fn time(&self, id: usize) {
        let kills = |id| unsafe {
            let _ = KillTimer(Some(self.input_window), id);
        };
        match id {
            CLEANUP => {
                if !self.st.borrow_mut().scene.cleanup().unwrap_or(false) {
                    kills(CLEANUP);
                }
            }
            SKIP_BY => {
                let e = &mut *self.st.borrow_mut();
                let now = Instant::now();
                e.skips.retain(|p| p.until > now);
                for p in &e.skips {
                    let _ = e.scene.jumps(&p.key_id);
                }
                if e.skips.is_empty() {
                    kills(SKIP_BY);
                }
            }
            HIDE => {
                kills(HIDE);
                unsafe {
                    let _ = ShowWindow(self.view, SW_HIDE);
                }
            }
            OPEN_PREVIEW => {
                kills(OPEN_PREVIEW);
                {
                    let e = &mut *self.st.borrow_mut();
                    let Some(Target::Elem(c)) = e.under_pointer.clone() else { return };
                    let _ = e.show_preview(&c, self.view);
                }
                self.region();
            }
            CLOSE_PREVIEW => {
                kills(CLOSE_PREVIEW);
                if self.st.borrow().hearing_leave {
                    let _ = self.st.borrow_mut().close_preview();
                    self.region();
                } else {
                    self.let_go();
                }
            }
            REPAINT => {
                kills(REPAINT);
                // With the hand on the dock or the pointer over it, swapping the drawing now would be noticeable.
                if self.st.borrow().pull.is_some() || self.st.borrow().scene.over {
                    return self.clock(REPAINT, 500);
                }
                self.redo();
            }
            PEEKER => self.peek_at(self.to_peek()),
            OPENS => {
                self.does_not_open();
                let which_ones = {
                    let e = self.st.borrow();
                    // With a button held or a menu open, the next move restarts the wait.
                    if e.pressed.is_some() || e.in_menu {
                        return;
                    }
                    e.calls(e.point.0, e.point.1)
                };
                [ICONS, CLOCK].into_iter().filter(|q| which_ones[*q]).for_each(|q| self.opens(q));
                {
                    let e = &mut *self.st.borrow_mut();
                    let (x, y) = e.point;
                    let _ = e.point_at(e.target_at(x, y), x);
                }
                self.region();
            }
            CLOSE_LEVEL => {
                kills(CLOSE_LEVEL);
                let closes = {
                    let e = &mut *self.st.borrow_mut();
                    let stays = e.on_level() || e.hearing_leave && matches!(e.under_pointer, Some(Target::Piece(_)));
                    !stays && std::mem::take(&mut e.level)
                };
                if closes {
                    self.new_corner();
                }
            }
            VOLUME_VANISHES => {
                kills(VOLUME_VANISHES);
                let e = &mut *self.st.borrow_mut();
                e.volume_app = None;
                let _ = e.label_it();
            }
            BRINGS => {
                kills(BRINGS);
                let window = {
                    let e = self.st.borrow();
                    match (&e.under_pointer, &e.brought) {
                        (Some(Target::Elem(c)), Some(_)) => e.items.iter().find(|i| i.app.id == *c).and_then(|i| i.windows.first().copied()),
                        _ => None,
                    }
                };
                if let Some(j) = window {
                    (self.action)(DockAction::SwitchTo(j));
                }
            }
            COLLAPSES => {
                kills(COLLAPSES);
                self.collapses();
            }
            _ => {}
        }
    }
    /// The pointer left with a button held, and now the button was released out there.
    fn dropped_outside(&self) {
        let outside = {
            let e = self.st.borrow();
            !e.hearing_leave && !e.in_menu && e.under_pointer.is_some()
        };
        if outside {
            self.let_go();
        }
    }
}

unsafe extern "system" fn default_one(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING && layer::holds(w) {
        layer::keep_below(&mut *(lp.0 as *mut WINDOWPOS));
        return LRESULT(0);
    }
    DefWindowProcW(w, m, wp, lp)
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Internal;
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if p.is_null() || m == WM_WINDOWPOSCHANGING {
        return default_one(w, m, wp, lp);
    }
    // An action may drop the dock; this copy holds it until the end of the message.
    Rc::increment_strong_count(p);
    let d = Rc::from_raw(p);
    let (x, y) = ((lp.0 & 0xffff) as i16, (lp.0 >> 16 & 0xffff) as i16);
    let (fx, fy) = d.in_scene(x.into(), y.into());
    match m {
        WM_SETCURSOR => {
            let Some(Target::Border(side)) = d.st.try_borrow().ok().and_then(|e| e.under_pointer.clone()) else { return DefWindowProcW(w, m, wp, lp) };
            let _ = LoadCursorW(
                None,
                match side {
                    GRIP | CLOCK_GRIP => IDC_SIZEALL,
                    0 if !d.amb.get().upright() => IDC_SIZENS,
                    0 => IDC_SIZEWE,
                    _ if d.amb.get().upright() => IDC_SIZENS,
                    _ => IDC_SIZEWE,
                },
            )
            .map(|c| SetCursor(Some(c)));
            return LRESULT(1);
        }
        WM_MOUSEMOVE => d.pointer_moves(fx, fy),
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => d.press_down(fx, fy, m),
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            d.lets_go(fx, fy, m - 1);
            d.dropped_outside();
        }
        WM_MOUSELEAVE => {
            let (stays, preview) = {
                let mut e = d.st.borrow_mut();
                e.hearing_leave = false;
                (e.in_menu || e.pressed.is_some() || e.brought.is_some(), e.scene.preview.owner_window.is_some())
            };
            // With the preview open, a slip outside can still come back.
            if preview && !stays {
                d.clock(CLOSE_PREVIEW, 200);
            } else if !stays {
                d.let_go();
            }
        }
        // Only arrives with something still held if someone else took the pointer midway.
        WM_CAPTURECHANGED => {
            if d.st.try_borrow().is_ok_and(|e| e.pressed.is_some()) {
                d.let_go();
            }
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x: x as i32, y: y as i32 };
            let _ = ScreenToClient(w, &mut p);
            let (x, y) = d.in_scene(p.x, p.y);
            d.wheel(x, y, (wp.0 >> 16 & 0xffff) as i16 as f32 / WHEEL_DELTA as f32);
        }
        WM_TIMER => d.time(wp.0),
        _ => return DefWindowProcW(w, m, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(id: &str, pinned: bool) -> ItemDock {
        ItemDock { app: doca_types::App { id: id.into(), name: id.into(), exe: None }, pinned, windows: vec![], is_active: false, icon: None, mark: Default::default(), buttons: vec![] }
    }
    #[test]
    fn order_matters() {
        let v = vec![item("a", true), item("b", true), item("x", false)];
        assert_eq!(order_of(&v), ["a", "b"]);
        assert!(equal(&v, &v.clone()) && !equal(&v, &v[1..]));
        let mut paused = v.clone();
        paused[0].buttons = vec![(1, vec![])];
        assert!(!equal(&v, &paused), "a button that changed reaches the open preview");
    }
}
