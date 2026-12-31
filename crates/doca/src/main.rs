//! Puts the parts together: one message loop, and everything that happens becomes an `Event` in a single queue.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod backup;
mod config;
mod create;
mod icons;
mod loads;
mod power;
mod relief;
mod shop;
mod space_requests;
mod spaces;
mod start;
mod state;
mod store;
mod theme;
mod timer;
mod tips;
mod volume;
mod wallpaper;
mod widgets;

use config::Config;
use doca_apps::Uninstaller;
use doca_clipboard::{Capture, Clips};
use doca_dock::{Dock, Floater};
use doca_hotkeys::StrokeKey;
use doca_i18n::{t, tf};
use doca_launchpad::Launchpad;
use doca_notices::Notices;
use doca_panel::{Panel, Tab};
use doca_store::Shelf;
use doca_tray::Tray;
use doca_types::*;
use doca_update::NewOne;
use doca_widgets::{Desk, Duties, Item, Manner, WidgetAction};
use smooth_compose::energy::is_saving;
use smooth_compose::Gfx;
use state::{Action, State};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::Power::POWERBROADCAST_SETTING;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Covers the magnified dock icon and the launchpad one up to 150% scale.
const SIDE: u32 = 128;
/// The class of the window that receives system notifications.
const CENTRAL_PROC: PCWSTR = w!("DocaCentral");
const WAKES: u32 = WM_APP;

/// The hotkeys: open the launchpad, the same through the Windows key (see `doca_hotkeys`) and the clips.
const LAUNCHPAD: i32 = 1;
const WINDOWS_KEY: i32 = 2;
const CLIPS: i32 = 3;

const LOCKED: u8 = 1;
const DARK: u8 = 2;
enum Event {
    /// The person confirmed, for this space as it was in the question.
    DeleteSpace(Space),
    OpenWindows(Vec<WindowInfo>, bool),
    /// Nobody sees the screen, for one of the two reasons below.
    Away(u8, bool),
    Status(Status),
    Apps(Vec<App>),
    Icon(String, Option<Image>),
    /// With the dock position it came from.
    Dock(usize, DockAction),
    Launchpad(LaunchpadAction),
    Panel(PanelAction),
    Hits(String, Vec<Hit>),
    ControlState(ControlState),
    Tray(Vec<TrayIcon>),
    Notices(Vec<Notice>),
    NoticeReader(std::result::Result<Notices, String>),
    Shortcut(i32),
    /// Win+number and Alt+Tab.
    Key(StrokeKey),
    /// One more second of the timer.
    Second,
    Marks(HashMap<Window, Mark>),
    Music(Option<Music>),
    Widget(WidgetAction),
    Store(shop::Arrived),
    /// The charge of each Bluetooth device.
    Devices(Vec<(String, u8)>),
    /// The app id and how its volume ended up.
    AppVolume(String, Volume),
    Loads(Vec<Load>),
    /// Whether it's empty.
    Trash(bool),
    Capture(Capture),
    /// Who sent it, and the code.
    Code(String, String),
    CodeReader(std::result::Result<Notices, String>),
    Downloaded(std::path::PathBuf),
    /// Something was plugged in or left.
    /// With whether one went away.
    DrivesChanged(bool),
    PickColor,
    Link(String),
    Import(Box<Config>),
    /// With the turn of the reading.
    Drives(u32, Vec<Drive>),
    ScreenChanged,
    TimeToCheck,
    DidCheck(std::result::Result<Option<NewOne>, String>),
    DidNotUpdate(String),
    Quit,
}

/// Queues it and wakes the loop. Works on any thread.
#[derive(Clone)]
struct Queue {
    sender: Sender<Event>,
    window: Window,
}
impl Queue {
    fn put(&self, e: Event) {
        if self.sender.send(e).is_ok() {
            unsafe { _ = PostMessageW(Some(HWND(self.window as _)), WAKES, WPARAM(0), LPARAM(0)) }
        }
    }
}

thread_local! {
    static QUEUE: OnceCell<(Queue, u32)> = const { OnceCell::new() };
}

/// Windows was saving energy the last time we looked.
static SAVING: AtomicBool = AtomicBool::new(false);

/// The ones that were there when Doca opened are no news.
fn just_plugged(before: Option<Vec<Drive>>, now: Vec<Drive>) -> Option<Drive> {
    let before = before?;
    now.into_iter().find(|d| before.iter().all(|b| b.letter != d.letter))
}

/// A letter showed up or went away.
fn is_drive(w: WPARAM, l: LPARAM) -> bool {
    matches!(w.0 as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) && l.0 != 0 && unsafe { (*(l.0 as *const DEV_BROADCAST_HDR)).dbch_devicetype } == DBT_DEVTYP_VOLUME
}

unsafe extern "system" fn central_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    QUEUE.with(|f| {
        let Some((queue, returned_msg)) = f.get() else { return };
        match m {
            WM_HOTKEY => queue.put(Event::Shortcut(w.0 as i32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => queue.put(Event::ScreenChanged),
            // The work area change, which the dock itself causes, also lands here and doesn't matter.
            // A contrast theme came, left or changed colors.
            WM_SYSCOLORCHANGE => queue.put(Event::ScreenChanged),
            WM_SETTINGCHANGE
                if matches!(SYSTEM_PARAMETERS_INFO_ACTION(w.0 as u32), SPI_SETDESKWALLPAPER | SPI_SETHIGHCONTRAST)
                    || (l.0 != 0 && unsafe { PCWSTR(l.0 as _).as_wide() } == w!("ImmersiveColorSet").as_wide()) =>
            {
                queue.put(Event::ScreenChanged)
            }
            WM_WTSSESSION_CHANGE if matches!(w.0 as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) => queue.put(Event::Away(LOCKED, w.0 as u32 == WTS_SESSION_LOCK)),
            WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE => {
                let s = l.0 as *const POWERBROADCAST_SETTING;
                if !s.is_null() && unsafe { (*s).PowerSetting } == GUID_CONSOLE_DISPLAY_STATE {
                    return queue.put(Event::Away(DARK, unsafe { (*s).Data[0] } == 0));
                }
                let now = is_saving();
                if SAVING.swap(now, Ordering::Relaxed) != now {
                    queue.put(Event::ScreenChanged);
                }
            }
            WM_DEVICECHANGE if is_drive(w, l) => queue.put(Event::DrivesChanged(w.0 as u32 == DBT_DEVICEREMOVECOMPLETE)),
            WM_COPYDATA => start::item_asked(l).into_iter().for_each(|file| open_item(file, queue.clone())),
            WM_CLOSE => queue.put(Event::Quit),
            // The session ends without returning to the loop.
            WM_ENDSESSION if w.0 != 0 => doca_taskbar::restore(),
            _ if m == *returned_msg => queue.put(Event::ScreenChanged),
            _ => {}
        }
    });
    match m {
        WM_CLOSE => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// Seen in the store before anything else; nothing is installed by opening a file.
fn open_item(file: PathBuf, queue: Queue) {
    std::thread::spawn(move || queue.put(Event::Store(shop::Arrived::Opened(shop::open_file(&file)))));
}

struct Doca {
    queue: Queue,
    state: State,
    /// One per monitor, the primary's first.
    docks: Vec<Dock>,
    monitors: Vec<isize>,
    floaters: Vec<Floater>,
    /// Only with their card open.
    loads: Option<loads::Watcher>,
    launchpad: Launchpad,
    panel: Panel,
    clips: Clips,
    gfx: Rc<Gfx>,
    ask_icon: Sender<App>,
    /// What the group menus show, read by the dock when opening one.
    groups: Groups,
    timer: Option<timer::Countdown>,
    /// While it exists, one `Second` arrives per second.
    pulse: Option<Arc<()>>,
    /// Stopped in full screen, when no one sees the dock.
    status_watcher: Option<doca_status::Watcher>,
    music_watcher: Option<doca_controls::MusicWatcher>,
    music: Option<Music>,
    trash_is_empty: Option<bool>,
    saw_trash: Option<Instant>,
    /// To a single thread, in order: with sound idle Windows takes up to a third of a second to wake it.
    age: Sender<ControlCommand>,
    spins: Sender<volume::Turn>,
    file: Option<std::path::PathBuf>,
    first_time: bool,
    hiding: bool,
    options: Options,
    store: StoreConfig,
    shelf: Shelf,
    notes: theme::Notes,
    theme_icons: theme::Icons,
    away: u8,
    /// Only while open.
    shop: Option<shop::Shop>,
    /// The theme being tried, not yet installed.
    trial: Option<doca_store::Package>,
    /// How it looked before the trial.
    untried: Appearance,
    /// Of the theme being worn.
    texture: Texture,
    desk: Desk,
    duties: Duties,
    /// While it exists, the charges of the devices are read from time to time.
    asks_devices: Option<Arc<()>>,
    status: Status,
    titles: Vec<(Window, String)>,
    fullscreen: bool,
    /// The screen changed during full screen.
    postponed_screen: bool,
    /// Grows with each letter: a search with an old number stops.
    query: Arc<AtomicU64>,
    /// The click that opens the panel is the same one that just closed it, for being outside it.
    panel_closed: Option<Instant>,
    key: Option<doca_hotkeys::Watcher>,
    tray: Option<Tray>,
    relief: Option<relief::Relief>,
    /// Hides again the bar that Explorer shows on its own.
    bar_watcher: Option<doca_taskbar::Watcher>,
    /// Only with the panel open: closed, nobody watches sound, music and notifications.
    controls: Option<doca_controls::Watcher>,
    notices: Option<Notices>,
    /// Only with the option on: reads the notifications as they arrive.
    codes: Option<Notices>,
    downloads: Option<doca_apps::Downloads>,
    /// `None` until the first reading, which announces nothing.
    drives: Option<Vec<Drive>>,
    /// The card showing is about a disk.
    drive_tip: Cell<bool>,
    drive_turn: Cell<u32>,
    update: Update,
    new_one: Option<NewOne>,
    /// A space is being rebuilt; only one at a time.
    reassembling: Arc<AtomicBool>,
}

type Groups = Rc<RefCell<HashMap<String, Vec<Recent>>>>;

impl Doca {
    fn handle_msg(&mut self, events: Vec<Event>) -> bool {
        let (mut dock, mut launchpad, mut screen) = (false, false, false);
        for e in events {
            match e {
                // The title of an inner window or one that doesn't even show also notifies. The first time there's no
                // watcher yet.
                Event::Away(why, on) => {
                    self.away = if on { self.away | why } else { self.away & !why };
                    self.desk.rest(self.away != 0);
                }
                Event::OpenWindows(js, fullscreen) if js == self.state.windows && fullscreen == self.fullscreen && self.status_watcher.is_some() => self.see_trash(),
                Event::OpenWindows(js, fullscreen) => {
                    self.titles = js.iter().map(|j| (j.id, j.title.clone())).collect();
                    self.fullscreen = fullscreen;
                    self.state.windows(js);
                    self.docks.iter().for_each(|d| d.titles(&self.titles));
                    self.desk.pause(fullscreen);
                    _ = self.docks.first().map(|d| d.show(!fullscreen));
                    if fullscreen {
                        self.close_shop();
                        self.docks.iter().for_each(Dock::drop_capture);
                        self.docks.iter().for_each(Dock::drop_tip);
                    }
                    self.see_trash();
                    self.watch_or_not();
                    dock = true;
                }
                Event::Status(s) => self.show_status(s),
                Event::Loads(p) => self.docks.iter().for_each(|d| d.loads(&p)),
                Event::Apps(apps) if apps.is_empty() || apps == self.state.installed => {}
                Event::Apps(apps) => {
                    self.state.installed = apps;
                    if std::mem::take(&mut self.first_time) {
                        self.state.pinned_apps = config::initial_ones(&self.state.installed);
                        self.state.pinned_apps.extend(doca_apps::downloads().map(|p| App::for_folder(&p)));
                        self.state.pinned_apps.push(state::trash());
                        self.save();
                    }
                    (dock, launchpad) = (true, true);
                }
                Event::Icon(id, image) => {
                    self.state.icons.insert(id, image.map(Arc::new));
                    (dock, launchpad) = (true, true);
                }
                Event::Dock(i, a) => {
                    let pinned_apps = self.state.pinned_apps.clone();
                    if !self.dock_action(i, a) {
                        return false;
                    }
                    dock = true;
                    launchpad |= self.save_if_changed(&pinned_apps);
                }
                Event::Launchpad(a) => {
                    let pinned_apps = self.state.pinned_apps.clone();
                    self.launchpad_action(a);
                    if self.save_if_changed(&pinned_apps) {
                        (dock, launchpad) = (true, true);
                    }
                }
                Event::Panel(a) => self.panel_action(a),
                Event::Hits(text, hits) => self.launchpad.hits(&text, &hits),
                Event::ControlState(mut c) => {
                    c.music = c.music.filter(|_| !self.duties.music);
                    self.panel.controls(&c)
                }
                Event::Tray(icons) => self.panel.tray(&icons),
                Event::Notices(notices) => self.panel.notices(Some(&notices)),
                Event::NoticeReader(Ok(a)) => self.notices = self.panel.is_open().map(|_| a),
                Event::NoticeReader(Err(e)) => {
                    eprintln!("doca: {e}");
                    self.panel.notices(None);
                }
                Event::Key(StrokeKey::Swaps(vk, shift)) => self.switch(vk, shift),
                Event::Key(StrokeKey::Released) => {
                    if let Some(j) = self.docks.first().and_then(Dock::switch_choice) {
                        self.dock_action(0, DockAction::SwitchTo(j));
                    }
                    self.docks.iter().for_each(Dock::end_switch);
                }
                Event::Key(StrokeKey::Number(n)) => {
                    if let Some(id) = self.state.number(n) {
                        self.dock_action(0, DockAction::Clicked(id));
                    }
                }
                Event::Second => self.second(),
                Event::Marks(m) => {
                    self.state.marks = m;
                    dock = true;
                }
                Event::Music(m) => {
                    self.docks.iter().for_each(|d| d.music(m.as_ref()));
                    self.desk.data(|d| d.music(m.clone()));
                    self.music = m;
                }
                Event::Store(a) => self.arrived(a),
                Event::Widget(a) => self.widget_action(a),
                Event::Devices(v) => self.desk.data(|d| d.devices = v),
                Event::AppVolume(id, v) => self.docks.iter().for_each(|d| d.app_volume(&id, v)),
                Event::Trash(is_blank) => {
                    if self.trash_is_empty.replace(is_blank).is_some_and(|was| was != is_blank) {
                        _ = self.ask_icon.send(state::trash());
                    }
                }
                // The id of a deleted one gets used again, and there may be two questions open.
                Event::DeleteSpace(e) if self.state.spaces.contains(&e) => {
                    self.state.delete_space(&e.app().id);
                    self.save();
                    dock = true;
                }
                Event::DeleteSpace(_) => {}
                Event::Capture(c) if self.options.show_capture && !doca_windows::is_fullscreen() => self.show_capture(c),
                // Turned off, or covered by full screen, while this one was coming.
                Event::Capture(_) => {}
                Event::Code(who, code) if self.options.tell_code => self.tip(tips::code(&who, code)),
                Event::Code(..) => {}
                Event::CodeReader(Ok(n)) => {
                    // Dropping one waits for its thread; the UI doesn't.
                    let unwanted = if self.options.tell_code { self.codes.replace(n) } else { Some(n) };
                    std::thread::spawn(move || drop(unwanted));
                }
                Event::CodeReader(Err(e)) => {
                    eprintln!("doca: {e}");
                    if e == doca_notices::DENIED {
                        self.apply(Options { tell_code: false, ..self.options });
                        self.save();
                        in_other_thread(|| Err(failed(t("O Windows não deixa a Doca ler as notificações. O acesso fica em Configurações, Privacidade e segurança, Notificações."))));
                    }
                }
                Event::Downloaded(file) if self.options.tell_download => self.tip(tips::download(&file)),
                Event::Downloaded(_) => {}
                Event::PickColor => _ = self.docks.first().map(Dock::pick_color),
                Event::Link(l) => _ = tips::qr(&l).map(|t| self.tip(t)),
                Event::Import(c) => {
                    self.import(*c);
                    (dock, launchpad) = (true, true);
                }
                Event::DrivesChanged(went_away) => {
                    // Its letter may go to another disk, and the card would eject that one.
                    if went_away && self.drive_tip.take() {
                        self.docks.iter().for_each(Dock::drop_tip);
                    }
                    self.read_drives();
                }
                // One that started before the last change may still have the disk that left.
                Event::Drives(turn, v) => {
                    if turn == self.drive_turn.get() {
                        self.show_drives(v);
                    }
                }
                Event::Shortcut(CLIPS) => self.open_clips(0),
                Event::Shortcut(_) => self.toggle_launchpad(),
                Event::ScreenChanged => screen = true,
                Event::TimeToCheck if self.options.check_update => self.check_update(false),
                Event::TimeToCheck => {}
                // One is already on the way.
                Event::DidCheck(_) if self.update == Update::Installing => {}
                Event::DidCheck(Ok(new_one)) => {
                    self.say_update(new_one.as_ref().map_or(Update::UpToDate, |n| Update::HasSome(n.version.to_string())));
                    self.new_one = new_one;
                }
                Event::DidCheck(Err(e)) => {
                    // Alone and without internet, it only tries again tomorrow.
                    if self.update == Update::Checking {
                        self.say_update(Update::Failed(e));
                    }
                }
                Event::DidNotUpdate(e) => self.say_update(Update::Failed(e)),
                Event::Quit => return false,
            }
        }
        // A game changes the resolution on entering: redoing the bars and work area then takes the foreground from it.
        // Leaving full screen is also an event, and then they're redone.
        screen |= self.postponed_screen;
        self.postponed_screen = screen && doca_windows::is_fullscreen();
        if screen && !self.postponed_screen {
            self.gfx.recover();
            if self.monitors != doca_dock::monitors() {
                report_error(self.create_docks().map_err(|e| e.to_string()));
            }
            self.floaters.iter().for_each(Floater::settle_in);
            self.settle_in(true);
        }
        if dock {
            *self.groups.borrow_mut() = self.state.groups();
            self.docks.iter().for_each(|d| d.spaces(self.state.spaces.iter().map(Space::app).collect()));
            let items = self.state.dock();
            self.docks.iter().for_each(|d| d.items(items));
        }
        for a in self.state.missing_icons() {
            _ = self.ask_icon.send(a);
        }
        if launchpad && self.launchpad.is_open() {
            self.launchpad.items(&self.state.launchpad());
        }
        true
    }

    fn dock_action(&mut self, i: usize, a: DockAction) -> bool {
        if !matches!(a, DockAction::Clicked(_) | DockAction::NewWindow(_) | DockAction::SwitchTo(_)) {
            return self.act_on_dock(i, a);
        }
        // The app first: on closing, our windows give the foreground back to whoever had it, and the right to call
        // another would go with it.
        unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) }
        let stays = self.act_on_dock(i, a);
        self.panel.close();
        self.clips.close();
        self.launchpad.close();
        self.docks.iter().for_each(Dock::end_switch);
        stays
    }

    fn act_on_dock(&mut self, i: usize, a: DockAction) -> bool {
        // The dock doesn't take focus from the panel, so the panel doesn't notice the click.
        if !matches!(
            a,
            DockAction::OpenPanel
                | DockAction::OpenNetwork
                | DockAction::OpenNotices
                | DockAction::Clicked(_)
                | DockAction::NewWindow(_)
                | DockAction::SwitchTo(_)
                | DockAction::Music(_)
                | DockAction::ChangeVolume(_)
                | DockAction::AppVolume(..)
                | DockAction::ToggleMute
                | DockAction::SilenceMic(_)
                | DockAction::UseKeyboard(_)
                | DockAction::Desktop(_)
                | DockAction::Tip(_)
                | DockAction::StopFloating(_)
        ) {
            self.panel.close();
        }
        // A group has no window of its own: opens what's closed and brings up the rest.
        if let DockAction::Clicked(id) | DockAction::NewWindow(id) = &a {
            if let Some(name) = id.strip_prefix(GROUP) {
                self.docks.iter().for_each(|d| d.opening(id));
                for app in self.state.of_group(name) {
                    match self.state.on_click(&app.id) {
                        Action::Open(_) => self.open(&app.id),
                        Action::Activate(j) | Action::Minimize(j) => doca_windows::activate(j),
                        Action::Nothing => {}
                    }
                }
                return true;
            }
            if let Some(e) = self.state.space(id).cloned() {
                self.reassemble(e);
                return true;
            }
        }
        match a {
            DockAction::SnapWindow(j, where_to) => _ = std::thread::spawn(move || doca_windows::snap_window(j, where_to)),
            DockAction::Timer(p) => self.request_timer(p),
            DockAction::Space(p) => self.request_space(p),
            DockAction::Clicked(id) => match self.state.on_click(&id) {
                Action::Open(_) => self.open(&id),
                Action::Activate(j) => doca_windows::activate(j),
                Action::Minimize(j) => doca_windows::minimize(j),
                Action::Nothing => {}
            },
            DockAction::NewWindow(id) => self.open(&id),
            DockAction::SwitchTo(j) => doca_windows::activate(j),
            DockAction::CloseOneWindow(j) => doca_windows::close(j),
            DockAction::ThumbButton(j, id) => doca_windows::thumb_button(j, id),
            DockAction::CloseWindows(id) => self.state.windows_of(&id).into_iter().for_each(doca_windows::close),
            DockAction::PinApp(id) => self.state.pin_app(&id),
            DockAction::Unpin(id) => self.state.unpin(&id),
            DockAction::AsAdmin(id) => self.launchpad_action(LaunchpadAction::AsAdmin(id)),
            DockAction::ShowFolder(id) => self.launchpad_action(LaunchpadAction::ShowFolder(id)),
            DockAction::Uninstall(id) => self.launchpad_action(LaunchpadAction::Uninstall(id)),
            DockAction::OpenSetting(uri) => address(uri),
            DockAction::PowerAction(e) => in_other_thread(move || power::perform(e)),
            DockAction::ForceClose(id) => {
                let (name, windows) = (self.state.app(&id).map(|a| a.name).unwrap_or_default(), self.state.windows_of(&id));
                in_other_thread(move || {
                    let failure = |e| failed(&tf("Não deu para fechar {}: {}", &[&name, &e]));
                    let targets = windows.into_iter().filter_map(|j| doca_windows::target(j).transpose()).collect::<std::result::Result<Vec<_>, String>>().map_err(failure)?;
                    if !confirm(&tf("Forçar o fechamento de {}?\nO que não foi salvo se perde.", &[&name])) {
                        return Ok(());
                    }
                    targets.iter().try_for_each(|a| a.terminate()).map_err(failure)
                });
            }
            DockAction::OpenRecent(id, r) => _ = self.state.app(&id).map(|a| in_other_thread(move || doca_apps::open_recent(&a, &r).map_err(|e| failed(&e)))),
            DockAction::OpenTask(t) => in_other_thread(move || doca_apps::open_task(&t).map_err(|e| failed(&e))),
            DockAction::CarryWindow(j, x, y) => _ = std::thread::spawn(move || doca_windows::carry_to(j, x, y)),
            DockAction::FloatWindow(j) => {
                self.floaters.retain(|f| f.window() != j);
                let taken: Vec<_> = self.floaters.iter().map(Floater::placement).collect();
                self.floaters.extend(self.docks.get(i).and_then(|d| d.float_window(j, &taken)));
            }
            DockAction::StopFloating(j) => self.floaters.retain(|f| f.window() != j),
            DockAction::UseKeyboard(id) => doca_status::use_keyboard(id),
            DockAction::Desktop(d) => desktop(d),
            DockAction::Tip(a) => {
                let window = self.queue.window;
                in_other_thread(move || tips::act(a, window).map_err(|e| failed(&e)));
            }
            DockAction::SilenceMic(sim) => _ = self.age.send(ControlCommand::SilenceMics(sim)),
            DockAction::PickColor => {
                let f = self.queue.clone();
                std::thread::spawn(move || {
                    // The menu that asked is still fading, and it would be in the picture.
                    std::thread::sleep(Duration::from_millis(300));
                    f.put(Event::PickColor);
                });
            }
            DockAction::Picked(c) => {
                let tip = tips::color(c);
                if doca_clipboard::copy(self.queue.window, &tip.text, false) {
                    self.tip(tip);
                }
            }
            DockAction::ExportSettings => {
                let c = self.config();
                in_other_thread(move || backup::export(&c).map_err(|e| failed(&e)));
            }
            DockAction::ImportSettings => {
                let f = self.queue.clone();
                in_other_thread(move || {
                    let Some(c) = backup::import().map_err(|e| failed(&e))? else { return Ok(()) };
                    if confirm(t("Trocar as suas configurações, os fixados, as pastas e os espaços pelos do arquivo?\nOs de agora ficam guardados em config.antes.json.")) {
                        f.put(Event::Import(Box::new(c)));
                    }
                    Ok(())
                });
            }
            DockAction::Loads(p) => self.request_load(p),
            DockAction::Released(id, files) => {
                let Some(app) = self.state.app(&id) else { return true };
                let f = self.queue.clone();
                in_other_thread(move || {
                    let r = doca_apps::drop_on(&app, &files).map_err(|e| failed(&e));
                    f.put(Event::Trash(doca_apps::trash_is_empty()));
                    r
                });
            }
            DockAction::PinFolder(p) => {
                let app = App::for_folder(&p);
                if !self.state.pinned(&app.id) {
                    self.state.pinned_apps.push(app);
                }
            }
            DockAction::ToggleTrash => self.state.toggle(state::trash()),
            DockAction::ToggleDownloads => _ = doca_apps::downloads().map(|p| self.state.toggle(App::for_folder(&p))),
            DockAction::EmptyTrash => {
                let f = self.queue.clone();
                in_other_thread(move || {
                    let r = doca_apps::empty_trash();
                    f.put(Event::Trash(doca_apps::trash_is_empty()));
                    r
                });
            }
            DockAction::ShowDesktop => _ = std::thread::spawn(doca_windows::desktop),
            DockAction::Music(c) => _ = self.age.send(c),
            DockAction::Reordered(ids) => self.state.reorder(&ids),
            DockAction::OpenLaunchpad => self.toggle_launchpad(),
            DockAction::OpenNetwork => {
                if self.panel.is_open() != Some(Tab::ControlState) {
                    self.toggle_panel(i, Tab::ControlState);
                    if self.panel.is_open().is_some() {
                        self.panel.show_wifi();
                    }
                } else if !self.panel.show_wifi() {
                    self.panel.close();
                }
            }
            DockAction::OpenPanel => self.toggle_panel(i, Tab::ControlState),
            DockAction::OpenNotices => self.toggle_panel(i, Tab::Notices),
            DockAction::OpenClips => self.open_clips(i),
            DockAction::OpenTaskManager => in_other_thread(|| doca_apps::open(&task_manager())),
            DockAction::ChangeVolume(v) => _ = self.age.send(ControlCommand::Volume(v)),
            DockAction::AppVolume(id, steps) => _ = self.spins.send(volume::Turn { names: self.state.names(&id), id, steps }),
            DockAction::ToggleMute => _ = self.age.send(ControlCommand::ToggleMute),
            DockAction::Options(o) => {
                self.apply(o);
                self.save();
            }
            DockAction::CheckUpdate => self.check_update(true),
            DockAction::Refresh => self.refresh(),
            DockAction::Store(r) => self.store_request(i, r),
            DockAction::OpenPage(p) => in_other_thread(move || doca_apps::open_page(p)),
            DockAction::Quit => return false,
        }
        true
    }

    fn show_status(&mut self, mut s: Status) {
        // The name the person knows is the Launchpad one.
        for q in s.camera.iter_mut().chain(s.mic.iter_mut().flat_map(|m| m.who.iter_mut())) {
            if let Some(a) = self.state.installed.iter().find(|a| belongs_to(a, &q.id)) {
                q.name = a.name.clone();
            }
        }
        s.drives = self.drives.clone().filter(|_| self.options.tell_drive).unwrap_or_default();
        self.docks.iter().for_each(|d| d.status(&s));
        self.desk.data(|d| d.status(s.clone()));
        self.status = s;
    }

    fn request_load(&mut self, p: LoadRequest) {
        match p {
            LoadRequest::DidOpen => {
                let f = self.queue.clone();
                let names = self.state.installed.iter().filter_map(|a| Some((a.exe.as_ref()?.to_string_lossy().to_lowercase(), a.name.clone()))).collect();
                self.loads = Some(loads::watch(names, move |p| f.put(Event::Loads(p))));
            }
            LoadRequest::DidClose => self.loads = None,
            LoadRequest::CalmDown(exe, sim) => {
                let watcher = self.loads.clone();
                std::thread::spawn(move || {
                    loads::calm_down(&exe, sim);
                    _ = watcher.as_ref().map(loads::Watcher::now);
                });
            }
            LoadRequest::Close(exe) => {
                let windows = self.state.windows_of_exe(&exe);
                if !windows.is_empty() {
                    return windows.into_iter().for_each(doca_windows::close);
                }
                in_other_thread(move || {
                    let name = doca_apps::name(exe.as_ref());
                    // The processes as of now: after the question the numbers could belong to others.
                    let targets = loads::processes_of(&exe);
                    if !confirm(&tf("{} não tem janela aberta. Encerrar mesmo assim?\nO que não foi salvo se perde.", &[&name])) {
                        return Ok(());
                    }
                    loads::terminate(targets).map_err(|e| failed(&tf("Não deu para fechar {}: {}", &[&name, &e])))
                });
            }
        }
    }

    fn launchpad_action(&mut self, a: LaunchpadAction) {
        match a {
            LaunchpadAction::Open(id) => self.open(&id),
            LaunchpadAction::PinApp(id) => self.state.pin_app(&id),
            LaunchpadAction::Unpin(id) => self.state.unpin(&id),
            LaunchpadAction::AsAdmin(id) => _ = self.state.app(&id).map(|a| in_other_thread(move || doca_apps::open_as_admin(&a).map_err(|e| failed(&e)))),
            LaunchpadAction::ShowFolder(id) => _ = self.state.app(&id).map(|a| in_other_thread(move || doca_apps::show_folder(&a))),
            LaunchpadAction::Uninstall(id) => _ = self.state.app(&id).map(|a| in_other_thread(move || uninstall(&a))),
            LaunchpadAction::PinGroup(name) => {
                let app = App::for_group(&name);
                if !self.state.pinned(&app.id) {
                    self.state.pinned_apps.push(app);
                }
            }
            LaunchpadAction::Folders(p) => {
                self.state.replace_folders(p);
                self.save();
            }
            LaunchpadAction::Search(text) => self.search(text),
            LaunchpadAction::OpenHit(a) if a.kind == HitKind::Store => self.open_shop(0),
            LaunchpadAction::OpenHit(a) if a.kind == HitKind::Timer => {
                if a.id == "timer:pomodoro" {
                    self.request_timer(TimerRequest::Pomodoro);
                } else if let Some(s) = a.id.strip_prefix("timer:").and_then(|s| s.parse().ok()) {
                    self.request_timer(TimerRequest::Begin(s));
                }
            }
            LaunchpadAction::OpenHit(a) => in_other_thread(move || doca_search::open(&a)),
            LaunchpadAction::DidClose => _ = self.query.fetch_add(1, Ordering::Relaxed),
        }
    }

    fn panel_action(&mut self, a: PanelAction) {
        match a {
            PanelAction::ControlCommand(c) => _ = self.age.send(c),
            PanelAction::Tray(id, button, x, y) => _ = self.tray.as_ref().map(|b| b.click(&id, button, x, y)),
            PanelAction::OpenNotice(a) => {
                _ = self.notices.as_ref().map(|v| v.remove(a.id));
                in_other_thread(move || doca_apps::open(&App { id: a.app, name: a.name, exe: None }));
            }
            PanelAction::RemoveNotice(id) => _ = self.notices.as_ref().map(|v| v.remove(id)),
            PanelAction::ClearNotices => _ = self.notices.as_ref().map(Notices::clear),
            PanelAction::OpenSetting(uri) => address(uri),
            PanelAction::DidClose => {
                self.panel_closed = Some(Instant::now());
                // Each one waits for its own thread to finish; the UI doesn't.
                let (c, a) = (self.controls.take(), self.notices.take());
                std::thread::spawn(move || drop((c, a)));
            }
        }
    }

    fn toggle_panel(&mut self, i: usize, tab: Tab) {
        if self.panel.is_open() == Some(tab) {
            return self.panel.close();
        }
        if self.panel_closed.take().is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        let Some((right_side, border, goes_down)) = self.docks.get(i).map(Dock::corner) else { return };
        self.panel.open(tab, (right_side, if goes_down { border + GAP } else { border - GAP }, goes_down));
        if self.controls.is_none() {
            let f = self.queue.clone();
            self.controls = Some(doca_controls::watch(move |c| f.put(Event::ControlState(c))));
            let f = self.queue.clone();
            std::thread::spawn(move || f.put(Event::ControlState(doca_controls::read())));
            // The first time may wait for the person to answer the Windows prompt.
            let f = self.queue.clone();
            std::thread::spawn(move || {
                let g = f.clone();
                f.put(Event::NoticeReader(Notices::fresh(move |a| g.put(Event::Notices(a)))));
            });
        }
    }

    fn open_clips(&self, i: usize) {
        if self.clips.is_open() {
            self.clips.close();
        } else if let Some(d) = self.docks.get(i) {
            self.clips.open(d.top_y() - GAP);
            d.bring_on_top();
        }
    }

    fn read_drives(&self) {
        let f = self.queue.clone();
        let turn = self.drive_turn.get().wrapping_add(1);
        self.drive_turn.set(turn);
        std::thread::spawn(move || f.put(Event::Drives(turn, doca_controls::drives())));
    }
    fn show_drives(&mut self, now: Vec<Drive>) {
        let before = self.drives.replace(now.clone());
        self.show_status(self.status.clone());
        if let Some(d) = just_plugged(before, now).filter(|_| self.options.tell_drive) {
            self.tip(tips::drive(&d));
        }
    }
    /// Starts and stops watching what the options ask for.
    fn watch_tips(&mut self) {
        if !self.options.tell_code {
            // It waits for its own thread to finish; the UI doesn't.
            let codes = self.codes.take();
            std::thread::spawn(move || drop(codes));
        } else if self.codes.is_none() {
            let f = self.queue.clone();
            std::thread::spawn(move || {
                let g = f.clone();
                f.put(Event::CodeReader(doca_notices::watch_codes(move |who, code| g.put(Event::Code(who, code)))));
            });
        }
        if !self.options.tell_download {
            self.downloads = None;
        } else if self.downloads.is_none() {
            let f = self.queue.clone();
            self.downloads = doca_apps::downloads().and_then(|p| doca_apps::watch_downloads(p, move |file| f.put(Event::Downloaded(file))));
        }
    }

    /// On the dock of the monitor the person is on, and never over a game or a video.
    fn tip(&self, tip: Tip) {
        if !doca_windows::is_fullscreen() {
            self.docks.iter().for_each(Dock::drop_tip);
            self.drive_tip.set(tip.buttons.iter().any(|b| matches!(b.1, TipAction::EjectDrive(_))));
            _ = self.dock_of_pointer().map(|d| d.tip(tip));
        }
    }
    fn show_capture(&self, c: Capture) {
        self.docks.iter().for_each(Dock::drop_capture);
        _ = self.dock_of_pointer().map(|d| d.capture(c));
    }
    fn dock_of_pointer(&self) -> Option<&Dock> {
        let mut p = POINT::default();
        let monitor = unsafe {
            _ = GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize
        };
        self.docks.get(self.monitors.iter().position(|m| *m == monitor).unwrap_or(0))
    }

    fn search(&self, text: String) {
        let turn = self.query.fetch_add(1, Ordering::Relaxed) + 1;
        if text.is_empty() {
            return;
        }
        let (query, queue) = (self.query.clone(), self.queue.clone());
        std::thread::spawn(move || {
            let still = || query.load(Ordering::Relaxed) == turn;
            // Fast typists don't pay for one search per letter.
            std::thread::sleep(Duration::from_millis(60));
            if still() {
                let hits = doca_search::search(&text, &still);
                if still() {
                    queue.put(Event::Hits(text, hits));
                }
            }
        });
    }

    fn open(&self, id: &str) {
        let Some(app) = self.state.app(id) else { return };
        self.docks.iter().for_each(|d| d.opening(id));
        in_other_thread(move || doca_apps::open(&app));
    }

    /// One of the bars is always in view at the screen edge.
    fn stays_at_edge(&self) -> bool {
        let o = &self.options;
        if o.apart() {
            return o.mode(false) != Collapse::Hide && o.row == 0;
        }
        let of_clock = if o.joint == Joint::Absent { o.clock_row } else { o.row };
        [(o.mode(false), o.row), (o.mode(true), of_clock)].iter().any(|(r, l)| *r != Collapse::Hide && *l == 0)
    }

    /// An Alt+Tab key press: the first one opens it.
    fn switch(&mut self, vk: u16, shift: bool) {
        let Some(d) = self.docks.first() else { return };
        if d.switching() {
            return d.switch_key(vk, shift);
        }
        if vk == VK_TAB.0 {
            let (windows, start) = self.state.for_switching(&doca_windows::in_z_order());
            let last_one = windows.len().saturating_sub(1);
            d.switch(windows, if shift { last_one } else { start });
        }
    }

    fn toggle_launchpad(&mut self) {
        if self.launchpad.is_open() {
            return self.launchpad.close();
        }
        self.launchpad.items(&self.state.launchpad());
        // Moved to the top, the dock would sit in the middle of the grid.
        let tall = self.docks.first().filter(|_| self.stays_at_edge()).map_or(0, Dock::height);
        self.launchpad.open(match self.options.side {
            Side::Bottom => (tall, 0),
            Side::Top => (0, tall),
            _ => (0, 0),
        });
        if self.options.row == 0 {
            self.docks.iter().for_each(Dock::bring_on_top);
        }
        self.list_apps();
    }

    fn request_timer(&mut self, p: TimerRequest) {
        let now = Instant::now();
        match p {
            TimerRequest::Begin(s) => self.timer = Some(timer::Countdown::new_one(s, now)),
            TimerRequest::Pomodoro => self.timer = Some(timer::Countdown::pomodoro(now)),
            TimerRequest::PauseResume => _ = self.timer.as_mut().map(|t| t.pause_resume(now)),
            TimerRequest::Stop => self.timer = None,
        }
        self.show_timer();
    }
    fn second(&mut self) {
        if self.timer.as_mut().is_some_and(|t| t.step(Instant::now())) {
            unsafe { _ = MessageBeep(MB_ICONWARNING) }
        }
        self.show_timer();
    }
    fn show_timer(&mut self) {
        let t = self.timer.as_ref().map(|t| t.see(Instant::now()));
        self.docks.iter().for_each(|d| d.timer(t));
        if !self.timer.as_ref().is_some_and(timer::Countdown::counting) {
            self.pulse = None;
        } else if self.pulse.is_none() {
            let lives = Arc::new(());
            let (looks, f) = (Arc::downgrade(&lives), self.queue.clone());
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(1));
                if looks.strong_count() == 0 {
                    break;
                }
                f.put(Event::Second);
            });
            self.pulse = Some(lives);
        }
    }

    /// In a full-screen game or video the dock goes away, and what it shows doesn't need to be read. With another
    /// monitor, the one there stays in view.
    fn watch_or_not(&mut self) {
        let needs = !self.fullscreen || self.docks.len() > 1;
        if needs == self.status_watcher.is_some() {
            return;
        }
        if !needs {
            // Each one waits for its own thread to finish; the UI doesn't.
            let v = (self.status_watcher.take(), self.music_watcher.take());
            std::thread::spawn(move || drop(v));
            return;
        }
        let f = self.queue.clone();
        self.status_watcher = Some(doca_status::watch(move |s| f.put(Event::Status(with_names(s)))));
        let f = self.queue.clone();
        self.music_watcher = Some(doca_controls::watch_music(move |m| f.put(Event::Music(m))));
        // The watcher only speaks when something changes, and what's on display may be from before the game.
        let f = self.queue.clone();
        std::thread::spawn(move || f.put(Event::Status(with_names(doca_status::read()))));
    }

    /// Only matters with it on the dock. shortcut: the icon only updates when some window changes; listen for shell
    /// changes if that bothers anyone.
    fn see_trash(&mut self) {
        if !self.state.pinned(TRASH) || self.saw_trash.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.saw_trash = Some(Instant::now());
        let f = self.queue.clone();
        std::thread::spawn(move || f.put(Event::Trash(doca_apps::trash_is_empty())));
    }

    fn list_apps(&self) {
        let queue = self.queue.clone();
        std::thread::spawn(move || queue.put(Event::Apps(doca_apps::enumerate_all())));
    }

    fn apply(&mut self, mut new_ones: Options) {
        new_ones.touch_edge();
        let before = std::mem::replace(&mut self.options, new_ones);
        let other_language = new_ones.language != before.language;
        if other_language {
            doca_i18n::set_value(new_ones.language);
            self.gfx.shared.set_locale(doca_i18n::tag());
        }
        // The name comes saved, in the language it was pinned in.
        self.state.pinned_apps.iter_mut().filter(|a| a.trash()).for_each(|a| *a = state::trash());
        // Also the first time, and if someone removed it from the list from outside without turning it off here.
        if new_ones.start_with_windows != before.start_with_windows || (new_ones.start_with_windows && start::installed_copy()) {
            report_error(start::turn_on(new_ones.start_with_windows));
        }
        self.clips.keep(new_ones.keep_clips);
        let f = self.queue.clone();
        self.clips.take_capture(new_ones.show_capture.then(|| Rc::new(move |c| away_from_fullscreen(f.clone(), c)) as _));
        let which_ones = |o: &Options| (o.windows_key, o.alt_tab);
        if which_ones(&new_ones) == (false, false) {
            self.key = None;
        } else if self.key.is_none() || which_ones(&new_ones) != which_ones(&before) {
            // The old hook goes first, or both would handle the same key.
            self.key = None;
            let f = self.queue.clone();
            self.key = doca_hotkeys::watch(new_ones.windows_key, new_ones.alt_tab, move |t| f.put(Event::Key(t))).map_err(|e| eprintln!("doca: {e}")).ok();
        }
        if new_ones.replace_taskbar != self.hiding {
            self.take_over(new_ones.replace_taskbar);
        }
        self.docks.iter().for_each(|d| d.options(&self.options));
        self.watch_tips();
        if new_ones.tell_drive != before.tell_drive {
            self.show_status(self.status.clone());
        }
        if new_ones.appearance != before.appearance && !other_language {
            self.desk.rebuild(self.manner());
        }
        self.settle_in(other_language);
        if other_language {
            self.show_widgets();
            // The date also changes.
            self.show_status(with_names(doca_status::read()));
        }
    }

    fn take_over(&mut self, sim: bool) {
        if sim {
            // Without a guard nothing gets hidden.
            match doca_taskbar::start_guard().and_then(|()| doca_taskbar::hide()) {
                Ok(()) => {
                    self.hiding = true;
                    self.relief = Some(relief::begin());
                    self.bar_watcher = Some(doca_taskbar::watch());
                    let f = self.queue.clone();
                    let g = self.queue.clone();
                    self.tray = Tray::new_one(move |v| f.put(Event::Tray(v)), move |m| g.put(Event::Marks(m))).map_err(|e| eprintln!("doca: {e}")).ok();
                    return;
                }
                Err(e) => eprintln!("doca: {e}"),
            }
        }
        self.hiding = false;
        self.options.replace_taskbar = false;
        self.tray = None;
        self.state.marks.clear();
        self.relief = None;
        // Before giving it back, or it would be hidden again.
        self.bar_watcher = None;
        self.panel.tray(&[]);
        for d in &self.docks {
            doca_taskbar::release(d.window());
            // Or its strip would be measured as part of the Windows taskbar.
            if let Some((w, ..)) = d.own_bar() {
                doca_taskbar::release(w);
            }
        }
        doca_taskbar::restore();
    }

    fn say_update(&mut self, a: Update) {
        self.docks.iter().for_each(|d| d.update(&a));
        self.update = a;
    }

    fn check_update(&mut self, on_demand: bool) {
        if matches!(self.update, Update::Checking | Update::Installing) {
            return;
        }
        if on_demand {
            self.say_update(Update::Checking);
        }
        let f = self.queue.clone();
        std::thread::spawn(move || f.put(Event::DidCheck(doca_update::find_all(env!("CARGO_PKG_VERSION")))));
    }

    /// Only at the person's request.
    fn refresh(&mut self) {
        let Some(new_one) = self.new_one.take() else { return };
        self.say_update(Update::Installing);
        let f = self.queue.clone();
        std::thread::spawn(move || {
            if let Err(e) = new_one.download(&update_folder()).and_then(|i| i.install()) {
                f.put(Event::DidNotUpdate(e.clone()));
                failed(&e);
            }
        });
    }

    fn create_docks(&mut self) -> Result<()> {
        let monitors = doca_dock::monitors();
        // Between one monitor leaving and another coming in there may be none; the next notification follows right
        // away.
        if monitors.is_empty() {
            return Ok(());
        }
        self.monitors = monitors;
        self.docks.clear();
        for (i, &m) in self.monitors.iter().enumerate() {
            let f = self.queue.clone();
            let dock = Dock::on_monitor(&self.gfx, m, Rc::new(move |a| f.put(Event::Dock(i, a))))?;
            dock.options(&self.options);
            dock.titles(&self.titles);
            dock.status(&self.status);
            dock.music(self.music.as_ref());
            dock.leave(self.duties);
            dock.update(&self.update);
            dock.timer(self.timer.as_ref().map(|t| t.see(Instant::now())));
            let groups = self.groups.clone();
            dock.of_app(move |a| match a.group() {
                Some(n) => OfApp { recents: groups.borrow().get(n).cloned().unwrap_or_default(), tasks: vec![] },
                None if a.space() => OfApp::default(),
                None => of_app(a),
            });
            dock.spaces(self.state.spaces.iter().map(Space::app).collect());
            dock.items(self.state.dock());
            self.docks.push(dock);
        }
        self.docks[0].show(!self.fullscreen);
        Ok(())
    }

    /// The position of each dock; with `redo`, also the sizes and painting, after creating or after the screen
    /// changes.
    fn settle_in(&self, redo: bool) {
        if redo && self.hiding {
            // Again: Explorer creates visible bars when it restarts or gains a monitor.
            report_error(doca_taskbar::hide());
        }
        if redo {
            self.desk.reserve_again();
        }
        for (d, &m) in self.docks.iter().zip(&self.monitors) {
            let reservation = self.hiding && self.stays_at_edge() && !self.options.windows_underneath;
            if !reservation {
                doca_taskbar::release(d.window());
            }
            let below = |s: Side| if self.hiding || s != Side::Bottom { 0 } else { real_taskbar(m) };
            d.gap(below(self.options.side), below(self.options.side_of(true)));
            if redo {
                d.rebuild();
            }
            if reservation {
                doca_taskbar::reserve(d.window(), self.options.side, d.height());
            }
            if let Some((w, side, px)) = d.own_bar() {
                if self.hiding && !self.options.windows_underneath && self.options.clock_row == 0 && self.options.mode(true) != Collapse::Hide {
                    doca_taskbar::reserve(w, side, px);
                } else {
                    doca_taskbar::release(w);
                }
            }
        }
        if redo {
            self.desk.rebuild(self.manner());
        }
        self.around();
        if !redo {
            return;
        }
        self.launchpad.rebuild();
        self.panel.rebuild();
        self.clips.rebuild();
        self.dress_shop();
    }

    fn save_if_changed(&self, before: &[App]) -> bool {
        let changed = before != self.state.pinned_apps;
        if changed {
            self.save();
        }
        changed
    }
    fn config(&self) -> Config {
        Config {
            pinned_apps: self.state.pinned_apps.clone(),
            options: self.options,
            folders: self.state.folders.clone(),
            spaces: self.state.spaces.clone(),
            store: self.store.clone(),
            blocks: self.desk.board(),
        }
    }
    fn save(&self) {
        report_error(self.try_save());
    }
    fn try_save(&self) -> std::result::Result<(), String> {
        self.file.as_ref().map_or(Ok(()), |a| config::save(a, &self.config()).map_err(|e| e.to_string()))
    }
    fn import(&mut self, c: Config) {
        self.end_trial();
        let before = self.config();
        if let Some(a) = &self.file {
            // Without the copy, nothing changes.
            if let Err(e) = config::save(&a.with_file_name("config.antes.json"), &before) {
                return in_other_thread(move || Err(failed(&tf("Não deu para salvar o arquivo: {}", &[&e]))));
            }
        }
        let known: Vec<App> = self.state.installed.iter().chain(&self.state.pinned_apps).chain(self.state.spaces.iter().flat_map(|s| s.windows.iter().map(|w| &w.app))).cloned().collect();
        let installed: Vec<_> = self.shelf.list().into_iter().chain(doca_widgets::models::all().into_iter().map(|p| p.info)).map(|i| i.id).collect();
        let c = backup::of_here(c, &known, &installed, &self.options);
        // The catalog number is this computer's: a file can neither lower it nor lock the store.
        let had = self.store.theme.is_some();
        self.store = StoreConfig { last_catalog: self.store.last_catalog, ..c.store };
        self.state.pinned_apps = c.pinned_apps;
        self.state.folders = c.folders;
        self.state.bring_spaces(c.spaces);
        self.launchpad.folders(&self.state.folders);
        self.theme_from_file(had);
        self.widgets_at(Some(c.blocks));
        self.apply(c.options);
        self.settle_in(true);
        self.save();
    }
}

/// Only hands over the capture when there's no full screen. The Windows snip also covers the screen and may still be
/// leaving it; a game or a video stays, and then the image is discarded.
fn away_from_fullscreen(f: Queue, c: Capture) {
    std::thread::spawn(move || {
        for _ in 0..15 {
            if !doca_windows::is_fullscreen() {
                return f.put(Event::Capture(c));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

/// Dragging a slider sends values faster than Windows applies them: only the newest matters.
fn only_the_latest(cs: Vec<ControlCommand>) -> Vec<ControlCommand> {
    let the_same = |a: &ControlCommand, b: &ControlCommand| match (a, b) {
        (ControlCommand::Volume(_), ControlCommand::Volume(_))
        | (ControlCommand::Mic(_), ControlCommand::Mic(_))
        | (ControlCommand::Brightness(_), ControlCommand::Brightness(_))
        | (ControlCommand::SwitchTo(_), ControlCommand::SwitchTo(_)) => true,
        (ControlCommand::ProgramVolume(x, _), ControlCommand::ProgramVolume(y, _)) => x == y,
        _ => false,
    };
    let mut v: Vec<ControlCommand> = vec![];
    for c in cs {
        if v.last().is_some_and(|u| the_same(u, &c)) {
            v.pop();
        }
        v.push(c);
    }
    v
}

/// Between the island and what opens above it, in physical pixels.
const GAP: i32 = 10;

fn update_folder() -> std::path::PathBuf {
    config::path().map_or_else(|| std::env::temp_dir().join("Doca-atualizacao"), |a| a.with_file_name("atualizacao"))
}

fn task_manager() -> App {
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\Taskmgr.exe");
    App { id: exe.to_string_lossy().into_owned(), name: t("Gerenciador de Tarefas").into(), exe: Some(exe) }
}

/// A program slow to open would hold up the dock.
fn in_other_thread(f: impl FnOnce() -> std::result::Result<(), String> + Send + 'static) {
    std::thread::spawn(move || report_error(f()));
}

fn report_error(r: std::result::Result<(), String>) {
    if let Err(e) = r {
        eprintln!("doca: {e}");
    }
}
/// Tells the person what didn't work in a request of theirs.
fn failed(text: &str) -> String {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Doca"), MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) };
    text.into()
}

/// For the menu, which waits for this: whatever takes too long is left out.
fn of_app(app: &App) -> OfApp {
    let until = Instant::now() + Duration::from_millis(200);
    let (sender, tasks) = channel();
    let a = app.clone();
    std::thread::spawn(move || sender.send(doca_apps::tasks(&a, 8)));
    let (sender, recents) = channel();
    let a = app.clone();
    std::thread::spawn(move || sender.send(doca_apps::recents(&a, if a.folder().is_some() { 15 } else { 8 })));
    let left_over = || until.saturating_duration_since(Instant::now());
    OfApp { recents: recents.recv_timeout(left_over()).unwrap_or_default(), tasks: tasks.recv_timeout(left_over()).unwrap_or_default() }
}

/// The id of who uses the microphone is the executable or, for Store apps, the package family.
fn belongs_to(a: &App, id: &str) -> bool {
    a.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(id)) || a.id.split_once('!').is_some_and(|(family, _)| family.eq_ignore_ascii_case(id))
}

/// Reads the name from the program file: call off the UI thread.
fn with_names(mut s: Status) -> Status {
    for q in s.camera.iter_mut().chain(s.mic.iter_mut().flat_map(|m| m.who.iter_mut())) {
        if q.id.contains('\\') {
            q.name = doca_apps::name(q.id.as_ref());
        }
    }
    s
}

/// `false` if the person gave up. The preselected button is No.
fn confirm(text: &str) -> bool {
    let style_of = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Doca"), style_of) == IDYES }
}

/// Opens the program's own uninstaller; if there isn't exactly one that is its own, the Windows list.
fn uninstall(app: &App) -> std::result::Result<(), String> {
    match doca_apps::uninstaller(app) {
        Uninstaller::Program { name, command } => {
            if !confirm(&tf("Desinstalar {}?", &[&name])) {
                return Ok(());
            }
            doca_apps::run_uninstaller(&command)
        }
        Uninstaller::Page(uri) => doca_apps::open_address(&uri),
    }
}

/// Through Windows' own shortcuts, the only public way. In another thread, which each step may keep waiting.
fn desktop(d: DesktopRequest) {
    std::thread::spawn(move || {
        let (keys, times) = desktop_keys(d);
        (0..times).all(|_| doca_hotkeys::type_shortcut(&keys))
    });
}

fn desktop_keys(d: DesktopRequest) -> (Vec<VIRTUAL_KEY>, usize) {
    match d {
        DesktopRequest::Move(n) => (vec![VK_LWIN, VK_CONTROL, if n > 0 { VK_RIGHT } else { VK_LEFT }], n.unsigned_abs() as usize),
        DesktopRequest::Add => (vec![VK_LWIN, VK_CONTROL, VK_D], 1),
        DesktopRequest::Close => (vec![VK_LWIN, VK_CONTROL, VK_F4], 1),
        DesktopRequest::Overview => (vec![VK_LWIN, VK_TAB], 1),
    }
}

fn address(uri: &'static str) {
    in_other_thread(move || doca_apps::open_address(uri));
}

/// How much the Windows taskbar takes at the bottom of the monitor.
fn real_taskbar(monitor: isize) -> i32 {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(HMONITOR(monitor as _), &mut m).as_bool() {
            return 0;
        }
    }
    m.rcMonitor.bottom - m.rcWork.bottom
}

fn create_central(name: PCWSTR) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class_name = WNDCLASSW { lpfnWndProc: Some(central_proc), hInstance: inst.into(), lpszClassName: CENTRAL_PROC, ..Default::default() };
        RegisterClassW(&class_name);
        // Top-level and hidden, not message-only: that's the only way it gets system broadcasts.
        CreateWindowExW(WS_EX_TOOLWINDOW, CENTRAL_PROC, name, WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

fn run(side_by_side: bool, seconds: Option<u32>, did_not_update: bool, item: Option<PathBuf>) -> Result<()> {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let apart = config::apart().is_some();
        let _only_one = CreateMutexW(None, false, if apart { w!("Local\\DocaTeste") } else { w!("Local\\DocaUnica") })?;
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        let name = if apart { w!("Doca (teste)") } else { w!("Doca") };
        if already {
            if let Some(file) = item {
                start::ask_running(name, &file);
            }
            return Ok(());
        }
        if did_not_update {
            std::thread::spawn(|| failed(t("A atualização não terminou. A Doca continua na versão de antes.")));
        }
        // Left over from a time when not even the guard managed to give it back.
        if !apart {
            doca_taskbar::restore();
        }

        let _dispatcher =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let hwnd = create_central(name)?;
        let (sender, receives) = channel();
        let queue = Queue { sender, window: hwnd.0 as Window };
        QUEUE.with(|f| _ = f.set((queue.clone(), RegisterWindowMessageW(w!("TaskbarCreated")))));

        let file = config::path();
        let read_one = file.as_deref().and_then(config::read);
        let first_time = read_one.is_none();
        let Config { pinned_apps, mut options, folders, spaces, store, blocks } = read_one.unwrap_or_default();
        doca_i18n::set_value(options.language);
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_i18n::tag());
        let (f, g) = (queue.clone(), queue.clone());
        let launchpad = Launchpad::fresh(&gfx, Rc::new(move |a| f.put(Event::Launchpad(a))))?;
        let panel = Panel::fresh(&gfx, Rc::new(move |a| g.put(Event::Panel(a))))?;
        let clips = Clips::fresh(&gfx)?;

        let (ask_icon, requests) = channel::<App>();
        let (age, controls) = channel::<ControlCommand>();
        let f = queue.clone();
        std::thread::spawn(move || {
            while let Ok(c) = controls.recv() {
                for c in only_the_latest(std::iter::once(c).chain(controls.try_iter()).collect()) {
                    let silence = matches!(c, ControlCommand::SilenceMics(_));
                    doca_controls::act(c);
                    // Only after being read back: the bar can't say it muted without having muted.
                    if silence {
                        f.put(Event::Status(with_names(doca_status::read())));
                    }
                }
            }
        });
        let f = queue.clone();
        let spins = volume::begin(move |id, v| f.put(Event::AppVolume(id, v)));
        let f = queue.clone();
        let folder = file.as_ref().map_or_else(|| std::env::temp_dir().join("Doca"), |a| a.with_file_name("icones"));
        let theme_icons = theme::Icons::default();
        let worn = theme_icons.clone();
        std::thread::spawn(move || {
            // To read the theme's pictures.
            _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            requests.iter().for_each(|a| f.put(Event::Icon(a.id.clone(), worn.of(&a, SIDE).or_else(|| icons::obtain(&folder, &a, SIDE, doca_apps::icon)))))
        });

        let store_folder = file.as_ref().map_or_else(|| std::env::temp_dir().join("Doca"), |a| a.to_path_buf()).with_file_name("loja");
        let shelf = Shelf::open(store_folder.clone());

        options.replace_taskbar &= !side_by_side && !apart;
        if apart {
            (options.windows_key, options.alt_tab, options.keep_clips, options.show_capture, options.tell_code, options.start_with_windows) = Default::default();
        }
        options.touch_edge();
        let mut state = State::default();
        state.pinned_apps = pinned_apps;
        state.folders = folders;
        state.bring_spaces(spaces);
        state.windows(doca_windows::enumerate_all());
        let status = doca_status::read();
        let f = queue.clone();
        let manner = Manner { appearance: options.appearance, texture: Texture::Smooth };
        let notes = file.as_ref().filter(|_| !side_by_side).map(|a| a.with_file_name("notas.json"));
        let desk = Desk::new(&gfx, manner, status.clone(), notes, blocks, Rc::new(move |a| f.put(Event::Widget(a))))?;
        let mut doca = Doca {
            queue: queue.clone(),
            state,
            docks: vec![],
            monitors: vec![],
            floaters: vec![],
            loads: None,
            launchpad,
            panel,
            clips,
            gfx,
            ask_icon,
            groups: Groups::default(),
            timer: None,
            pulse: None,
            status_watcher: None,
            music_watcher: None,
            music: None,
            trash_is_empty: None,
            saw_trash: None,
            age,
            spins,
            // Side by side is only for trying out: it doesn't change what was chosen.
            store,
            notes: theme::Notes(store_folder),
            away: 0,
            theme_icons,
            shop: None,
            trial: None,
            untried: Appearance::default(),
            texture: Texture::Smooth,
            desk,
            duties: Duties::default(),
            asks_devices: None,
            shelf,
            file: file.filter(|_| !side_by_side),
            first_time,
            hiding: false,
            // `apply` only touches the registry when the option changes, and here it was only read.
            options,
            status,
            titles: vec![],
            fullscreen: doca_windows::is_fullscreen(),
            postponed_screen: false,
            query: Arc::default(),
            panel_closed: None,
            key: None,
            tray: None,
            relief: None,
            bar_watcher: None,
            controls: None,
            notices: None,
            codes: None,
            downloads: None,
            drives: None,
            drive_tip: Cell::new(false),
            drive_turn: Cell::new(0),
            update: Update::default(),
            new_one: None,
            reassembling: Arc::default(),
        };
        let shortcut = |id, m: HOT_KEY_MODIFIERS, t: VIRTUAL_KEY| RegisterHotKey(Some(hwnd), id, m | MOD_NOREPEAT, t.0 as u32).is_ok();
        // The first one is usually taken by the Claude app; whichever is free wins.
        if !shortcut(LAUNCHPAD, MOD_CONTROL | MOD_ALT, VK_SPACE) && !shortcut(LAUNCHPAD, MOD_WIN | MOD_ALT, VK_SPACE) {
            eprintln!("doca: Ctrl+Alt+Space and Win+Alt+Space already belong to other programs");
        }
        // Without this one, the Windows key would open nothing: better to leave it to Windows.
        if !shortcut(WINDOWS_KEY, MOD_WIN, doca_hotkeys::KEY) {
            options.windows_key = false;
            eprintln!("doca: the Windows key stayed with Windows");
        }
        if !shortcut(CLIPS, MOD_WIN | MOD_ALT, VK_V) {
            eprintln!("doca: Win+Alt+V already belongs to another program");
        }
        let f = queue.clone();
        doca.clips.on_link(Rc::new(move |l| f.put(Event::Link(l))));
        doca.start_store();
        // A trial cut short gave back the appearance.
        options.appearance = doca.options.appearance;
        doca.create_docks()?;
        doca.launchpad.folders(&doca.state.folders);
        doca.apply(options);
        doca.settle_in(true);
        doca.show_widgets();
        doca.handle_msg(vec![Event::OpenWindows(doca_windows::enumerate_all(), doca.fullscreen)]);
        doca.list_apps();
        doca.read_drives();
        if let Some(file) = item {
            open_item(file, queue.clone());
        }
        // Only while developing: the store on the screen without going through a menu.
        if cfg!(debug_assertions) && std::env::args().any(|a| a == "--loja") {
            queue.put(Event::Dock(0, DockAction::Store(StoreRequest::Open)));
        }
        SAVING.store(is_saving(), Ordering::Relaxed);
        // Until the program ends.
        for what in [&GUID_POWER_SAVING_STATUS, &GUID_CONSOLE_DISPLAY_STATE] {
            _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), what, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
        _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

        let f = queue.clone();
        let _windows = doca_windows::watch(move || f.put(Event::OpenWindows(doca_windows::enumerate_all(), doca_windows::is_fullscreen())));
        if start::installed_copy() {
            let f = queue.clone();
            std::thread::spawn(move || {
                // The installer from last time. If it hasn't finished yet, it's left for next time.
                _ = std::fs::remove_dir_all(update_folder());
                // Right after the computer boots there may still be no network.
                std::thread::sleep(Duration::from_secs(60));
                loop {
                    f.put(Event::TimeToCheck);
                    std::thread::sleep(Duration::from_secs(24 * 3600));
                }
            });
        }
        if let Some(s) = seconds {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(s as u64));
                queue.put(Event::Quit);
            });
        }

        run_loop(&mut doca, &receives);

        doca.end_trial();
        if !apart {
            doca.take_over(false);
        }
        loads::release_all();
        Ok(())
    }
}

/// The queue is drained after each message, not when handling the one that wakes it: an open menu has its own loop,
/// which would consume it.
fn run_loop(doca: &mut Doca, receives: &Receiver<Event>) {
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            let events: Vec<_> = receives.try_iter().collect();
            if !events.is_empty() && !doca.handle_msg(events) {
                return;
            }
        }
    }
}

fn main() {
    doca_i18n::set_value(Language::Windows);
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    if args.iter().any(|a| a == "--guarda") {
        return after("--guarda").map_or_else(doca_taskbar::restore, doca_taskbar::keep);
    }
    if args.iter().any(|a| a == "--restaurar") {
        return doca_taskbar::restore();
    }
    let requests: [(&str, fn() -> std::result::Result<(), String>); 3] = [("--instalar", start::install), ("--sair", start::quit), ("--desinstalar", start::uninstall)];
    if let Some((_, perform)) = requests.iter().find(|(name, _)| args.iter().any(|a| a == name)) {
        let r = perform();
        let code_text = i32::from(r.is_err());
        report_error(r);
        // The installer reads the code to know whether it can touch the files.
        std::process::exit(code_text);
    }
    let r = run(args.iter().any(|a| a == "--ao-lado"), after("--segundos"), args.iter().any(|a| a == "--nao-atualizou"), start::item_in(std::env::args_os().skip(1)));
    doca_widgets::draw::drop_cover();
    if let Err(e) = r {
        doca_taskbar::restore();
        eprintln!("doca: {e}");
        let text = HSTRING::from(tf("A Doca não conseguiu iniciar.\n{}", &[&e]));
        unsafe { MessageBoxW(None, &text, w!("Doca"), MB_ICONERROR) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_applies_only_the_last_and_keeps_the_order() {
        use ControlCommand::*;
        let p = |i: &str, v| ProgramVolume(i.into(), v);
        let r = only_the_latest(vec![Volume(0.1), Volume(0.2), ToggleMute, ToggleMute, Volume(0.3), Mic(0.4), Mic(0.9), p("a", 0.1), p("b", 0.1), p("b", 0.2)]);
        assert_eq!(r, [Volume(0.2), ToggleMute, ToggleMute, Volume(0.3), Mic(0.9), p("a", 0.1), p("b", 0.2)]);
    }

    #[test]
    fn only_a_drive_plugged_now_is_told() {
        let d = |letter| Drive { letter, name: String::new() };
        assert_eq!(just_plugged(None, vec![d('E')]), None, "it was there when Doca opened");
        assert_eq!(just_plugged(Some(vec![d('E')]), vec![d('E'), d('F')]), Some(d('F')));
        assert_eq!(just_plugged(Some(vec![d('E'), d('F')]), vec![d('F')]), None, "one left");
        assert_eq!(just_plugged(Some(vec![d('E')]), vec![d('F')]), Some(d('F')), "swapped");
    }

    #[test]
    fn windows_telling_of_a_volume_and_not_of_anything_else() {
        let tells = |event: u32, kind| {
            let h = DEV_BROADCAST_HDR { dbch_size: size_of::<DEV_BROADCAST_HDR>() as u32, dbch_devicetype: kind, ..Default::default() };
            is_drive(WPARAM(event as usize), LPARAM(&h as *const _ as isize))
        };
        assert!(tells(DBT_DEVICEARRIVAL, DBT_DEVTYP_VOLUME) && tells(DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME));
        assert!(!tells(DBT_DEVICEARRIVAL, Default::default()) && !tells(7, DBT_DEVTYP_VOLUME));
        assert!(!is_drive(WPARAM(DBT_DEVICEARRIVAL as usize), LPARAM(0)));
    }

    #[test]
    fn each_desktop_request_is_the_shortcut_of_windows() {
        assert_eq!(desktop_keys(DesktopRequest::Move(-2)), (vec![VK_LWIN, VK_CONTROL, VK_LEFT], 2));
        assert_eq!(desktop_keys(DesktopRequest::Move(1)), (vec![VK_LWIN, VK_CONTROL, VK_RIGHT], 1));
        assert_eq!(desktop_keys(DesktopRequest::Move(0)).1, 0);
        assert_eq!(desktop_keys(DesktopRequest::Close), (vec![VK_LWIN, VK_CONTROL, VK_F4], 1));
    }

    /// Creates a desktop, goes back and forth and closes it. Whoever is at the computer sees it, so only on request:
    /// `cargo test -p doca -- --ignored`.
    #[test]
    #[ignore = "switches the desktop in view"]
    fn a_real_desktop_comes_and_goes() {
        let view = || doca_status::read().desktops.map_or((0, 1), |d| (d.current, d.names.len()));
        let ask = |d: DesktopRequest, want: (usize, usize)| {
            desktop(d);
            let since = std::time::Instant::now();
            while view() != want && since.elapsed() < Duration::from_secs(4) {
                std::thread::sleep(Duration::from_millis(50));
            }
            // The animation of Windows swallows what comes in the middle of it.
            std::thread::sleep(Duration::from_millis(600));
            view()
        };
        let (current, n) = view();
        let made = ask(DesktopRequest::Add, (n, n + 1));
        assert_eq!(made, (n, n + 1), "nothing was created, nothing to undo");
        let went = ask(DesktopRequest::Move(-1), (n - 1, n + 1));
        let back = ask(DesktopRequest::Move(1), (n, n + 1));
        // Closes only the new one, which is the last and empty.
        let closed = if back == (n, n + 1) { ask(DesktopRequest::Close, (n - 1, n)) } else { back };
        let home = ask(DesktopRequest::Move(current as i32 - closed.0 as i32), (current, n));
        assert_eq!((went, back, closed, home), ((n - 1, n + 1), (n, n + 1), (n - 1, n), (current, n)));
    }
}
