//! Where each panel piece goes. Just math, in logical pixels: the scene compares a plan with the previous one and
//! repaints only what changed.
use crate::Tab;
use doca_access::Kind as Heard;
use doca_i18n::{t, tf};
use doca_status::calendar::Month;
use doca_types::{ControlState, Device, Image, Notice, TrayIcon};
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_shapes::color::{accent_bgra, Color};
use smooth_shapes::{rect, Rect};
use std::sync::Arc;

pub const WIDTH: f32 = 372.0;
pub const RADIUS: f32 = 22.0;
const M: f32 = 14.0;
const W: f32 = WIDTH - 2.0 * M;
const TABS: Rect = rect(M, M, W, 34.0);
const TOP_Y: f32 = M + 34.0 + 10.0;
const SPACING: f32 = 8.0;
const FOOTER: f32 = 54.0;
const PROGRAM: f32 = 46.0;
/// Half a line extra shows there is more to scroll.
const PROGRAMS: f32 = 5.0;
const CELL_SIZE: f32 = 30.0;
const PER_ROW: usize = 10;
pub const NOTICE_TEXT: f32 = 12.5;

pub const SHORTCUTS: [(char, &str, &str); 2] = [('\u{E7F4}', "Tela", "ms-settings:display"), ('\u{E713}', "Configurações", "ms-settings:")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wireless {
    Wifi,
    Bluetooth,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    Volume,
    Mic,
    Brightness,
    Time,
    Program(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Id {
    Tab(Tab),
    CardView(u8),
    Section(u8),
    Music,
    Previous,
    PlayIt,
    NextOne,
    Ctl(Ctl),
    /// The number next to a control.
    Value(Ctl),
    Duration,
    Muted,
    CurrentOutput,
    Output(String),
    MicMuted,
    CurrentInput,
    InputWindow(String),
    Sun,
    /// Turns the radio on and off, and the list of what's in it.
    TurnOn(Wireless),
    Open(Wireless),
    /// By name.
    Network(String),
    Device(String),
    More(Wireless),
    PermitLocal,
    Program(String),
    ProgramMuted(String),
    Icon(String),
    Shortcut(usize),
    Month,
    MonthFirst,
    MonthAfter,
    Week,
    Days,
    Clear,
    Group(String),
    Notice(u32),
    Remove(u32),
    NoteMsg,
    Permit,
}

/// Compares the address first, which is almost always enough.
#[derive(Clone, Debug)]
pub struct Photo(pub Option<Arc<Image>>);
impl PartialEq for Photo {
    fn eq(&self, o: &Photo) -> bool {
        match (&self.0, &o.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Text,
    Gentle,
    Weak,
}

/// Everything a piece's painting depends on.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawing {
    /// Only receives the pointer; the scene does the painting.
    Nothing,
    CardView,
    ColorCard(Color),
    Section(String),
    Text(String, Align, Tone),
    Glyph(char, f32, Tone),
    Music {
        title: String,
        artist: String,
        cover: Photo,
    },
    Slider {
        value: f32,
        dimmed: bool,
        fine: bool,
        color: Option<Color>,
    },
    /// `None` is the row that opens the list.
    Output {
        name: String,
        active: Option<bool>,
        opened: bool,
        input_window: bool,
    },
    Program {
        name: String,
        icon: Photo,
    },
    Icon {
        name: String,
        icon: Photo,
    },
    Shortcut(usize),
    Key {
        glyph: char,
        enabled: bool,
    },
    Radio {
        name: &'static str,
        state: String,
        opened: bool,
    },
    Row {
        glyph: char,
        name: String,
        detail: String,
        active: bool,
    },
    Title(String),
    Week(u32),
    Days {
        month: Month,
        today: (Month, u32),
        start: u32,
    },
    Group {
        name: String,
        how_many_of: usize,
    },
    Notice {
        title: String,
        text: String,
        hour: String,
    },
    NoteMsg(char, &'static str),
    Button(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    FixedOne,
    /// The body, which only scrolls if the panel doesn't fit on the monitor.
    Body,
    /// The programs or the notifications, inside the body.
    List,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub id: Id,
    pub zone: Zone,
    /// Horizontally, of the panel; vertically, of the zone's content.
    pub area: Rect,
    pub drawing: Drawing,
    /// The highlight corner, if it responds to the person.
    pub target: Option<f32>,
}

/// A scrolling area: where it appears inside the outer zone and the height of its contents.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub y: f32,
    pub h: f32,
    pub total: f32,
}
impl View {
    pub fn spare(&self) -> f32 {
        (self.total - self.h).max(0.0)
    }
    /// The scroll that shows from `y` to `y + h`, moving as little as possible.
    pub fn show(&self, scrolled: f32, y: f32, h: f32) -> f32 {
        const BREATH: f32 = 10.0;
        scrolled.max(y + h + BREATH - self.h).min(y - BREATH).clamp(0.0, self.spare())
    }
    /// Start and size of the indicator, if there is something to scroll.
    pub fn bar(&self, scrolled: f32) -> Option<(f32, f32)> {
        let free = self.h - 8.0;
        let t = (free * self.h / self.total.max(1.0)).max(24.0).min(free);
        (self.spare() > 0.5).then(|| (4.0 + (free - t) * scrolled / self.spare(), t))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub height: f32,
    pub parts_list: Vec<Chunk>,
    pub body: View,
    pub list: View,
}

/// How far each zone is scrolled: body and list.
pub type Scroll = (f32, f32);

impl Plan {
    /// How much to add to a zone piece's `y` to get to the panel.
    pub fn shifts(&self, z: Zone, r: Scroll) -> f32 {
        match z {
            Zone::FixedOne => 0.0,
            Zone::Body => self.body.y - r.0,
            Zone::List => self.body.y - r.0 + self.list.y - r.1,
        }
    }
    /// The scrolling zone under the point, the inner one first.
    pub fn zone_at(&self, y: f32, r: Scroll) -> Zone {
        let inside = |j: View, y: f32| y >= j.y && y < j.y + j.h;
        if !inside(self.body, y) {
            Zone::FixedOne
        } else if inside(self.list, y - self.body.y + r.0) {
            Zone::List
        } else {
            Zone::Body
        }
    }
    /// What responds at the point. Pieces on top come later.
    pub fn at_place(&self, x: f32, y: f32, r: Scroll) -> Option<&Chunk> {
        let z = self.zone_at(y, r);
        let y = y - self.shifts(z, r);
        self.parts_list.iter().rev().find(|p| p.zone == z && p.target.is_some() && p.area.contains(x, y))
    }
    /// What the screen reader says of a piece; `None` for what is only decoration or already said by another one.
    pub fn spoken(&self, p: &Chunk, current: Tab) -> Option<(Heard, String)> {
        let program = |id: &String| {
            let Drawing::Program { name, .. } = &self.chunk(&Id::Program(id.clone()))?.drawing else { return None };
            Some(name.as_str())
        };
        let muted = |c: Ctl| self.chunk(&Id::Ctl(c)).is_some_and(|c| matches!(c.drawing, Drawing::Slider { dimmed: true, .. }));
        let button = |s: &str| Some((Heard::Button, s.to_string()));
        match &p.id {
            Id::Tab(tab) => return Some((Heard::Tab(current == *tab), t(if *tab == Tab::Notices { "Avisos" } else { "Controles" }).into())),
            Id::Previous => return button(t("Anterior")),
            Id::PlayIt => return button(t(if matches!(p.drawing, Drawing::Glyph('\u{F8AE}', ..)) { "Pausar" } else { "Tocar" })),
            Id::NextOne => return button(t("Próxima")),
            Id::MonthFirst => return button(t("Mês anterior")),
            Id::MonthAfter => return button(t("Próximo mês")),
            // With whose it is: that is also how the reader's request finds the right one.
            Id::Remove(n) => {
                let title = match self.chunk(&Id::Notice(*n)).map(|c| &c.drawing) {
                    Some(Drawing::Notice { title, .. }) => title.as_str(),
                    _ => "",
                };
                return button(&format!("{}: {title}", t("Tirar a notificação")));
            }
            Id::Muted => return Some((Heard::Switch(muted(Ctl::Volume)), t("Sem som").into())),
            Id::MicMuted => return Some((Heard::Switch(muted(Ctl::Mic)), t("Calar o microfone").into())),
            Id::ProgramMuted(id) => return Some((Heard::Switch(muted(Ctl::Program(id.clone()))), tf("Calar {}", &[&program(id)?]))),
            Id::TurnOn(w) => {
                let Drawing::Key { enabled, .. } = p.drawing else { return None };
                return Some((Heard::Switch(enabled), if *w == Wireless::Wifi { "Wi-Fi" } else { "Bluetooth" }.into()));
            }
            Id::Ctl(c) => {
                let Drawing::Slider { value, .. } = p.drawing else { return None };
                let name = match c {
                    Ctl::Volume => t("Volume"),
                    Ctl::Mic => t("Microfone"),
                    Ctl::Brightness => t("Brilho"),
                    Ctl::Time => t("Posição da música"),
                    Ctl::Program(id) => program(id)?,
                };
                return Some((Heard::Slider(value), name.into()));
            }
            // The slider says them.
            Id::Value(_) | Id::Duration | Id::Program(_) => return None,
            _ => {}
        }
        let said = |v: &[&str]| v.iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ");
        let (kind, name) = match &p.drawing {
            Drawing::Nothing
            | Drawing::CardView
            | Drawing::ColorCard(_)
            | Drawing::Slider { .. }
            | Drawing::Key { .. }
            | Drawing::Glyph(..)
            | Drawing::Program { .. }
            | Drawing::Week(_)
            | Drawing::Days { .. } => return None,
            Drawing::Section(s) => (Heard::Title, s.clone()),
            Drawing::Group { name, .. } => (Heard::Title, name.clone()),
            Drawing::Output { name, active: Some(sim), .. } => (Heard::Choice(*sim), name.clone()),
            Drawing::Text(s, ..) | Drawing::Title(s) | Drawing::Output { name: s, .. } | Drawing::Icon { name: s, .. } => (Heard::Text, s.clone()),
            Drawing::Music { title, artist, .. } => (Heard::Text, said(&[title, artist])),
            Drawing::Shortcut(i) => (Heard::Text, t(SHORTCUTS[*i].1).into()),
            Drawing::Radio { name, state, .. } => (Heard::Text, said(&[name, state])),
            Drawing::Row { name, detail, .. } => (Heard::Text, said(&[name, detail])),
            Drawing::Notice { title, text, hour } => (Heard::Text, said(&[title, text, hour])),
            Drawing::NoteMsg(_, s) | Drawing::Button(s) => (Heard::Text, s.to_string()),
        };
        Some((if kind == Heard::Text && p.target.is_some() { Heard::Button } else { kind }, name))
    }
    pub fn chunk(&self, id: &Id) -> Option<&Chunk> {
        self.parts_list.iter().find(|p| p.id == *id)
    }
    /// The next target in reading order, wrapping around.
    pub fn following(&self, current: Option<&Id>, comes_back: bool) -> Option<Id> {
        let v: Vec<&Id> = self.parts_list.iter().filter(|p| p.target.is_some()).map(|p| &p.id).collect();
        let n = v.len();
        let i = match current.and_then(|a| v.iter().position(|i| *i == a)) {
            _ if n == 0 => return None,
            Some(i) if comes_back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if comes_back => n - 1,
            None => 0,
        };
        Some(v[i].clone())
    }
    /// The nearest target in an arrow's direction.
    pub fn neighbor(&self, current: &Id, dx: f32, dy: f32) -> Option<Id> {
        let middle = |p: &Chunk| {
            let (x, y) = p.area.center_point();
            (x, y + self.shifts(p.zone, (0.0, 0.0)))
        };
        let (x, y) = middle(self.chunk(current)?);
        let cost = |p: &Chunk| {
            let (px, py) = middle(p);
            let front = (px - x) * dx + (py - y) * dy;
            let side = ((px - x) * dy).abs() + ((py - y) * dx).abs();
            // Horizontally, only targets on the same row count.
            (front > 4.0 && (dx == 0.0 || side < 14.0)).then_some(front + side * 0.35)
        };
        self.parts_list.iter().filter(|p| p.target.is_some() && p.id != *current).filter_map(|p| Some((cost(p)?, p))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1.id.clone())
    }
}

/// Radius of a slider's knob.
pub fn button(fine: bool) -> f32 {
    if fine {
        6.0
    } else {
        8.5
    }
}
/// The value with the knob's center at `x`: it never leaves the area.
pub fn value_at(a: Rect, fine: bool, x: f32) -> f32 {
    let r = button(fine);
    ((x - a.x - r) / (a.w - 2.0 * r).max(1.0)).clamp(0.0, 1.0)
}
pub fn x_of(a: Rect, fine: bool, value: f32) -> f32 {
    let r = button(fine);
    a.x + r + (a.w - 2.0 * r) * value.clamp(0.0, 1.0)
}

pub fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[derive(Default)]
pub struct InfoData {
    pub controls: ControlState,
    pub tray: Vec<TrayIcon>,
    /// `None`: Windows didn't allow it.
    pub notices: Option<Vec<Notice>>,
    /// A widget shows the month in its place.
    pub no_month: bool,
}

/// What doesn't come from outside: what the person opened, and the clock.
pub struct Mode {
    pub outputs: bool,
    pub inputs: bool,
    pub wireless: Option<Wireless>,
    pub month: Month,
    pub today: (Month, u32),
    pub start: u32,
    /// Of the song, in seconds.
    pub position: f32,
}

struct WorkOf {
    parts_list: Vec<Chunk>,
    zone: Zone,
    y: f32,
}
impl WorkOf {
    fn puts(&mut self, id: Id, area: Rect, drawing: Drawing) {
        self.parts_list.push(Chunk { id, zone: self.zone, area, drawing, target: None });
    }
    fn target(&mut self, id: Id, area: Rect, radius: f32, drawing: Drawing) {
        self.parts_list.push(Chunk { id, zone: self.zone, area, drawing, target: Some(radius) });
    }
    fn card_view(&mut self, n: u8, h: f32) -> f32 {
        self.color_card(n, h, None)
    }
    fn color_card(&mut self, n: u8, h: f32, color: Option<Color>) -> f32 {
        let y = self.y;
        self.puts(Id::CardView(n), rect(M, y, W, h), color.map_or(Drawing::CardView, Drawing::ColorCard));
        self.y += h + SPACING;
        y
    }
    fn section(&mut self, n: u8, name: &str) {
        self.y += 2.0;
        self.puts(Id::Section(n), rect(M + 6.0, self.y, W - 110.0, 20.0), Drawing::Section(name.into()));
        self.y += 24.0;
    }
    fn hundred(&mut self, c: Ctl, v: f32, right_side: f32, y: f32, h: f32) {
        self.puts(Id::Value(c), rect(right_side - 40.0, y, 40.0, h), Drawing::Text(format!("{}%", (v * 100.0).round()), Align::Right, Tone::Gentle));
    }
}

/// The speaker according to the level.
fn sound(level: f32, muted: bool) -> char {
    match level {
        _ if muted => '\u{E74F}',
        n if n < 0.005 => '\u{E992}',
        n if n < 0.34 => '\u{E993}',
        n if n < 0.67 => '\u{E994}',
        _ => '\u{E995}',
    }
}

/// Lays out with the list unconstrained and, if it exceeds `maximum`, takes the excess from the list, down to a
/// minimum; the rest scrolls.
fn fits(maximum: f32, minimum: f32, assembles: impl Fn(f32) -> (WorkOf, View), footer: f32) -> (WorkOf, View, View) {
    let (mut o, mut list) = assembles(f32::MAX);
    let free = maximum - TOP_Y - footer;
    let passes = o.y - SPACING - free;
    if passes > 0.0 && list.h > minimum {
        (o, list) = assembles((list.h - passes).max(minimum));
    }
    let total = (o.y - SPACING).max(0.0);
    let body = View { y: TOP_Y, h: total.min(free).max(0.0), total };
    (o, list, body)
}

fn tabs() -> Vec<Chunk> {
    let middle = TABS.w / 2.0;
    [(Tab::ControlState, 0.0), (Tab::Notices, middle)]
        .map(|(a, x)| Chunk { id: Id::Tab(a), zone: Zone::FixedOne, area: rect(TABS.x + x, TABS.y, middle, TABS.h).inset(3.0, 3.0), drawing: Drawing::Nothing, target: Some(9.0) })
        .into()
}
pub fn well() -> Rect {
    TABS
}

/// `maximum` is the height the monitor allows. `hand` gives the value of whatever is being moved.
pub fn controls(d: &InfoData, m: &Mode, hand: &dyn Fn(&Ctl) -> Option<f32>, maximum: f32) -> Plan {
    let c = &d.controls;
    let (rows, footer) = (d.tray.len().div_ceil(PER_ROW), if maximum > 0.0 { FOOTER + 10.0 + M } else { 0.0 });
    let assembles = |view: f32| {
        let mut o = WorkOf { parts_list: tabs(), zone: Zone::Body, y: 0.0 };
        if let Some(mu) = &c.music {
            music(&mut o, mu, m, hand);
        }
        wireless(&mut o, c, m);
        if c.volume.is_some() || !c.outputs.is_empty() {
            volume(&mut o, c, m, hand);
        }
        if c.mic.is_some() || !c.inputs.is_empty() {
            mic(&mut o, c, m, hand);
        }
        if let Some(b) = c.brightness {
            let v = hand(&Ctl::Brightness).unwrap_or(b);
            let y = o.card_view(3, 48.0);
            o.puts(Id::Sun, rect(M + 7.0, y + 7.0, 34.0, 34.0), Drawing::Glyph('\u{E706}', 17.0, Tone::Text));
            slider(&mut o, Ctl::Brightness, y, v, false);
        }
        let mut list = View::default();
        if !c.programs.is_empty() {
            o.section(1, t("Programas"));
            let n = c.programs.len() as f32;
            let natural = if n > PROGRAMS { PROGRAMS + 0.5 } else { n } * PROGRAM;
            list = View { h: natural.min(view), total: n * PROGRAM, y: o.y + 3.0 };
            o.card_view(4, list.h + 6.0);
            let y = std::mem::replace(&mut o.y, 0.0);
            o.zone = Zone::List;
            for p in &c.programs {
                program(&mut o, p, hand);
            }
            (o.zone, o.y) = (Zone::Body, y);
        }
        if rows > 0 {
            o.section(2, t("Segundo plano"));
            let y = o.card_view(5, rows as f32 * CELL_SIZE + 8.0) + 4.0;
            let w = (W - 8.0) / PER_ROW as f32;
            for (i, b) in d.tray.iter().enumerate() {
                let a = rect(M + 4.0 + (i % PER_ROW) as f32 * w, y + (i / PER_ROW) as f32 * CELL_SIZE, w, CELL_SIZE).center(28.0, 28.0);
                // The first name in the tooltip serves as the letter when there is no icon.
                o.target(Id::Icon(b.id.clone()), a, 8.0, Drawing::Icon { name: b.hint.clone(), icon: Photo(b.icon.clone()) });
            }
        }
        (o, list)
    };
    let (mut o, list, body) = fits(maximum, 2.0 * PROGRAM, assembles, footer);
    let y = TOP_Y + body.h + 10.0;
    o.zone = Zone::FixedOne;
    for (i, a) in rect(M, y, W, FOOTER).columns(SHORTCUTS.len(), SPACING).into_iter().enumerate() {
        o.target(Id::Shortcut(i), a, 12.0, Drawing::Shortcut(i));
    }
    Plan { height: y + FOOTER + M, parts_list: o.parts_list, body, list }
}

fn slider(o: &mut WorkOf, c: Ctl, y: f32, v: f32, dimmed: bool) {
    o.hundred(c.clone(), v, M + W - 14.0, y, 48.0);
    o.target(Id::Ctl(c), rect(M + 46.0, y + 12.0, W - 46.0 - 58.0, 24.0), 12.0, Drawing::Slider { value: v, dimmed, fine: false, color: None });
}

fn music(o: &mut WorkOf, mu: &doca_types::Music, m: &Mode, hand: &dyn Fn(&Ctl) -> Option<f32>) {
    let has_time = mu.duration > 0.0;
    let color = mu.cover.as_deref().and_then(|i| accent_bgra(&i.bgra));
    let y = o.color_card(1, if has_time { 124.0 } else { 96.0 }, color);
    o.puts(Id::Music, rect(M + 12.0, y + 12.0, W - 24.0, 72.0), Drawing::Music { title: mu.title.clone(), artist: mu.artist.clone(), cover: Photo(mu.cover.clone()) });
    // The button's glyph, not its edge, aligns with the title.
    let mut x = M + 84.0;
    let plays = if mu.playing { '\u{F8AE}' } else { '\u{F5B0}' };
    for (id, g, t, can) in [(Id::Previous, '\u{F8AC}', 15.0, mu.can_go_back), (Id::PlayIt, plays, 20.0, true), (Id::NextOne, '\u{F8AD}', 15.0, mu.can_advance)] {
        let a = rect(x, y + 50.0, 38.0, 34.0);
        let d = Drawing::Glyph(g, t, if can { Tone::Text } else { Tone::Weak });
        if can {
            o.target(id, a, 10.0, d);
        } else {
            o.puts(id, a, d);
        }
        x += 42.0;
    }
    if has_time {
        let v = hand(&Ctl::Time).unwrap_or(m.position / mu.duration).clamp(0.0, 1.0);
        let (y, w) = (y + 92.0, if mu.duration >= 3600.0 { 50.0 } else { 38.0 });
        o.puts(Id::Value(Ctl::Time), rect(M + 12.0, y, w, 20.0), Drawing::Text(clock(v * mu.duration), Align::Left, Tone::Gentle));
        o.puts(Id::Duration, rect(M + W - 12.0 - w, y, w, 20.0), Drawing::Text(clock(mu.duration), Align::Right, Tone::Gentle));
        o.target(Id::Ctl(Ctl::Time), rect(M + 12.0 + w, y, W - 24.0 - 2.0 * w, 20.0), 10.0, Drawing::Slider { value: v, dimmed: false, fine: true, color });
    }
}

/// A card for each radio, side by side, and the list of the open one below them.
fn wireless(o: &mut WorkOf, c: &ControlState, m: &Mode) {
    const ROW: f32 = 34.0;
    let turned_off = || t("Desligado").to_string();
    let wifi = c.wifi.as_ref().map(|w| {
        let state = match &w.network {
            _ if !w.enabled => turned_off(),
            _ if w.connecting => t("Conectando…").into(),
            Some(r) => r.clone(),
            None => t("Sem conexão").into(),
        };
        (Wireless::Wifi, '\u{E701}', "Wi-Fi", w.enabled, state)
    });
    let bluetooth = c.bluetooth.as_ref().map(|b| {
        let enabled_ones: Vec<_> = b.devices.iter().filter(|a| a.connected).collect();
        let state = match enabled_ones.as_slice() {
            _ if !b.enabled => turned_off(),
            [] => t("Ligado").into(),
            [one] => one.name.clone(),
            v => tf("{} aparelhos", &[&v.len()]),
        };
        (Wireless::Bluetooth, '\u{E702}', "Bluetooth", b.enabled, state)
    });
    let radios: Vec<_> = wifi.into_iter().chain(bluetooth).collect();
    if radios.is_empty() {
        return;
    }
    let y = o.y;
    let placements = rect(M, y, W, 54.0).columns(radios.len(), SPACING);
    for (i, (a, (which, glyph, name, enabled, state))) in placements.into_iter().zip(radios).enumerate() {
        o.puts(Id::CardView(7 + i as u8), a, Drawing::CardView);
        o.target(Id::TurnOn(which), rect(a.x + 9.0, y + 9.0, 36.0, 36.0), 18.0, Drawing::Key { glyph, enabled });
        o.target(Id::Open(which), rect(a.x + 50.0, y + 5.0, a.w - 55.0, 44.0), 10.0, Drawing::Radio { name, state, opened: m.wireless == Some(which) });
    }
    o.y += 54.0 + SPACING;

    let mut rows = vec![];
    match (m.wireless, &c.wifi, &c.bluetooth) {
        (Some(Wireless::Wifi), Some(w), _) => {
            for r in w.networks.iter().flatten().filter(|_| w.enabled) {
                let detail = match r {
                    r if r.is_connected => t("Conectada"),
                    r if r.profile.is_some() => t("Conhecida"),
                    r if r.holds_on => t("Com senha"),
                    _ => t("Aberta"),
                }
                .into();
                let glyph = ['\u{E872}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'][r.signal.min(4) as usize];
                rows.push((Id::Network(r.name.clone()), true, Drawing::Row { glyph, name: r.name.clone(), detail, active: r.is_connected }));
            }
            if w.networks.is_none() {
                rows.push((Id::PermitLocal, true, Drawing::Row { glyph: '\u{E819}', name: t("Permitir ver as redes em volta").into(), detail: String::new(), active: false }));
            }
        }
        (Some(Wireless::Bluetooth), _, Some(b)) => {
            for a in b.devices.iter().filter(|_| b.enabled) {
                let detail = match a {
                    Device { connected: true, battery: Some(b), .. } => format!("{} · {b}%", t("Conectado")),
                    a if a.connected => t("Conectado").into(),
                    a if a.is_audio => t("Conectar").into(),
                    _ => t("Pareado").into(),
                };
                let glyph = if a.is_audio { '\u{E7F6}' } else { '\u{E702}' };
                rows.push((Id::Device(a.id.clone()), a.is_audio, Drawing::Row { glyph, name: a.name.clone(), detail, active: a.connected }));
            }
        }
        _ => return,
    }
    let which = m.wireless.unwrap_or(Wireless::Wifi);
    rows.push((Id::More(which), true, Drawing::Row { glyph: '\u{E713}', name: t("Mais opções").into(), detail: String::new(), active: false }));
    let y = o.card_view(9, rows.len() as f32 * ROW + 12.0) + 6.0;
    for (i, (id, answers, drawing)) in rows.into_iter().enumerate() {
        let a = rect(M + 6.0, y + i as f32 * ROW, W - 12.0, ROW);
        if answers {
            o.target(id, a, 10.0, drawing);
        } else {
            o.puts(id, a, drawing);
        }
    }
}

fn volume(o: &mut WorkOf, c: &ControlState, m: &Mode, hand: &dyn Fn(&Ctl) -> Option<f32>) {
    endpoint(o, 2, c.volume, &c.outputs, m.outputs, false, Ctl::Volume, Id::Muted, Id::CurrentOutput, Id::Output, t("Escolher a saída de som"), sound, hand);
}

fn mic(o: &mut WorkOf, c: &ControlState, m: &Mode, hand: &dyn Fn(&Ctl) -> Option<f32>) {
    let glyph = |_: f32, muted: bool| if muted { '\u{EC54}' } else { '\u{E720}' };
    endpoint(o, 6, c.mic, &c.inputs, m.inputs, true, Ctl::Mic, Id::MicMuted, Id::CurrentInput, Id::InputWindow, t("Escolher o microfone"), glyph, hand);
}

#[allow(clippy::too_many_arguments)]
fn endpoint(
    o: &mut WorkOf,
    card_view: u8,
    vol: Option<doca_types::Volume>,
    list: &[doca_types::Output],
    opened: bool,
    input_window: bool,
    ctl: Ctl,
    muted: Id,
    current_id: Id,
    item_id: fn(String) -> Id,
    blank: &str,
    glyph: fn(f32, bool) -> char,
    hand: &dyn Fn(&Ctl) -> Option<f32>,
) {
    const ROW: f32 = 34.0;
    let open_ones = if opened { list.len() as f32 } else { 0.0 };
    let (sound_h, listing_h) = (if vol.is_some() { 48.0 } else { 6.0 }, if list.is_empty() { 0.0 } else { ROW * (1.0 + open_ones) + 6.0 });
    let y = o.card_view(card_view, sound_h + listing_h);
    if let Some(v) = vol {
        let level = hand(&ctl).unwrap_or(v.level);
        o.target(muted, rect(M + 7.0, y + 7.0, 34.0, 34.0), 10.0, Drawing::Glyph(glyph(level, v.muted), 17.0, Tone::Text));
        slider(o, ctl, y, level, v.muted);
    }
    if list.is_empty() {
        return;
    }
    let mut row = rect(M + 6.0, y + sound_h, W - 12.0, ROW);
    let current = list.iter().find(|s| s.active).map_or(blank, |s| &s.name);
    o.target(current_id, row, 10.0, Drawing::Output { name: current.into(), active: None, opened, input_window });
    if opened {
        for s in list {
            row.y += ROW;
            o.target(item_id(s.id.clone()), row, 10.0, Drawing::Output { name: s.name.clone(), active: Some(s.active), opened: false, input_window });
        }
    }
}

fn program(o: &mut WorkOf, p: &doca_types::ProgramSound, hand: &dyn Fn(&Ctl) -> Option<f32>) {
    let (y, c) = (o.y, Ctl::Program(p.id.clone()));
    let v = hand(&c).unwrap_or(p.level);
    let right_side = M + W - 52.0;
    o.puts(Id::Program(p.id.clone()), rect(M + 12.0, y + 3.0, right_side - 40.0 - M - 12.0, 40.0), Drawing::Program { name: p.name.clone(), icon: Photo(p.icon.clone()) });
    o.hundred(c.clone(), v, right_side, y + 4.0, 18.0);
    o.target(Id::Ctl(c), rect(M + 47.0, y + 22.0, right_side + 5.0 - M - 47.0, 18.0), 9.0, Drawing::Slider { value: v, dimmed: p.muted, fine: true, color: None });
    o.target(Id::ProgramMuted(p.id.clone()), rect(M + W - 42.0, y + 8.0, 30.0, 30.0), 9.0, Drawing::Glyph(sound(v, p.muted), 15.0, if p.muted { Tone::Weak } else { Tone::Text }));
    o.y += PROGRAM;
}

/// Widths of a notification's text and title.
pub const NOTICE: (f32, f32) = (W - 28.0, W - 28.0 - 84.0);

pub fn notices(d: &InfoData, m: &Mode, letters: &Shared, maximum: f32) -> Plan {
    let groups = d.notices.as_deref().map(group_up).unwrap_or_default();
    let three_lines = letters.measure("Ág", NOTICE_TEXT, 400, None).1 * 3.0;
    let assembles = |view: f32| {
        let mut o = WorkOf { parts_list: tabs(), zone: Zone::Body, y: 0.0 };
        if !d.no_month {
            calendar(&mut o, m, letters);
        }
        let mut list = View::default();
        if d.notices.is_none() {
            let y = o.card_view(2, 138.0);
            o.puts(Id::NoteMsg, rect(M + 10.0, y + 14.0, W - 20.0, 66.0), Drawing::NoteMsg('\u{E7BA}', t("O Windows não deixou ler as notificações")));
            let w = letters.measure(t("Abrir configurações"), 12.5, 600, None).0.ceil() + 30.0;
            o.target(Id::Permit, rect(M, y + 90.0, W, 32.0).center(w, 32.0), 10.0, Drawing::Button(t("Abrir configurações")));
        } else if groups.is_empty() {
            let y = o.card_view(2, 92.0);
            o.puts(Id::NoteMsg, rect(M + 10.0, y + 12.0, W - 20.0, 66.0), Drawing::NoteMsg('\u{EA8F}', t("Nenhuma notificação")));
        } else {
            o.section(1, t("Notificações"));
            let w = letters.measure(t("Limpar tudo"), 12.0, 600, None).0.ceil() + 20.0;
            o.target(Id::Clear, rect(M + W - w, o.y - 26.0, w, 24.0), 8.0, Drawing::Text(t("Limpar tudo").into(), Align::Center, Tone::Gentle));
            let y = std::mem::replace(&mut o.y, 0.0);
            o.zone = Zone::List;
            for (name, app, v) in &groups {
                o.puts(Id::Group(app.to_string()), rect(M + 4.0, o.y, W - 8.0, 26.0), Drawing::Group { name: name.to_string(), how_many_of: v.len() });
                o.y += 28.0;
                v.iter().for_each(|a| notice(&mut o, a, letters, three_lines));
                o.y += 6.0;
            }
            let total = o.y - 6.0 - 6.0;
            list = View { y, h: total.min(view), total };
            (o.zone, o.y) = (Zone::Body, y + list.h + SPACING);
        }
        (o, list)
    };
    let (o, list, body) = fits(maximum, 150.0, assembles, M);
    Plan { height: TOP_Y + body.h + M, parts_list: o.parts_list, body, list }
}

fn calendar(o: &mut WorkOf, m: &Mode, letters: &Shared) {
    let y = o.card_view(1, 236.0);
    let name = m.month.name();
    let w = letters.measure(&name, 14.0, 600, None).0.ceil() + 20.0;
    o.target(Id::Month, rect(M + 7.0, y + 7.0, w, 30.0), 9.0, Drawing::Title(name));
    for (id, g, x) in [(Id::MonthFirst, '\u{E70E}', 70.0), (Id::MonthAfter, '\u{E70D}', 38.0)] {
        o.target(id, rect(M + W - x, y + 7.0, 30.0, 30.0), 9.0, Drawing::Glyph(g, 11.0, Tone::Text));
    }
    o.puts(Id::Week, rect(M + 8.0, y + 40.0, W - 16.0, 18.0), Drawing::Week(m.start));
    o.puts(Id::Days, rect(M + 8.0, y + 60.0, W - 16.0, 168.0), Drawing::Days { month: m.month, today: m.today, start: m.start });
}

fn notice(o: &mut WorkOf, a: &Notice, letters: &Shared, three_lines: f32) {
    let (title, text) = if a.title.trim().is_empty() { (&a.text, "") } else { (&a.title, a.text.trim()) };
    let high = if text.is_empty() { 0.0 } else { letters.measure(text, NOTICE_TEXT, 400, Some(NOTICE.0)).1.min(three_lines).ceil() + 2.0 };
    let area = rect(M, o.y, W, 38.0 + high);
    o.target(Id::Notice(a.id), area, 14.0, Drawing::Notice { title: title.trim().into(), text: text.into(), hour: a.hour.clone() });
    o.target(Id::Remove(a.id), rect(area.right() - 33.0, o.y + 6.0, 26.0, 26.0), 8.0, Drawing::Glyph('\u{E711}', 9.5, Tone::Gentle));
    o.y += area.h + 6.0;
}

/// Per app, in the order each appears: name, app and its notifications.
fn group_up(v: &[Notice]) -> Vec<(&str, &str, Vec<&Notice>)> {
    let mut g: Vec<(&str, &str, Vec<&Notice>)> = vec![];
    for a in v {
        match g.iter_mut().find(|g| g.1 == a.app) {
            Some(g) => g.2.push(a),
            None => g.push((&a.name, &a.app, vec![a])),
        }
    }
    g
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_shortcut_has_a_translation() {
        assert!(super::SHORTCUTS.iter().all(|a| doca_i18n::missing(a.1).is_empty()));
    }
    use super::*;
    use doca_types::*;

    fn mode() -> Mode {
        let month = Month { year: 2026, month: 12 };
        Mode { outputs: false, inputs: false, wireless: None, month, today: (month, 25), start: 0, position: 30.0 }
    }
    fn info_data(programs: usize) -> InfoData {
        let programs = (0..programs).map(|i| ProgramSound { id: i.to_string(), name: "P".into(), icon: None, level: 0.5, muted: false }).collect();
        let music = Music { title: "T".into(), artist: "A".into(), cover: None, playing: true, position: 30.0, duration: 120.0, can_go_back: false, can_advance: true };
        let outputs = ["a", "b", "c"].map(|s| Output { id: s.into(), name: s.into(), active: s == "a" }).into();
        let inputs = ["m1", "m2"].map(|s| Output { id: s.into(), name: s.into(), active: s == "m1" }).into();
        InfoData {
            no_month: false,
            controls: ControlState {
                outputs,
                inputs,
                programs,
                volume: Some(Volume { level: 0.4, muted: false }),
                mic: Some(Volume { level: 0.8, muted: false }),
                brightness: Some(0.7),
                music: Some(music),
                wifi: Some(Wifi {
                    enabled: true,
                    connecting: false,
                    network: Some("casa".into()),
                    networks: Some(vec![WifiNetwork { name: "casa".into(), profile: Some("casa".into()), signal: 4, is_connected: true, holds_on: true }]),
                }),
                bluetooth: Some(Bluetooth {
                    enabled: true,
                    devices: [("f", true), ("m", false)].map(|(id, is_audio)| Device { id: id.into(), name: id.into(), connected: false, is_audio, battery: None }).into(),
                }),
            },
            tray: (0..PER_ROW + 2).map(|i| TrayIcon { id: i.to_string(), hint: "D".into(), icon: None }).collect(),
            notices: Some(vec![]),
        }
    }
    fn notice(id: u32, app: &str, text: &str) -> Notice {
        Notice { id, app: app.into(), name: app.into(), title: "Oi".into(), text: text.into(), hour: "14:32".into() }
    }
    const NOTHING: &dyn Fn(&Ctl) -> Option<f32> = &|_| None;
    fn check(p: &Plan, maximum: f32) {
        assert!(p.height <= maximum + 0.01, "{} > {maximum}", p.height);
        assert!(p.body.h >= 0.0 && p.body.y + p.body.h <= p.height);
        for a in &p.parts_list {
            assert!(a.area.x >= M - 0.01 && a.area.right() <= WIDTH - M + 0.01, "{a:?}");
            let end = [p.height, p.body.total, p.list.total][a.zone as usize];
            assert!(a.area.y >= 0.0 && a.area.bottom() <= end + 0.01, "{a:?}");
        }
        let mut ids: Vec<_> = p.parts_list.iter().map(|p| format!("{:?}", p.id)).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), p.parts_list.len());
    }

    #[test]
    fn what_does_not_exist_vanishes() {
        let mut d = info_data(2);
        let p = controls(&d, &mode(), NOTHING, 2000.0);
        check(&p, 2000.0);
        assert!(p.chunk(&Id::Music).is_some() && p.chunk(&Id::Ctl(Ctl::Brightness)).is_some());
        assert!(p.chunk(&Id::Previous).unwrap().target.is_none());
        assert_eq!(p.body.spare() + p.list.spare(), 0.0);
        (d.controls.music, d.controls.brightness) = (None, None);
        let q = controls(&d, &mode(), NOTHING, 2000.0);
        assert!(q.chunk(&Id::Music).is_none() && q.chunk(&Id::Ctl(Ctl::Brightness)).is_none() && q.height < p.height);
        let blank = controls(&InfoData::default(), &mode(), NOTHING, 2000.0);
        check(&blank, 2000.0);
        assert_eq!(blank.parts_list.len(), 2 + 2);
    }
    #[test]
    fn wireless_listings() {
        let d = info_data(1);
        let closed = controls(&d, &mode(), NOTHING, 2000.0);
        let is_open = |which| controls(&d, &Mode { wireless: Some(which), ..mode() }, NOTHING, 2000.0);
        let (w, b) = (is_open(Wireless::Wifi), is_open(Wireless::Bluetooth));
        check(&w, 2000.0);
        check(&b, 2000.0);
        assert_eq!((w.height - closed.height, b.height - closed.height), (2.0 * 34.0 + 20.0, 3.0 * 34.0 + 20.0));
        assert!(b.chunk(&Id::Device("f".into())).unwrap().target.is_some() && b.chunk(&Id::Device("m".into())).unwrap().target.is_none(), "only the audio one connects from here");
        let without_local = InfoData { controls: ControlState { wifi: Some(Wifi { networks: None, ..d.controls.wifi.clone().unwrap() }), ..Default::default() }, ..Default::default() };
        assert!(controls(&without_local, &Mode { wireless: Some(Wireless::Wifi), ..mode() }, NOTHING, 2000.0).chunk(&Id::PermitLocal).is_some());
    }
    #[test]
    fn never_goes_past_the_monitor() {
        let mut m = mode();
        m.outputs = true;
        for maximum in [300.0, 480.0, 640.0, 800.0, 1200.0] {
            check(&controls(&info_data(12), &m, NOTHING, maximum), maximum);
        }
        let p = controls(&info_data(12), &mode(), NOTHING, 2000.0);
        assert_eq!((p.list.h, p.list.total), (5.5 * PROGRAM, 12.0 * PROGRAM));
        // Shrink the list first; only then scroll the body.
        let q = controls(&info_data(12), &mode(), NOTHING, p.height - 100.0);
        assert!(q.body.spare() < 0.01 && (q.list.h - (p.list.h - 100.0)).abs() < 0.01);
    }
    #[test]
    fn the_output_list_opens_in_place() {
        let (d, mut m) = (info_data(1), mode());
        let before = controls(&d, &m, NOTHING, 2000.0).height;
        m.outputs = true;
        let p = controls(&d, &m, NOTHING, 2000.0);
        assert_eq!(p.height - before, 3.0 * 34.0);
        assert_eq!(p.chunk(&Id::Output("b".into())).unwrap().drawing, Drawing::Output { name: "b".into(), active: Some(false), opened: false, input_window: false });
        m.inputs = true;
        let q = controls(&d, &m, NOTHING, 2000.0);
        assert_eq!(q.height - p.height, 2.0 * 34.0);
        assert_eq!(q.chunk(&Id::InputWindow("m2".into())).unwrap().drawing, Drawing::Output { name: "m2".into(), active: Some(false), opened: false, input_window: true });
        assert!(q.chunk(&Id::Ctl(Ctl::Mic)).unwrap().area.y > q.chunk(&Id::Ctl(Ctl::Volume)).unwrap().area.y);
    }
    #[test]
    fn control_round_trip() {
        let a = rect(50.0, 0.0, 200.0, 20.0);
        for fine in [true, false] {
            for v in [0.0, 0.25, 0.5, 1.0] {
                assert!((value_at(a, fine, x_of(a, fine, v)) - v).abs() < 1e-5);
            }
            assert_eq!((value_at(a, fine, -900.0), value_at(a, fine, 900.0)), (0.0, 1.0));
            assert!(x_of(a, fine, 1.0) + button(fine) <= a.right() && x_of(a, fine, 0.0) - button(fine) >= a.x);
        }
        // What is in hand beats the state.
        let p = controls(&info_data(1), &mode(), &|c| (*c == Ctl::Volume).then_some(0.9), 2000.0);
        assert!(matches!(p.chunk(&Id::Ctl(Ctl::Volume)).unwrap().drawing, Drawing::Slider { value: 0.9, .. }));
    }
    #[test]
    fn scroll() {
        let j = View { y: 0.0, h: 100.0, total: 300.0 };
        assert_eq!(j.spare(), 200.0);
        assert_eq!(j.show(0.0, 20.0, 30.0), 0.0);
        assert_eq!(j.show(0.0, 150.0, 40.0), 100.0);
        assert_eq!(j.show(200.0, 40.0, 40.0), 30.0);
        assert_eq!(j.show(0.0, 280.0, 20.0), 200.0);
        let (a, t) = j.bar(0.0).unwrap();
        let (b, _) = j.bar(200.0).unwrap();
        assert!(a == 4.0 && (b + t - 96.0).abs() < 0.01);
        assert_eq!(View { h: 100.0, total: 80.0, y: 0.0 }.bar(0.0), None);
    }
    #[test]
    fn hit_testing_respects_the_scroll() {
        let p = controls(&info_data(12), &mode(), NOTHING, 2000.0);
        let y = p.body.y + p.list.y + 23.0;
        let x = M + W - 27.0;
        assert_eq!(p.at_place(x, y, (0.0, 0.0)).unwrap().id, Id::ProgramMuted("0".into()));
        assert_eq!(p.at_place(x, y, (0.0, 3.0 * PROGRAM)).unwrap().id, Id::ProgramMuted("3".into()));
        // What is scrolled out of view doesn't respond underneath the footer.
        let footer = p.chunk(&Id::Shortcut(0)).unwrap().area;
        assert_eq!(p.at_place(footer.cx(), footer.cy(), (0.0, 0.0)).unwrap().id, Id::Shortcut(0));
        assert_eq!(p.at_place(1.0, 1.0, (0.0, 0.0)), None);
    }
    #[test]
    fn the_keyboard_walks_through_everything() {
        let p = controls(&info_data(2), &mode(), NOTHING, 2000.0);
        let mut seen = vec![];
        let mut id = p.following(None, false);
        while let Some(i) = id.filter(|i| !seen.contains(i)) {
            id = p.following(Some(&i), false);
            seen.push(i);
        }
        assert_eq!(seen.len(), p.parts_list.iter().filter(|p| p.target.is_some()).count());
        assert_eq!(p.following(Some(&seen[0]), true).as_ref(), seen.last());
        let icon = |i: u32| Id::Icon(i.to_string());
        assert_eq!(p.neighbor(&icon(0), 1.0, 0.0), Some(icon(1)));
        assert_eq!(p.neighbor(&icon(0), 0.0, 1.0), Some(icon(PER_ROW as u32)));
        assert_eq!(p.neighbor(&Id::Shortcut(0), 0.0, 1.0), None);
    }
    #[test]
    fn notices_by_app() {
        let letters = smooth_compose::Gfx::fonts().unwrap();
        let mut d = InfoData { notices: Some(vec![notice(1, "Correio", "curto"), notice(2, "Agenda", ""), notice(3, "Correio", &"longo ".repeat(200))]), ..Default::default() };
        let p = notices(&d, &mode(), &letters, 2000.0);
        check(&p, 2000.0);
        let order: Vec<_> = p.parts_list.iter().filter_map(|p| if let Id::Notice(i) = p.id { Some(i) } else { None }).collect();
        assert_eq!(order, [1, 3, 2]);
        let h = |i| p.chunk(&Id::Notice(i)).unwrap().area.h;
        assert!(h(2) < h(1) && h(1) < h(3) && h(3) < 100.0);
        // The X sits on top of the card.
        let x = p.chunk(&Id::Remove(1)).unwrap();
        assert_eq!(p.at_place(x.area.cx(), x.area.cy() + p.shifts(Zone::List, (0.0, 0.0)), (0.0, 0.0)).unwrap().id, Id::Remove(1));
        d.notices = Some((0..40).map(|i| notice(i, "Correio", "x")).collect());
        let filled = notices(&d, &mode(), &letters, 700.0);
        check(&filled, 700.0);
        assert!(filled.list.spare() > 0.0 && filled.body.spare() < 0.01);
        d.notices = Some(vec![]);
        assert!(notices(&d, &mode(), &letters, 700.0).chunk(&Id::Permit).is_none());
        d.notices = None;
        assert!(notices(&d, &mode(), &letters, 700.0).chunk(&Id::Permit).is_some());
    }
    #[test]
    fn the_month_leaves_no_hole() {
        let letters = smooth_compose::Gfx::fonts().unwrap();
        let mut d = info_data(0);
        d.notices = Some(vec![]);
        let with = notices(&d, &mode(), &letters, 2000.0);
        d.no_month = true;
        let without = notices(&d, &mode(), &letters, 2000.0);
        assert!(without.chunk(&Id::Days).is_none() && without.height < with.height - 200.0);
    }
    #[test]
    fn music_clock() {
        assert_eq!([0.0, 61.9, 3725.0].map(clock), ["0:00", "1:01", "1:02:05"]);
    }
    #[test]
    fn a_colorful_cover_tints_the_music_card() {
        let mut d = info_data(1);
        assert_eq!(controls(&d, &mode(), NOTHING, 2000.0).chunk(&Id::CardView(1)).unwrap().drawing, Drawing::CardView);
        d.controls.music.as_mut().unwrap().cover = Some(Arc::new(Image { width: 10, height: 10, bgra: [40, 200, 30, 255].repeat(100) }));
        assert!(matches!(controls(&d, &mode(), NOTHING, 2000.0).chunk(&Id::CardView(1)).unwrap().drawing, Drawing::ColorCard(_)));
    }
}
