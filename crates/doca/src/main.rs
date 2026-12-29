//! Junta as partes: um laço de mensagens, e tudo que acontece vira um `Event` numa fila só.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod config;
mod icons;
mod loads;
mod power;
mod relief;
mod space_requests;
mod spaces;
mod start;
mod state;
mod timer;
mod volume;

use config::Config;
use doca_apps::Uninstaller;
use doca_clipboard::{Capture, Clips};
use doca_dock::{Dock, Floater};
use doca_hotkeys::StrokeKey;
use doca_i18n::{t, tf};
use doca_launchpad::Launchpad;
use doca_notices::Notices;
use doca_panel::{Panel, Tab};
use doca_tray::Tray;
use doca_types::*;
use doca_update::NewOne;
use smooth_compose::Gfx;
use state::{Perform, State};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Cobre o ícone ampliado da dock e o do launchpad até uma escala de 150%.
const SIDE: u32 = 128;
/// A classe da janela que recebe os avisos do sistema.
const CENTRAL_PROC: PCWSTR = w!("DocaCentral");
const WAKES: u32 = WM_APP;

/// Os atalhos: abrir o launchpad, o mesmo pela tecla Windows (veja `doca_hotkeys`) e os copiados.
const LAUNCHPAD: i32 = 1;
const WINDOWS_KEY: i32 = 2;
const CLIPS: i32 = 3;

enum Event {
    /// A pessoa confirmou, para este espaço como ele estava na pergunta.
    DeleteSpace(Space),
    OpenWindows(Vec<WindowInfo>, bool),
    Status(Status),
    Apps(Vec<App>),
    Icon(String, Option<Image>),
    /// Com a posição da dock de onde veio.
    Dock(usize, DockAction),
    Launchpad(LaunchpadAction),
    Panel(PanelAction),
    Hits(String, Vec<Hit>),
    ControlState(ControlState),
    Tray(Vec<TrayIcon>),
    Notices(Vec<Notice>),
    NoticeReader(std::result::Result<Notices, String>),
    Shortcut(i32),
    /// Win+número e o Alt+Tab.
    Key(StrokeKey),
    /// Mais um segundo do timer.
    Second,
    Marks(HashMap<Window, Mark>),
    Music(Option<Music>),
    /// O id do app e como ficou o volume dele.
    AppVolume(String, Volume),
    Loads(Vec<Load>),
    /// Se está vazia.
    Trash(bool),
    Capture(Capture),
    ScreenChanged,
    TimeToCheck,
    DidCheck(std::result::Result<Option<NewOne>, String>),
    DidNotUpdate(String),
    Quit,
}

/// Põe na fila e acorda o laço. Serve em qualquer thread.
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

unsafe extern "system" fn central_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    QUEUE.with(|f| {
        let Some((queue, returned_msg)) = f.get() else { return };
        match m {
            WM_HOTKEY => queue.put(Event::Shortcut(w.0 as i32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => queue.put(Event::ScreenChanged),
            // A mudança de área útil, que a própria dock causa, também chega aqui e não interessa.
            WM_SETTINGCHANGE if w.0 as u32 == SPI_SETDESKWALLPAPER.0 || (l.0 != 0 && unsafe { PCWSTR(l.0 as _).as_wide() } == w!("ImmersiveColorSet").as_wide()) => queue.put(Event::ScreenChanged),
            WM_CLOSE => queue.put(Event::Quit),
            // A sessão acaba sem voltar ao laço.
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

struct Doca {
    queue: Queue,
    state: State,
    /// Uma por monitor, a do principal primeiro.
    docks: Vec<Dock>,
    monitors: Vec<isize>,
    floaters: Vec<Floater>,
    /// Só com o cartão deles aberto.
    loads: Option<loads::Watcher>,
    launchpad: Launchpad,
    panel: Panel,
    clips: Clips,
    gfx: Rc<Gfx>,
    ask_icon: Sender<App>,
    /// O que os menus dos grupos mostram, lido pela dock na hora de abrir um.
    groups: Groups,
    timer: Option<timer::Countdown>,
    /// Enquanto existir, chega um `Second` por segundo.
    pulse: Option<Arc<()>>,
    /// Parados em tela cheia, quando ninguém vê a dock.
    status_watcher: Option<doca_status::Watcher>,
    music_watcher: Option<doca_controls::MusicWatcher>,
    music: Option<Music>,
    trash_is_empty: Option<bool>,
    saw_trash: Option<Instant>,
    /// Para uma thread só, na ordem: com o som parado o Windows leva até um terço de segundo para acordá-lo.
    age: Sender<ControlCommand>,
    spins: Sender<volume::Turn>,
    file: Option<std::path::PathBuf>,
    first_time: bool,
    hiding: bool,
    options: Options,
    status: Status,
    titles: Vec<(Window, String)>,
    fullscreen: bool,
    /// A tela mudou durante uma tela cheia.
    postponed_screen: bool,
    /// Cresce a cada letra: uma busca com número velho para.
    query: Arc<AtomicU64>,
    /// O clique que abre o painel é o mesmo que acabou de fechá-lo, por ter sido fora dele.
    panel_closed: Option<Instant>,
    key: Option<doca_hotkeys::Watcher>,
    tray: Option<Tray>,
    relief: Option<relief::Relief>,
    /// Esconde de novo a barra que o Explorer mostra por conta própria.
    bar_watcher: Option<doca_taskbar::Watcher>,
    /// Só com o painel aberto: fechado, ninguém fica olhando som, música e avisos.
    controls: Option<doca_controls::Watcher>,
    notices: Option<Notices>,
    update: Update,
    new_one: Option<NewOne>,
    /// Um espaço está sendo remontado; só um por vez.
    reassembling: Arc<AtomicBool>,
}

type Groups = Rc<RefCell<HashMap<String, Vec<Recent>>>>;

impl Doca {
    fn handle_msg(&mut self, events: Vec<Event>) -> bool {
        let (mut dock, mut launchpad, mut screen) = (false, false, false);
        for e in events {
            match e {
                // O título de uma janela de dentro ou uma que nem aparece também avisam. Na primeira vez ainda não há vigia.
                Event::OpenWindows(js, fullscreen) if js == self.state.windows && fullscreen == self.fullscreen && self.status_watcher.is_some() => self.see_trash(),
                Event::OpenWindows(js, fullscreen) => {
                    self.titles = js.iter().map(|j| (j.id, j.title.clone())).collect();
                    self.fullscreen = fullscreen;
                    self.state.windows(js);
                    self.docks.iter().for_each(|d| d.titles(&self.titles));
                    _ = self.docks.first().map(|d| d.show(!fullscreen));
                    if fullscreen {
                        self.docks.iter().for_each(Dock::drop_capture);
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
                Event::ControlState(c) => self.panel.controls(&c),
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
                    self.music = m;
                }
                Event::AppVolume(id, v) => self.docks.iter().for_each(|d| d.app_volume(&id, v)),
                Event::Trash(is_blank) => {
                    if self.trash_is_empty.replace(is_blank).is_some_and(|was| was != is_blank) {
                        _ = self.ask_icon.send(state::trash());
                    }
                }
                // O id de um apagado volta a ser usado, e pode haver duas perguntas abertas.
                Event::DeleteSpace(e) if self.state.spaces.contains(&e) => {
                    self.state.delete_space(&e.app().id);
                    self.save();
                    dock = true;
                }
                Event::DeleteSpace(_) => {}
                Event::Capture(c) if self.options.show_capture && !doca_windows::is_fullscreen() => self.show_capture(c),
                // Desligada, ou coberta por uma tela cheia, enquanto esta vinha.
                Event::Capture(_) => {}
                Event::Shortcut(CLIPS) => self.open_clips(0),
                Event::Shortcut(_) => self.toggle_launchpad(),
                Event::ScreenChanged => screen = true,
                Event::TimeToCheck if self.options.check_update => self.check_update(false),
                Event::TimeToCheck => {}
                // Já há uma a caminho.
                Event::DidCheck(_) if self.update == Update::Installing => {}
                Event::DidCheck(Ok(new_one)) => {
                    self.say_update(new_one.as_ref().map_or(Update::UpToDate, |n| Update::HasSome(n.version.to_string())));
                    self.new_one = new_one;
                }
                Event::DidCheck(Err(e)) => {
                    // Sozinha e sem internet, ela só tenta de novo amanhã.
                    if self.update == Update::Checking {
                        self.say_update(Update::Failed(e));
                    }
                }
                Event::DidNotUpdate(e) => self.say_update(Update::Failed(e)),
                Event::Quit => return false,
            }
        }
        // Um jogo troca a resolução ao entrar: refazer as barras e a área útil nessa hora tira a frente dele.
        // Sair da tela cheia também é um evento, e aí se refaz.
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
        // Primeiro o app: ao fechar, as nossas janelas devolvem a frente a quem a tinha, e com ela iria o direito
        // de chamar outro.
        unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) }
        let stays = self.act_on_dock(i, a);
        self.panel.close();
        self.clips.close();
        self.launchpad.close();
        self.docks.iter().for_each(Dock::end_switch);
        stays
    }

    fn act_on_dock(&mut self, i: usize, a: DockAction) -> bool {
        // A dock não tira o foco do painel, então ele não percebe o clique.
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
                | DockAction::StopFloating(_)
        ) {
            self.panel.close();
        }
        // Um grupo não tem janela própria: abre o que está fechado e traz o resto.
        if let DockAction::Clicked(id) | DockAction::NewWindow(id) = &a {
            if let Some(name) = id.strip_prefix(GROUP) {
                self.docks.iter().for_each(|d| d.opening(id));
                for app in self.state.of_group(name) {
                    match self.state.on_click(&app.id) {
                        Perform::Open(_) => self.open(&app.id),
                        Perform::Activate(j) | Perform::Minimize(j) => doca_windows::activate(j),
                        Perform::Nothing => {}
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
                Perform::Open(_) => self.open(&id),
                Perform::Activate(j) => doca_windows::activate(j),
                Perform::Minimize(j) => doca_windows::minimize(j),
                Perform::Nothing => {}
            },
            DockAction::NewWindow(id) => self.open(&id),
            DockAction::SwitchTo(j) => doca_windows::activate(j),
            DockAction::CloseOneWindow(j) => doca_windows::close(j),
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
            DockAction::SilenceMic(sim) => _ = self.age.send(ControlCommand::SilenceMics(sim)),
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
            DockAction::OpenPage(p) => in_other_thread(move || doca_apps::open_page(p)),
            DockAction::Quit => return false,
        }
        true
    }

    fn show_status(&mut self, mut s: Status) {
        // O nome que a pessoa conhece é o do Launchpad.
        for q in s.camera.iter_mut().chain(s.mic.iter_mut().flat_map(|m| m.who.iter_mut())) {
            if let Some(a) = self.state.installed.iter().find(|a| belongs_to(a, &q.id)) {
                q.name = a.name.clone();
            }
        }
        self.docks.iter().for_each(|d| d.status(&s));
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
                    // Os processos de agora: depois da pergunta os números poderiam ser de outros.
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
                // Cada um espera a própria thread acabar; a interface não.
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
            // A primeira vez pode esperar a pessoa responder ao pedido do Windows.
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

    /// Na dock do monitor em que a pessoa está.
    fn show_capture(&self, c: Capture) {
        let mut p = POINT::default();
        let monitor = unsafe {
            _ = GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize
        };
        self.docks.iter().for_each(Dock::drop_capture);
        let i = self.monitors.iter().position(|m| *m == monitor).unwrap_or(0);
        _ = self.docks.get(i).map(|d| d.capture(c));
    }

    fn search(&self, text: String) {
        let turn = self.query.fetch_add(1, Ordering::Relaxed) + 1;
        if text.is_empty() {
            return;
        }
        let (query, queue) = (self.query.clone(), self.queue.clone());
        std::thread::spawn(move || {
            let still = || query.load(Ordering::Relaxed) == turn;
            // Quem digita rápido não paga uma busca por letra.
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

    /// Alguma das barras está sempre à vista na borda da tela.
    fn stays_at_edge(&self) -> bool {
        let o = &self.options;
        let of_clock = if o.joint == Joint::Absent { o.clock_row } else { o.row };
        [(o.mode(false), o.row), (o.mode(true), of_clock)].iter().any(|(r, l)| *r != Collapse::Hide && *l == 0)
    }

    /// Uma tecla do Alt+Tab: a primeira o abre.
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
        // Levada para cima, a dock ficaria no meio da grade.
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

    /// Num jogo ou vídeo em tela cheia a dock some, e o que ela mostra não precisa ser lido. Com outro monitor,
    /// a de lá continua à vista.
    fn watch_or_not(&mut self) {
        let needs = !self.fullscreen || self.docks.len() > 1;
        if needs == self.status_watcher.is_some() {
            return;
        }
        if !needs {
            // Cada um espera a própria thread acabar; a interface não.
            let v = (self.status_watcher.take(), self.music_watcher.take());
            std::thread::spawn(move || drop(v));
            return;
        }
        let f = self.queue.clone();
        self.status_watcher = Some(doca_status::watch(move |s| f.put(Event::Status(with_names(s)))));
        let f = self.queue.clone();
        self.music_watcher = Some(doca_controls::watch_music(move |m| f.put(Event::Music(m))));
        // O vigia só fala quando algo muda, e o que está à mostra pode ser de antes do jogo.
        let f = self.queue.clone();
        std::thread::spawn(move || f.put(Event::Status(with_names(doca_status::read()))));
    }

    /// Só importa com ela na dock. shortcut: o ícone só se atualiza quando alguma janela muda; ouvir as mudanças
    /// do shell se isso incomodar.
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

    fn apply(&mut self, new_ones: Options) {
        let before = std::mem::replace(&mut self.options, new_ones);
        let other_language = new_ones.language != before.language;
        if other_language {
            doca_i18n::set_value(new_ones.language);
            self.gfx.shared.set_locale(doca_i18n::tag());
        }
        // O nome vem gravado, da língua em que ela foi fixada.
        self.state.pinned_apps.iter_mut().filter(|a| a.trash()).for_each(|a| *a = state::trash());
        // Também na primeira vez, e se alguém tirou da lista por fora sem desligar aqui.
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
            // O gancho velho sai antes, ou os dois tratariam a mesma tecla.
            self.key = None;
            let f = self.queue.clone();
            self.key = doca_hotkeys::watch(new_ones.windows_key, new_ones.alt_tab, move |t| f.put(Event::Key(t))).map_err(|e| eprintln!("doca: {e}")).ok();
        }
        if new_ones.replace_taskbar != self.hiding {
            self.take_over(new_ones.replace_taskbar);
        }
        self.docks.iter().for_each(|d| d.options(&self.options));
        self.settle_in(other_language);
        if other_language {
            // A data também muda.
            self.show_status(with_names(doca_status::read()));
        }
    }

    fn take_over(&mut self, sim: bool) {
        if sim {
            // Sem guarda não se esconde nada.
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
        // Antes de devolver, ou ela seria escondida outra vez.
        self.bar_watcher = None;
        self.panel.tray(&[]);
        self.docks.iter().for_each(|d| doca_taskbar::release(d.window()));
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

    /// Só a pedido da pessoa.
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
        // Entre um monitor sair e outro entrar pode não haver nenhum; o próximo aviso chega em seguida.
        if monitors.is_empty() {
            return Ok(());
        }
        self.docks.iter().for_each(|d| doca_taskbar::release(d.window()));
        self.monitors = monitors;
        self.docks.clear();
        for (i, &m) in self.monitors.iter().enumerate() {
            let f = self.queue.clone();
            let dock = Dock::on_monitor(&self.gfx, m, Rc::new(move |a| f.put(Event::Dock(i, a))))?;
            dock.options(&self.options);
            dock.titles(&self.titles);
            dock.status(&self.status);
            dock.music(self.music.as_ref());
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

    /// O lugar de cada dock; com `redo`, também as medidas e a pintura, depois de criar ou de a tela mudar.
    fn settle_in(&self, redo: bool) {
        if redo && self.hiding {
            // De novo: o Explorer cria barras visíveis quando reinicia ou ganha um monitor.
            report_error(doca_taskbar::hide());
        }
        for (d, &m) in self.docks.iter().zip(&self.monitors) {
            let reservation = self.hiding && self.stays_at_edge() && !self.options.windows_underneath;
            if !reservation {
                doca_taskbar::release(d.window());
            }
            d.gap(if self.hiding || self.options.side != Side::Bottom { 0 } else { real_taskbar(m) });
            if redo {
                d.rebuild();
            }
            if reservation {
                doca_taskbar::reserve(d.window(), self.options.side, d.height());
            }
        }
        if !redo {
            return;
        }
        self.launchpad.rebuild();
        self.panel.rebuild();
        self.clips.rebuild();
    }

    fn save_if_changed(&self, before: &[App]) -> bool {
        let changed = before != self.state.pinned_apps;
        if changed {
            self.save();
        }
        changed
    }
    fn save(&self) {
        if let Some(a) = &self.file {
            report_error(
                config::save(a, &Config { pinned_apps: self.state.pinned_apps.clone(), options: self.options, folders: self.state.folders.clone(), spaces: self.state.spaces.clone() })
                    .map_err(|e| e.to_string()),
            );
        }
    }
}

/// Só entrega a captura quando não há tela cheia. O recorte do Windows também cobre a tela e ainda pode estar saindo
/// dela; um jogo ou um vídeo continua, e aí a imagem é apagada.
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

/// Quem arrasta um controle manda valores mais rápido do que o Windows os aplica: só o mais novo interessa.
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

/// Entre a ilha e o que abre acima dela, em pixels físicos.
const GAP: i32 = 10;

fn update_folder() -> std::path::PathBuf {
    config::path().map_or_else(|| std::env::temp_dir().join("Doca-atualizacao"), |a| a.with_file_name("atualizacao"))
}

fn task_manager() -> App {
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\Taskmgr.exe");
    App { id: exe.to_string_lossy().into_owned(), name: t("Gerenciador de Tarefas").into(), exe: Some(exe) }
}

/// Um programa lento para abrir seguraria a dock.
fn in_other_thread(f: impl FnOnce() -> std::result::Result<(), String> + Send + 'static) {
    std::thread::spawn(move || report_error(f()));
}

fn report_error(r: std::result::Result<(), String>) {
    if let Err(e) = r {
        eprintln!("doca: {e}");
    }
}
/// Diz à pessoa o que não deu certo num pedido dela.
fn failed(text: &str) -> String {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Doca"), MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) };
    text.into()
}

/// Para o menu, que espera por isto: o que demorar fica de fora.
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

/// O id de quem usa o microfone é o executável ou, da Loja, a família do pacote.
fn belongs_to(a: &App, id: &str) -> bool {
    a.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(id)) || a.id.split_once('!').is_some_and(|(family, _)| family.eq_ignore_ascii_case(id))
}

/// Lê o nome no arquivo do programa: chamar fora da thread da interface.
fn with_names(mut s: Status) -> Status {
    for q in s.camera.iter_mut().chain(s.mic.iter_mut().flat_map(|m| m.who.iter_mut())) {
        if q.id.contains('\\') {
            q.name = doca_apps::name(q.id.as_ref());
        }
    }
    s
}

/// `false` se a pessoa desistiu. O botão marcado é o Não.
fn confirm(text: &str) -> bool {
    let style_of = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Doca"), style_of) == IDYES }
}

/// Abre o desinstalador do próprio programa; sem achar um só que seja dele, a lista do Windows.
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

fn address(uri: &'static str) {
    in_other_thread(move || doca_apps::open_address(uri));
}

/// Quanto a barra do Windows ocupa embaixo do monitor.
fn real_taskbar(monitor: isize) -> i32 {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(HMONITOR(monitor as _), &mut m).as_bool() {
            return 0;
        }
    }
    m.rcMonitor.bottom - m.rcWork.bottom
}

fn create_central() -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class_name = WNDCLASSW { lpfnWndProc: Some(central_proc), hInstance: inst.into(), lpszClassName: CENTRAL_PROC, ..Default::default() };
        RegisterClassW(&class_name);
        // De topo e escondida, não de mensagens: só assim recebe os avisos gerais do sistema.
        CreateWindowExW(WS_EX_TOOLWINDOW, CENTRAL_PROC, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }
}

fn run(side_by_side: bool, seconds: Option<u32>, did_not_update: bool) -> Result<()> {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _only_one = CreateMutexW(None, false, w!("Local\\DocaUnica"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        if did_not_update {
            std::thread::spawn(|| failed(t("A atualização não terminou. A Doca continua na versão de antes.")));
        }
        // Sobrou de uma vez em que nem o guarda conseguiu devolver.
        doca_taskbar::restore();

        let _dispatcher =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let hwnd = create_central()?;
        let (sender, receives) = channel();
        let queue = Queue { sender, window: hwnd.0 as Window };
        QUEUE.with(|f| _ = f.set((queue.clone(), RegisterWindowMessageW(w!("TaskbarCreated")))));

        let file = config::path();
        let read_one = file.as_deref().and_then(config::read);
        let first_time = read_one.is_none();
        let Config { pinned_apps, mut options, folders, spaces } = read_one.unwrap_or_default();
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
                    // Só depois de lido de volta: a barra não pode dizer que calou sem ter calado.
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
        std::thread::spawn(move || requests.iter().for_each(|a| f.put(Event::Icon(a.id.clone(), icons::obtain(&folder, &a, SIDE, doca_apps::icon)))));

        options.replace_taskbar &= !side_by_side;
        options.touch_edge();
        let mut state = State::default();
        state.pinned_apps = pinned_apps;
        state.folders = folders;
        state.bring_spaces(spaces);
        state.windows(doca_windows::enumerate_all());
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
            // Ao lado é só para experimentar: não muda o que foi escolhido.
            file: file.filter(|_| !side_by_side),
            first_time,
            hiding: false,
            // `apply` só mexe no registro quando a opção muda, e aqui ela só foi lida.
            options,
            status: doca_status::read(),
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
            update: Update::default(),
            new_one: None,
            reassembling: Arc::default(),
        };
        let shortcut = |id, m: HOT_KEY_MODIFIERS, t: VIRTUAL_KEY| RegisterHotKey(Some(hwnd), id, m | MOD_NOREPEAT, t.0 as u32).is_ok();
        // O primeiro costuma ser do aplicativo do Claude; vale o que estiver livre.
        if !shortcut(LAUNCHPAD, MOD_CONTROL | MOD_ALT, VK_SPACE) && !shortcut(LAUNCHPAD, MOD_WIN | MOD_ALT, VK_SPACE) {
            eprintln!("doca: Ctrl+Alt+Espaço e Win+Alt+Espaço já são de outros programas");
        }
        // Sem este, a tecla Windows não abriria nada: melhor deixá-la com o Windows.
        if !shortcut(WINDOWS_KEY, MOD_WIN, doca_hotkeys::KEY) {
            options.windows_key = false;
            eprintln!("doca: a tecla Windows ficou com o Windows");
        }
        if !shortcut(CLIPS, MOD_WIN | MOD_ALT, VK_V) {
            eprintln!("doca: Win+Alt+V já é de outro programa");
        }
        doca.create_docks()?;
        doca.launchpad.folders(&doca.state.folders);
        doca.apply(options);
        doca.settle_in(true);
        doca.handle_msg(vec![Event::OpenWindows(doca_windows::enumerate_all(), doca.fullscreen)]);
        doca.list_apps();

        let f = queue.clone();
        let _windows = doca_windows::watch(move || f.put(Event::OpenWindows(doca_windows::enumerate_all(), doca_windows::is_fullscreen())));
        if start::installed_copy() {
            let f = queue.clone();
            std::thread::spawn(move || {
                // O instalador da última vez. Se ele ainda não acabou, fica para a próxima.
                _ = std::fs::remove_dir_all(update_folder());
                // Logo depois de ligar o computador ainda pode não haver rede.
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

        doca.take_over(false);
        loads::release_all();
        Ok(())
    }
}

/// A fila é esvaziada depois de cada mensagem, e não ao tratar a que acorda: um menu aberto tem o
/// próprio laço, que a consumiria.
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
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        // O instalador lê o código para saber se pode mexer nos arquivos.
        std::process::exit(code_text);
    }
    if let Err(e) = run(args.iter().any(|a| a == "--ao-lado"), after("--segundos"), args.iter().any(|a| a == "--nao-atualizou")) {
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
}
