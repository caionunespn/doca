//! What the store shows, where, and what each piece asks for. No window here.
use crate::switcher::finds;
use doca_i18n::{t, tf};
use doca_types::{Content, Image, ItemInfo, StoreRequest, Texture};
use smooth_shapes::{rect, Rect};
use std::sync::Arc;

pub const WIDTH: f32 = 800.0;
pub const HEIGHT: f32 = 548.0;
/// The column of tabs.
pub const LATERAL: f32 = 176.0;
pub const X: Rect = rect(WIDTH - 48.0, 14.0, 34.0, 34.0);
pub const QUERY: Rect = rect(LATERAL + 18.0, 14.0, WIDTH - LATERAL - 18.0 - 58.0, 34.0);
pub const CREATE: Rect = rect(10.0, HEIGHT - 50.0, LATERAL - 20.0, 36.0);
/// Where the window is held to be dragged.
pub const GRIP: Rect = rect(0.0, 0.0, LATERAL, 54.0);
const LIST: Rect = rect(LATERAL + 18.0, 60.0, WIDTH - LATERAL - 36.0, HEIGHT - 60.0);
const BAR: Rect = rect(LATERAL + 18.0, HEIGHT - 62.0, WIDTH - LATERAL - 36.0, 48.0);
const COLUMNS: usize = 3;
const GAP: f32 = 14.0;
const LINE_GAP: f32 = 18.0;
/// Of a preview, 16 by 9 in the width of a column.
const SHOT: f32 = 105.0;
const WORDS: f32 = 33.0;
const BUTTON: f32 = 28.0;
/// While there is nothing else to show.
const EMPTY_ONES: usize = 6;

pub fn tab_area(i: usize) -> Rect {
    rect(10.0, 62.0 + i as f32 * 40.0, LATERAL - 20.0, 36.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Themes,
    Widgets,
    Mine,
}
pub const TABS: [(Tab, char); 3] = [(Tab::Themes, '\u{E790}'), (Tab::Widgets, '\u{E74C}'), (Tab::Mine, '\u{E896}')];

impl Tab {
    pub fn name(self) -> &'static str {
        t(match self {
            Tab::Themes => "Temas",
            Tab::Widgets => "Widgets",
            Tab::Mine => "Instalados",
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CardState {
    New,
    Trying,
    InUse,
    /// On the desktop.
    Added,
    /// There is a newer version than the installed one.
    Newer,
    /// Only a newer Doca opens it.
    Needs(String),
    Busy,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub info: ItemInfo,
    pub content: Content,
    pub thumb: Option<Arc<Image>>,
    pub state: CardState,
    /// In the computer. The widgets that come with Doca don't count.
    pub mine: bool,
    /// The store has it now.
    pub listed: bool,
    /// The form the widget is in, or will come in.
    pub full: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Net {
    #[default]
    Loading,
    Ready,
    Offline,
}

/// What is going on, at the foot of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub title: String,
    pub line: String,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoreView {
    pub net: Net,
    pub cards: Vec<Card>,
    pub bar: Option<Bar>,
    /// Of the theme being worn.
    pub texture: Texture,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Ask(StoreRequest),
    ClearSearch,
    /// Only says how things are.
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub text: String,
    pub does: Does,
    pub strong: bool,
}
impl Button {
    pub fn ask(text: &str, r: StoreRequest) -> Button {
        Button { text: text.into(), does: Does::Ask(r), strong: false }
    }
    pub fn strong(text: &str, r: StoreRequest) -> Button {
        Button { strong: true, ..Button::ask(text, r) }
    }
    fn says(text: String) -> Button {
        Button { text, does: Does::Nothing, strong: false }
    }
}

/// One clear button for each state.
pub fn button(c: &Card) -> Button {
    let id = || c.info.id.clone();
    let theme = matches!(c.content, Content::Theme(_));
    let start = || if theme { StoreRequest::Try(id()) } else { StoreRequest::Add(id(), c.full) };
    match &c.state {
        CardState::New if theme => Button::ask(t("Testar"), start()),
        CardState::New => Button::ask(t("Adicionar"), start()),
        CardState::Trying => Button::says(t("Testando").into()),
        CardState::InUse => Button::says(t("Em uso").into()),
        CardState::Added => Button::ask(t("Remover"), StoreRequest::TakeOff(id())),
        CardState::Newer => Button::strong(t("Atualizar"), StoreRequest::Update(id())),
        CardState::Needs(v) => Button::says(tf("Precisa da Doca {}", &[v])),
        CardState::Busy => Button::says(t("Baixando…").into()),
        CardState::Failed(_) => Button::ask(t("Tentar de novo"), start()),
    }
}

/// The ones of an installed item.
fn buttons_of_mine(c: &Card) -> Vec<Button> {
    let id = || c.info.id.clone();
    let mut v = vec![];
    match c.state {
        CardState::Newer => v.push(button(c)),
        CardState::Busy => return vec![button(c)],
        _ if !c.listed => v.push(Button::ask(t("Enviar"), StoreRequest::Send(id()))),
        _ => {}
    }
    v.extend([Button::ask(t("Exportar"), StoreRequest::Export(id())), Button::ask(t("Remover"), StoreRequest::Remove(id()))]);
    v
}

/// The second line of a card, below the name.
pub fn small_line(c: &Card, tab: Tab) -> String {
    let mut v = vec![];
    if tab == Tab::Mine {
        v.push(t(if matches!(c.content, Content::Theme(_)) { "Tema" } else { "Widget" }).to_string());
    }
    if let CardState::Failed(e) = &c.state {
        return e.clone();
    }
    v.push(c.info.author.clone());
    match &c.content {
        Content::Theme(s) if !s.icons.is_empty() && tab != Tab::Mine => v.push(t("Ícones").into()),
        _ => {}
    }
    v.join(" · ")
}

/// A card in the list, measured from the top of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Position in the view; `None` for a card still to come.
    pub card: Option<usize>,
    pub area: Rect,
    pub shot: Rect,
    pub words: Rect,
    pub buttons: Vec<(Rect, Button)>,
    /// Compact and complete.
    pub forms: Option<[Rect; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// A line above the cards, and its button.
    pub note: Option<(Rect, Rect, Button)>,
    pub cells: Vec<Cell>,
    /// What to say in place of the cards.
    pub empty: Option<(&'static str, Option<(Rect, Button)>)>,
    pub height: f32,
}

/// `measure` is the width of a button's text.
pub fn arrange(v: &StoreView, tab: Tab, search: &str, measure: &dyn Fn(&str) -> f32) -> Plan {
    let mut p = Plan::default();
    let mut y = 4.0;
    let wide = |b: &Button| measure(&b.text) + if b.does == Does::Nothing { 4.0 } else { 24.0 };
    if v.net == Net::Offline && tab != Tab::Mine {
        let b = Button::ask(t("Tentar de novo"), StoreRequest::Reload);
        let a = rect(0.0, y, LIST.w, 46.0);
        let w = wide(&b);
        p.note = Some((a, rect(a.right() - w - 10.0, a.cy() - BUTTON / 2.0, w, BUTTON), b));
        y = a.bottom() + 14.0;
    }
    let shows = |c: &Card| {
        let theme = matches!(c.content, Content::Theme(_));
        let there = match tab {
            Tab::Themes => theme,
            Tab::Widgets => !theme,
            Tab::Mine => c.mine,
        };
        there && (search.trim().is_empty() || finds(&format!("{} {} {}", c.info.name, c.info.author, c.info.description), search))
    };
    let shown: Vec<usize> = v.cards.iter().enumerate().filter(|(_, c)| shows(c)).map(|(i, _)| i).collect();
    if tab == Tab::Mine {
        for i in shown {
            let area = rect(0.0, y, LIST.w, 62.0);
            let mut x = area.right();
            let mut buttons = vec![];
            for b in buttons_of_mine(&v.cards[i]).into_iter().rev() {
                let w = wide(&b);
                x -= w;
                buttons.insert(0, (rect(x, area.cy() - BUTTON / 2.0, w, BUTTON), b));
                x -= 6.0;
            }
            let shot = rect(0.0, area.y + 4.0, 96.0, 54.0);
            let words = rect(shot.right() + 14.0, area.cy() - WORDS / 2.0, (x - shot.right() - 22.0).max(40.0), WORDS);
            p.cells.push(Cell { card: Some(i), area, shot, words, buttons, forms: None });
            y = area.bottom() + 6.0;
        }
    } else {
        // Before the first catalog arrives, the ones to come have their place kept.
        let waiting = if v.net == Net::Loading && search.trim().is_empty() { EMPTY_ONES.saturating_sub(shown.len()) } else { 0 };
        let column = (LIST.w - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
        let tall = SHOT + 9.0 + WORDS + if tab == Tab::Widgets { 9.0 + BUTTON } else { 0.0 };
        let everyone: Vec<Option<usize>> = shown.into_iter().map(Some).chain(std::iter::repeat_n(None, waiting)).collect();
        for (n, card) in everyone.into_iter().enumerate() {
            let area = rect((n % COLUMNS) as f32 * (column + GAP), y + (n / COLUMNS) as f32 * (tall + LINE_GAP), column, tall);
            let shot = rect(area.x, area.y, area.w, SHOT);
            let line = rect(area.x, shot.bottom() + 9.0, area.w, WORDS);
            let (mut words, mut buttons, mut forms) = (line, vec![], None);
            if let Some(i) = card {
                let b = button(&v.cards[i]);
                // The name never disappears behind a long word of another language.
                let w = wide(&b).min(line.w - 56.0);
                buttons.push((rect(line.right() - w, line.cy() - BUTTON / 2.0, w, BUTTON), b));
                words.w -= w + 8.0;
                if tab == Tab::Widgets {
                    let c = rect(area.x, line.bottom() + 9.0, area.w, BUTTON);
                    forms = Some([rect(c.x, c.y, c.w / 2.0, c.h), rect(c.cx(), c.y, c.w / 2.0, c.h)]);
                }
            }
            p.cells.push(Cell { card, area, shot, words, buttons, forms });
        }
        y = p.cells.last().map_or(y, |c| c.area.bottom());
    }
    if p.cells.is_empty() {
        let b = Button { text: t("Limpar busca").into(), does: Does::ClearSearch, strong: false };
        let w = wide(&b);
        p.empty = Some(if search.trim().is_empty() {
            (t(if tab == Tab::Mine { "Nada instalado ainda" } else { "Nada por aqui ainda" }), None)
        } else {
            (t("Nada com esse nome"), Some((rect((LIST.w - w) / 2.0, y + 150.0, w, BUTTON), b)))
        });
        y += 190.0;
    }
    p.height = y + 18.0;
    p
}

/// Where the list shows, above the bar when there is one.
pub fn list_area(bar: bool) -> Rect {
    Rect { h: if bar { BAR.y - 12.0 - LIST.y } else { LIST.h }, ..LIST }
}
pub const fn bar_area() -> Rect {
    BAR
}
/// From left to right, against the right end.
pub fn bar_buttons(v: &[Button], measure: &dyn Fn(&str) -> f32) -> Vec<Rect> {
    let mut x = BAR.right() - 10.0;
    let mut out: Vec<Rect> = v
        .iter()
        .rev()
        .map(|b| {
            let w = measure(&b.text) + 24.0;
            x -= w + 8.0;
            rect(x + 8.0, BAR.cy() - 15.0, w, 30.0)
        })
        .collect();
    out.reverse();
    out
}

/// What the pointer or the keyboard is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Query,
    Note,
    /// The cell and which of its buttons.
    Cell(usize, usize),
    /// The cell, and whether it's the complete one.
    Form(usize, bool),
    Empty,
    Bar(usize),
    /// The fields to name a theme: its name and who made it.
    Field(usize),
    Tab(usize),
    Create,
    Close,
}

/// Everything that can be reached, in the order of the Tab key, each where it is on the window with the list at
/// `scrolled`.
pub fn spots(p: &Plan, bar: &[Rect], fields: &[Rect], scrolled: f32) -> Vec<(Spot, Rect)> {
    let here = |r: Rect| r.offset(LIST.x, LIST.y - scrolled);
    let mut v = vec![(Spot::Query, QUERY)];
    v.extend(p.note.iter().map(|n| (Spot::Note, here(n.1))));
    for (i, c) in p.cells.iter().enumerate() {
        v.extend(c.buttons.iter().enumerate().map(|(n, b)| (Spot::Cell(i, n), here(b.0))));
        v.extend(c.forms.iter().flat_map(|f| [(Spot::Form(i, false), here(f[0])), (Spot::Form(i, true), here(f[1]))]));
    }
    v.extend(p.empty.iter().filter_map(|e| Some((Spot::Empty, here(e.1.as_ref()?.0)))));
    v.extend(fields.iter().enumerate().map(|(i, r)| (Spot::Field(i), *r)));
    v.extend(bar.iter().enumerate().map(|(i, r)| (Spot::Bar(i), *r)));
    v.extend((0..TABS.len()).map(|i| (Spot::Tab(i), tab_area(i))));
    v.extend([(Spot::Create, CREATE), (Spot::Close, X)]);
    v
}
impl Spot {
    /// Goes along with the list.
    pub fn scrolls(self) -> bool {
        matches!(self, Spot::Note | Spot::Cell(..) | Spot::Form(..) | Spot::Empty)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Back,
    Left,
    Right,
    Up,
    Down,
}

/// Where the focus goes. It always lands somewhere.
pub fn step(all: &[(Spot, Rect)], now: Spot, to: Step) -> Spot {
    let Some(i) = all.iter().position(|s| s.0 == now) else { return Spot::Query };
    let n = all.len();
    let a = all[i].1;
    let (dx, dy) = match to {
        Step::Next => return all[(i + 1) % n].0,
        Step::Back => return all[(i + n - 1) % n].0,
        Step::Left => (-1.0, 0.0),
        Step::Right => (1.0, 0.0),
        Step::Up => (0.0, -1.0),
        Step::Down => (0.0, 1.0),
    };
    // The nearest one that way, counting only the distance between the edges.
    let apart = |p: f32, l: f32, q: f32, m: f32| (q - (p + l)).max(p - (q + m)).max(0.0);
    let cost = |b: Rect| {
        let ahead = (b.cx() - a.cx()) * dx + (b.cy() - a.cy()) * dy;
        let (x, y) = (apart(a.x, a.w, b.x, b.w), apart(a.y, a.h, b.y, b.h));
        let (along, across) = if dx == 0.0 { (y, x) } else { (x, y) };
        // Side by side doesn't count as above or below.
        (ahead > 4.0 && along > 0.0 || ahead > 20.0).then_some(along + 2.5 * across + 0.05 * ((b.cx() - a.cx()).abs() + (b.cy() - a.cy()).abs()))
    };
    let best = all.iter().filter_map(|s| Some((s.0, cost(s.1)?))).min_by(|p, q| p.1.total_cmp(&q.1));
    best.map_or(now, |b| b.0)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use doca_types::*;

    pub fn card(id: &str, name: &str, author: &str, theme: bool, state: CardState) -> Card {
        let form = |size| Form { size, root: Piece::Month { monday: false }, upright: None };
        let content = if theme {
            Content::Theme(Box::new(ThemeSpec {
                theme: Theme::IsDark,
                pane: Pane::Normal,
                corners: Corners::Regular,
                zoom: Zoom::Wave,
                magnifier: 60,
                accent: "#dc1f3a".into(),
                tint: vec!["#0c0c0c".into()],
                tint_strength: 60,
                font: ThemeFont::Standard,
                texture: Texture::Smooth,
                wallpaper: None,
                icons: Default::default(),
            }))
        } else {
            Content::Widget(Box::new(WidgetSpec { options: vec![], compact: form(WidgetSize::Small), full: form(WidgetSize::Large) }))
        };
        let info = ItemInfo { id: id.into(), version: 1, name: name.into(), author: author.into(), description: "Um item".into(), license: License::Cc0, minimum: "0.15.0".into() };
        Card { info, content, thumb: None, state, mine: false, listed: true, full: true }
    }
    pub fn measure(s: &str) -> f32 {
        s.chars().count() as f32 * 7.0
    }
    pub fn view() -> StoreView {
        let mut cards: Vec<Card> = (0..8).map(|i| card(&format!("tema-{i}"), &format!("Tema {i}"), "Doca", true, CardState::New)).collect();
        cards.push(card("mare", "Maré", "Inês", true, CardState::New));
        cards.extend((0..5).map(|i| card(&format!("widget-{i}"), &format!("Widget {i}"), "Doca", false, CardState::New)));
        cards[2].mine = true;
        StoreView { net: Net::Ready, cards, bar: None, texture: Texture::Smooth }
    }
    fn names(v: &StoreView, tab: Tab, s: &str) -> Vec<String> {
        arrange(v, tab, s, &measure).cells.iter().filter_map(|c| Some(v.cards[c.card?].info.name.clone())).collect()
    }

    #[test]
    fn search_ignores_accents_and_case() {
        let v = view();
        assert_eq!(names(&v, Tab::Themes, "mare"), ["Maré"]);
        assert_eq!(names(&v, Tab::Themes, "INES"), ["Maré"]);
        assert_eq!(names(&v, Tab::Themes, " ").len(), 9);
        assert_eq!(names(&v, Tab::Widgets, "widget 3"), ["Widget 3"]);
        let p = arrange(&v, Tab::Themes, "xyz", &measure);
        assert!(p.cells.is_empty() && p.empty.unwrap().1.unwrap().1.does == Does::ClearSearch);
    }

    #[test]
    fn every_state_has_one_clear_button() {
        let one = |theme, state| {
            let b = button(&card("x-1", "X", "Doca", theme, state));
            (b.text, b.does)
        };
        let ask = |s: &str, r| (s.to_string(), Does::Ask(r));
        let says = |s: &str| (s.to_string(), Does::Nothing);
        let id = || "x-1".to_string();
        assert_eq!(one(true, CardState::New), ask("Testar", StoreRequest::Try(id())));
        assert_eq!(one(false, CardState::New), ask("Adicionar", StoreRequest::Add(id(), true)));
        assert_eq!(one(true, CardState::Trying), says("Testando"));
        assert_eq!(one(true, CardState::InUse), says("Em uso"));
        assert_eq!(one(false, CardState::Added), ask("Remover", StoreRequest::TakeOff(id())));
        assert_eq!(one(true, CardState::Newer), ask("Atualizar", StoreRequest::Update(id())));
        assert_eq!(one(true, CardState::Needs("0.20.0".into())), says("Precisa da Doca 0.20.0"));
        assert_eq!(one(true, CardState::Failed("x".into())), ask("Tentar de novo", StoreRequest::Try(id())));
        // A second click has nothing to ask for.
        assert_eq!(one(false, CardState::Busy), says("Baixando…"));
    }

    #[test]
    fn offline_shows_the_saved_catalog() {
        let v = StoreView { net: Net::Offline, ..view() };
        let p = arrange(&v, Tab::Themes, "", &measure);
        assert_eq!((p.cells.len(), p.note.unwrap().2.does), (9, Does::Ask(StoreRequest::Reload)));
        // What is installed doesn't depend on the internet.
        assert_eq!(arrange(&v, Tab::Mine, "", &measure).note, None);
        let loading = StoreView { net: Net::Loading, cards: vec![], ..view() };
        assert_eq!(arrange(&loading, Tab::Themes, "", &measure).cells.len(), EMPTY_ONES);
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_list() {
        for net in [Net::Loading, Net::Ready, Net::Offline] {
            for long in [1.0, 2.2] {
                let v = StoreView { net, ..view() };
                for (tab, _) in TABS {
                    let p = arrange(&v, tab, "", &|s| measure(s) * long);
                    for (i, c) in p.cells.iter().enumerate() {
                        assert!(c.area.x >= 0.0 && c.area.right() <= LIST.w + 0.1 && c.area.bottom() <= p.height);
                        assert!(p.cells[..i].iter().all(|o| o.area.right() <= c.area.x || o.area.bottom() <= c.area.y));
                        assert!(c.words.w >= 40.0 && c.buttons.iter().all(|b| b.0.x >= c.words.x && b.0.right() <= c.area.right() + 0.1), "{tab:?} {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn keyboard_reaches_every_card() {
        for (tab, _) in TABS {
            let v = view();
            let p = arrange(&v, tab, "", &measure);
            let all = spots(&p, &[], &[], 0.0);
            // With Tab, all of them and back to the start.
            let mut at = Spot::Query;
            let mut seen = vec![];
            for _ in 0..all.len() {
                at = step(&all, at, Step::Next);
                seen.push(at);
            }
            assert_eq!(at, Spot::Query);
            assert!(all.iter().all(|s| seen.contains(&s.0)));
            assert_eq!(step(&all, Spot::Query, Step::Back), Spot::Close);
            // With the arrows alone, every card.
            let mut reached = vec![Spot::Query];
            let mut i = 0;
            while i < reached.len() {
                for s in [Step::Left, Step::Right, Step::Up, Step::Down] {
                    let to = step(&all, reached[i], s);
                    assert!(all.iter().any(|a| a.0 == to));
                    if !reached.contains(&to) {
                        reached.push(to);
                    }
                }
                i += 1;
            }
            let missing: Vec<_> = all.iter().filter(|s| !reached.contains(&s.0)).collect();
            assert!(missing.is_empty(), "{tab:?} {missing:?}");
        }
        let p = arrange(&view(), Tab::Themes, "", &measure);
        let all = spots(&p, &[], &[], 0.0);
        let go = |from, s| step(&all, from, s);
        assert_eq!((go(Spot::Cell(0, 0), Step::Right), go(Spot::Cell(1, 0), Step::Down), go(Spot::Cell(4, 0), Step::Up)), (Spot::Cell(1, 0), Spot::Cell(4, 0), Spot::Cell(1, 0)));
        // One that is gone gives the search back.
        assert_eq!(go(Spot::Cell(40, 0), Step::Down), Spot::Query);
    }
}
