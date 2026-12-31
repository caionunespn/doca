//! What a store item can say. Only data: whatever isn't here, an item can't ask for.
use crate::{Corners, Pane, Theme, Zoom};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemInfo {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub author: String,
    pub description: String,
    pub license: License,
    /// The oldest Doca that understands it, like "0.15.0".
    #[serde(rename = "min_doca")]
    pub minimum: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum License {
    #[serde(rename = "CC0-1.0")]
    Cc0,
    #[serde(rename = "CC-BY-4.0")]
    CcBy,
    #[serde(rename = "MIT")]
    Mit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    #[serde(rename = "theme")]
    Theme(Box<ThemeSpec>),
    #[serde(rename = "widget")]
    Widget(Box<WidgetSpec>),
}

/// There is no text color: Doca works it out, so no theme is unreadable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSpec {
    #[serde(rename = "mode", with = "ModeName")]
    pub theme: Theme,
    #[serde(rename = "glass", with = "GlassName")]
    pub pane: Pane,
    #[serde(with = "CornersName")]
    pub corners: Corners,
    #[serde(with = "ZoomName")]
    pub zoom: Zoom,
    /// In percent, up to 90.
    #[serde(rename = "magnify")]
    pub magnifier: u8,
    /// `#rrggbb`, like the ones in `tint`.
    pub accent: String,
    #[serde(default)]
    pub tint: Vec<String>,
    /// In percent, up to 60.
    #[serde(default)]
    pub tint_strength: u8,
    #[serde(default)]
    pub font: ThemeFont,
    #[serde(default)]
    pub texture: Texture,
    /// The name of one of the item's pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// From the program, "explorer.exe" or a Store app's id, to one of the item's pictures.
    #[serde(default)]
    pub icons: BTreeMap<String, String>,
}

/// The settings of these four are saved in Portuguese since the first Doca. An item says them in English.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Theme", rename_all = "lowercase")]
enum ModeName {
    #[serde(rename = "auto")]
    Automatic,
    Light,
    #[serde(rename = "dark")]
    IsDark,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Pane", rename_all = "lowercase")]
enum GlassName {
    #[serde(rename = "clear")]
    Transparent,
    Normal,
    Frosted,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Corners", rename_all = "lowercase")]
enum CornersName {
    Square,
    #[serde(rename = "normal")]
    Regular,
    #[serde(rename = "round")]
    Rounded,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Zoom", rename_all = "lowercase")]
enum ZoomName {
    Wave,
    #[serde(rename = "single")]
    Icon,
}

/// Never a file: only typefaces Windows has, or that the store itself signs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeFont {
    #[default]
    #[serde(rename = "default")]
    Standard,
    #[serde(rename = "mono")]
    Mono,
    #[serde(rename = "serif")]
    Serif,
    #[serde(rename = "technical")]
    Technical,
    #[serde(rename = "terminal")]
    Terminal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Texture {
    #[default]
    #[serde(rename = "smooth")]
    Smooth,
    #[serde(rename = "dots")]
    Dots,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetSpec {
    /// What the person can turn on and off in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ItemOption>,
    pub compact: Form,
    pub full: Form,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemOption {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub size: WidgetSize,
    pub root: Piece,
    /// The one for when it stands. Without it, rows and columns of `root` trade places.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upright: Option<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetSize {
    Tiny,
    Strip,
    Small,
    Medium,
    Large,
}
impl WidgetSize {
    /// In logical pixels.
    pub fn area(self) -> (f32, f32) {
        match self {
            WidgetSize::Tiny => (150.0, 67.0),
            WidgetSize::Strip => (316.0, 67.0),
            WidgetSize::Small => (150.0, 150.0),
            WidgetSize::Medium => (316.0, 150.0),
            WidgetSize::Large => (316.0, 316.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Piece {
    #[serde(rename = "column")]
    Column {
        items: Vec<Piece>,
        #[serde(default)]
        gap: u8,
    },
    #[serde(rename = "row")]
    Row {
        items: Vec<Piece>,
        #[serde(default)]
        gap: u8,
    },
    #[serde(rename = "stack")]
    Stack { items: Vec<Piece> },
    /// Its pieces go straight into whoever holds it: `items` with the option on, `otherwise` with it off.
    #[serde(rename = "if")]
    When {
        option: String,
        items: Vec<Piece>,
        #[serde(rename = "else", default)]
        otherwise: Vec<Piece>,
    },
    /// Takes what is left over.
    #[serde(rename = "space")]
    Space {},
    #[serde(rename = "text")]
    Text {
        /// Plain text, with data between braces: `{time}`.
        value: String,
        #[serde(default = "body")]
        size: u8,
        #[serde(rename = "bold", default)]
        strong: bool,
        #[serde(default)]
        color: PieceColor,
    },
    #[serde(rename = "icon")]
    Icon {
        name: Glyph,
        #[serde(default = "body")]
        size: u8,
        #[serde(default)]
        color: PieceColor,
    },
    #[serde(rename = "cover")]
    Cover {},
    #[serde(rename = "bar")]
    Bar { value: Level },
    #[serde(rename = "ring")]
    Ring { value: Level },
    /// The last minute, one line for each.
    #[serde(rename = "chart")]
    Chart { values: Vec<Level> },
    #[serde(rename = "month")]
    Month {
        /// The week starts on Monday.
        #[serde(default)]
        monday: bool,
    },
    /// The battery of the Bluetooth devices.
    #[serde(rename = "devices")]
    Devices {},
    #[serde(rename = "notes")]
    Notes {},
    #[serde(rename = "button")]
    Button { action: PieceAction },
}

fn body() -> u8 {
    13
}

impl Piece {
    /// Everyone inside it, shown or not.
    pub fn children(&self) -> impl Iterator<Item = &Piece> {
        let (a, b): (&[Piece], &[Piece]) = match self {
            Piece::Column { items, .. } | Piece::Row { items, .. } | Piece::Stack { items } => (items, &[]),
            Piece::When { items, otherwise, .. } => (items, otherwise),
            _ => (&[], &[]),
        };
        a.iter().chain(b)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceColor {
    #[default]
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "dim")]
    Dim,
    #[serde(rename = "accent")]
    Accent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Glyph {
    #[serde(rename = "clock")]
    Clock,
    #[serde(rename = "calendar")]
    Calendar,
    #[serde(rename = "music")]
    Music,
    #[serde(rename = "battery")]
    Battery,
    #[serde(rename = "cpu")]
    Processor,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "note")]
    Note,
}

/// What goes from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    #[serde(rename = "battery")]
    Battery,
    #[serde(rename = "cpu")]
    Processor,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "music.position")]
    Position,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceAction {
    #[serde(rename = "music.play")]
    Play,
    #[serde(rename = "music.previous")]
    Back,
    #[serde(rename = "music.next")]
    Forward,
}

/// Everything a widget can show. Windows, notifications, the clipboard and files are not here on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Datum {
    Hour,
    Date,
    Day,
    Weekday,
    Month,
    Battery,
    Charging,
    Processor,
    Memory,
    Title,
    Artist,
    Position,
}
impl Datum {
    pub const ALL: [(&'static str, Datum); 12] = [
        ("time", Datum::Hour),
        ("date", Datum::Date),
        ("day", Datum::Day),
        ("weekday", Datum::Weekday),
        ("month", Datum::Month),
        ("battery", Datum::Battery),
        ("charging", Datum::Charging),
        ("cpu", Datum::Processor),
        ("memory", Datum::Memory),
        ("music.title", Datum::Title),
        ("music.artist", Datum::Artist),
        ("music.position", Datum::Position),
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bit {
    Plain(String),
    Datum(Datum),
}

/// The pieces of a text such as `{time} · {day}`; `None` with a brace out of place or data that doesn't exist.
pub fn bits(text: &str) -> Option<Vec<Bit>> {
    let (mut v, mut rest) = (vec![], text);
    while let Some(i) = rest.find(['{', '}']) {
        let (plain, from) = rest.split_at(i);
        let (name, after) = from.strip_prefix('{')?.split_once('}')?;
        if !plain.is_empty() {
            v.push(Bit::Plain(plain.into()));
        }
        v.push(Bit::Datum(Datum::ALL.iter().find(|d| d.0 == name)?.1));
        rest = after;
    }
    if !rest.is_empty() {
        v.push(Bit::Plain(rest.into()));
    }
    Some(v)
}

/// What the person has from the store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreConfig {
    /// The id of the theme in use.
    #[serde(rename = "tema")]
    pub theme: Option<String>,
    pub widgets: Vec<Placed>,
    /// The highest catalog number already accepted.
    #[serde(rename = "ultimo_catalogo")]
    pub last_catalog: u32,
}

/// A widget on the screen. Where it is, the block with the same key says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// From 2 on: 0 is the dock and 1 the bar.
    #[serde(rename = "chave")]
    pub key: u32,
    pub item: String,
    #[serde(rename = "completo", default)]
    pub full: bool,
    /// What it repeats leaves the bar and the panel while it is on the screen.
    #[serde(rename = "tira_da_doca", default)]
    pub leaves_doca: bool,
    /// The item's options the person changed.
    #[serde(rename = "opcoes", default)]
    pub options: BTreeMap<String, bool>,
}

/// The number in `#rrggbb`.
pub fn hex_color(s: &str) -> Option<u32> {
    let digits = s.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    u32::from_str_radix(digits, 16).ok()
}
