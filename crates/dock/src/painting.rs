//! What is drawn inside the islands. Measurements in logical pixels.
use doca_i18n::{t, tf};
use doca_types::{App, Battery, Desktops, Drive, Image, Mark, Music, Network, Progress, Script, Status, Timer, Usage, Volume, Who};
use doca_widgets::Duties;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};

pub const STATUS_HEIGHT: f32 = 48.0;
const GAP: f32 = 6.0;
const GRIP: f32 = 14.0;
/// How far the grip dots go, which don't slide with the rest.
pub const TO_THE_GRIP: f32 = GAP + GRIP;
const BUTTON: f32 = 36.0;
/// From the volume track to the ends of its place.
const TIP: f32 = 12.0;
const HOUR: (f32, u16) = (14.0, 600);
const DATE: (f32, u16) = (11.5, 400);
const LEFT_OVER: (f32, u16) = (13.0, 600);

/// From here down the battery always shows.
const LOW: f32 = 0.2;

/// What the right island shows.
#[derive(Clone, Copy)]
pub struct Corner<'a> {
    pub s: &'a Status,
    pub music: Option<&'a Music>,
    pub timer: Option<&'a Timer>,
    /// The volume is open to be dragged.
    pub level: bool,
    /// There is a new version of Doca.
    pub new_one: bool,
    /// What a widget shows in place of the bar.
    pub left: Duties,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// The grip dots used to move the bar.
    Grip,
    Cover,
    PlayIt,
    NextOne,
    Timer,
    /// Only shows when there is a new version.
    NewOne,
    /// Only with more than one.
    Desktops,
    /// Only with a flash drive or an external disk.
    Drives,
    /// Only with some program using one.
    Mic,
    Camera,
    Usage,
    /// Only with more than one installed.
    Keyboard,
    Network,
    Sound,
    /// Where the volume is dragged; while open, takes the place of what comes after the sound.
    Level,
    Battery,
    Clock,
    /// The button that shows the desktop.
    TableTop,
}

/// Each part of the right island with its place, and the island width.
/// `upright`: the parts go one below the other, and the time is the only text that fits.
pub fn pieces(Corner { s, music, timer, level, new_one, left }: Corner, letters: &Shared, upright: bool, grips: bool) -> (Vec<(Piece, Rect)>, f32) {
    let music = music.is_some() && !left.music;
    // Fixed width: with each second's own width, the island would jitter.
    let left_over = timer.map_or(0.0, |t| {
        let model = match t.total {
            36000.. => "00:00:00",
            3600.. => "0:00:00",
            _ => "00:00",
        };
        letters.measure(model, LEFT_OVER.0, LEFT_OVER.1, None).0.ceil() + 38.0
    });
    let clock = letters.measure(&s.hour, HOUR.0, HOUR.1, None).0.max(letters.measure(&s.date, DATE.0, DATE.1, None).0).ceil() + 20.0;
    let (left_over, clock) = if upright { (44.0, 42.0) } else { (left_over, if left.clock { BUTTON } else { clock }) };
    // Nobody should run out of battery because a window covers the widget.
    let low = s.battery.is_some_and(|b| b.charge <= LOW && !b.charging);
    let mut x = GAP;
    let mut v = vec![];
    let all_of = [
        (Piece::Grip, grips, GRIP),
        (Piece::Cover, music, BUTTON),
        (Piece::PlayIt, music, BUTTON - 4.0),
        (Piece::NextOne, music, BUTTON - 4.0),
        (Piece::Timer, timer.is_some(), left_over),
        (Piece::NewOne, new_one, BUTTON),
        (Piece::Desktops, s.desktops.is_some(), s.desktops.as_ref().map_or(0.0, |d| dots_length(d.names.len()) + 16.0)),
        (Piece::Drives, !s.drives.is_empty(), BUTTON - 4.0),
        (Piece::Mic, s.mic.is_some(), BUTTON - 4.0),
        (Piece::Camera, !s.camera.is_empty(), BUTTON - 4.0),
        (Piece::Usage, !left.usage, BUTTON),
        (Piece::Keyboard, s.keyboard.is_some(), BUTTON - 2.0),
        (Piece::Network, true, BUTTON),
        (Piece::Sound, s.volume.is_some(), BUTTON),
        (Piece::Battery, s.battery.is_some() && (!left.battery || low), if upright { 30.0 } else { BUTTON + 6.0 }),
        (Piece::Clock, true, clock),
        (Piece::TableTop, true, BUTTON),
    ];
    for (p, has, w) in all_of {
        if has {
            v.push((p, rect(x, GAP, w, STATUS_HEIGHT - 2.0 * GAP)));
            x += w;
        }
    }
    if let Some(i) = v.iter().position(|p| level && p.0 == Piece::Sound) {
        v.truncate(i + 1);
        let r = v[i].1;
        v.push((Piece::Level, rect(r.right(), r.y, x - r.right(), r.h)));
    }
    (v, x + GAP)
}

/// The volume, from 0 to 1, with the hand at `x` inside part `a`. Upright, loudest is at the top.
pub fn level_at(x: f32, a: Rect, upright: bool) -> f32 {
    let t = ((x - a.x - TIP) / (a.w - 2.0 * TIP)).clamp(0.0, 1.0);
    if upright {
        1.0 - t
    } else {
        t
    }
}

/// What is left at each end with only the time showing: `bare` when held on the icons, or without the grip dots.
pub fn clock_margin(bare: bool) -> f32 {
    if bare {
        GAP
    } else {
        TO_THE_GRIP
    }
}
/// Of the `pieces`, only the grip dots and the time, with the time in the middle of the island's new width.
pub fn hour_only(pieces: Vec<(Piece, Rect)>, bare: bool) -> (Vec<(Piece, Rect)>, f32) {
    let at_tip = |p| if p == Piece::Clock { clock_margin(bare) } else { GAP };
    let v: Vec<_> = pieces.into_iter().filter(|p| p.0 == Piece::Clock || p.0 == Piece::Grip && !bare).map(|(p, r)| (p, rect(at_tip(p), r.y, r.w, r.h))).collect();
    let w = v.last().map_or(0.0, |p| p.1.right()) + clock_margin(bare);
    (v, w)
}

pub fn drive_name(d: &Drive) -> String {
    format!("{} ({}:)", d.name, d.letter)
}

pub fn desktop_name(d: &Desktops, i: usize) -> String {
    d.names.get(i).filter(|n| !n.trim().is_empty()).cloned().unwrap_or_else(|| tf("Área de trabalho {}", &[&(i + 1)]))
}

/// The dot of a desktop, the longer one of the desktop in view, and between them.
const DOTS: (f32, f32, f32) = (6.0, 15.0, 5.0);
/// How many fit; the one in view is always among them.
const MOST_DOTS: usize = 6;

fn dots_length(n: usize) -> f32 {
    let others = n.clamp(1, MOST_DOTS) as f32 - 1.0;
    DOTS.1 + others * (DOTS.0 + DOTS.2)
}

fn desktops(q: &mut Painter, d: &Desktops, a: Rect, upright: bool, p: &Palette) {
    let n = d.names.len().min(MOST_DOTS);
    let current = d.current.min(n - 1);
    let mut along = -dots_length(n) / 2.0;
    for i in 0..n {
        let w = if i == current { DOTS.1 } else { DOTS.0 };
        let r = if upright { rect(a.cx() - DOTS.0 / 2.0, a.cy() + along, DOTS.0, w) } else { rect(a.cx() + along, a.cy() - DOTS.0 / 2.0, w, DOTS.0) };
        q.fill(r, DOTS.0 / 2.0, p.text.alpha(if i == current { 1.0 } else { 0.4 }));
        along += w + DOTS.2;
    }
}

pub fn hint(p: Piece, Corner { s, music, timer, left, .. }: Corner) -> Option<String> {
    let hundred = |v: f32| (v * 100.0).round() as i32;
    let names = |v: &[Who]| v.iter().map(|q| q.name.as_str()).collect::<Vec<_>>().join(", ");
    match p {
        Piece::Grip => None,
        Piece::Cover => music.map(|m| if m.artist.is_empty() { m.title.clone() } else { tf("{}, de {}", &[&m.title, &m.artist]) }),
        Piece::PlayIt => music.map(|m| if m.playing { t("Pausar") } else { t("Tocar") }.into()),
        Piece::NextOne => Some(t("Próxima").into()),
        Piece::Timer => timer.map(|c| {
            match c {
                Timer { ended: true, .. } => t("Acabou. Clique para tirar"),
                Timer { paused: true, .. } => t("Continuar o timer"),
                Timer { rest_time: true, .. } => t("Descanso. Clique para pausar"),
                _ => t("Pausar o timer"),
            }
            .into()
        }),
        Piece::NewOne => Some(t("Há uma versão nova da Doca").into()),
        Piece::Desktops => s.desktops.as_ref().map(|d| desktop_name(d, d.current)),
        Piece::Drives => Some(s.drives.iter().map(drive_name).collect::<Vec<_>>().join(", ")),
        Piece::Mic => s.mic.as_ref().map(|m| tf(if m.muted { "Microfone calado: {}. Clique para devolver" } else { "Microfone em uso: {}. Clique para calar" }, &[&names(&m.who)])),
        Piece::Camera => Some(tf("Câmera em uso: {}", &[&names(&s.camera)])),
        Piece::Keyboard => script(s).map(|e| e.name.clone()),
        Piece::TableTop => Some(t("Área de trabalho").into()),
        Piece::Usage => Some(tf("Processador {}%, memória {}%", &[&hundred(s.usage.processor), &hundred(s.usage.memory)])),
        Piece::Network => Some(match s.network {
            Network::Absent => t("Sem conexão").into(),
            Network::Cable => t("Rede cabeada").into(),
            Network::Wifi(n) => tf("Wi-Fi, sinal {} de 4", &[&n.min(4)]),
        }),
        Piece::Sound | Piece::Level => s.volume.map(|v| if v.muted { t("Sem som").into() } else { tf("Volume {}%", &[&hundred(v.level)]) }),
        Piece::Battery => s.battery.map(|b| tf(if b.charging { "Bateria {}%, carregando" } else { "Bateria {}%" }, &[&hundred(b.charge)])),
        Piece::Clock if left.clock => Some(t("Notificações").into()),
        Piece::Clock => Some(format!("{}, {}", s.hour, s.date)),
    }
}

pub fn status(q: &mut Painter, Corner { s, music, timer, left, .. }: Corner, pieces: &[(Piece, Rect)], upright: bool, p: &Palette, cover_color: Option<Color>) {
    if let (Some(color), Some((_, a)), Some((_, b))) = (cover_color, pieces.iter().find(|p| p.0 == Piece::Cover), pieces.iter().find(|p| p.0 == Piece::NextOne)) {
        let strip = rect(a.x, a.y, b.right() - a.x, b.bottom() - a.y);
        let (left_px, dir, border) = if p.dark { (0.30, 0.08, 0.22) } else { (0.24, 0.06, 0.20) };
        q.fill_gradient(strip, 11.0, &[(0.0, color.alpha(left_px)), (1.0, color.alpha(dir))], true);
        q.stroke(strip, 11.0, 1.0, color.alpha(border));
    }
    for (piece, a) in pieces {
        match piece {
            Piece::Grip => grip(q, *a, upright, p),
            Piece::Cover => {
                let c = rect(a.cx() - 14.0, a.cy() - 14.0, 28.0, 28.0);
                match music.and_then(|m| bitmap(m.cover.as_deref()?)) {
                    Some(b) => {
                        q.image(&b, c, 7.0, 1.0);
                        q.stroke(c, 7.0, 1.0, if p.dark { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.10) });
                    }
                    None => {
                        q.fill(c, 7.0, p.text.alpha(0.14));
                        q.icon('\u{E8D6}', c, 14.0, p.text);
                    }
                }
            }
            Piece::PlayIt => q.icon(if music.is_some_and(|m| m.playing) { '\u{E769}' } else { '\u{E768}' }, *a, 14.0, p.text),
            Piece::NextOne => q.icon('\u{E893}', *a, 14.0, p.text.alpha(if music.is_some_and(|m| m.can_advance) { 1.0 } else { 0.35 })),
            Piece::Timer => {
                let Some(t) = timer else { continue };
                let color = match t {
                    Timer { ended: true, .. } => p.bad,
                    Timer { rest_time: true, .. } => p.good,
                    _ => p.text,
                };
                let color = if t.paused { color.alpha(0.5) } else { color };
                let missing = if t.ended { 1.0 } else { t.left_over as f32 / t.total.max(1) as f32 };
                if upright {
                    q.ring(a.cx(), a.y + 14.0, 7.4, 2.2, missing, color, p.text.alpha(0.18));
                    q.text(
                        &doca_types::format_time(t.left_over),
                        rect(a.x - 4.0, a.y + 25.0, a.w + 8.0, 16.0),
                        TextStyle { size: 10.0, weight: LEFT_OVER.1, align: Align::Center, color, wrap: false },
                    );
                    continue;
                }
                q.ring(a.x + 16.0, a.cy(), 7.4, 2.2, missing, color, p.text.alpha(0.18));
                q.text(&doca_types::format_time(t.left_over), rect(a.x + 29.0, a.y, a.w - 31.0, a.h), TextStyle { size: LEFT_OVER.0, weight: LEFT_OVER.1, align: Align::Left, color, wrap: false });
            }
            Piece::NewOne => q.icon('\u{E896}', *a, 15.0, p.accent),
            Piece::Desktops => _ = s.desktops.as_ref().map(|d| desktops(q, d, *a, upright, p)),
            Piece::Drives => q.icon('\u{E88E}', *a, 15.5, p.text),
            Piece::TableTop => table_top(q, *a, p),
            Piece::Mic => {
                let muted = s.mic.as_ref().is_some_and(|m| m.muted);
                in_use(q, if muted { '\u{EC54}' } else { '\u{E720}' }, *a, if muted { p.soft(0.6) } else { p.text }, (!muted).then_some(rgb(0xff9f0a)));
            }
            Piece::Camera => in_use(q, '\u{E722}', *a, p.text, Some(rgb(0x34c759))),
            Piece::Keyboard => {
                let Some(e) = script(s) else { continue };
                let c = a.center(25.0, 19.0);
                q.stroke(c, 5.0, 1.3, p.soft(0.5));
                q.text(&e.abbreviation, c, TextStyle { size: 11.0, weight: 600, align: Align::Center, color: p.text, wrap: false });
            }
            Piece::Usage => usage(q, s.usage, *a, p),
            Piece::Network => network(q, s.network, *a, p),
            Piece::Sound => sound(q, s.volume.unwrap_or(Volume { level: 0.0, muted: true }), *a, p),
            Piece::Level => {
                let v = s.volume.unwrap_or(Volume { level: 0.0, muted: true });
                let t = if upright { a.center(5.0, a.h - 2.0 * TIP) } else { a.center(a.w - 2.0 * TIP, 5.0) };
                let n = v.level.clamp(0.0, 1.0);
                let (filled, x, y) = if upright { (rect(t.x, t.bottom() - t.h * n, t.w, t.h * n), t.cx(), t.bottom() - t.h * n) } else { (rect(t.x, t.y, t.w * n, t.h), t.x + t.w * n, t.cy()) };
                q.fill(t, 2.5, p.text.alpha(0.18));
                q.fill(filled, 2.5, if v.muted { p.text.alpha(0.4) } else { p.accent });
                q.circle(x, y, 7.5, Color::BLACK.alpha(0.18));
                q.circle(x, y, 6.5, p.knob());
            }
            Piece::Battery => {
                if let Some(b) = s.battery {
                    battery(q, b, *a, p)
                }
            }
            // Still the way to the notifications.
            Piece::Clock if left.clock => q.icon('\u{EA8F}', *a, 15.5, p.text),
            Piece::Clock => {
                let (hour, date, y) = if upright { (12.5, 9.5, 4.0) } else { (HOUR.0, DATE.0, 1.0) };
                let row = |y, h| rect(a.x - 4.0, a.y + y, a.w + 8.0, h);
                // "10:32 PM" doesn't fit upright at normal size.
                let hour = hour * (40.0 / q.measure(&s.hour, hour, HOUR.1)).min(1.0).max(if upright { 0.0 } else { 1.0 });
                q.text(&s.hour, row(y, 18.0), TextStyle { size: hour, weight: HOUR.1, align: Align::Center, color: p.text, wrap: false });
                q.text(&if upright { day_and_month(&s.date) } else { s.date.clone() }, row(y + 17.0, 16.0), TextStyle { size: date, weight: DATE.1, align: Align::Center, color: p.dim, wrap: false });
            }
        }
    }
}

/// The keyboard in use.
fn script(s: &Status) -> Option<&Script> {
    s.keyboard.as_ref().and_then(|t| t.everything.get(t.current))
}

/// An icon with the little light saying someone is using it.
fn in_use(q: &Painter, glyph: char, a: Rect, color: Color, light_value: Option<Color>) {
    q.icon(glyph, a, 15.5, color);
    if let Some(l) = light_value {
        q.circle(a.cx() + 8.0, a.cy() - 7.5, 2.9, l);
    }
}

/// The six grip dots in the middle of `a`; upright, lying flat.
pub fn grip(q: &Painter, a: Rect, upright: bool, p: &Palette) {
    for i in 0..6 {
        let (x, y) = ((i % 2) as f32 * 5.0 - 2.5, (i / 2) as f32 * 6.0 - 6.0);
        let (x, y) = if upright { (y, x) } else { (x, y) };
        q.circle(a.cx() + x, a.cy() + y, 1.25, p.soft(0.45));
    }
}

/// From "sex., 25 de dez." it keeps "25 dez": what fits in the upright bar.
fn day_and_month(date: &str) -> String {
    let words: Vec<&str> = date.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty() && *p != "de").collect();
    let Some(day) = words.iter().position(|p| p.starts_with(|c: char| c.is_ascii_digit())) else { return date.into() };
    // In English the month comes first; in Japanese and Chinese, attached to the day.
    let de = if day + 1 == words.len() && words[day].chars().all(|c| c.is_ascii_digit()) { day.saturating_sub(1) } else { day };
    words[de..].iter().take(if words[day].ends_with('日') { 1 } else { 2 }).copied().collect::<Vec<_>>().join(" ")
}

/// An empty screen with its bar.
fn table_top(q: &Painter, a: Rect, p: &Palette) {
    let c = rect(a.cx() - 9.0, a.cy() - 7.0, 18.0, 14.0);
    q.stroke(c, 3.6, 1.5, p.text);
    q.fill(rect(c.x + 4.5, c.bottom() - 4.4, 9.0, 1.7), 0.85, p.text);
}

/// The outer ring is the processor, the inner one the memory.
fn usage(q: &Painter, u: Usage, a: Rect, p: &Palette) {
    for (radius, v, color) in [(9.3, u.processor, p.text), (5.4, u.memory, p.soft(0.62))] {
        q.ring(a.cx(), a.cy(), radius, 2.2, v, color, p.text.alpha(0.18));
    }
}

fn network(q: &Painter, r: Network, a: Rect, p: &Palette) {
    match r {
        Network::Cable => q.icon('\u{E839}', a, 17.0, p.text),
        _ => {
            let bars = if let Network::Wifi(n) = r { n.min(4) } else { 0 };
            let (x, y) = (a.cx(), a.cy() + 5.8);
            let color = |n: u8| if bars >= n { p.text } else { p.text.alpha(0.28) };
            q.circle(x, y - 0.6, 1.7, color(1));
            for (n, radius) in [(2, 5.0), (3, 9.0), (4, 13.0)] {
                q.arc(x, y, radius, 1.7, -0.115, 0.115, color(n));
            }
            if r == Network::Absent {
                q.circle(x + 6.5, y - 1.5, 4.6, p.bad);
                q.fill(rect(x + 4.2, y - 2.2, 4.6, 1.4), 0.7, Color::WHITE);
            }
        }
    }
}

/// The cone is made of one-pixel columns: the top and bottom edges come out smoothed.
fn sound(q: &Painter, v: Volume, a: Rect, p: &Palette) {
    let px = 1.0 / q.scale;
    let grid = |v: f32| (v * q.scale).round() * px;
    let (x, y) = (grid(a.cx() - 9.0), a.cy());
    let (box_rect, cone) = (4.0, 5.5);
    q.fill(rect(x, y - 2.7, box_rect + 1.0, 5.4), 1.2, p.text);
    let n = (cone * q.scale) as i32;
    for i in 0..n {
        let h = 2.7 + 3.8 * (i as f32 + 0.5) / n as f32;
        // The last two columns round the mouth.
        let h = h - (i + 2 - n).max(0) as f32 * 0.5;
        q.fill(rect(grid(x + box_rect) + i as f32 * px, y - h, px, 2.0 * h), 0.0, p.text);
    }
    let source = x + box_rect + 2.5;
    if v.muted {
        q.icon('\u{E711}', rect(x + 11.5, y - 5.0, 10.0, 10.0), 9.5, p.text);
        return;
    }
    for (radius, de) in [(6.0, 0.005), (9.3, 0.34), (12.6, 0.67)] {
        let color = if v.level >= de { p.text } else { p.text.alpha(0.28) };
        q.arc(source, y, radius, 1.6, 0.25 - 0.12, 0.25 + 0.12, color);
    }
}

fn battery(q: &Painter, b: Battery, a: Rect, p: &Palette) {
    let c = rect(a.cx() - 14.0, a.cy() - 6.5, 25.0, 13.0);
    q.stroke(c, 4.2, 1.3, p.soft(0.5));
    q.fill(rect(c.right() + 1.2, c.cy() - 2.2, 1.9, 4.4), 0.95, p.soft(0.5));
    let color = match b {
        Battery { charging: true, .. } => p.good,
        Battery { charge, .. } if charge <= 0.2 => p.bad,
        _ => p.text,
    };
    let d = c.inset(2.4, 2.4);
    q.fill(rect(d.x, d.y, (d.w * b.charge.clamp(0.0, 1.0)).max(2.0), d.h), 2.0, color);
    if b.charging {
        // An outline in the glass color separates the bolt from the fill.
        radius(q, c.cx(), c.cy(), 1.3, p.solid);
        radius(q, c.cx(), c.cy(), 0.0, p.text);
    }
}

/// The battery bolt, in one-pixel lines like the sound cone. `more` thickens both sides.
fn radius(q: &Painter, x: f32, y: f32, more: f32, color: Color) {
    let px = 1.0 / q.scale;
    let y = (y * q.scale).round() * px;
    let straight = |de: (f32, f32), until: (f32, f32), t: f32| de.0 + (until.0 - de.0) * (t - de.1) / (until.1 - de.1);
    let n = (6.5 * q.scale) as i32;
    for i in -n..n {
        let t = (i as f32 + 0.5) * px;
        let left_px = if t < 1.0 { straight((1.2, -6.5), (-3.6, 1.0), t) } else { straight((-0.5, 1.0), (-1.2, 6.5), t) };
        let dir = if t < -1.0 { straight((1.2, -6.5), (0.5, -1.0), t) } else { straight((3.6, -1.0), (-1.2, 6.5), t) };
        q.fill(rect(x + left_px - more, y + i as f32 * px, dir - left_px + 2.0 * more, px), 0.0, color);
    }
}

/// Over the icon, in the top corner, the count or the badge; at the bottom, the progress.
pub fn mark(q: &mut Painter, m: &Mark, p: &Palette) {
    let l = q.size.0;
    let side = l * 0.36;
    if let Some(n) = m.countdown {
        let text = if n > 99 { "99+".into() } else { n.to_string() };
        let size = side * 0.66;
        let w = (q.measure(&text, size, 700) + side * 0.5).max(side);
        let a = rect(l - w, 0.0, w, side);
        q.fill(a, side / 2.0, rgb(0xf0383f));
        q.text(&text, a, TextStyle { size, weight: 700, align: Align::Center, color: Color::WHITE, wrap: false });
    } else if let Some(b) = m.badge.as_deref().and_then(bitmap) {
        q.image_fit(&b, rect(l - side, 0.0, side, side), 1.0);
    }
    let Some(progress) = m.progress else { return };
    let (v, color) = match progress {
        // Without how much is left, the full bar only says something is going on.
        Progress::Lacking => (1.0, Color::WHITE.alpha(0.7)),
        Progress::Normal(v) => (v, p.good),
        Progress::Paused(v) => (v, rgb(0xffc531)),
        Progress::Fault(v) => (v, p.bad),
    };
    let a = rect(l * 0.12, l * 0.80, l * 0.76, l * 0.10);
    q.fill(a.inset(-l * 0.02, -l * 0.02), a.h, Color::BLACK.alpha(0.62));
    q.fill(rect(a.x, a.y, (a.w * v.clamp(0.0, 1.0)).max(a.h), a.h), a.h / 2.0, color);
}

pub fn launcher(q: &mut Painter, is_dark: bool) {
    let l = q.size.0;
    let a = plate(l);
    let background = if is_dark { [rgb(0x747a8a), rgb(0x3c404c)] } else { [rgb(0xffffff), rgb(0xd9dde6)] };
    q.fill_gradient(a, corner(a), &[(0.0, background[0]), (1.0, background[1])], false);
    q.stroke(a, corner(a), l / 48.0 * 0.8, if is_dark { Color::WHITE.alpha(0.20) } else { Color::BLACK.alpha(0.10) });
    let palette_colors = [0xff5f57, 0xffa02e, 0xffd23f, 0x35c759, 0x2fc4b8, 0x32a5ff, 0x5b6cff, 0xb45cf0, 0xff5c9e];
    let (side, spacing) = (a.w * 0.19, a.w * 0.085);
    let i0 = (a.w - 3.0 * side - 2.0 * spacing) / 2.0;
    for (i, c) in palette_colors.into_iter().enumerate() {
        let r = rect(a.x + i0 + (i % 3) as f32 * (side + spacing), a.y + i0 + (i / 3) as f32 * (side + spacing), side, side);
        q.fill_gradient(r, side * 0.3, &[(0.0, rgb(c).mix(Color::WHITE, 0.18)), (1.0, rgb(c))], false);
    }
}

/// A drawn icon takes a bit less than the frame, like the Windows ones.
fn plate(l: f32) -> Rect {
    rect(0.0, 0.0, l, l).inset(l * 0.045, l * 0.045)
}
fn corner(a: Rect) -> f32 {
    a.w * 0.235
}

pub fn bitmap(i: &Image) -> Option<std::rc::Rc<Bitmap>> {
    let correct = i.width > 0 && i.height > 0 && i.bgra.len() as u64 == i.width as u64 * i.height as u64 * 4;
    correct.then(|| Bitmap::new(i.width, i.height, i.bgra.clone()))
}

/// If almost everything visible in the image is white, it vanishes on light glass.
pub fn almost_white(i: &Image) -> bool {
    let (mut seen, mut blanks) = (0u32, 0u32);
    for p in i.bgra.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        seen += 1;
        // Premultiplied: the white of a soft edge is worth its alpha.
        blanks += (p[..3].iter().all(|c| *c as u32 * 100 >= p[3] as u32 * 88)) as u32;
    }
    seen > 0 && blanks * 100 >= seen * 88
}

pub fn icon(q: &mut Painter, app: &App, image: Option<&Image>, is_dark: bool) {
    if let Some(b) = image.and_then(bitmap) {
        if !is_dark && image.is_some_and(almost_white) {
            let a = plate(q.size.0);
            q.fill_gradient(a, corner(a), &[(0.0, rgb(0xa3abba)), (1.0, rgb(0x7d8696))], false);
            return q.image_fit(&b, a.inset(a.w * 0.13, a.w * 0.13), 1.0);
        }
        return q.image_fit(&b, q.area(), 1.0);
    }
    let a = plate(q.size.0);
    // The name picks the color, so it is the same every day.
    let h = app.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color = Color::from_hsl(h as f32, 0.62, 0.52);
    q.fill_gradient(a, corner(a), &[(0.0, color.mix(Color::WHITE, 0.22)), (1.0, color.mix(Color::BLACK, 0.14))], false);
    let letter: String = app.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    q.text(&letter, a, TextStyle { size: a.w * 0.52, weight: 600, align: Align::Center, color: Color::WHITE, wrap: false });
}

#[cfg(test)]
mod tests {
    use super::*;
    use doca_types::{Keyboard, Mic};
    #[test]
    fn a_broken_image_becomes_the_initial() {
        assert!(bitmap(&Image { width: 2, height: 2, bgra: vec![0; 15] }).is_none());
        assert!(bitmap(&Image { width: 0, height: 0, bgra: vec![] }).is_none());
        assert!(bitmap(&Image { width: 2, height: 2, bgra: vec![0; 16] }).is_some());
    }
    #[test]
    fn short_date() {
        assert_eq!(["sex., 25 de dez.", "Fri, Dec 25", "12月25日 金", "12월 25일 금", "hoje"].map(day_and_month), ["25 dez", "Dec 25", "12月25日", "12월 25일", "hoje"]);
    }
    #[test]
    fn parts_vanish_without_a_device() {
        let letters = smooth_compose::Gfx::fonts().unwrap();
        let mut s = Status { hour: "14:32".into(), ..Default::default() };
        fn so(s: &Status) -> Corner<'_> {
            Corner { s, music: None, timer: None, level: false, new_one: false, left: Duties::default() }
        }
        assert_eq!(pieces(so(&s), &letters, false, true).0.iter().map(|p| p.0).collect::<Vec<_>>(), [Piece::Grip, Piece::Usage, Piece::Network, Piece::Clock, Piece::TableTop]);
        s.volume = Some(Volume { level: 0.5, muted: false });
        s.battery = Some(Battery { charge: 0.5, charging: false });
        let music = Music { title: "a".into(), artist: String::new(), cover: None, playing: true, position: 0.0, duration: 0.0, can_go_back: false, can_advance: false };
        let timer = Timer { left_over: 9, total: 60, paused: false, ended: false, rest_time: false };
        let (v, w) = pieces(Corner { music: Some(&music), timer: Some(&timer), ..so(&s) }, &letters, false, true);
        assert_eq!(v.len(), 11);
        assert_eq!(pieces(Corner { new_one: true, ..so(&s) }, &letters, false, true).0[1].0, Piece::NewOne);
        assert!(v.windows(2).all(|p| p[0].1.right() == p[1].1.x) && v[10].1.right() < w);
        assert_eq!(hint(Piece::Sound, so(&s)).as_deref(), Some("Volume 50%"));
        // Open, the volume doesn't change the width or move the sound from its place.
        let (is_open, wn) = pieces(Corner { music: Some(&music), timer: Some(&timer), level: true, ..so(&s) }, &letters, false, true);
        let (sound, level) = (is_open[is_open.len() - 2], is_open[is_open.len() - 1]);
        assert!(wn == w && v.contains(&sound) && level.0 == Piece::Level && level.1.right() == v[10].1.right());
        let a = level.1;
        assert_eq!([a.x, a.cx(), a.right()].map(|x| (level_at(x, a, false) * 100.0).round()), [0.0, 50.0, 100.0]);
        assert_eq!(level_at(a.x, a, true), 1.0);
        // Stuck to the icons, only the time, in the middle.
        for held_one in [false, true] {
            let (h, w) = hour_only(v.clone(), held_one);
            assert_eq!((h.len(), h.last().unwrap().1.cx()), (if held_one { 1 } else { 2 }, w / 2.0));
        }
        // Without the dots everything moves up, and nothing else changes.
        let (dotless, bare) = pieces(so(&s), &letters, false, false);
        let (dotted, wide) = pieces(so(&s), &letters, false, true);
        assert_eq!((dotless.len() + 1, dotless[0].0, dotless[0].1.x, wide - bare), (dotted.len(), dotted[1].0, dotted[0].1.x, GRIP));
        let zoom = || vec![Who { id: "zoom".into(), name: "Zoom".into() }];
        s.camera = zoom();
        s.mic = Some(Mic { who: zoom(), muted: false });
        s.keyboard = Some(Keyboard { current: 1, everything: ["PT", "EN"].map(|x| Script { id: 0, abbreviation: x.into(), name: x.to_lowercase() }).into() });
        assert_eq!(pieces(so(&s), &letters, false, true).0[1..5].iter().map(|p| p.0).collect::<Vec<_>>(), [Piece::Mic, Piece::Camera, Piece::Usage, Piece::Keyboard]);
        assert_eq!([Piece::Mic, Piece::Keyboard].map(|p| hint(p, so(&s)).unwrap()), ["Microfone em uso: Zoom. Clique para calar", "en"]);
        s.usage = Usage { processor: 0.12, memory: 0.6 };
        assert_eq!(hint(Piece::Usage, so(&s)).as_deref(), Some("Processador 12%, memória 60%"));
    }
    #[test]
    fn what_a_widget_shows_leaves_the_bar() {
        let letters = smooth_compose::Gfx::fonts().unwrap();
        let music = Music { title: "a".into(), artist: String::new(), cover: None, playing: true, position: 0.0, duration: 0.0, can_go_back: false, can_advance: false };
        let all = Duties { clock: true, calendar: true, music: true, battery: true, usage: true };
        let shown = |charge, charging| {
            let s = Status { hour: "14:32".into(), battery: Some(Battery { charge, charging }), ..Default::default() };
            let c = Corner { s: &s, music: Some(&music), timer: None, level: false, new_one: false, left: all };
            assert_eq!(hint(Piece::Clock, c).as_deref(), Some("Notificações"));
            pieces(c, &letters, false, true).0.iter().map(|p| p.0).collect::<Vec<_>>()
        };
        assert_eq!(shown(0.8, false), [Piece::Grip, Piece::Network, Piece::Clock, Piece::TableTop]);
        assert!(shown(0.19, false).contains(&Piece::Battery));
        assert!(!shown(0.19, true).contains(&Piece::Battery));
    }
    #[test]
    fn only_a_white_figure_gets_a_plate() {
        let does = |px: &[[u8; 4]]| almost_white(&Image { width: px.len() as u32, height: 1, bgra: px.concat() });
        assert!(does(&[[255; 4], [180; 4], [0; 4], [250, 250, 250, 255]]));
        assert!(!does(&[[255; 4], [200, 60, 20, 255]]));
        assert!(!does(&[[0; 4]]));
    }
}
