//! What a store item can say. Only data: whatever isn't here, an item can't ask for.
use crate::{Corners, Pane, Theme, Zoom};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemInfo {
    pub id: String,
    #[serde(rename = "versao")]
    pub version: u32,
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(rename = "autor")]
    pub author: String,
    #[serde(rename = "descricao")]
    pub description: String,
    #[serde(rename = "licenca")]
    pub license: License,
    /// The oldest Doca that understands it, like "0.15.0".
    #[serde(rename = "doca_minima")]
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
    #[serde(rename = "tema")]
    Theme(Box<ThemeSpec>),
    #[serde(rename = "widget")]
    Widget(Box<WidgetSpec>),
}

/// There is no text color: Doca works it out, so no theme is unreadable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSpec {
    #[serde(rename = "claro_escuro")]
    pub theme: Theme,
    #[serde(rename = "vidro")]
    pub pane: Pane,
    #[serde(rename = "cantos")]
    pub corners: Corners,
    pub zoom: Zoom,
    /// In percent, up to 90.
    #[serde(rename = "lupa")]
    pub magnifier: u8,
    /// `#rrggbb`, like the ones in `tint`.
    #[serde(rename = "destaque")]
    pub accent: String,
    #[serde(rename = "tinta", default)]
    pub tint: Vec<String>,
    /// In percent, up to 60.
    #[serde(rename = "forca_da_tinta", default)]
    pub tint_strength: u8,
    #[serde(rename = "fonte", default)]
    pub font: ThemeFont,
    #[serde(rename = "textura", default)]
    pub texture: Texture,
    /// The name of one of the item's pictures.
    #[serde(rename = "papel", default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// From the program, "explorer.exe" or a Store app's id, to one of the item's pictures.
    #[serde(rename = "icones", default)]
    pub icons: BTreeMap<String, String>,
}

/// Never a file: only typefaces Windows has, or that the store itself signs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeFont {
    #[default]
    #[serde(rename = "padrao")]
    Standard,
    #[serde(rename = "mono")]
    Mono,
    #[serde(rename = "serifa")]
    Serif,
    #[serde(rename = "tecnica")]
    Technical,
    #[serde(rename = "terminal")]
    Terminal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Texture {
    #[default]
    #[serde(rename = "lisa")]
    Smooth,
    #[serde(rename = "pontos")]
    Dots,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetSpec {
    /// What the person can turn on and off in it.
    #[serde(rename = "opcoes", default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ItemOption>,
    #[serde(rename = "compacta")]
    pub compact: Form,
    #[serde(rename = "completa")]
    pub full: Form,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemOption {
    pub id: String,
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(rename = "ligada", default)]
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    #[serde(rename = "tamanho")]
    pub size: WidgetSize,
    #[serde(rename = "raiz")]
    pub root: Piece,
    /// The one for when it stands. Without it, rows and columns of `root` trade places.
    #[serde(rename = "em_pe", default, skip_serializing_if = "Option::is_none")]
    pub upright: Option<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetSize {
    F,
    L,
    P,
    M,
    G,
}
impl WidgetSize {
    /// In logical pixels.
    pub fn area(self) -> (f32, f32) {
        match self {
            WidgetSize::F => (150.0, 67.0),
            WidgetSize::L => (316.0, 67.0),
            WidgetSize::P => (150.0, 150.0),
            WidgetSize::M => (316.0, 150.0),
            WidgetSize::G => (316.0, 316.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", deny_unknown_fields)]
pub enum Piece {
    #[serde(rename = "coluna")]
    Column {
        #[serde(rename = "itens")]
        items: Vec<Piece>,
        #[serde(rename = "vao", default)]
        gap: u8,
    },
    #[serde(rename = "linha")]
    Row {
        #[serde(rename = "itens")]
        items: Vec<Piece>,
        #[serde(rename = "vao", default)]
        gap: u8,
    },
    #[serde(rename = "pilha")]
    Stack {
        #[serde(rename = "itens")]
        items: Vec<Piece>,
    },
    /// Its pieces go straight into whoever holds it: `items` with the option on, `otherwise` with it off.
    #[serde(rename = "se")]
    When {
        #[serde(rename = "opcao")]
        option: String,
        #[serde(rename = "itens")]
        items: Vec<Piece>,
        #[serde(rename = "senao", default)]
        otherwise: Vec<Piece>,
    },
    /// Takes what is left over.
    #[serde(rename = "espaco")]
    Space {},
    #[serde(rename = "texto")]
    Text {
        /// Plain text, with data between braces: `{hora}`.
        #[serde(rename = "valor")]
        value: String,
        #[serde(rename = "corpo", default = "body")]
        size: u8,
        #[serde(rename = "forte", default)]
        strong: bool,
        #[serde(rename = "cor", default)]
        color: PieceColor,
    },
    #[serde(rename = "icone")]
    Icon {
        #[serde(rename = "nome")]
        name: Glyph,
        #[serde(rename = "corpo", default = "body")]
        size: u8,
        #[serde(rename = "cor", default)]
        color: PieceColor,
    },
    #[serde(rename = "capa")]
    Cover {},
    #[serde(rename = "barra")]
    Bar {
        #[serde(rename = "dado")]
        value: Level,
    },
    #[serde(rename = "anel")]
    Ring {
        #[serde(rename = "dado")]
        value: Level,
    },
    /// The last minute, one line for each.
    #[serde(rename = "grafico")]
    Chart {
        #[serde(rename = "dados")]
        values: Vec<Level>,
    },
    #[serde(rename = "mes")]
    Month {
        /// The week starts on Monday.
        #[serde(rename = "segunda", default)]
        monday: bool,
    },
    /// The battery of the Bluetooth devices.
    #[serde(rename = "aparelhos")]
    Devices {},
    #[serde(rename = "notas")]
    Notes {},
    #[serde(rename = "botao")]
    Button {
        #[serde(rename = "acao")]
        action: PieceAction,
    },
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
    #[serde(rename = "texto")]
    Text,
    #[serde(rename = "suave")]
    Dim,
    #[serde(rename = "destaque")]
    Accent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Glyph {
    #[serde(rename = "relogio")]
    Clock,
    #[serde(rename = "calendario")]
    Calendar,
    #[serde(rename = "musica")]
    Music,
    #[serde(rename = "bateria")]
    Battery,
    #[serde(rename = "processador")]
    Processor,
    #[serde(rename = "memoria")]
    Memory,
    #[serde(rename = "nota")]
    Note,
}

/// What goes from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    #[serde(rename = "bateria")]
    Battery,
    #[serde(rename = "processador")]
    Processor,
    #[serde(rename = "memoria")]
    Memory,
    #[serde(rename = "musica.posicao")]
    Position,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceAction {
    #[serde(rename = "musica.tocar")]
    Play,
    #[serde(rename = "musica.voltar")]
    Back,
    #[serde(rename = "musica.avancar")]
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
        ("hora", Datum::Hour),
        ("data", Datum::Date),
        ("dia", Datum::Day),
        ("semana", Datum::Weekday),
        ("mes", Datum::Month),
        ("bateria", Datum::Battery),
        ("carregando", Datum::Charging),
        ("processador", Datum::Processor),
        ("memoria", Datum::Memory),
        ("musica.titulo", Datum::Title),
        ("musica.artista", Datum::Artist),
        ("musica.posicao", Datum::Position),
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bit {
    Plain(String),
    Datum(Datum),
}

/// The pieces of a text such as `{hora} · {dia}`; `None` with a brace out of place or data that doesn't exist.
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
