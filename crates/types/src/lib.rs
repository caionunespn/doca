//! What the parts exchange with each other. Nothing Windows here.
mod block;
mod item;
mod space;
mod text_edit;

pub use block::*;
pub use item::*;
use serde::{Deserialize, Serialize};
pub use space::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use text_edit::TextEdit;

/// An HWND. A plain number so it can cross threads.
pub type Window = isize;

/// BGRA pixels with premultiplied alpha, row by row, no padding.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A file name in at most `maximum` characters, without hiding what it is: cuts in the middle, because the extension
/// is at the end, and replaces the invisible characters that would reverse the letter order.
pub fn file_label(name: &str, maximum: usize) -> String {
    let stranger = |c: char| c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let v: Vec<char> = name.chars().map(|c| if stranger(c) { '\u{fffd}' } else { c }).collect();
    if v.len() <= maximum {
        return v.into_iter().collect();
    }
    let extension = v.iter().rev().position(|c| *c == '.').map_or(0, |n| n + 1);
    let end = (maximum / 3).max(8).max(extension).min(maximum.saturating_sub(1));
    v[..maximum.saturating_sub(end + 1)].iter().chain(&['…']).chain(&v[v.len() - end..]).collect()
}

/// A program from the Start menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// The parsing name inside `shell:AppsFolder`: the AUMID, or what Windows uses in its place. For an open program
    /// that isn't in the menu, the executable path.
    pub id: String,
    #[serde(rename = "nome")]
    pub name: String,
    /// The executable, when known.
    pub exe: Option<PathBuf>,
}

/// What tells a folder put in the dock apart from a program, at the start of the `id`.
pub const FOLDER: &str = "pasta:";
/// The same for a launchpad folder, which opens all its apps.
pub const GROUP: &str = "grupo:";
/// The `id` of the Recycle Bin in the dock: its parsing name in the shell.
pub const TRASH: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

impl App {
    /// A folder as a dock icon.
    pub fn for_folder(path: &Path) -> App {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        App { id: format!("{FOLDER}{}", path.display()), name, exe: None }
    }
    pub fn folder(&self) -> Option<&Path> {
        self.id.strip_prefix(FOLDER).map(Path::new)
    }
    /// The launchpad folder with this name as a dock icon.
    pub fn for_group(name: &str) -> App {
        App { id: format!("{GROUP}{name}"), name: name.into(), exe: None }
    }
    pub fn group(&self) -> Option<&str> {
        self.id.strip_prefix(GROUP)
    }
    pub fn trash(&self) -> bool {
        self.id == TRASH
    }
    /// Ships with Windows, like File Explorer: there is nothing to uninstall.
    pub fn of_windows_ui(&self) -> bool {
        let folder = std::env::var_os("windir").map(|p| p.to_string_lossy().to_lowercase() + "\\");
        self.exe.as_ref().zip(folder).is_some_and(|(e, p)| e.to_string_lossy().to_lowercase().starts_with(&p))
    }
}

/// A window that would deserve a button on the taskbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: Window,
    pub title: String,
    pub exe: Option<PathBuf>,
    /// Only when the window or its package declares one.
    pub aumid: Option<String>,
    pub minimized: bool,
    pub active: bool,
}

/// An open window, for Alt+Tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub window: Window,
    pub title: String,
    pub minimized: bool,
    pub app: App,
    pub icon: Option<Arc<Image>>,
}

/// A dock icon.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDock {
    pub app: App,
    pub pinned: bool,
    pub windows: Vec<Window>,
    pub is_active: bool,
    pub icon: Option<Arc<Image>>,
    pub mark: Mark,
    pub buttons: Vec<(Window, Vec<ThumbButton>)>,
}

/// What a program puts over its own icon on the taskbar.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mark {
    /// How many unread things, when it can be known.
    pub countdown: Option<u32>,
    /// The small picture the program sent.
    pub badge: Option<Arc<Image>>,
    pub progress: Option<Progress>,
    /// Only in what comes for one window; an icon has them in `ItemDock::buttons`.
    pub buttons: Vec<ThumbButton>,
}

/// A button the program puts under its thumbnail, such as pause.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbButton {
    pub id: u32,
    pub icon: Arc<Image>,
    pub enabled: bool,
    pub clickable: bool,
    /// The click also closes the thumbnails.
    pub closes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Running without saying how much is left.
    Lacking,
    /// From 0 to 1.
    Normal(f32),
    Paused(f32),
    Fault(f32),
}

/// A file, folder or page an app opened recently, or something inside a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    /// The parsing name in the shell: a path, almost always.
    pub target: String,
}

/// Apps grouped into a single launchpad icon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchpadFolder {
    #[serde(rename = "nome")]
    pub name: String,
    /// The apps' `id`s, in order.
    pub apps: Vec<String>,
}

/// A launchpad icon.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemLaunchpad {
    pub app: App,
    pub pinned: bool,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Network {
    #[default]
    Absent,
    Cable,
    /// Signal bars, from 0 to 4.
    Wifi(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    /// From 0 to 1.
    pub charge: f32,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// From 0 to 1.
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    /// In the user's format, for example "14:32".
    pub hour: String,
    /// Short, for example "Fri, Dec 25".
    pub date: String,
    pub network: Network,
    pub battery: Option<Battery>,
    pub volume: Option<Volume>,
    pub usage: Usage,
    /// Only with more than one installed.
    pub keyboard: Option<Keyboard>,
    /// Only with more than one.
    pub desktops: Option<Desktops>,
    /// The flash drives and external disks.
    pub drives: Vec<Drive>,
    /// Who is listening right now; `None` if nobody.
    pub mic: Option<Mic>,
    /// Who has the camera open.
    pub camera: Vec<Who>,
}

/// A flash drive or an external disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub letter: char,
    pub name: String,
}

/// A card that shows next to the dock for a few seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub look: Look,
    pub title: String,
    pub text: String,
    /// At most two.
    pub buttons: Vec<(&'static str, TipAction)>,
}

/// The drawing of a card.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Icon(char),
    /// 0xRRGGBB.
    Color(u32),
    /// How many dots on each side, and which are dark.
    Qr(usize, Vec<bool>),
}

/// What a button of the card does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TipAction {
    /// Out of the history and the cloud.
    CopyCode(String),
    /// Like any copy.
    CopyText(String),
    OpenFile(PathBuf),
    ShowFile(PathBuf),
    OpenDrive(char),
    EjectDrive(char),
}

/// The virtual desktops, and which one is in view.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Desktops {
    pub current: usize,
    /// Empty for the ones the person didn't name.
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopRequest {
    /// This many to the right, or to the left when negative.
    Move(i32),
    Add,
    /// The one in view; its windows go to the one next to it.
    Close,
    /// Windows' own Task View.
    Overview,
}

/// The installed keyboards and the one in use in the foreground window.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keyboard {
    pub current: usize,
    pub everything: Vec<Script>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Script {
    /// The number Windows gives it.
    pub id: isize,
    /// What fits on the bar, like "PT".
    pub abbreviation: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mic {
    pub who: Vec<Who>,
    /// All connected microphones are muted.
    pub muted: bool,
}

/// A program using something on the computer: the executable or the Store package, and what to call it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Who {
    pub id: String,
    pub name: String,
}

/// How heavy a program is, with its processes added up.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Load {
    /// The executable path.
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Image>>,
    /// From 0 to 1, of the whole computer.
    pub processor: f32,
    /// In bytes.
    pub memory: u64,
    /// In efficiency mode, at the user's request.
    pub is_calm: bool,
    /// Part of Windows: it can't be calmed or closed from here.
    pub of_windows_ui: bool,
}

/// Something the program itself offers in its menu, like "New Incognito window".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub program: PathBuf,
    pub arguments: String,
    pub folder: String,
}

/// What an app's menu offers beyond Doca's actions.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct OfApp {
    pub recents: Vec<Recent>,
    pub tasks: Vec<Task>,
}

/// From 0 to 1, rounded so it doesn't notify on every jitter.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Usage {
    pub processor: f32,
    pub memory: f32,
}

/// What the user picks in the settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Hides the Windows taskbar and takes its place.
    #[serde(rename = "no_lugar_da_barra")]
    pub replace_taskbar: bool,
    /// What each bar does away from the pointer.
    #[serde(rename = "icones")]
    pub icons: Collapse,
    #[serde(rename = "relogio")]
    pub clock: Collapse,
    /// Windows use the whole screen and the dock sits on top, instead of stopping above it.
    #[serde(rename = "janelas_por_baixo")]
    pub windows_underneath: bool,
    /// In percent, within `SIZES`.
    #[serde(rename = "tamanho")]
    pub size: u8,
    /// Upright, the points below are counted along the side and away from it.
    #[serde(rename = "lado")]
    pub side: Side,
    /// The point of the screen where the dock sits: from -2, on the left, to 2, with 0 in the middle.
    #[serde(rename = "coluna")]
    pub column: i8,
    /// And from 0, at the bottom, to 4, at the top.
    #[serde(rename = "linha")]
    pub row: u8,
    /// The same for the clock bar. On the same line as the icons it is always at one end.
    #[serde(rename = "relogio_coluna")]
    pub clock_column: i8,
    #[serde(rename = "relogio_linha")]
    pub clock_row: u8,
    /// The two bars became one, which moves and tucks away with the icon bar.
    #[serde(rename = "juncao")]
    pub joint: Joint,
    /// The bars' place in the other orientation, lying or upright.
    #[serde(rename = "outro")]
    pub other: Placement,
    /// The clock bar's own side of the screen, when it doesn't follow the icons'. Its points count from there.
    #[serde(rename = "relogio_lado")]
    pub clock_side: Option<Side>,
    /// The dots the bars are dragged by.
    #[serde(rename = "pontinhos")]
    pub grips: bool,
    /// Behind every window, instead of in front.
    #[serde(rename = "icones_atras")]
    pub icons_behind: bool,
    #[serde(rename = "relogio_atras")]
    pub clock_behind: bool,
    /// The Windows key opens the launchpad.
    #[serde(rename = "tecla_windows")]
    pub windows_key: bool,
    /// Our Alt+Tab instead of Windows'.
    pub alt_tab: bool,
    #[serde(rename = "iniciar_com_windows")]
    pub start_with_windows: bool,
    #[serde(rename = "guardar_copiados")]
    pub keep_clips: bool,
    /// The thumbnail of each screenshot, for a few seconds next to the dock.
    #[serde(rename = "mostrar_captura")]
    pub show_capture: bool,
    /// The sign-in code that comes in a notification, with a button to copy it. Reads every notification, so it's only
    /// on if the person asks.
    #[serde(rename = "avisar_codigo")]
    pub tell_code: bool,
    #[serde(rename = "avisar_download")]
    pub tell_download: bool,
    /// Flash drives and external disks, on the bar and when they arrive.
    #[serde(rename = "avisar_disco")]
    pub tell_drive: bool,
    /// Ask GitHub, on startup and once a day, whether there is a new version. Installing is always the user's call.
    #[serde(rename = "procurar_atualizacao")]
    pub check_update: bool,
    #[serde(rename = "idioma")]
    pub language: Language,
    #[serde(rename = "aparencia")]
    pub appearance: Appearance,
}

/// Which language Doca speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// Windows' language.
    #[default]
    Windows,
    #[serde(rename = "Portugues")]
    Portuguese,
    #[serde(rename = "Ingles")]
    English,
    #[serde(rename = "Espanhol")]
    Spanish,
    #[serde(rename = "Frances")]
    French,
    #[serde(rename = "Alemao")]
    German,
    #[serde(rename = "Japones")]
    Japanese,
    #[serde(rename = "Chines")]
    Chinese,
    #[serde(rename = "Coreano")]
    Korean,
}

/// The screen edge where the dock lives; on the sides, it stands upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    #[serde(rename = "Embaixo")]
    Bottom,
    #[serde(rename = "Cima")]
    Top,
    #[serde(rename = "Esquerda")]
    Left,
    #[serde(rename = "Direita")]
    Right,
}

impl Side {
    pub fn upright(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    pub fn opposite(self) -> Side {
        match self {
            Side::Bottom => Side::Top,
            Side::Top => Side::Bottom,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// Where the two bars are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    #[serde(rename = "lado")]
    pub side: Side,
    #[serde(rename = "coluna")]
    pub column: i8,
    #[serde(rename = "linha")]
    pub row: u8,
    #[serde(rename = "relogio_coluna")]
    pub clock_column: i8,
    #[serde(rename = "relogio_linha")]
    pub clock_row: u8,
    #[serde(rename = "juncao")]
    pub joint: Joint,
}

impl Default for Placement {
    /// The one for the orientation not yet used: upright, on the left.
    fn default() -> Self {
        Placement { side: Side::Left, column: 0, row: 0, clock_column: 2, clock_row: 0, joint: Joint::Absent }
    }
}

impl Options {
    /// What the icon bar, or the clock bar, does away from the pointer. Joined, one can't leave the screen without the
    /// other: the one that would hide stays tucked.
    pub fn mode(&self, clock: bool) -> Collapse {
        let (hers, another) = if clock { (self.clock, self.icons) } else { (self.icons, self.clock) };
        // Behind the windows, nobody would reach the screen edge to call it.
        if hers == Collapse::Hide && self.behind(clock) {
            Collapse::Never
        } else if self.joint != Joint::Absent && hers == Collapse::Hide && another != Collapse::Hide {
            Collapse::One
        } else {
            hers
        }
    }
    /// Joined, the clock bar goes with the icons.
    pub fn behind(&self, clock: bool) -> bool {
        if clock && self.joint == Joint::Absent {
            self.clock_behind
        } else {
            self.icons_behind
        }
    }
    pub fn side_of(&self, clock: bool) -> Side {
        self.clock_side.filter(|_| clock && self.joint == Joint::Absent).unwrap_or(self.side)
    }
    /// The two bars don't fit the same drawing: each one gets its own.
    pub fn apart(&self) -> bool {
        self.joint == Joint::Absent && (self.side_of(true) != self.side || self.icons_behind != self.clock_behind)
    }
    /// The options for the drawing with a single bar. The other one stays out of its way, on another line.
    pub fn only(&self, clock: bool) -> Options {
        let other_line = |l: u8| u8::from(l == 0);
        let mut o = Options { side: self.side_of(clock), icons_behind: self.behind(clock), clock_behind: self.behind(clock), ..*self };
        if clock {
            (o.column, o.row) = (0, other_line(self.clock_row));
        } else {
            o.clock_row = other_line(self.row);
        }
        o
    }
    /// The way back: what changed in the drawing with a single bar, over the options of both.
    pub fn from_only(&self, clock: bool, o: Options) -> Options {
        if clock {
            Options { side: self.side, column: self.column, row: self.row, icons_behind: self.icons_behind, other: self.other, ..o }
        } else {
            // Icons that crossed the middle changed side; the clock bar stays where it is.
            let clock_side = self.clock_side.or((o.side != self.side).then_some(self.side));
            Options { clock_column: self.clock_column, clock_row: self.clock_row, clock_behind: self.clock_behind, clock_side, ..o }
        }
    }
    pub fn placement(&self) -> Placement {
        Placement { side: self.side, column: self.column, row: self.row, clock_column: self.clock_column, clock_row: self.clock_row, joint: self.joint }
    }
    fn by_place(&mut self, l: Placement) {
        (self.side, self.column, self.row, self.clock_column, self.clock_row, self.joint) = (l.side, l.column, l.row, l.clock_column, l.clock_row, l.joint);
    }
    /// Lays the dock down or stands it up. Each orientation remembers where its bars go.
    pub fn orient(&mut self, upright: bool) {
        if self.side.upright() != upright {
            self.touch_edge();
            let from_here = self.placement();
            let fresh = std::mem::replace(&mut self.other, from_here);
            self.by_place(fresh);
            if self.clock_side.is_some() {
                (self.clock_column, self.clock_row) = (from_here.clock_column, from_here.clock_row);
            }
            self.touch_edge();
        }
    }
    /// Past the middle, the icons belong to the opposite edge: that way they rest against it and grow into the screen.
    /// What is visible stays where it is.
    pub fn touch_edge(&mut self) {
        // Before 0.9.0 the other orientation's side was not saved.
        if self.other.side.upright() == self.side.upright() {
            self.other.side = if self.side.upright() { Side::Bottom } else { Side::Left };
        }
        if self.joint != Joint::Absent {
            (self.clock_side, self.clock_behind) = (None, self.icons_behind);
        }
        if let Some(s) = self.clock_side.filter(|_| self.clock_row > 2) {
            (self.clock_side, self.clock_row) = (Some(s.opposite()), 4 - self.clock_row.min(4));
        }
        if self.row > 2 {
            (self.side, self.row) = (self.side.opposite(), 4 - self.row.min(4));
            if self.clock_side.is_none() {
                self.clock_row = 4 - self.clock_row.min(4);
            }
            self.joint = match self.joint {
                Joint::Above => Joint::Below,
                Joint::Below => Joint::Above,
                j => j,
            };
        }
    }
}

/// Which side of the icons the clock is stuck to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joint {
    #[serde(rename = "Nenhuma")]
    Absent,
    #[serde(rename = "Acima")]
    Above,
    #[serde(rename = "Abaixo")]
    Below,
    #[serde(rename = "Esquerda")]
    Left,
    #[serde(rename = "Direita")]
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Collapse {
    #[serde(rename = "Nunca")]
    Never,
    /// Only the first icon is left, or only the time.
    #[serde(rename = "Um")]
    One,
    /// Leaves the screen and comes back from the edge.
    #[serde(rename = "Esconder")]
    Hide,
}

/// The style of the dock's glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    #[serde(rename = "tema")]
    pub theme: Theme,
    #[serde(rename = "vidro")]
    pub pane: Pane,
    #[serde(rename = "cor")]
    pub color: ColorChoice,
    #[serde(rename = "cantos")]
    pub corners: Corners,
    pub zoom: Zoom,
    /// How much the icon under the pointer grows, in percent, up to 90.
    #[serde(rename = "lupa")]
    pub magnifier: u8,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { theme: Theme::Automatic, pane: Pane::Normal, color: ColorChoice::Absent, corners: Corners::Regular, zoom: Zoom::Wave, magnifier: 60 }
    }
}

/// What grows with the pointer on the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Zoom {
    /// The hovered icon and, less and less, its neighbors.
    #[serde(rename = "Onda")]
    Wave,
    /// Only the hovered one, leaving the others alone.
    #[serde(rename = "Icone")]
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    /// Windows' one.
    #[serde(rename = "Automatico")]
    Automatic,
    #[serde(rename = "Claro")]
    Light,
    #[serde(rename = "Escuro")]
    IsDark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pane {
    #[serde(rename = "Transparente")]
    Transparent,
    Normal,
    #[serde(rename = "Fosco")]
    Frosted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorChoice {
    #[serde(rename = "Nenhuma")]
    Absent,
    #[serde(rename = "Capa")]
    Cover,
    #[serde(rename = "Azul")]
    Blue,
    #[serde(rename = "Roxo")]
    Purple,
    #[serde(rename = "Rosa")]
    Pink,
    #[serde(rename = "Vermelho")]
    Red,
    #[serde(rename = "Laranja")]
    Orange,
    #[serde(rename = "Verde")]
    Green,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corners {
    #[serde(rename = "Retos")]
    Square,
    #[serde(rename = "Normais")]
    Regular,
    #[serde(rename = "Redondos")]
    Rounded,
}

/// The timer next to the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    /// In seconds.
    pub left_over: u32,
    pub total: u32,
    pub paused: bool,
    /// Stays on screen until the user sees it.
    pub ended: bool,
    /// The break between two pomodoros.
    pub rest_time: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerRequest {
    /// In seconds.
    Begin(u32),
    /// 25 minutes of work and 5 of rest, until stopped.
    Pomodoro,
    PauseResume,
    Stop,
}

/// Where to put a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Left,
    Right,
    Maximized,
    OtherMonitor,
}

/// The smallest and largest dock size. The real largest also depends on how many icons fit on screen.
pub const SIZES: std::ops::RangeInclusive<u8> = 70..=130;

impl Default for Options {
    fn default() -> Self {
        Options {
            replace_taskbar: true,
            icons: Collapse::Never,
            clock: Collapse::Never,
            windows_underneath: true,
            size: 100,
            side: Side::Bottom,
            column: 0,
            row: 0,
            clock_column: 2,
            clock_row: 0,
            joint: Joint::Absent,
            other: Placement::default(),
            clock_side: None,
            grips: true,
            icons_behind: false,
            clock_behind: false,
            windows_key: true,
            alt_tab: true,
            start_with_windows: true,
            keep_clips: true,
            show_capture: true,
            tell_code: false,
            tell_download: true,
            tell_drive: true,
            check_update: true,
            language: Language::Windows,
            appearance: Appearance::default(),
        }
    }
}

/// A sound output or input.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub active: bool,
}

/// The volume of a program that is using sound.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramSound {
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Image>>,
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Image>>,
    pub playing: bool,
    /// In seconds, at the moment of the notice.
    pub position: f32,
    /// Zero when the program doesn't say.
    pub duration: f32,
    pub can_go_back: bool,
    pub can_advance: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ControlState {
    pub outputs: Vec<Output>,
    pub inputs: Vec<Output>,
    pub programs: Vec<ProgramSound>,
    pub volume: Option<Volume>,
    pub mic: Option<Volume>,
    /// From 0 to 1; `None` if no screen allows changing it.
    pub brightness: Option<f32>,
    pub music: Option<Music>,
    /// `None` without the adapter, or before the first reading.
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<Bluetooth>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wifi {
    pub enabled: bool,
    pub connecting: bool,
    /// The network in use.
    pub network: Option<String>,
    /// `None`: Windows doesn't let us see it without the location permission.
    pub networks: Option<Vec<WifiNetwork>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WifiNetwork {
    pub name: String,
    /// The name Windows saved it under, if already joined.
    pub profile: Option<String>,
    /// From 0 to 4.
    pub signal: u8,
    pub is_connected: bool,
    pub holds_on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bluetooth {
    pub enabled: bool,
    /// Only the paired ones.
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// Headphones and speakers: the ones Windows lets us connect and disconnect from here.
    pub is_audio: bool,
    /// From 0 to 100, if connected and it says.
    pub battery: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlCommand {
    Volume(f32),
    ToggleMute,
    UseOutput(String),
    Mic(f32),
    ToggleMicMute,
    /// All at once, whichever one a program chose.
    SilenceMics(bool),
    UseInput(String),
    ProgramVolume(String, f32),
    ProgramMuted(String),
    Brightness(f32),
    PlayPause,
    Previous,
    NextOne,
    /// In seconds.
    SwitchTo(f32),
    TurnOnWifi(bool),
    /// The profile of a known network.
    ConnectWifi(String),
    DisconnectWifi,
    TurnOnBluetooth(bool),
    /// The device id, and whether to connect or disconnect.
    ConnectBluetooth(String, bool),
}

/// A background program's icon, of the ones that sit near the clock.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayIcon {
    pub id: String,
    pub hint: String,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    LeftButton,
    Double,
    RightButton,
}

/// A Windows notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u32,
    /// The AUMID of whoever notified, to open on click.
    pub app: String,
    pub name: String,
    pub title: String,
    pub text: String,
    /// "14:32", or the short date if it wasn't today.
    pub hour: String,
}

/// A search result that is not an app.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    /// The file path, the typed calculation or where it is in Settings.
    pub detail: String,
    pub kind: HitKind,
    pub icon: Option<Arc<Image>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Calc,
    Timer,
    SettingPage,
    File,
    /// Doca's own store.
    Store,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DockAction {
    /// Normal click on an app icon (app id).
    Clicked(String),
    /// Middle click, or "Nova janela" in the menu.
    NewWindow(String),
    /// Picked by title in the app's menu.
    SwitchTo(Window),
    CloseWindows(String),
    PinApp(String),
    Unpin(String),
    AsAdmin(String),
    ShowFolder(String),
    Uninstall(String),
    /// Kills the app without waiting for it.
    ForceClose(String),
    OpenRecent(String, Recent),
    /// One of the tasks the app puts in its own menu.
    OpenTask(Task),
    /// Drops the window at this screen point, in physical pixels: at an edge it snaps.
    CarryWindow(Window, i32, i32),
    /// Shows the window live, small, on top of everything.
    FloatWindow(Window),
    StopFloating(Window),
    /// Switches the foreground window to the keyboard with this number.
    UseKeyboard(isize),
    Desktop(DesktopRequest),
    Tip(TipAction),
    /// Starts the eyedropper.
    PickColor,
    /// The color the person clicked on, 0xRRGGBB.
    Picked(u32),
    ExportSettings,
    ImportSettings,
    /// Mutes or unmutes all connected microphones.
    SilenceMic(bool),
    Loads(LoadRequest),
    /// Files dropped on an icon.
    Released(String, Vec<PathBuf>),
    /// A folder dropped on the island, outside the icons.
    PinFolder(PathBuf),
    /// Adds or removes the Recycle Bin and Downloads.
    ToggleTrash,
    ToggleDownloads,
    EmptyTrash,
    /// Minimizes everything, or restores what was open.
    ShowDesktop,
    SnapWindow(Window, Snap),
    Timer(TimerRequest),
    Space(SpaceRequest),
    Music(ControlCommand),
    /// The new order of pinned items, after dragging.
    Reordered(Vec<String>),
    OpenLaunchpad,
    /// Click on the network: the panel, already with the Wi-Fi list.
    OpenNetwork,
    /// Click on the music cover or the battery.
    OpenPanel,
    /// Click on the clock.
    OpenNotices,
    OpenClips,
    /// Opens Task Manager.
    OpenTaskManager,
    /// An `ms-settings:` address hardcoded.
    OpenSetting(&'static str),
    PowerAction(PowerAction),
    /// The X on a window preview.
    CloseOneWindow(Window),
    /// A button the program itself put under the preview.
    ThumbButton(Window, u32),
    /// An option changed; the whole set comes, already with the change.
    Options(Options),
    ChangeVolume(f32),
    /// The wheel over a program's icon, in steps: only its sound.
    AppVolume(String, f32),
    ToggleMute,
    CheckUpdate,
    /// Download and install the one found.
    Refresh,
    OpenPage(Page),
    Store(StoreRequest),
    /// "Sair da Doca", in the background menu.
    Quit,
}

/// What the store window asks for. The text is the item's id.
#[derive(Clone, Debug, PartialEq)]
pub enum StoreRequest {
    Open,
    /// The window is gone, and with it what was being tried.
    Closed,
    Reload,
    Try(String),
    Keep,
    Undo,
    /// The theme's wallpaper over one that Windows changes by itself, and that can't be given back.
    Wallpaper,
    /// A widget to the desktop: complete, or compact.
    Add(String, bool),
    Form(String, bool),
    TakeOff(String),
    Update(String),
    Remove(String),
    Export(String),
    Send(String),
    Import,
    /// The look of now as a theme, with its name and who made it.
    SaveLook(String, String),
    NewWidget,
    /// Closes the message, or stops following the draft.
    Dismiss,
}

/// The card of who is weighing things down.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadRequest {
    /// Starts wanting the list, from time to time.
    DidOpen,
    DidClose,
    /// Puts the program in or takes it out of efficiency mode.
    CalmDown(String, bool),
    Close(String),
}

/// What is known about a newer version.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    NotChecked,
    Checking,
    UpToDate,
    /// Its number.
    HasSome(String),
    Installing,
    /// What to tell the user.
    Failed(String),
}

/// The only web pages Doca opens, in the user's browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Project,
    License,
    WhatsNew,
    /// How to send an item.
    Community,
}

impl Page {
    pub fn address(self) -> &'static str {
        match self {
            Page::Project => "https://github.com/caionunespn/doca",
            Page::License => "https://github.com/caionunespn/doca/blob/main/LICENSE",
            Page::WhatsNew => "https://github.com/caionunespn/doca/releases/latest",
            Page::Community => "https://github.com/caionunespn/doca-loja",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    LockScreen,
    Suspend,
    Restart,
    TurnOff,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LaunchpadAction {
    Open(String),
    PinApp(String),
    Unpin(String),
    AsAdmin(String),
    ShowFolder(String),
    Uninstall(String),
    /// The text changed; its matches come back through `hits`. Empty when the search was cleared.
    Search(String),
    /// Open the file or the setting; for a calculation, copy the result.
    OpenHit(Hit),
    /// Put the folder with this name in the dock.
    PinGroup(String),
    /// The folders changed; the whole set comes.
    Folders(Vec<LaunchpadFolder>),
    /// Already started closing, by Esc, outside click or focus loss.
    DidClose,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    ControlCommand(ControlCommand),
    /// With the screen point, in physical pixels, where the program's menu should appear.
    Tray(String, Button, i32, i32),
    OpenNotice(Notice),
    RemoveNotice(u32),
    ClearNotices,
    /// An `ms-settings:` address hardcoded.
    OpenSetting(&'static str),
    DidClose,
}

/// Reads a free-form time (in seconds, from 1 s to 24 h): `15`, `2,5`, `90s`, `1h30`, `1:30`, `1:05:00`.
pub fn read_time(text: &str) -> Option<u32> {
    const MAXIMUM: f64 = 24.0 * 3600.0;
    let s = text.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let pieces: Vec<u32> = s.split(':').map(|p| (!p.is_empty()).then(|| p.parse().ok()).flatten()).collect::<Option<_>>()?;
        let seg = match pieces.as_slice() {
            [m, s] => m.checked_mul(60)?.checked_add(*s)?,
            [h, m, s] if *m < 60 && *s < 60 => h.checked_mul(3600)?.checked_add(m * 60)?.checked_add(*s)?,
            _ => return None,
        };
        return (1..=MAXIMUM as u32).contains(&seg).then_some(seg);
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut total = 0.0f64;
    let mut pieces = 0u32;
    let mut last_one: Option<char> = None;
    let mut explicit = false;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start_id = i;
        let mut point = false;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || (!point && matches!(bytes[i], b'.' | b','))) {
            point |= matches!(bytes[i], b'.' | b',');
            i += 1;
        }
        if i == start_id {
            return None;
        }
        let num: f64 = s[start_id..i].replace(',', ".").parse().ok()?;
        if !num.is_finite() || num < 0.0 {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let u_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'0'..=b'9' | b'.' | b',') {
            i += 1;
        }
        let u = &s[u_start..i];
        // Abbreviated, as in "2 Std. 5 Min.".
        if !u.is_empty() && bytes.get(i) == Some(&b'.') {
            i += 1;
        }
        let (factor, next_y) = match u {
            "h" | "hr" | "hrs" | "hora" | "horas" | "hour" | "hours" | "heure" | "heures" | "std" | "stunde" | "stunden" | "時間" | "小时" | "小時" | "시간" => {
                explicit = true;
                (3600.0, 'h')
            }
            "m" | "min" | "mins" | "minuto" | "minutos" | "minute" | "minutes" | "minuten" | "分" | "分钟" | "分鐘" | "분" => {
                explicit = true;
                (60.0, 'm')
            }
            "s" | "seg" | "segs" | "segundo" | "segundos" | "sec" | "secs" | "second" | "seconds" | "seconde" | "secondes" | "sek" | "sekunde" | "sekunden" | "秒" | "초" => {
                explicit = true;
                (1.0, 's')
            }
            "" => match last_one {
                None => (60.0, 'm'),
                Some('h') if explicit => (60.0, 'm'),
                Some('m') if explicit => (1.0, 's'),
                _ => return None,
            },
            _ => return None,
        };
        total += num * factor;
        last_one = Some(next_y);
        pieces += 1;
    }
    if pieces == 0 || !total.is_finite() {
        return None;
    }
    let seg = total.round();
    (1.0..=MAXIMUM).contains(&seg).then_some(seg as u32)
}

pub fn format_time(seconds: u32) -> String {
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        h => format!("{h}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// Merges pinned items and open windows into the dock icons: first the pinned ones, in their order, then the open
/// ones, in the order they appeared.
pub fn group_up(pinned_apps: &[App], installed: &[App], windows: &[WindowInfo]) -> Vec<ItemDock> {
    let mut items: Vec<ItemDock> =
        pinned_apps.iter().map(|a| ItemDock { app: a.clone(), pinned: true, windows: vec![], is_active: false, icon: None, mark: Mark::default(), buttons: vec![] }).collect();
    for j in windows {
        let i = match items.iter().position(|i| belongs(j, &i.app)) {
            Some(i) => i,
            None => {
                let app = installed.iter().find(|a| belongs(j, a)).cloned().or_else(|| {
                    let exe = j.exe.clone()?;
                    let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned())?;
                    Some(App { id: exe.to_string_lossy().into_owned(), name, exe: Some(exe) })
                });
                let Some(app) = app else { continue };
                items.push(ItemDock { app, pinned: false, windows: vec![], is_active: false, icon: None, mark: Mark::default(), buttons: vec![] });
                items.len() - 1
            }
        };
        items[i].windows.push(j.id);
        items[i].is_active |= j.active;
    }
    items
}

fn belongs(j: &WindowInfo, a: &App) -> bool {
    if let Some(id) = &j.aumid {
        if id.eq_ignore_ascii_case(&a.id) {
            return true;
        }
    }
    match (&j.exe, &a.exe) {
        (Some(x), Some(y)) => x.as_os_str().eq_ignore_ascii_case(y.as_os_str()),
        (Some(x), None) => x.as_os_str().eq_ignore_ascii_case(&a.id),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str, exe: &str) -> App {
        App { id: id.into(), name: id.into(), exe: (!exe.is_empty()).then(|| exe.into()) }
    }
    fn win_of(id: Window, exe: &str, aumid: Option<&str>, active: bool) -> WindowInfo {
        WindowInfo { id, title: String::new(), exe: Some(exe.into()), aumid: aumid.map(Into::into), minimized: false, active }
    }
    #[test]
    fn a_bar_of_its_own_only_when_it_needs_one() {
        let o = Options::default();
        assert!(!o.apart());
        assert!(!Options { clock_side: Some(o.side), ..o }.apart());
        assert!(Options { clock_behind: true, ..o }.apart());
        let left = Options { clock_side: Some(Side::Left), ..o };
        assert!(left.apart() && left.side_of(true) == Side::Left && left.side_of(false) == o.side);
        // Joined, it goes with the icons.
        let mut j = Options { joint: Joint::Right, clock_behind: true, ..left };
        assert!(!j.apart() && j.side_of(true) == o.side && !j.behind(true));
        j.touch_edge();
        assert_eq!((j.clock_side, j.clock_behind), (None, false));
        // Hidden behind the windows, nobody would call it.
        assert_eq!(Options { clock: Collapse::Hide, clock_behind: true, ..o }.mode(true), Collapse::Never);
    }
    #[test]
    fn each_drawing_changes_only_its_own_bar() {
        let whole = Options { clock_side: Some(Side::Left), clock_column: 0, clock_row: 0, column: -1, ..Options::default() };
        for clock in [false, true] {
            let mut o = whole.only(clock);
            assert_ne!(o.row, o.clock_row);
            o.touch_edge();
            assert_eq!(whole.from_only(clock, o), whole);
        }
        let mut o = whole.only(true);
        (o.clock_column, o.clock_row) = (2, 4);
        o.touch_edge();
        let n = whole.from_only(true, o);
        assert_eq!((n.clock_side, n.clock_column, n.clock_row, n.side, n.column, n.row), (Some(Side::Right), 2, 0, whole.side, -1, 0));
        // Only the layer tells them apart, and the icons cross the screen.
        let whole = Options { clock_behind: true, ..Options::default() };
        let mut o = whole.only(false);
        o.row = 4;
        o.touch_edge();
        let n = whole.from_only(false, o);
        assert_eq!((n.side, n.row, n.clock_side, n.clock_row), (Side::Top, 0, Some(Side::Bottom), 0));
    }
    #[test]
    fn a_file_label_does_not_hide_the_extension() {
        assert_eq!(file_label("nota.pdf", 60), "nota.pdf");
        let long = file_label(&format!("fatura.pdf{}.exe", " ".repeat(90)), 60);
        assert!(long.starts_with("fatura.pdf") && long.ends_with(".exe") && long.chars().count() == 60);
        assert_eq!(file_label("fatura\u{202e}fdp.exe", 60), "fatura\u{fffd}fdp.exe");
        assert!(file_label(&format!("{}.automaticDestinations-ms", "a".repeat(70)), 60).ends_with("….automaticDestinations-ms"));
        assert!(file_label(&format!("a.{}", "b".repeat(90)), 60).chars().count() == 60);
        assert_eq!(file_label("ééé", 1), "…");
    }

    #[test]
    fn pinned_first_and_windows_in_the_right_app() {
        let pinned_apps = [app("Edge", r"C:\e.exe"), app("Loja!App", "")];
        let everything = [app("Bloco", r"C:\n.exe")];
        let js = [
            win_of(1, r"C:\N.EXE", None, false),
            win_of(2, r"C:\e.exe", None, true),
            win_of(3, r"C:\host.exe", Some("loja!app"), false),
            win_of(4, r"C:\x\Solto.exe", None, false),
            win_of(5, r"c:\n.exe", None, false),
        ];
        let r = group_up(&pinned_apps, &everything, &js);
        let v: Vec<_> = r.iter().map(|i| (i.app.name.as_str(), i.pinned, i.windows.clone(), i.is_active)).collect();
        assert_eq!(v, [("Edge", true, vec![2], true), ("Loja!App", true, vec![3], false), ("Bloco", false, vec![1, 5], false), ("Solto", false, vec![4], false)]);
    }
    #[test]
    fn reads_and_formats_free_time() {
        for (text, seg) in [
            ("15", Some(900)),
            ("2,5", Some(150)),
            ("45s", Some(45)),
            ("15 min", Some(900)),
            ("1h", Some(3600)),
            ("1h30", Some(5400)),
            ("1h 30m 15s", Some(5415)),
            ("2m30", Some(150)),
            ("1:30", Some(90)),
            ("0:45", Some(45)),
            ("1:05:00", Some(3900)),
            ("24h", Some(86400)),
            ("2 hours 5 minutes", Some(7500)),
            ("1 Std. 30 Min", Some(5400)),
            ("1時間30分", Some(5400)),
            ("5分钟", Some(300)),
            ("1시간 30분 5초", Some(5405)),
            ("0", None),
            ("5é", None),
            ("", None),
            ("10 20", None),
            ("abc", None),
            ("25h", None),
            ("1:70:00", None),
        ] {
            assert_eq!(read_time(text), seg, "{text}");
        }
        assert_eq!([45, 900, 3905].map(format_time), ["0:45", "15:00", "1:05:05"]);
    }
}
