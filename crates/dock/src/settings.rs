//! The settings window: every change applies right away, so you can watch the dock change beside it.
use crate::calc;
use crate::menu;
use crate::scene::{tone, Ambience};
use crate::side;
use crate::switcher::finds;
use crate::Dpi;
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_i18n::{t, tf};
use doca_types::{Collapse, ColorChoice, Corners, DockAction, Joint, Options, Page, Pane, Side, StoreRequest, TextEdit, Theme, Update, Zoom, SIZES};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 454.0;
const MARGIN: f32 = 36.0;
const M: f32 = 18.0;
/// The column of groups.
const LATERAL: f32 = 176.0;
const X: Rect = rect(WIDTH - 46.0, 14.0, 32.0, 32.0);
const QUERY: Rect = rect(LATERAL + M, 14.0, WIDTH - LATERAL - 2.0 * M - 40.0, 34.0);
/// Where the search text goes.
const FIELD: Rect = rect(QUERY.x + 32.0, QUERY.y, QUERY.w - 42.0, QUERY.h);
const TOP_Y: f32 = 62.0;
const ROW: f32 = 46.0;
/// How many rows show at once.
const FIT_IN: usize = ((HEIGHT - TOP_Y - 14.0) / ROW) as usize;
/// Letters in the search.
const MAXIMUM: usize = 40;
const JA: Duration = Duration::ZERO;

enum Kind {
    /// An empty name is a dot in the middle of the path.
    Choice(&'static [&'static str]),
    PaletteColors,
    /// The minimum, the maximum, the step and the current value, in percent.
    Slide(u8, u8, u8, fn(&Options) -> u8),
    TurnsOn,
    /// A thumbnail of the screen with the bars, for dragging.
    Map,
    /// Five drawings: apart, and the clock on each side.
    JoinUp,
    /// A button that resets everything, with a second click to confirm.
    Restores,
    /// A button with the current language, which opens the menu of the others.
    Tongue,
    /// The name, the version, the author and the license, read only.
    Over,
    /// The update status, and the button that checks or installs.
    Refreshes,
    /// A button that asks Doca for something, and what it says.
    Asks(&'static str, fn() -> DockAction),
    /// A button that opens the page in the browser, and what it says.
    Opens(&'static str, Page),
}

/// Each option becomes a number: the index of the choice, the slider step, or zero and one.
struct Row {
    name: &'static str,
    /// Other words the search finds it by.
    words: &'static str,
    kind: Kind,
    read: fn(&Options) -> usize,
    put: fn(&mut Options, usize),
}

const THEMES: [Theme; 3] = [Theme::Automatic, Theme::Light, Theme::IsDark];
const PANES: [Pane; 3] = [Pane::Transparent, Pane::Normal, Pane::Frosted];
const CORNERS: [Corners; 3] = [Corners::Square, Corners::Regular, Corners::Rounded];
const PALETTE_COLORS: [(ColorChoice, &str); 8] = [
    (ColorChoice::Absent, "Nenhuma"),
    (ColorChoice::Cover, "Capa da música"),
    (ColorChoice::Blue, "Azul"),
    (ColorChoice::Purple, "Roxo"),
    (ColorChoice::Pink, "Rosa"),
    (ColorChoice::Red, "Vermelho"),
    (ColorChoice::Orange, "Laranja"),
    (ColorChoice::Green, "Verde"),
];
const ZOOMS: [Zoom; 2] = [Zoom::Wave, Zoom::Icon];
const COLLAPSE: [Collapse; 3] = [Collapse::Never, Collapse::One, Collapse::Hide];
const MAGNIFIER: u8 = 10;
const SIZE: u8 = 5;

/// The language's slot in the menu.
fn of_language(o: &Options) -> usize {
    doca_i18n::everything().iter().position(|l| l.0 == o.language).unwrap_or(0)
}
fn placement<T: PartialEq>(v: &[T], x: &T) -> usize {
    v.iter().position(|y| y == x).unwrap_or(0)
}

/// Where the bar is on screen: left to right and top to bottom, 0 to 4.
fn point(o: &Options, clock: bool) -> (usize, usize) {
    let row = usize::from(if clock { o.clock_row } else { o.row }.min(4));
    let side = o.side_of(clock);
    let far = if matches!(side, Side::Top | Side::Left) { row } else { 4 - row };
    let along = (column(o, clock) + 2) as usize;
    if side.upright() {
        (far, along)
    } else {
        (along, far)
    }
}
/// Moves the bar there. Moving the clock separates it from the icons.
fn put_at_point(o: &mut Options, clock: bool, (x, y): (usize, usize)) {
    let side = o.side_of(clock);
    let (along, far) = if side.upright() { (y, x) } else { (x, y) };
    let column = along.min(4) as i8 - 2;
    let row = if matches!(side, Side::Top | Side::Left) { far.min(4) } else { 4 - far.min(4) } as u8;
    if clock {
        (o.clock_column, o.clock_row, o.joint) = (column, row, Joint::Absent);
    } else {
        (o.column, o.row) = (column, row);
        o.touch_edge();
    }
}
/// The point along the edge, as the dock really uses it.
fn column(o: &Options, clock: bool) -> i8 {
    let c = if clock { calc::column_of_clock(o.clock_column, o.joint == Joint::Absent && o.side_of(true) == o.side && o.row == o.clock_row) } else { o.column };
    c.clamp(-2, 2)
}
/// Which side of the icons the clock shows on, in the order None, Above, Below, Left and Right.
const JOINTS: [Joint; 5] = [Joint::Absent, Joint::Above, Joint::Below, Joint::Left, Joint::Right];
/// Only the screen reader says them; whoever sees gets a drawing.
const JOINT_NAMES: [&str; 5] = ["Separado", "Em cima", "Embaixo", "À esquerda", "À direita"];
fn joint_on_screen(side: Side, j: Joint) -> usize {
    let view = match (side, j) {
        (Side::Bottom, j) | (_, j @ Joint::Absent) => j,
        (Side::Top, Joint::Above) => Joint::Below,
        (Side::Top, Joint::Below) => Joint::Above,
        (Side::Top, j) => j,
        (_, Joint::Left) => Joint::Above,
        (_, Joint::Right) => Joint::Below,
        (Side::Left, Joint::Above) | (Side::Right, Joint::Below) => Joint::Right,
        _ => Joint::Left,
    };
    placement(&JOINTS, &view)
}

fn screen_joint(side: Side, view: usize) -> Joint {
    JOINTS.into_iter().find(|j| joint_on_screen(side, *j) == view).unwrap_or(Joint::Absent)
}

/// The two bars in a thumbnail of the screen at `screen`. The proportions are just for drawing; the points are the
/// real ones.
fn mini(o: &Options, screen: Rect) -> [Rect; 2] {
    if o.side_of(true) != o.side {
        return [mini(&Options { clock_side: None, ..o.only(false) }, screen)[0], mini(&Options { clock_side: None, ..o.only(true) }, screen)[1]];
    }
    let (l, tall) = if o.side.upright() { (screen.h, screen.w) } else { (screen.w, screen.h) };
    const BORDER: f32 = 5.0;
    const ICONS: f32 = 13.0;
    const CLOCK: f32 = 9.0;
    let compact = |clock| o.mode(clock) == Collapse::One;
    let li = if compact(false) { ICONS * 1.5 } else { l * 0.44 };
    let lr = if compact(true) { l * 0.12 } else { l * 0.22 };
    let at_place = |c: i8, width_px: f32, de: f32, until: f32| calc::column(c, de + width_px / 2.0, l / 2.0, until - width_px / 2.0) - width_px / 2.0;
    let foot = |row: u8, thick_one: f32| tall - BORDER - (tall - 2.0 * BORDER - thick_one) * f32::from(row.min(4)) / 4.0;
    let (icons, clock) = match o.joint {
        Joint::Absent => {
            let joined = o.row == o.clock_row;
            let c = column(o, true);
            let x = at_place(c, lr, BORDER, l - BORDER);
            // On the same line, the icons move aside.
            let (de, until) = if !joined {
                (BORDER, l - BORDER)
            } else if c < 0 {
                (x + lr + BORDER, l - BORDER)
            } else {
                (BORDER, x - BORDER)
            };
            let i = rect(at_place(column(o, false), li, de, until), foot(o.row, ICONS) - ICONS, li, ICONS);
            let y = if joined { i.bottom() } else { foot(o.clock_row, CLOCK) };
            let axis = if o.side.upright() && (joined || o.clock_row == 0) { (ICONS - CLOCK) / 2.0 } else { 0.0 };
            (i, rect(x, y - CLOCK - axis, lr, CLOCK))
        }
        Joint::Left | Joint::Right => {
            let x = at_place(column(o, false), li + lr, BORDER, l - BORDER);
            let y = foot(o.row, ICONS) - ICONS;
            let left_side = o.joint == Joint::Left;
            (rect(if left_side { x + lr } else { x }, y, li, ICONS), rect(if left_side { x } else { x + li }, y + (ICONS - CLOCK) / 2.0, lr, CLOCK))
        }
        j => {
            let width_px = li.max(lr);
            let x = at_place(column(o, false), width_px, BORDER, l - BORDER) + (width_px - li) / 2.0;
            let y = foot(o.row, ICONS + CLOCK) - ICONS - CLOCK;
            let above = j == Joint::Above;
            (rect(x, if above { y + CLOCK } else { y }, li, ICONS), rect(x + (li - lr) / 2.0, if above { y } else { y + ICONS }, lr, CLOCK))
        }
    };
    [icons, clock].map(|r| side::to_screen(o.side, tall, r).offset(screen.x, screen.y))
}
/// The options with the bar dropped with its center at `p` of the thumbnail: at the nearest point, or stuck to the
/// other one.
fn drop_on_mini(o: &Options, screen: Rect, clock: bool, p: (f32, f32)) -> Options {
    let far = |r: Rect| (r.cx() - p.0).hypot(r.cy() - p.1);
    let near = |clock: bool| {
        let everything = (0..25).map(|i| {
            let mut n = *o;
            put_at_point(&mut n, clock, (i % 5, i / 5));
            n
        });
        everything.min_by(|a, b| far(mini(a, screen)[clock as usize]).total_cmp(&far(mini(b, screen)[clock as usize]))).unwrap_or(*o)
    };
    let bars = mini(o, screen);
    let hand = Rect { x: p.0 - bars[clock as usize].w / 2.0, y: p.1 - bars[clock as usize].h / 2.0, ..bars[clock as usize] };
    let (icons, r) = if clock { (bars[0], hand) } else { (hand, bars[1]) };
    let sticks = if clock || o.joint == Joint::Absent { calc::side(icons, r, 4.0, None) } else { None };
    let mut n = if clock && sticks.is_some() { *o } else { near(clock) };
    if let Some(j) = sticks {
        n.joint = screen_joint(n.side, placement(&JOINTS, &j));
    }
    n
}

/// The name, the icon and the rows of each group.
const GROUPS: [(&str, char, &[Row]); 7] = [
    (
        "Aparência",
        '\u{E790}',
        &[
            Row {
                name: "Tema",
                words: "modo noturno",
                kind: Kind::Choice(&["Automático", "Claro", "Escuro"]),
                read: |o| placement(&THEMES, &o.appearance.theme),
                put: |o, i| o.appearance.theme = THEMES[i],
            },
            Row {
                name: "Vidro",
                words: "transparência opacidade",
                kind: Kind::Choice(&["Transparente", "Normal", "Fosco"]),
                read: |o| placement(&PANES, &o.appearance.pane),
                put: |o, i| o.appearance.pane = PANES[i],
            },
            Row {
                name: "Cor",
                words: "tinta capa da música azul roxo rosa vermelho laranja verde",
                kind: Kind::PaletteColors,
                read: |o| placement(&PALETTE_COLORS.map(|c| c.0), &o.appearance.color),
                put: |o, i| o.appearance.color = PALETTE_COLORS[i].0,
            },
            Row {
                name: "Cantos",
                words: "bordas arredondadas",
                kind: Kind::Choice(&["Retos", "Normais", "Redondos"]),
                read: |o| placement(&CORNERS, &o.appearance.corners),
                put: |o, i| o.appearance.corners = CORNERS[i],
            },
            Row {
                name: "Tamanho",
                words: "escala maior menor",
                kind: Kind::Slide(*SIZES.start(), *SIZES.end(), SIZE, |o| o.size),
                read: |o| usize::from(o.size.saturating_sub(*SIZES.start()) / SIZE),
                put: |o, i| o.size = SIZES.start() + i as u8 * SIZE,
            },
            Row {
                name: "Zoom ao passar o mouse",
                words: "lupa onda wave hover crescer",
                kind: Kind::Choice(&["Em onda", "Só o ícone"]),
                read: |o| placement(&ZOOMS, &o.appearance.zoom),
                put: |o, i| o.appearance.zoom = ZOOMS[i],
            },
            Row {
                name: "Tamanho do zoom",
                words: "lupa aumentar ícone ampliar",
                kind: Kind::Slide(0, 90, MAGNIFIER, |o| o.appearance.magnifier),
                read: |o| usize::from(o.appearance.magnifier / MAGNIFIER),
                put: |o, i| o.appearance.magnifier = i as u8 * MAGNIFIER,
            },
            Row {
                name: "Mais temas",
                words: "loja widgets papel de parede ícones personalizar visual baixar",
                kind: Kind::Asks("Abrir a loja", || DockAction::Store(StoreRequest::Open)),
                read: |_| 0,
                put: |_, _| {},
            },
        ],
    ),
    (
        "Posição",
        '\u{E7C2}',
        &[
            Row { name: "Orientação", words: "deitada em pé lado posição", kind: Kind::Choice(&["Horizontal", "Vertical"]), read: |o| o.side.upright().into(), put: |o, i| o.orient(i == 1) },
            Row {
                name: "Posição das barras",
                words: "lugar mover relógio ícones esquerda direita centro meio alto topo embaixo horizontal vertical tela",
                kind: Kind::Map,
                read: |_| 0,
                put: |_, _| {},
            },
            Row {
                name: "Juntar o relógio",
                words: "acoplar grudar unir separar barras acima abaixo esquerda direita",
                kind: Kind::JoinUp,
                read: |o| joint_on_screen(o.side, o.joint),
                put: |o, i| o.joint = screen_joint(o.side, i),
            },
            Row { name: "Pontinhos de arrastar as barras", words: "esconder mostrar alça mover pegador limpar", kind: Kind::TurnsOn, read: |o| o.grips.into(), put: |o, i| o.grips = i > 0 },
        ],
    ),
    (
        "Comportamento",
        '\u{E7C4}',
        &[
            Row {
                name: "Barra dos ícones",
                words: "recolher esconder sozinha ocultar",
                kind: Kind::Choice(&["À vista", "Um ícone", "Esconder"]),
                read: |o| placement(&COLLAPSE, &o.icons),
                put: |o, i| o.icons = COLLAPSE[i],
            },
            Row {
                name: "Barra do relógio",
                words: "recolher esconder sozinha ocultar",
                kind: Kind::Choice(&["À vista", "Só a hora", "Esconder"]),
                read: |o| placement(&COLLAPSE, &o.clock),
                put: |o, i| o.clock = COLLAPSE[i],
            },
            Row { name: "No lugar da barra do Windows", words: "tarefas substituir", kind: Kind::TurnsOn, read: |o| o.replace_taskbar.into(), put: |o, i| o.replace_taskbar = i > 0 },
            Row {
                name: "Janela maximizada",
                words: "maximizar tela cheia full screen reservar espaço por baixo acima",
                kind: Kind::Choice(&["Tela toda", "Até a dock"]),
                read: |o| (!o.windows_underneath).into(),
                put: |o, i| o.windows_underneath = i == 0,
            },
            Row {
                name: "Dock atrás das janelas",
                words: "camada abaixo acima frente fundo área de trabalho",
                kind: Kind::TurnsOn,
                read: |o| o.icons_behind.into(),
                put: |o, i| o.icons_behind = i > 0,
            },
            Row {
                name: "Barra atrás das janelas",
                words: "camada abaixo acima frente fundo área de trabalho relógio",
                kind: Kind::TurnsOn,
                read: |o| o.behind(true).into(),
                put: |o, i| {
                    o.clock_behind = i > 0;
                    if o.joint != Joint::Absent {
                        o.icons_behind = i > 0;
                    }
                },
            },
        ],
    ),
    (
        "Avisos",
        '\u{EA8F}',
        &[
            Row {
                name: "Código de acesso",
                words: "copiar login senha verificação notificação dois fatores sms 2fa",
                kind: Kind::TurnsOn,
                read: |o| o.tell_code.into(),
                put: |o, i| o.tell_code = i > 0,
            },
            Row { name: "Download concluído", words: "baixar arquivo navegador terminou pasta", kind: Kind::TurnsOn, read: |o| o.tell_download.into(), put: |o, i| o.tell_download = i > 0 },
            Row { name: "Pendrive e disco externo", words: "ejetar remover usb hd", kind: Kind::TurnsOn, read: |o| o.tell_drive.into(), put: |o, i| o.tell_drive = i > 0 },
        ],
    ),
    (
        "Teclas e sistema",
        '\u{E765}',
        &[
            Row {
                name: "Idioma",
                // In all languages, for someone who landed on one they can't read.
                words: "língua tradução language idioma langue sprache 言語 语言 언어",
                kind: Kind::Tongue,
                read: of_language,
                put: |o, i| o.language = doca_i18n::everything()[i].0,
            },
            Row { name: "Tecla Windows abre os aplicativos", words: "atalho launchpad iniciar teclado", kind: Kind::TurnsOn, read: |o| o.windows_key.into(), put: |o, i| o.windows_key = i > 0 },
            Row { name: "Alt+Tab da Doca", words: "atalho trocar janelas teclado", kind: Kind::TurnsOn, read: |o| o.alt_tab.into(), put: |o, i| o.alt_tab = i > 0 },
            Row { name: "Iniciar com o Windows", words: "ligar abrir junto", kind: Kind::TurnsOn, read: |o| o.start_with_windows.into(), put: |o, i| o.start_with_windows = i > 0 },
            Row { name: "Guardar o que copio", words: "copiados área de transferência histórico", kind: Kind::TurnsOn, read: |o| o.keep_clips.into(), put: |o, i| o.keep_clips = i > 0 },
            Row {
                name: "Mostrar a captura de tela na dock",
                words: "print printscreen recorte miniatura imagem copiar texto ocr",
                kind: Kind::TurnsOn,
                read: |o| o.show_capture.into(),
                put: |o, i| o.show_capture = i > 0,
            },
        ],
    ),
    (
        "Cópia",
        '\u{E74E}',
        &[
            Row { name: "Configurações iniciais", words: "restaurar reset resetar padrão voltar redefinir", kind: Kind::Restores, read: |_| 0, put: |o, _| *o = Options::default() },
            Row { name: "Exportar configurações", words: "salvar cópia backup arquivo json", kind: Kind::Asks("Exportar", || DockAction::ExportSettings), read: |_| 0, put: |_, _| {} },
            Row { name: "Importar configurações", words: "trazer restaurar cópia backup arquivo json", kind: Kind::Asks("Importar", || DockAction::ImportSettings), read: |_| 0, put: |_, _| {} },
        ],
    ),
    (
        "Sobre",
        '\u{E946}',
        &[
            Row { name: "Doca", words: "versão criador autor quem fez caio nunes licença mit", kind: Kind::Over, read: |_| 0, put: |_, _| {} },
            Row { name: "Atualização", words: "versão nova procurar atualizar update instalar", kind: Kind::Refreshes, read: |_| 0, put: |_, _| {} },
            Row {
                name: "Procurar todo dia",
                words: "atualização automática sozinha versão nova internet github",
                kind: Kind::TurnsOn,
                read: |o| o.check_update.into(),
                put: |o, i| o.check_update = i > 0,
            },
            Row { name: "O que mudou nesta versão", words: "novidades notas changelog", kind: Kind::Opens("Novidades", Page::WhatsNew), read: |_| 0, put: |_, _| {} },
            Row { name: "Licença MIT", words: "termos direitos uso", kind: Kind::Opens("Ler a licença", Page::License), read: |_| 0, put: |_, _| {} },
            Row { name: "Código aberto", words: "github fonte projeto repositório", kind: Kind::Opens("Ver no GitHub", Page::Project), read: |_| 0, put: |_, _| {} },
        ],
    ),
];
const OVER: usize = GROUPS.len() - 1;
const CREATOR: &str = "Caio Nunes";

/// A row: the group and its place in it.
type Which = (usize, usize);

fn row(q: Which) -> &'static Row {
    &GROUPS[q.0].2[q.1]
}
/// The rows of one group or, with something in the search, those of all groups that have it in the name, the options
/// or the other words.
fn seen_ones(group: usize, query: &str) -> Vec<Which> {
    let all_of = GROUPS.iter().enumerate().flat_map(|(g, (_, _, l))| (0..l.len()).map(move |i| (g, i)));
    if query.trim().is_empty() {
        return all_of.filter(|q| q.0 == group).collect();
    }
    let text = |q: Which| {
        let l = row(q);
        let options = if let Kind::Choice(v) = l.kind { v.iter().map(|n| t(n)).collect::<Vec<_>>().join(" ") } else { String::new() };
        format!("{} {} {} {options}", t(GROUPS[q.0].0), t(l.name), t(l.words))
    };
    all_of.filter(|q| finds(&text(*q), query)).collect()
}

impl Row {
    fn how_many_of(&self) -> usize {
        match self.kind {
            Kind::Choice(v) => v.len(),
            Kind::PaletteColors => PALETTE_COLORS.len(),
            Kind::Slide(de, until, step, _) => usize::from((until - de) / step) + 1,
            Kind::TurnsOn => 2,
            Kind::Tongue => doca_i18n::everything().len(),
            Kind::Restores | Kind::Map | Kind::Over | Kind::Refreshes | Kind::Opens(..) | Kind::Asks(..) => 1,
            Kind::JoinUp => JOINTS.len(),
        }
    }
    fn tall(&self) -> f32 {
        match self.kind {
            Kind::Map => 4.0 * ROW,
            Kind::Over => 2.0 * ROW,
            _ => ROW,
        }
    }
    /// Where you operate it, in the row at `a`.
    fn control(&self, a: Rect) -> Rect {
        match self.kind {
            Kind::TurnsOn => rect(a.right() - 40.0, a.cy() - 11.0, 40.0, 22.0),
            // The name stays at the bottom, with the hint.
            Kind::Map => {
                let h = a.h - 32.0;
                a.center((h * 16.0 / 9.0).round(), h).offset(0.0, -10.0)
            }
            Kind::Over => a,
            Kind::Tongue | Kind::Restores | Kind::Refreshes | Kind::Opens(..) | Kind::Asks(..) => rect(a.right() - 140.0, a.cy() - 15.0, 140.0, 30.0),
            // The value goes on the right.
            Kind::Slide(..) => rect(a.right() - 272.0, a.cy() - 15.0, 226.0, 30.0),
            _ => rect(a.right() - 272.0, a.cy() - 15.0, 272.0, 30.0),
        }
    }
    /// The slider value with the pointer at `x`, even outside it.
    fn on_track(&self, x: f32) -> usize {
        let (c, n) = (self.control(area(0)), self.how_many_of() - 1);
        // The knob doesn't go past the ends.
        ((x - c.x - 9.0) / (c.w - 18.0) * n as f32).round().clamp(0.0, n as f32) as usize
    }
}

/// The row that shows at position `i`.
fn area(i: usize) -> Rect {
    rect(LATERAL + M, TOP_Y + i as f32 * ROW, WIDTH - LATERAL - 2.0 * M, ROW)
}
/// The restore button, always visible at the foot of the sidebar.
const RESTORES: Rect = rect(10.0, HEIGHT - 50.0, LATERAL - 20.0, 36.0);
fn group_area(i: usize) -> Rect {
    rect(10.0, TOP_Y + i as f32 * 40.0, LATERAL - 20.0, 36.0)
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// The row and the value it would get.
    Value(Which, usize),
    Group(usize),
    Map(Which),
    Query,
    Restore,
    Close,
}

pub struct Settings {
    pub d: Rc<Internal>,
}

pub struct Internal {
    gfx: Rc<Gfx>,
    action: Rc<dyn Fn(DockAction)>,
    window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    is_open: Cell<bool>,
    /// For the example only: shows up without taking the keyboard from whoever is using the computer.
    pub discreet: Cell<bool>,
    before: Cell<HWND>,
    /// Never borrowed while calling Windows or `action`.
    st: RefCell<State>,
}

struct State {
    scale: f32,
    o: Options,
    update: Update,
    /// What it's wearing, to redo the glass only when that changes.
    amb: Option<Ambience>,
    p: Palette,
    layer_view: Option<Layer>,
    _style_of: Option<GlassStyle>,
    _pane: Option<Glass>,
    under_pointer: Option<Target>,
    pressed: Option<Target>,
    /// The largest size that fits on screen now.
    maximum: u8,
    /// In the thumbnail, whether the clock's bar is the selected one, and its center while held.
    of_clock: bool,
    in_hand: Option<(f32, f32)>,
    /// From the bar's center to the pointer that picked it up.
    grip: (f32, f32),
    /// The first click on restore already happened.
    certainty: bool,
    group: usize,
    query: TextEdit,
    /// How much of the start of the search scrolled out of the field.
    spare: Cell<f32>,
    cursor: Option<Caret>,
    /// How many rows have scrolled past the top.
    scrolled: usize,
    /// The row the keyboard acts on; with none, it types in the search.
    focused: Option<Which>,
}

impl Settings {
    pub fn fresh(gfx: &Rc<Gfx>, action: Rc<dyn Fn(DockAction)>) -> Result<Settings> {
        let _dpi = Dpi::fresh();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name = w!("DocaAjustes");
            let c = WNDCLASSW { lpfnWndProc: Some(receives), hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let window = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                &HSTRING::from(t("Configurações da Doca")),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst),
                None,
            )?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let assembles = || -> Result<Settings> {
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let st = State {
                    scale: 1.0,
                    o: Options::default(),
                    update: Update::default(),
                    amb: None,
                    p: Palette::new(true, Color::WHITE, 0.7),
                    layer_view: None,
                    _style_of: None,
                    _pane: None,
                    under_pointer: None,
                    pressed: None,
                    maximum: *SIZES.end(),
                    of_clock: false,
                    in_hand: None,
                    grip: (0.0, 0.0),
                    certainty: false,
                    group: 0,
                    query: TextEdit::default(),
                    spare: Cell::new(0.0),
                    cursor: None,
                    scrolled: 0,
                    focused: None,
                };
                Ok(Settings {
                    d: Rc::new(Internal {
                        gfx: gfx.clone(),
                        action,
                        window,
                        root,
                        _target: target,
                        is_open: Cell::new(false),
                        discreet: Cell::new(false),
                        before: Cell::new(HWND::default()),
                        st: RefCell::new(st),
                    }),
                })
            };
            let a = assembles().inspect_err(|_| {
                let _ = DestroyWindow(window);
            })?;
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&a.d) as isize);
            let d = Rc::downgrade(&a.d);
            doca_access::attach(window, doca_access::Finger::Scrolls { notch: 40.0, whole: true }, move || d.upgrade()?.heard());
            Ok(a)
        }
    }

    pub fn is_open(&self) -> bool {
        self.d.is_open.get()
    }

    /// Opens in the middle of the monitor, above `top_y`, the top of the dock in physical pixels.
    pub fn open(&self, amb: Ambience, top_y: i32, p: Palette, o: Options, maximum: u8, over: bool) -> Result<()> {
        let d = &self.d;
        let ceiling = amb.background - amb.height;
        // On a short screen the whole thing shrinks.
        let k = amb.scale.min((top_y - ceiling) as f32 / (HEIGHT + 24.0));
        {
            let e = &mut *d.st.borrow_mut();
            (e.scale, e.o, e.under_pointer, e.pressed, e.focused, e.scrolled) = (k, o, None, None, None, 0);
            e.query = TextEdit::default();
            (e.maximum, e.certainty) = (maximum, false);
            if over {
                e.group = OVER;
            }
            e.dress(d, amb, p)?;
        }
        let _dpi = Dpi::fresh();
        let (w, h) = d.size(k);
        let x = amb.x + (amb.width - w) / 2;
        let y = ceiling + (top_y - ceiling - h) / 2;
        d.is_open.set(true);
        unsafe {
            d.before.set(GetForegroundWindow());
            let _ = SetWindowPos(d.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOOWNERZORDER);
            if d.discreet.get() {
                let _ = ShowWindow(d.window, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(d.window, SW_SHOW);
                let _ = SetForegroundWindow(d.window);
                let _ = SetFocus(Some(d.window));
            }
        }
        if d.is_open.get() {
            let motion = Motion { reduced: amb.is_calm, ..Default::default() };
            d.root.SetCenterPoint(Vector3 { X: w as f32 / 2.0, Y: h as f32, Z: 0.0 })?;
            go(&d.root, h!("Offset.Y"), Some(16.0 * k), 0.0, motion.panel(), JA)?;
            scale(&d.root, Some(0.96), 1.0, motion.panel(), JA)?;
            fade(&d.root, Some(0.0), 1.0, motion.popover(), JA)?;
        }
        Ok(())
    }

    pub fn update(&self, a: &Update) {
        let e = &mut *self.d.st.borrow_mut();
        e.update = a.clone();
        let _ = e.paint();
    }

    /// The options now in effect, whether they came from here or not.
    pub fn refresh(&self, amb: Ambience, p: Palette, o: Options, maximum: u8) {
        if !self.is_open() {
            return;
        }
        let e = &mut *self.d.st.borrow_mut();
        (e.o, e.maximum) = (o, maximum);
        let same_as =
            e.p == p && e.amb.is_some_and(|a| (a.manner, a.is_dark, a.transparent, a.highlight_text, a.contrast) == (amb.manner, amb.is_dark, amb.transparent, amb.highlight_text, amb.contrast));
        let _ = if same_as { e.paint() } else { e.dress(&self.d, amb, p) };
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

impl State {
    /// New glass and painting, in place of the old ones.
    fn dress(&mut self, d: &Internal, amb: Ambience, p: Palette) -> Result<()> {
        let k = self.scale;
        let (w, h) = d.size(k);
        let background = if amb.transparent { Backdrop::Live } else { Backdrop::Solid };
        let style_of = GlassStyle::new(&d.gfx, background, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&d.gfx, (w as f32, h as f32))?;
        pane.style(&style_of, &p)?;
        pane.show()?;
        pane.move_to(Shape { rect: rect(MARGIN, MARGIN, WIDTH, HEIGHT).scale(k), radius: Ambience { scale: k, ..amb }.corner(22.0, HEIGHT) }, None)?;
        let layer_view = d.gfx.layer()?;
        layer_view.visual.SetOffset(Vector3 { X: (MARGIN * k).round(), Y: (MARGIN * k).round(), Z: 0.0 })?;
        let cursor = Caret::new(&d.gfx, p.text)?;
        layer_view.visual.Children()?.InsertAtTop(&cursor.visual)?;
        pane.content.Children()?.InsertAtTop(&layer_view.visual)?;
        d.root.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        let children = d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&pane.root)?;
        (self.amb, self.p) = (Some(amb), p);
        self.cursor = Some(cursor);
        (self.layer_view, self._style_of, self._pane) = (Some(layer_view), Some(style_of), Some(pane));
        self.paint()
    }

    /// For the screen reader.
    fn heard(&self) -> Hears {
        let searching = !self.query.text.is_empty();
        let mut parts = vec![Part::new(Heard::Field(self.query.text.clone()), t("Buscar uma configuração"), QUERY)];
        let mut focus = Some(0);
        parts.extend(GROUPS.iter().enumerate().map(|(i, g)| Part::new(Heard::Tab(i == self.group && !searching), t(g.0), group_area(i))));
        for (q, a) in self.placements(self.scrolled) {
            if self.focused == Some(q) {
                focus = Some(parts.len());
            }
            let (l, name, now) = (row(q), t(row(q).name), (row(q).read)(&self.in_effect()));
            let c = l.control(a);
            let mut one_of = |names: &mut dyn Iterator<Item = String>| {
                for (v, (option, r)) in names.zip(c.columns(l.how_many_of(), 0.0)).enumerate() {
                    if v == now && self.focused == Some(q) {
                        focus = Some(parts.len());
                    }
                    parts.push(Part::new(Heard::Choice(v == now), format!("{name}: {option}"), r));
                }
            };
            match l.kind {
                Kind::Choice(names) => one_of(&mut names.iter().enumerate().map(|(i, n)| if n.is_empty() { (i + 1).to_string() } else { t(n).into() })),
                Kind::PaletteColors => one_of(&mut PALETTE_COLORS.iter().map(|c| t(c.1).into())),
                Kind::JoinUp => one_of(&mut JOINT_NAMES.iter().map(|n| t(n).into())),
                Kind::Slide(de, until, _, value) => {
                    let v = f32::from(value(&self.in_effect()).clamp(de, until) - de) / f32::from(until - de);
                    parts.push(Part::new(Heard::Slider(v), name, c).ends(9.0));
                }
                Kind::TurnsOn => parts.push(Part::new(Heard::Switch(now == 1), name, c)),
                Kind::Map => parts.push(Part::new(Heard::Picture, name, a)),
                Kind::Over => {
                    parts.push(Part::new(Heard::Text, format!("Doca {}. {}. {}", env!("CARGO_PKG_VERSION"), tf("Criada por {}", &[&CREATOR]), t("Gratuita e de código aberto, sob a licença MIT")), a))
                }
                Kind::Tongue => parts.push(Part::new(Heard::Button, format!("{name}: {}", doca_i18n::everything()[now].1), c)),
                Kind::Restores => parts.push(Part::new(Heard::Button, if self.certainty { t("Restaurar mesmo?") } else { name }, c)),
                Kind::Refreshes => parts.push(Part::new(Heard::Button, format!("{name}: {}", self.update_text()), c)),
                Kind::Opens(what, _) | Kind::Asks(what, _) => parts.push(Part::new(Heard::Button, format!("{name}: {}", t(what)), c)),
            }
        }
        parts.push(Part::new(Heard::Button, t(if self.certainty { "Restaurar mesmo?" } else { "Restaurar" }), RESTORES));
        parts.push(Part::new(Heard::Button, t("Fechar"), X));
        parts.iter_mut().for_each(|p| (p.area, p.ends) = (p.area.offset(MARGIN, MARGIN).scale(self.scale), p.ends * self.scale));
        Hears { title: t("Configurações da Doca").into(), parts, focus }
    }
    /// Where the update stands.
    fn update_text(&self) -> String {
        match &self.update {
            Update::NotChecked => t("Ainda não procurei hoje").into(),
            Update::Checking => t("Procurando…").into(),
            Update::UpToDate => t("Esta é a versão mais nova").into(),
            Update::HasSome(v) => tf("A versão {} está pronta para instalar", &[v]),
            Update::Installing => t("Baixando e conferindo. A Doca vai reabrir").into(),
            Update::Failed(e) => e.clone(),
        }
    }

    /// The options with the size the dock actually has.
    fn in_effect(&self) -> Options {
        Options { size: self.o.size.min(self.maximum), ..self.o }
    }
    fn seen_ones(&self) -> Vec<Which> {
        seen_ones(self.group, &self.query.text)
    }
    fn at_place(&self, x: f32, y: f32) -> Option<Target> {
        if X.contains(x, y) {
            return Some(Target::Close);
        }
        if QUERY.contains(x, y) {
            return Some(Target::Query);
        }
        if RESTORES.contains(x, y) {
            return Some(Target::Restore);
        }
        if let Some(i) = (0..GROUPS.len()).find(|&i| group_area(i).contains(x, y)) {
            return Some(Target::Group(i));
        }
        let (q, a) = self.placements(self.scrolled).into_iter().find(|(_, a)| a.contains(x, y))?;
        let l = row(q);
        let c = l.control(a);
        let v = match l.kind {
            Kind::TurnsOn => 1 - (l.read)(&self.o),
            _ if !c.contains(x, y) => return None,
            Kind::Over => return None,
            Kind::Map => return Some(Target::Map(q)),
            Kind::Tongue => 0,
            Kind::Slide(..) => l.on_track(x),
            _ => c.columns(l.how_many_of(), 0.0).iter().position(|r| r.contains(x, y))?,
        };
        Some(Target::Value(q, v))
    }
    /// The rows that show with `scrolled` of them above, and where.
    fn placements(&self, scrolled: usize) -> Vec<(Which, Rect)> {
        let (mut y, end) = (TOP_Y, TOP_Y + FIT_IN as f32 * ROW + 0.5);
        let mut v = vec![];
        for q in self.seen_ones().into_iter().skip(scrolled) {
            let a = Rect { y, h: row(q).tall(), ..area(0) };
            if a.bottom() > end {
                break;
            }
            y = a.bottom();
            v.push((q, a));
        }
        v
    }
    fn map(&self, q: Which) -> Option<Rect> {
        self.placements(self.scrolled).into_iter().find(|l| l.0 == q).map(|(q, a)| row(q).control(a))
    }
    /// Edits the search; if the text changed, the list starts over.
    fn edit(&mut self, f: impl FnOnce(&mut TextEdit) -> bool) {
        let before = self.query.clone();
        self.query.in_a_search(f);
        if self.query.text != before.text {
            self.scrolled = 0;
        }
        self.focused = None;
        let _ = self.paint();
    }
    fn scroll_by(&mut self, put: isize) {
        let n = self.seen_ones().len();
        // Only until the last one shows.
        let end = (0..n).find(|&r| self.placements(r).len() == n - r).unwrap_or(0);
        self.scrolled = self.scrolled.saturating_add_signed(put).min(end);
        self.under_pointer = None;
        let _ = self.paint();
    }
    fn focus_on(&mut self, i: usize) {
        self.focused = self.seen_ones().get(i).copied();
        self.scrolled = self.scrolled.min(i);
        while self.scrolled + self.placements(self.scrolled).len() <= i && self.scrolled < i {
            self.scrolled += 1;
        }
        let _ = self.paint();
    }

    fn paint(&self) -> Result<()> {
        let Some(layer_view) = &self.layer_view else { return Ok(()) };
        let (p, seen_ones, searching) = (&self.p, self.seen_ones(), !self.query.text.is_empty());
        let mut where_to = None;
        layer_view.paint(WIDTH, HEIGHT, self.scale, |q| {
            q.fill(rect(LATERAL, 0.0, 1.0, HEIGHT), 0.0, p.line);
            q.text(t("Configurações"), rect(M, 16.0, LATERAL - M, 30.0), letter(16.0, 600, Align::Left, p.text));
            for (i, (name, icon, _)) in GROUPS.iter().enumerate() {
                let (a, this_one) = (group_area(i), i == self.group && !searching);
                if this_one || self.under_pointer == Some(Target::Group(i)) {
                    q.fill(a, 10.0, if this_one { p.raised } else { p.glow });
                }
                q.icon(*icon, rect(a.x + 6.0, a.y, 26.0, a.h), 15.0, if this_one { p.accent } else { p.text });
                q.text(t(name), rect(a.x + 38.0, a.y, a.w - 42.0, a.h - 1.0), letter(12.5, if this_one { 600 } else { 400 }, Align::Left, p.text));
            }
            if self.under_pointer == Some(Target::Restore) || self.certainty {
                q.fill(RESTORES, 10.0, if self.certainty { p.bad.alpha(0.22) } else { p.glow });
            }
            let color = if self.certainty { p.bad } else { p.dim };
            q.icon('\u{E777}', rect(RESTORES.x + 6.0, RESTORES.y, 26.0, RESTORES.h), 14.0, color);
            q.text(
                t(if self.certainty { "Restaurar mesmo?" } else { "Restaurar" }),
                rect(RESTORES.x + 38.0, RESTORES.y, RESTORES.w - 42.0, RESTORES.h - 1.0),
                letter(12.5, if self.certainty { 600 } else { 400 }, Align::Left, color),
            );
            if self.under_pointer == Some(Target::Close) {
                q.fill(X, 9.0, p.track);
            }
            q.icon('\u{E711}', X, 11.0, p.dim);

            q.fill(QUERY, 10.0, p.well);
            if self.focused.is_none() {
                q.stroke(QUERY, 10.0, 1.2, p.accent.alpha(0.6));
            }
            q.icon('\u{E721}', rect(QUERY.x + 4.0, QUERY.y, 26.0, QUERY.h), 12.5, p.dim);
            let until = |q: &Painter, i: usize| q.measure(&self.query.text[..i], 13.0, 400);
            let (width_px, cursor, marked) = (until(q, self.query.text.len()), until(q, self.query.cursor), self.query.selection());
            let spare = self.spare.get().min(cursor).max(cursor - FIELD.w).clamp(0.0, (width_px - FIELD.w).max(0.0));
            self.spare.set(spare);
            q.clip(FIELD);
            if searching {
                if !marked.is_empty() {
                    let x = until(q, marked.start);
                    q.fill(rect(FIELD.x - spare + x, FIELD.y + 7.0, until(q, marked.end) - x, FIELD.h - 14.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&self.query.text, rect(FIELD.x - spare, FIELD.y, width_px + 8.0, FIELD.h - 1.0), letter(13.0, 400, Align::Left, p.text));
            } else {
                q.text(t("Buscar uma configuração"), rect(FIELD.x + 2.0, FIELD.y, FIELD.w, FIELD.h - 1.0), letter(13.0, 400, Align::Left, p.faint));
            }
            q.unclip();
            where_to = Some(rect(FIELD.x + cursor - spare, FIELD.cy() - 8.5, 1.5, 17.0));

            if seen_ones.is_empty() {
                q.text(t("Nada com esse nome"), rect(LATERAL, TOP_Y + 60.0, WIDTH - LATERAL, 24.0), letter(14.0, 400, Align::Center, p.dim));
            }
            let placements = self.placements(self.scrolled);
            placements.iter().for_each(|&(v, a)| self.row(q, v, a, searching));
            if placements.len() < seen_ones.len() {
                let (tall, n) = (FIT_IN as f32 * ROW, seen_ones.len() as f32);
                q.fill(rect(WIDTH - 8.0, TOP_Y + tall * self.scrolled as f32 / n, 3.0, tall * placements.len() as f32 / n), 1.5, p.faint);
            }
        })?;
        if let (Some(c), Some(r)) = (&self.cursor, where_to) {
            c.visual.SetIsVisible(self.focused.is_none())?;
            c.place(r.scale(self.scale))?;
        }
        Ok(())
    }

    fn row(&self, q: &Painter, which: Which, a: Rect, with_group: bool) {
        let (p, l) = (&self.p, row(which));
        let c = l.control(a);
        let now = (l.read)(&self.in_effect());
        let under_pointer = match self.under_pointer {
            Some(Target::Value(j, v)) if j == which => Some(v),
            _ => None,
        };
        if self.focused == Some(which) {
            q.stroke(a.inset(-8.0, 3.0), 9.0, 1.5, p.accent);
        }
        if let Kind::Map = l.kind {
            return self.paint_map(q, c, a);
        }
        if let Kind::Over = l.kind {
            q.text(concat!("Doca ", env!("CARGO_PKG_VERSION")), rect(a.x, a.y + 4.0, a.w, 30.0), letter(20.0, 600, Align::Left, p.text));
            q.text(&tf("Criada por {}", &[&CREATOR]), rect(a.x, a.y + 35.0, a.w, 20.0), letter(13.0, 400, Align::Left, p.text));
            q.text(t("Gratuita e de código aberto, sob a licença MIT"), rect(a.x, a.y + 55.0, a.w, 20.0), letter(12.0, 400, Align::Left, p.dim));
            return;
        }
        let how_to = if let Kind::Refreshes = l.kind { self.update_text() } else { String::new() };
        let bottom_side = if how_to.is_empty() && with_group { t(GROUPS[which.0].0) } else { &how_to };
        let with_group = !bottom_side.is_empty();
        let rises = if with_group { 8.0 } else { 0.0 };
        q.text(t(l.name), rect(a.x, a.y - rises, c.x - a.x - 8.0, a.h), letter(13.0, 400, Align::Left, p.text));
        if with_group {
            q.text(bottom_side, rect(a.x, a.y + 9.0, c.x - a.x - 8.0, a.h), letter(10.5, 400, Align::Left, p.faint));
        }
        match l.kind {
            Kind::Choice(names) => {
                q.fill(c, 9.0, p.well);
                for (v, (r, name)) in c.columns(names.len(), 0.0).into_iter().zip(names).enumerate() {
                    let r = r.inset(2.5, 2.5);
                    if v == now {
                        q.fill(r, 7.0, p.accent);
                    } else if under_pointer == Some(v) {
                        q.fill(r, 7.0, p.track);
                    }
                    let (load, color) = if v == now { (600, p.on_accent) } else { (400, p.text) };
                    if name.is_empty() {
                        q.circle(r.cx(), r.cy(), 2.5, color.alpha(if v == now { 1.0 } else { 0.4 }));
                    }
                    q.text(t(name), r, letter(12.0, load, Align::Center, color));
                }
            }
            Kind::PaletteColors => {
                let x = a.x + q.measure(t(l.name), 13.0, 400) + 8.0;
                q.text(t(PALETTE_COLORS[under_pointer.unwrap_or(now)].1), rect(x, a.y - rises, c.x - x - 4.0, a.h), letter(11.0, 400, Align::Left, p.dim));
                for (v, r) in c.columns(PALETTE_COLORS.len(), 0.0).into_iter().enumerate() {
                    let (x, y) = r.center_point();
                    match (tone(PALETTE_COLORS[v].0), PALETTE_COLORS[v].0) {
                        (Some(color), _) => q.circle(x, y, 9.5, color),
                        (None, which) => {
                            q.circle(x, y, 9.5, p.track);
                            q.icon(if which == ColorChoice::Cover { '\u{EC4F}' } else { '\u{E711}' }, r.center(20.0, 20.0), if which == ColorChoice::Cover { 11.0 } else { 8.0 }, p.text);
                        }
                    }
                    if v == now || under_pointer == Some(v) {
                        q.stroke(r.center(27.0, 27.0), 13.5, 2.0, if v == now { p.text } else { p.faint });
                    }
                }
            }
            Kind::Slide(de, until, _, value) => {
                let v = value(&self.in_effect());
                let rail = rect(c.x, c.cy() - 2.5, c.w, 5.0);
                let x = c.x + 9.0 + (c.w - 18.0) * (f32::from(v.clamp(de, until) - de) / f32::from(until - de));
                q.fill(rail, 2.5, p.text.alpha(if p.dark { 0.17 } else { 0.13 }));
                q.fill(rect(c.x, rail.y, x - c.x, rail.h), 2.5, p.accent);
                q.circle(x, c.cy(), 9.0, Color::BLACK.alpha(if p.dark { 0.30 } else { 0.22 }));
                q.circle(x, c.cy(), 8.0, p.knob());
                q.text(&format!("{v}%"), rect(c.right(), c.y, a.right() - c.right(), c.h), letter(12.0, 400, Align::Right, p.dim));
            }
            Kind::Map | Kind::Over => {}
            Kind::JoinUp => {
                q.fill(c, 9.0, p.well);
                let upright = self.o.side.upright();
                for (v, r) in c.columns(JOINTS.len(), 0.0).into_iter().enumerate() {
                    let r = r.inset(2.5, 2.5);
                    if v == now {
                        q.fill(r, 7.0, p.accent);
                    } else if under_pointer == Some(v) {
                        q.fill(r, 7.0, p.track);
                    }
                    let color = if v == now { p.on_accent } else { p.text };
                    // The icons' bar full size, and the clock's, smaller and lighter, beside it.
                    let (bw, bh, rw, rh) = if upright { (5.0, 12.5, 4.0, 6.0) } else { (20.0, 6.0, 9.0, 4.5) };
                    let spacing = if v == 0 { 3.0 } else { 1.0 };
                    let (dx, dy) = match v {
                        1 => (0.0, -1.0),
                        2 => (0.0, 1.0),
                        3 => (-1.0, 0.0),
                        4 => (1.0, 0.0),
                        _ if upright => (0.0, 1.0),
                        _ => (1.0, 0.0),
                    };
                    let (sx, sy) = (dx * ((bw + rw) / 2.0 + spacing), dy * ((bh + rh) / 2.0 + spacing));
                    let (cx, cy) = (r.cx() - sx / 2.0, r.cy() - sy / 2.0);
                    q.fill(rect(cx - bw / 2.0, cy - bh / 2.0, bw, bh), 2.0, color);
                    q.fill(rect(cx + sx - rw / 2.0, cy + sy - rh / 2.0, rw, rh), 1.5, color.alpha(0.6));
                }
            }
            Kind::Restores => {
                q.fill(
                    c,
                    9.0,
                    if self.certainty {
                        p.bad.alpha(0.22)
                    } else if under_pointer.is_some() {
                        p.raised
                    } else {
                        p.track
                    },
                );
                q.text(t(if self.certainty { "Restaurar mesmo?" } else { "Restaurar" }), c, letter(12.0, 600, Align::Center, if self.certainty { p.bad } else { p.text }));
            }
            Kind::Tongue => {
                q.fill(c, 9.0, if under_pointer.is_some() { p.raised } else { p.track });
                q.text(doca_i18n::everything()[now].1, rect(c.x + 14.0, c.y, c.w - 40.0, c.h), letter(12.0, 600, Align::Left, p.text));
                q.icon('\u{E70D}', rect(c.right() - 28.0, c.y, 16.0, c.h), 9.0, p.dim);
            }
            Kind::Refreshes | Kind::Opens(..) | Kind::Asks(..) => {
                let has_some = matches!(self.update, Update::HasSome(_));
                let (name, strong, stopped) = match l.kind {
                    Kind::Opens(name, _) | Kind::Asks(name, _) => (t(name), false, false),
                    _ => (t(if has_some { "Atualizar" } else { "Procurar" }), has_some, matches!(self.update, Update::Checking | Update::Installing)),
                };
                q.fill(c, 9.0, if strong { p.accent } else { p.track });
                if under_pointer.is_some() && !stopped {
                    q.fill(c, 9.0, p.glow);
                }
                let color = if strong { p.on_accent } else { p.text };
                q.text(name, c, letter(12.0, 600, Align::Center, if stopped { p.faint } else { color }));
            }
            Kind::TurnsOn => {
                let enabled = now == 1;
                q.fill(c, 11.0, if enabled { p.accent } else { p.text.alpha(0.20) });
                if under_pointer.is_some() {
                    q.fill(c, 11.0, p.glow);
                }
                q.circle(if enabled { c.right() - 11.0 } else { c.x + 11.0 }, c.cy(), 8.0, if enabled { p.on_accent } else { p.knob() });
            }
        }
    }

    fn paint_map(&self, q: &Painter, c: Rect, a: Rect) {
        let p = &self.p;
        q.fill_gradient(c, 9.0, &[(0.0, p.accent.mix(Color::BLACK, 0.45).alpha(0.55)), (1.0, p.accent.mix(Color::BLACK, 0.7).alpha(0.55))], false);
        q.stroke(c, 9.0, 1.2, p.text.alpha(0.28));
        for i in 0..25 {
            let (x, y) = ((i % 5) as f32 / 4.0, (i / 5) as f32 / 4.0);
            q.circle(c.x + 14.0 + x * (c.w - 28.0), c.y + 12.0 + y * (c.h - 24.0), 1.3, Color::WHITE.alpha(0.22));
        }
        let bar = |r: Rect, clock: bool, strength: f32| {
            let rounded = r.w.min(r.h) / 2.6;
            // A hidden one is dimmed; a collapsed one, with a single icon or just the time.
            let mode = self.o.mode(clock);
            let strength = if mode == Collapse::Hide { 0.4 * strength } else { strength };
            q.fill(r, rounded, Color::WHITE.alpha(if clock { 0.62 } else { 0.92 } * strength));
            // The icons, to tell which is which.
            let n = match (clock, mode) {
                (true, _) => 0,
                (_, Collapse::One) => 1,
                _ => 6,
            };
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let (x, y) = if r.w > r.h { (r.x + 4.0 + t * (r.w - 8.0), r.cy()) } else { (r.cx(), r.y + 4.0 + t * (r.h - 8.0)) };
                q.fill(rect(x - 3.0, y - 3.0, 6.0, 6.0), 1.8, p.accent.alpha(strength));
            }
        };
        let bars = mini(&self.o, c);
        for (i, r) in bars.into_iter().enumerate() {
            let clock = i == 1;
            let in_hand = self.in_hand.filter(|_| clock == self.of_clock);
            bar(r, clock, if in_hand.is_some() { 0.3 } else { 1.0 });
            if clock == self.of_clock && in_hand.is_none() {
                q.stroke(r.inset(-2.5, -2.5), r.w.min(r.h) / 2.0, 1.5, p.accent.mix(Color::WHITE, 0.35));
            }
        }
        if let Some((x, y)) = self.in_hand {
            let i = usize::from(self.of_clock);
            let destination = mini(&drop_on_mini(&self.o, c, self.of_clock, (x, y)), c)[i];
            q.fill(destination, 4.0, p.accent.alpha(0.55));
            let r = bars[i];
            bar(rect(x - r.w / 2.0, y - r.h / 2.0, r.w, r.h), self.of_clock, 0.9);
        }
        q.text(t("Arraste uma barra, ou clique num ponto. Encoste uma na outra para juntar."), rect(a.x, c.bottom() + 3.0, a.w, 20.0), letter(11.0, 400, Align::Center, p.dim));
    }

    /// The options with row `which` at this value, if that changes anything.
    fn put(&mut self, which: Which, v: usize) -> Option<Options> {
        let l = row(which);
        if (l.read)(&self.in_effect()) == v {
            return None;
        }
        let before = self.o;
        (l.put)(&mut self.o, v);
        if self.o.size != before.size {
            self.o.size = self.o.size.min(self.maximum);
        }
        if self.o == before {
            return None;
        }
        let _ = self.paint();
        Some(self.o)
    }
}

fn letter(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Internal {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        self.st.try_borrow().ok().map(|e| e.heard())
    }
    /// Of the window, including room for the shadow.
    fn size(&self, k: f32) -> (i32, i32) {
        (((WIDTH + 2.0 * MARGIN) * k).round() as i32, ((HEIGHT + 2.0 * MARGIN) * k).round() as i32)
    }

    fn close(&self) {
        if !self.is_open.replace(false) {
            return;
        }
        unsafe {
            let before = self.before.take();
            if GetForegroundWindow() == self.window && !before.is_invalid() {
                let _ = SetForegroundWindow(before);
            }
            let _ = ShowWindow(self.window, SW_HIDE);
        }
    }

    /// Everything as shipped, except pins and folders, which aren't settings. The first click only asks.
    fn restore(&self) {
        let o = {
            let e = &mut *self.st.borrow_mut();
            let certainty = std::mem::replace(&mut e.certainty, true);
            if certainty {
                (e.o, e.certainty) = (Options::default(), false);
            }
            let _ = e.paint();
            certainty.then_some(e.o)
        };
        if let Some(o) = o {
            (self.action)(DockAction::Options(o));
        }
    }
    /// What the thumbnail says wins.
    fn changes_to(&self, o: Options) {
        let changed = {
            let e = &mut *self.st.borrow_mut();
            let changed = e.o != o;
            (e.o, e.in_hand) = (o, None);
            let _ = e.paint();
            changed
        };
        if changed {
            (self.action)(DockAction::Options(o));
        }
    }
    fn change(&self, which: Which, v: usize) {
        if matches!(row(which).kind, Kind::Restores) {
            return self.restore();
        }
        let request = match row(which).kind {
            Kind::Opens(_, page) => Some(DockAction::OpenPage(page)),
            Kind::Asks(_, what) => Some(what()),
            Kind::Refreshes => match self.st.borrow().update {
                Update::Checking | Update::Installing => return,
                Update::HasSome(_) => Some(DockAction::Refresh),
                _ => Some(DockAction::CheckUpdate),
            },
            _ => None,
        };
        if let Some(a) = request {
            return (self.action)(a);
        }
        let new_one = self.st.borrow_mut().put(which, v);
        if let Some(o) = new_one {
            (self.action)(DockAction::Options(o));
        }
    }
    /// The language menu, below the button of row `q`.
    fn choose_language(&self, q: Which) {
        let (o, k, is_dark, button) = {
            let e = self.st.borrow();
            let Some(a) = e.placements(e.scrolled).into_iter().find(|l| l.0 == q).map(|l| l.1) else { return };
            (e.o, e.scale, e.p.dark, row(q).control(a))
        };
        let mut p = POINT { x: ((button.cx() + MARGIN) * k) as i32, y: ((button.bottom() + MARGIN + 4.0) * k) as i32 };
        let _dpi = Dpi::fresh();
        unsafe {
            let _ = ClientToScreen(self.window, &mut p);
        }
        let rows = doca_i18n::everything().into_iter().enumerate().map(|(i, (l, name))| menu::Row::Mark(name.into(), l == o.language, i)).collect();
        if let Some(i) = menu::open(self.window, rows, (p.x, p.y), Side::Top, is_dark) {
            self.change(q, i);
        }
    }
    /// The position in the search text nearest to `x`.
    fn cursor_at(&self, x: f32, mark_it: bool) {
        let e = &mut *self.st.borrow_mut();
        let n = self.gfx.shared.char_at(&e.query.text, 13.0, 400, x - FIELD.x + e.spare.get());
        let i = e.query.text.char_indices().nth(n).map_or(e.query.text.len(), |(i, _)| i);
        e.edit(|b| b.go_to(i, mark_it));
    }

    fn move_by(&self, x: f32, y: f32) {
        let pressed = self.st.borrow().pressed;
        match pressed {
            Some(Target::Value(q, _)) if matches!(row(q).kind, Kind::Slide(..)) => return self.change(q, row(q).on_track(x)),
            Some(Target::Query) => return self.cursor_at(x, true),
            Some(Target::Map(q)) => {
                let e = &mut *self.st.borrow_mut();
                let Some(c) = e.map(q) else { return };
                // A click alone doesn't move it.
                let (px, py) = (x - e.grip.0, y - e.grip.1);
                let r = mini(&e.o, c)[usize::from(e.of_clock)];
                if e.in_hand.is_some() || (px - r.cx()).hypot(py - r.cy()) > 3.0 {
                    let inside = c.inset(r.w / 2.0, r.h / 2.0);
                    e.in_hand = Some((px.clamp(inside.x, inside.right()), py.clamp(inside.y, inside.bottom())));
                    let _ = e.paint();
                }
                return;
            }
            _ => {
                let e = &mut *self.st.borrow_mut();
                let under_pointer = e.at_place(x, y);
                if std::mem::replace(&mut e.under_pointer, under_pointer) != under_pointer {
                    let _ = e.paint();
                }
            }
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn go_down(&self, x: f32, y: f32) {
        if !rect(0.0, 0.0, WIDTH, HEIGHT).contains(x, y) {
            return self.close();
        }
        let target = {
            let e = &mut *self.st.borrow_mut();
            e.pressed = e.at_place(x, y);
            e.certainty &= match e.pressed {
                Some(Target::Restore) => true,
                Some(Target::Value(q, _)) => matches!(row(q).kind, Kind::Restores),
                _ => false,
            };
            e.focused = None;
            let _ = e.paint();
            e.pressed
        };
        unsafe { SetCapture(self.window) };
        match target {
            Some(Target::Value(q, v)) if matches!(row(q).kind, Kind::Slide(..)) => self.change(q, v),
            Some(Target::Map(q)) => {
                let e = &mut *self.st.borrow_mut();
                let Some(c) = e.map(q) else { return };
                let bars = mini(&e.o, c);
                let under_pointer = bars.iter().rposition(|r| r.inset(-4.0, -4.0).contains(x, y));
                match under_pointer {
                    Some(i) => {
                        e.of_clock = i == 1;
                        e.grip = (x - bars[i].cx(), y - bars[i].cy());
                    }
                    // On an empty point, the selected one goes there.
                    None => (e.grip, e.in_hand) = ((0.0, 0.0), Some((x, y))),
                }
                let _ = e.paint();
            }
            Some(Target::Query) => self.cursor_at(x, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            _ => {}
        }
    }
    fn go_up(&self, x: f32, y: f32) {
        let (was, target) = {
            let e = &mut *self.st.borrow_mut();
            (e.pressed.take(), e.at_place(x, y))
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        match was {
            Some(Target::Value(q, _)) if was == target && matches!(row(q).kind, Kind::Tongue) => self.choose_language(q),
            Some(Target::Value(q, v)) if was == target => self.change(q, v),
            Some(Target::Group(g)) if was == target => self.opens_group(g),
            Some(Target::Restore) if was == target => self.restore(),
            Some(Target::Map(q)) => {
                let new_one = {
                    let e = self.st.borrow();
                    e.map(q).zip(e.in_hand).map(|(c, p)| drop_on_mini(&e.o, c, e.of_clock, p))
                };
                if let Some(o) = new_one {
                    self.changes_to(o);
                }
            }
            Some(Target::Close) if was == target => return self.close(),
            _ => {}
        }
        // After a change, there's a different value under the pointer.
        self.move_by(x, y);
    }
    fn opens_group(&self, g: usize) {
        let e = &mut *self.st.borrow_mut();
        (e.group, e.scrolled, e.focused) = (g, 0, None);
        e.query = TextEdit::default();
        let _ = e.paint();
    }

    fn key(&self, vk: VIRTUAL_KEY) -> bool {
        let pressed_one = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (shift, ctrl) = (pressed_one(VK_SHIFT), pressed_one(VK_CONTROL));
        let (focused, o) = {
            let e = self.st.borrow();
            (e.focused, e.in_effect())
        };
        if !matches!(vk, VK_RETURN | VK_SPACE) {
            self.st.borrow_mut().certainty = false;
        }
        match (vk, focused) {
            (VK_ESCAPE, _) => {
                let is_blank = self.st.borrow().query.text.is_empty();
                if is_blank {
                    self.close();
                } else {
                    self.st.borrow_mut().edit(|b| b.select_all() | b.erase(false, false));
                }
            }
            // Ctrl+Tab switches group; Tab and the arrows, row, and from the first one they go back to the search.
            (VK_TAB, _) if ctrl => {
                let g = self.st.borrow().group;
                self.opens_group((g + if shift { GROUPS.len() - 1 } else { 1 }) % GROUPS.len());
            }
            // In the thumbnail, the arrows move the selected bar, and space selects the other one.
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, Some(q)) if matches!(row(q).kind, Kind::Map) => {
                let (mut o, clock) = {
                    let e = self.st.borrow();
                    (e.o, e.of_clock)
                };
                let (x, y) = point(&o, clock);
                let goes = match vk {
                    VK_LEFT => (x.saturating_sub(1), y),
                    VK_RIGHT => ((x + 1).min(4), y),
                    VK_UP => (x, y.saturating_sub(1)),
                    _ => (x, (y + 1).min(4)),
                };
                put_at_point(&mut o, clock, goes);
                self.changes_to(o);
            }
            (VK_SPACE | VK_RETURN, Some(q)) if matches!(row(q).kind, Kind::Map) => {
                let e = &mut *self.st.borrow_mut();
                e.of_clock = !e.of_clock;
                let _ = e.paint();
            }
            (VK_SPACE | VK_RETURN, Some(q)) if matches!(row(q).kind, Kind::Tongue) => self.choose_language(q),
            (VK_TAB | VK_UP | VK_DOWN, _) => {
                let rises = vk == VK_UP || vk == VK_TAB && shift;
                let e = &mut *self.st.borrow_mut();
                let v = e.seen_ones();
                // The search counts as the position before the first.
                let n = v.len() + 1;
                let i = focused.and_then(|f| v.iter().position(|q| *q == f)).map_or(0, |i| i + 1);
                match (i + if rises { n - 1 } else { 1 }) % n {
                    0 => {
                        e.focused = None;
                        let _ = e.paint();
                    }
                    i => e.focus_on(i - 1),
                }
            }
            (VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN, Some(q)) => {
                let l = row(q);
                let (v, n) = ((l.read)(&o), l.how_many_of());
                self.change(
                    q,
                    match vk {
                        VK_LEFT => v.saturating_sub(1),
                        VK_RIGHT => (v + 1).min(n - 1),
                        _ if matches!(l.kind, Kind::Slide(..)) => v,
                        _ => (v + 1) % n,
                    },
                );
            }
            (VK_LEFT | VK_RIGHT, None) => self.st.borrow_mut().edit(|b| b.step(vk == VK_RIGHT, ctrl, shift)),
            (VK_HOME, None) => self.st.borrow_mut().edit(|b| b.go_to(0, shift)),
            (VK_END, None) => self.st.borrow_mut().edit(|b| b.go_to(b.text.len(), shift)),
            (VK_DELETE, None) => self.st.borrow_mut().edit(|b| b.erase(true, ctrl)),
            _ => return false,
        }
        true
    }
    fn write_out(&self, unit: u16) {
        // Windows already translates Ctrl+letter.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const ERASE: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const ERASE_WORD: u16 = 127;
        let focused = self.st.borrow().focused.is_some();
        match unit {
            // Space already acted on the selected row.
            32 if focused => {}
            CTRL_A => self.st.borrow_mut().edit(TextEdit::select_all),
            CTRL_Z => self.st.borrow_mut().edit(TextEdit::undo),
            CTRL_C | CTRL_X => {
                let s = self.st.borrow().query.selected().to_string();
                if !s.is_empty() && doca_search::copy_out(&s).is_ok() && unit == CTRL_X {
                    self.st.borrow_mut().edit(|b| b.erase(false, false));
                }
            }
            CTRL_V => {
                if let Some(s) = doca_search::clip_item() {
                    self.st.borrow_mut().edit(|b| b.paste(s, MAXIMUM));
                }
            }
            ERASE | ERASE_WORD => self.st.borrow_mut().edit(|b| b.erase(false, unit == ERASE_WORD)),
            _ => {
                // shortcut: letters outside the basic plane (emoji) don't go in; no setting has one in its name.
                if let Some(c) = char::from_u32(unit.into()).filter(|c| !c.is_control()) {
                    self.st.borrow_mut().edit(|b| b.insert(c.encode_utf8(&mut [0; 4]), MAXIMUM));
                }
            }
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let point = || {
            let k = self.st.borrow().scale;
            (lp.0 as i16 as f32 / k - MARGIN, (lp.0 >> 16) as i16 as f32 / k - MARGIN)
        };
        match m {
            WM_CLOSE => self.close(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.before.take();
                if !self.discreet.get() {
                    self.close();
                }
            }
            _ if !self.is_open.get() => return None,
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_CHAR => self.write_out(wp.0 as u16),
            WM_MOUSEWHEEL => self.st.borrow_mut().scroll_by(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }),
            WM_MOUSEMOVE => {
                let (x, y) = point();
                self.move_by(x, y);
            }
            WM_MOUSELEAVE => {
                let e = &mut *self.st.borrow_mut();
                if e.under_pointer.take().is_some() {
                    let _ = e.paint();
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                self.go_down(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                self.go_up(x, y);
            }
            WM_CAPTURECHANGED => {
                let e = &mut *self.st.borrow_mut();
                if e.pressed.take().is_some() && e.in_hand.take().is_some() {
                    let _ = e.paint();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Internal;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDES: [Side; 4] = [Side::Bottom, Side::Top, Side::Left, Side::Right];

    fn all_of() -> Vec<Which> {
        (0..GROUPS.len()).flat_map(|g| seen_ones(g, "")).collect()
    }

    #[test]
    fn everything_has_a_translation() {
        let mut texts: Vec<&str> = PALETTE_COLORS.iter().map(|c| c.1).collect();
        for (group, _, rows) in GROUPS {
            texts.push(group);
            for l in rows {
                texts.extend([l.name, l.words]);
                match l.kind {
                    Kind::Choice(v) => texts.extend(v),
                    Kind::Opens(name, _) | Kind::Asks(name, _) => texts.push(name),
                    _ => {}
                }
            }
        }
        let remaining: Vec<_> = texts.iter().filter(|s| **s != "Doca" && !doca_i18n::missing(s).is_empty()).collect();
        assert!(remaining.is_empty(), "{remaining:#?}");
    }

    #[test]
    fn each_value_round_trips() {
        for side in SIDES {
            for q in all_of() {
                let l = row(q);
                for v in 0..l.how_many_of() {
                    // On different lines: on the same one, the clock only stays at the ends.
                    let mut o = Options { side, clock_row: 1, ..Default::default() };
                    (l.put)(&mut o, v);
                    assert_eq!((l.read)(&o), v, "{} {side:?}", l.name);
                }
            }
        }
    }

    #[test]
    fn each_orientation_remembers_its_place() {
        let mut o = Options { side: Side::Top, column: -1, row: 1, joint: Joint::Above, ..Default::default() };
        let before = o.placement();
        o.orient(true);
        assert_eq!((o.side, o.column, o.row, o.joint), (Side::Left, 0, 0, Joint::Absent));
        put_at_point(&mut o, false, (4, 2));
        assert_eq!((o.side, o.row, point(&o, true)), (Side::Right, 0, (0, 4)), "the clock's one doesn't leave the left");
        o.orient(false);
        assert_eq!(o.placement(), before);
        o.orient(true);
        assert_eq!(o.side, Side::Right);
    }

    #[test]
    fn in_the_thumbnail_each_point_is_its_own() {
        let screen = rect(100.0, 50.0, 270.0, 152.0);
        for (upright, mode) in [false, true].into_iter().flat_map(|e| COLLAPSE.map(|m| (e, m))) {
            for clock in [false, true] {
                for i in 0..25 {
                    let mut o = Options { icons: mode, clock: mode, ..Default::default() };
                    o.orient(upright);
                    // The other one in a corner where it doesn't get in this point's way.
                    let wants = (i % 5, i / 5);
                    let far = if upright { ((wants.0 + 2) % 5, 2) } else { (2, (wants.1 + 2) % 5) };
                    put_at_point(&mut o, !clock, far);
                    let mut n = o;
                    put_at_point(&mut n, clock, wants);
                    assert_eq!(point(&n, clock), wants, "{upright} {clock}");
                    let bars = mini(&n, screen);
                    assert!(bars.iter().all(|r| r.x >= screen.x && r.right() <= screen.right() && r.y >= screen.y && r.bottom() <= screen.bottom()), "{bars:?}");
                    // Dropped in the middle of where it is, it stays there.
                    let back_again = drop_on_mini(&n, screen, clock, bars[clock as usize].center_point());
                    assert_eq!(point(&back_again, clock), wants, "{upright} {clock}");
                    assert_eq!(back_again.joint, Joint::Absent);
                }
            }
        }
    }

    #[test]
    fn in_the_thumbnail_it_sticks_on_the_side_seen() {
        let screen = rect(0.0, 0.0, 270.0, 152.0);
        for side in SIDES {
            let o = Options { side, row: 1, clock_row: 4, ..Default::default() };
            let i = mini(&o, screen)[0];
            for (view, (x, y)) in [(1, (i.cx(), i.y - 5.0)), (2, (i.cx(), i.bottom() + 5.0)), (3, (i.x - 5.0, i.cy())), (4, (i.right() + 5.0, i.cy()))] {
                let n = drop_on_mini(&o, screen, true, (x, y));
                assert_eq!(joint_on_screen(side, n.joint), view, "{side:?}");
                let [icons, clock] = mini(&n, screen);
                assert_eq!(calc::side(icons, clock, 1.0, None), Some(JOINTS[view]));
            }
        }
    }

    #[test]
    fn search_finds_by_name_option_and_synonym() {
        let names = |b: &str| seen_ones(0, b).into_iter().map(|q| row(q).name).collect::<Vec<_>>();
        assert_eq!(names("opacidade"), ["Vidro"]);
        assert_eq!(names("orientacao"), ["Orientação"]);
        assert_eq!(names("escuro"), ["Tema"]);
        assert_eq!(names("juntar"), ["Juntar o relógio"]);
        assert!(names("xyz").is_empty() && names("esconder").len() == 3 && names(" ").len() == GROUPS[0].2.len());
    }

    /// What has a fixed width, in every language and with the font of every theme.
    #[test]
    fn texts_fit_with_every_face() {
        use smooth_compose::{Face, Gfx};
        let fonts = Gfx::fonts().unwrap();
        // The sidebars of both windows, the store's two forms and its card buttons.
        let beside = group_area(0).w - 42.0;
        let mut all: Vec<(&str, f32, u16, f32)> = GROUPS.iter().map(|g| (g.0, 12.5, 600, beside)).collect();
        all.extend(["Restaurar mesmo?", "Restaurar", "Criar"].map(|s| (s, 12.5, 400, beside)));
        all.extend(["Temas", "Widgets", "Instalados"].map(|s| (s, 12.5, 600, beside)));
        all.extend(["Compacto", "Completo"].map(|s| (s, 11.5, 600, 89.0)));
        all.extend(["Testar", "Adicionar", "Remover", "Atualizar", "Tentar de novo"].map(|s| (s, 12.0, 600, 106.0)));
        let mut over = vec![];
        for face in [Face::SYSTEM, Face::MONO, Face::SERIF, Face::TECHNICAL, Face::TERMINAL] {
            fonts.set_face(face);
            for &(name, size, weight, room) in &all {
                for (tag, text) in doca_i18n::in_every_language(name) {
                    let w = fonts.measure(text, size, weight, None).0;
                    if w > room {
                        over.push(format!("{tag} {}: {text} takes {w:.0} of {room}", face.text));
                    }
                }
            }
        }
        assert!(over.is_empty(), "{}", over.join("\n"));
    }

    #[test]
    fn rows_fit_and_each_answers_at_its_point() {
        assert!(area(FIT_IN - 1).bottom() <= HEIGHT);
        let mut e = State {
            scale: 1.0,
            o: Options::default(),
            update: Update::default(),
            amb: None,
            p: Palette::new(true, Color::WHITE, 0.7),
            layer_view: None,
            _style_of: None,
            _pane: None,
            under_pointer: None,
            pressed: None,
            maximum: *SIZES.end(),
            of_clock: false,
            in_hand: None,
            grip: (0.0, 0.0),
            certainty: false,
            group: 0,
            query: TextEdit::default(),
            spare: Cell::new(0.0),
            cursor: None,
            scrolled: 0,
            focused: None,
        };
        for g in 0..GROUPS.len() {
            e.group = g;
            assert_eq!(e.placements(0).len(), e.seen_ones().len(), "one group doesn't need to scroll");
            for (q, a) in e.placements(0) {
                if let Kind::Over = row(q).kind {
                    continue;
                }
                let c = row(q).control(a);
                assert!(c.y >= a.y && c.bottom() <= a.bottom() && c.x > a.x && c.right() <= a.right());
                assert!(matches!(e.at_place(c.x + 3.0, c.cy()), Some(Target::Value(v, _) | Target::Map(v)) if v == q), "{q:?}");
            }
            let a = group_area(g);
            assert_eq!(e.at_place(a.cx(), a.cy()), Some(Target::Group(g)));
        }
        assert_eq!(e.at_place(RESTORES.cx(), RESTORES.cy()), Some(Target::Restore));
        let magnifier = GROUPS[0].2.iter().find(|l| l.name == "Tamanho do zoom").unwrap();
        assert_eq!((magnifier.on_track(-50.0), magnifier.on_track(999.0)), (0, 9));
        assert_eq!((e.at_place(X.cx(), X.cy()), e.at_place(QUERY.cx(), QUERY.cy())), (Some(Target::Close), Some(Target::Query)));
    }
}
