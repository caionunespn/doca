//! Everything that is seen: the islands, the icons and the label. Measurements in physical pixels, with origin at the
//! windows' corner. Here things only get their targets; the compositor does the moving.
use crate::calc;
use crate::painting::{self, Corner, Piece};
use crate::pane::Pane;
use crate::preview::Preview;
use crate::side;
use doca_types::{Appearance, Collapse, ColorChoice, Corners, ItemDock, Joint, Mark, Options, Pane as Manner, Side, Zoom};
use smooth_compose::glass::{fade, go, scale, ui_color};
use smooth_compose::parts::{glide, Frame};
use smooth_compose::play::hop;
use smooth_compose::wallpaper;
use smooth_compose::{Align, Backdrop, Gfx, GlassStyle, Layer, TextStyle};
use smooth_motion::{Motion, Spring};
use smooth_shapes::color::{accent_bgra, rgb, Color, Contrast, Palette};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub const LAUNCHER: &str = "\u{1}lancador";
const DASH: &str = "\u{1}traco";

/// `None` when there is no color, or when it depends on the music cover.
pub fn tone(c: ColorChoice) -> Option<Color> {
    Some(match c {
        ColorChoice::Absent | ColorChoice::Cover => return None,
        ColorChoice::Blue => rgb(0x2f7bff),
        ColorChoice::Purple => rgb(0x8a4dff),
        ColorChoice::Pink => rgb(0xff4f9a),
        ColorChoice::Red => rgb(0xf0383f),
        ColorChoice::Orange => rgb(0xff8a1f),
        ColorChoice::Green => rgb(0x1fb866),
    })
}

/// What changes when the monitor or theme changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambience {
    /// Of the monitor, in screen coordinates.
    pub x: i32,
    pub background: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub is_dark: bool,
    pub transparent: bool,
    pub highlight_text: Color,
    /// The Windows contrast theme, which rules over the rest.
    pub contrast: Option<Contrast>,
    pub is_calm: bool,
    /// The dots the bars are dragged by.
    pub grips: bool,
    /// How far the dock is above its normal place, in pixels.
    pub rises: i32,
    pub manner: Appearance,
    /// Upright, the monitor above is seen turned: `width` is the length of the side.
    pub side: Side,
    /// The real monitor, on screen: x, y, width and height.
    pub screen: (i32, i32, i32, i32),
}

impl Ambience {
    pub fn upright(&self) -> bool {
        self.side.upright()
    }
    /// The same monitor for a small window, which is never turned.
    pub fn lying(self) -> Ambience {
        let (x, y, width, height) = self.screen;
        Ambience { x, background: y + height, width, height, side: Side::Bottom, ..self }
    }
    /// Upright, the preview and the label ask for more space away from the edge.
    fn metrics(&self) -> Metrics {
        let m = Metrics::new_ones(self.width, self.scale, self.grows(), self.upright());
        Metrics { grip: if self.grips { m.grip } else { 0.0 }, ..m }
    }
    /// The top of the dock windows, with `gap` free pixels below them.
    pub fn top_y(&self, gap: i32, m: &Metrics) -> i32 {
        self.background - self.rises - gap - m.height as i32
    }
    /// How much the wave spreads the icons.
    fn magnifier(&self) -> f32 {
        if self.manner.zoom == Zoom::Wave {
            self.grows()
        } else {
            0.0
        }
    }
    /// How much the pointed icon grows. Alone, only up to the gap between it and its neighbors.
    fn grows(&self) -> f32 {
        let entire = f32::from(self.manner.magnifier.min(90)) / 100.0;
        if self.manner.zoom == Zoom::Wave {
            entire
        } else {
            entire * 0.4
        }
    }
    /// The radius of an `r` logical pixel corner on a pane `tall` high.
    pub fn corner(&self, r: f32, tall: f32) -> f32 {
        let k = match self.manner.corners {
            Corners::Square => 0.3,
            Corners::Regular => 1.0,
            Corners::Rounded => 1.6,
        };
        ((r * k).min(tall / 2.0) * self.scale).round()
    }
    /// The colors, with `more` body in the glass beyond the chosen one.
    pub(crate) fn palette_colors(&self, more: f32, cover: Option<Color>) -> Palette {
        let strength = match self.manner.pane {
            Manner::Transparent => 0.3,
            Manner::Normal => 0.44,
            Manner::Frosted => 0.82,
        } + if self.is_dark { 0.02 } else { -0.02 };
        let mut p = Palette::under(self.contrast, self.is_dark, self.highlight_text, strength + more);
        let which = if self.manner.color == ColorChoice::Cover { cover } else { tone(self.manner.color) };
        let Some(color) = which else { return p };
        if p.is_contrast {
            return p;
        }
        // Little in light and only up to halfway in dark, so text stays readable.
        let tints = |c: Color| c.mix(color.alpha(c.a), if self.is_dark { 0.42 } else { 0.28 });
        p.tint = (tints(p.tint.0), tints(p.tint.1));
        p
    }
    /// How far the icon bar goes up to dock at the opposite edge, with the same margin.
    pub fn filled(&self) -> i32 {
        let m = self.metrics();
        (self.height - (2.0 * m.gap + m.island) as i32).max(0)
    }
    /// Same for the clock bar, which is thinner. Upright, it follows the icons' axis, and the math is theirs.
    pub fn clock_filled(&self) -> i32 {
        let m = self.metrics();
        if self.upright() {
            self.filled()
        } else {
            self.filled() + (m.island - painting::STATUS_HEIGHT * self.scale) as i32
        }
    }
    /// The clock bar height: in line with the icons, theirs.
    pub fn clock_rise(&self, o: &Options) -> i32 {
        calc::row(o.clock_row, if o.row == o.clock_row { self.filled() } else { self.clock_filled() })
    }
}

/// Measurements in physical pixels, integers so edges come out sharp.
#[derive(Clone, Copy)]
pub struct Metrics {
    pub width: f32,
    pub height: f32,
    pub gap: f32,
    pub island: f32,
    icon: f32,
    cell_size: f32,
    dash: f32,
    pub indent: f32,
    /// The dock's grab area, before the first icon.
    grip: f32,
    /// Side at which icons are painted: that of the most magnified icon.
    larger: f32,
    /// Where the icons stand.
    ground: f32,
    /// Bottom of the islands.
    pub background: f32,
}

impl Metrics {
    /// `magnifier` is how much the icon under the pointer grows.
    pub fn new_ones(width: i32, k: f32, magnifier: f32, upright: bool) -> Metrics {
        let q = |v: f32| (v * k).round();
        // Fits the window preview, with its shadow.
        let height = q(if upright { 420.0 } else { 330.0 });
        let gap = q(11.0);
        let background = height - gap;
        Metrics {
            width: width as f32,
            height,
            gap,
            island: q(70.0),
            icon: q(48.0),
            cell_size: q(48.0) + q(8.0),
            dash: q(18.0),
            indent: q(6.0),
            grip: q(12.0),
            larger: q(48.0 * (1.0 + magnifier)),
            // Upright there is no floor: the icons sit in the middle of the glass.
            ground: background - q(if upright { 11.0 } else { 13.0 }),
            background,
        }
    }
    /// How far an icon on the floor is from the middle of the glass: without the open dots, the floor doesn't need to
    /// be tall.
    fn lift_to_middle(&self, fits: f32) -> f32 {
        (self.background - self.island / 2.0 - (self.ground - (self.icon * fits).round() / 2.0)).round()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Launcher,
    App,
    Dash,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WhereTo {
    Column(i8),
    LetsGo(f32),
}

pub struct Elem {
    pub key_id: String,
    pub kind: Kind,
    props: CompositionPropertySet,
    home: ContainerVisual,
    inside: ContainerVisual,
    /// Inside it, what has to stay upright with the dock turned.
    foot: ContainerVisual,
    layer_view: Option<Layer>,
    /// The count, the badge and the progress, only while there is one.
    mark: Option<Layer>,
    point: Option<SpriteVisual>,
    /// The black silhouette, which darkens the pressed icon.
    is_dark: Option<SpriteVisual>,
    /// Where they are heading, at rest.
    c: f32,
    w: f32,
    leaving: Option<Instant>,
}

pub struct Scene {
    gfx: Rc<Gfx>,
    pub m: Metrics,
    pub amb: Ambience,
    pub motion: Motion,
    p: Palette,
    /// Dominant color of the cover of the music playing.
    cover_color: Option<Color>,
    /// Turns everything when the dock stands upright.
    pub screen: ContainerVisual,
    /// Where the bar in hand will end up if dropped.
    ghost: Frame,
    /// Slides off screen with everything inside.
    pub stage: ContainerVisual,
    /// What the expressions call `l`: the lens (x, k, r), the island (a, b), how far it is shifted sideways (dx), the
    /// dock's top on the monitor (t), the clock bar's (u) and the scale while resizing (s).
    lens: CompositionPropertySet,
    /// The blurred wallpaper, which doesn't change when only the dock changes.
    pub wallpaper: Option<CompositionBrush>,
    /// The icon bar and the clock bar, which leave the screen each on its own.
    bars: [ContainerVisual; 2],
    icons: ContainerVisual,
    dots: ContainerVisual,
    mark: Layer,
    island: Pane,
    right_side: Pane,
    middle_point: ContainerVisual,
    status_sheet: Layer,
    highlighter: Frame,
    _grip: [Layer; 2],
    /// The clock bar's grip dots, which disappear when it is collapsed and snapped: then it is moved by the icons'
    /// ones.
    clock_grip: ContainerVisual,
    margin: f32,
    /// The line between the two when they are joined.
    boundary: SpriteVisual,
    tag: Pane,
    tag_sheet: Layer,
    tag_foot: ContainerVisual,
    /// Of its text, in pixels.
    hint_width: f32,
    /// How far the clock bar content is shifted sideways: collapsed, only the time stays in its small window.
    runs: f32,
    spare: f32,
    pub preview: Preview,
    _styles: [GlassStyle; 2],
    pub elems: Vec<Elem>,
    /// Edges of the center island at rest.
    a: f32,
    b: f32,
    /// How much the icons shrank to fit; 1 is normal.
    fits: f32,
    /// Only the first icon in view.
    pub compact: bool,
    /// How far the icons move down to sit in the middle of the glass.
    goes_down: f32,
    pub pieces: Vec<(Piece, Rect)>,
    pub status_rect: Rect,
    /// Only the time of the right island is in view.
    pub hour_only: bool,
    /// Its open width, in logical pixels, unrounded.
    logical_clock: f32,
    /// Its place when open.
    pub whole: Rect,
    /// The clock bar's point, and how far it is above its normal place.
    pub clock_where: WhereTo,
    pub raise_clock: i32,
    /// The two bars are on the same line, and the icon one moves aside.
    pub joined: bool,
    /// What the icon bar leaves free on the left and right.
    reservation: (f32, f32),
    clock_top: f32,
    /// The two are one, with the clock on this side.
    pub joint: Joint,
    /// Where it would snap if dropped now.
    pub near: Option<Joint>,
    /// The clock pane's `x`, `m` and `n`, and the icon pane's numbers, to animate only what changes.
    held: (f32, f32, f32),
    plate: [f32; 6],
    /// The middle of the screen for the icon island, counting what the clock takes from one side.
    pub normal: f32,
    /// The point where the island sits, or its middle while it is in hand or on its way to one.
    pub where_to: WhereTo,
    /// The middle of the island: now, and the smallest and largest that fit on screen.
    pub island_center: f32,
    pub limits: (f32, f32),
    /// Half the island width: the current one, and when collapsed to the first icon.
    half: f32,
    half_collapsed: f32,
    /// The island lives collapsed, so the screen points are those of the first icon.
    pub only_the_first: bool,
    pub over: bool,
    /// The pointer just left, and the lens is still shrinking where it was.
    left_already: Option<Instant>,
    /// Where the pointer put the lens.
    eye: f32,
    /// The icon that grew alone.
    focused: Option<String>,
    /// When the icons started coming out from behind the first.
    did_open: Option<Instant>,
    /// The icon in hand, which `arrange` doesn't move into place.
    pub loose: Option<String>,
    /// How far the island is to the right of the monitor's middle.
    dx: f32,
    /// The two parts of `dx`: the point it is heading to with a spring, and what the hand moved since then.
    point: f32,
    hand: f32,
    top_y: f32,
    /// How stretched the scene is.
    s: f32,
    hint: Option<(String, f32)>,
}

/// Fills the frames between one mouse message and the next, with no noticeable lag.
pub const FOLLOWS: Spring = Spring::new(110.0, 1.0);
/// How long the lens takes to fade after the pointer leaves.
const SHRINKS: Duration = Duration::from_millis(350);
/// What the icons take to almost reach their place when the bar opens.
const OPENS: Duration = Duration::from_millis(150);
const CLEANUP: Duration = Duration::from_millis(500);

fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

impl Scene {
    /// `wallpaper` is the previous scene's, if the wallpaper and monitor are the same.
    pub fn new_one(gfx: &Rc<Gfx>, amb: Ambience, wallpaper: Option<CompositionBrush>) -> Result<Scene> {
        let c = &gfx.compositor;
        let k = amb.scale;
        let m = amb.metrics();
        let area = (m.width, m.height);
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let p = amb.palette_colors(0.0, None);

        let lens = c.CreatePropertySet()?;
        for (n, v) in [
            (h!("x"), 0.0),
            (h!("o"), 0.0),
            (h!("q"), 0.0),
            (h!("k"), 0.0),
            (h!("r"), calc::REACH * m.cell_size),
            (h!("a"), m.width / 2.0),
            (h!("b"), m.width / 2.0),
            (h!("i"), 0.0),
            (h!("j"), 0.0),
            (h!("z"), m.icon),
            (h!("dx"), 0.0),
            (h!("dp"), 0.0),
            (h!("dm"), 0.0),
            (h!("t"), 0.0),
            (h!("u"), 0.0),
            (h!("v"), 0.0),
            (h!("cm"), 0.0),
            (h!("cx"), 0.0),
            (h!("cy"), m.height),
            (h!("s"), 1.0),
            (h!("dy"), 0.0),
        ] {
            lens.InsertScalar(n, v)?;
        }
        for (n, u) in [(h!("i"), "l.a"), (h!("j"), "l.b")] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(calc::formula(u)))?;
            e.SetReferenceParameter(h!("l"), &lens)?;
            lens.StartAnimation(n, &e)?;
        }
        for (n, u) in [(h!("dx"), h!("l.dp + l.dm")), (h!("x"), h!("l.o + l.q"))] {
            let e = c.CreateExpressionAnimationWithExpression(u)?;
            e.SetReferenceParameter(h!("l"), &lens)?;
            lens.StartAnimation(n, &e)?;
        }
        // shortcut: upright without Windows transparency effects the glass is flat; the wallpaper would have to be
        // turned too.
        let wallpaper = if amb.transparent || amb.side != Side::Bottom {
            None
        } else {
            wallpaper.or_else(|| wallpaper::blurred(gfx, m.width, amb.height as f32).and_then(|l| l.stretch().and_then(|_| l.brush().cast())).ok())
        };
        let background = || match &wallpaper {
            _ if amb.transparent => Backdrop::Live,
            Some(b) => Backdrop::Wallpaper(b.clone()),
            None => Backdrop::Solid,
        };
        let strength = if amb.is_dark { 0.85 } else { 0.5 };
        // The label shadow is smaller: it is one line tall.
        let styles = [GlassStyle::new(gfx, background(), k, strength)?, GlassStyle::new(gfx, background(), k * 0.4, strength)?];
        let screen = amb.height as f32;
        // With the clock snapped, the icon pane is the pane of both: `e` and `d` are what it takes from the sides, and
        // `p`, its width when it is above or below. Above (`v`), it rises with the growing icon.
        let plate = ["((l.i + l.j - Max(l.j - l.i, g.p)) / 2 - g.e)", "(g.y - l.v * l.k * l.z)", "(Max(l.j - l.i, g.p) + g.e + g.d)", "(g.h + l.v * l.k * l.z)"];
        let island = Pane::fresh(gfx, area, screen, "l.dx", "l.t", plate, &lens, &styles[0], &p)?;
        let right_side = Pane::fresh(gfx, area, screen, "0", "(l.u - l.v * l.k * l.z)", ["(g.x + g.m * (l.dx + l.i * (1 - g.n) + l.j * g.n))", "g.y", "g.w", "g.h"], &lens, &styles[0], &p)?;
        let strong = amb.palette_colors(0.2, None);
        let gap = m.gap;
        let middle = format!("Clamp({} + l.dx * g.x - g.w / 2, {gap}, {} - {gap} - g.w)", calc::formula("g.c"), m.width);
        let tag = Pane::fresh(gfx, area, screen, "0", "l.t", [&middle, "g.y", "g.w", "g.h"], &lens, &styles[1], &strong)?;
        let preview = Preview::new_one(gfx, &m, &amb, &lens, &styles[0], strong)?;
        for (v, n, x) in [
            (&island, h!("y"), m.background - m.island),
            (&island, h!("h"), m.island),
            (&island, h!("r"), amb.corner(22.0, 70.0)),
            (&right_side, h!("y"), m.background - (painting::STATUS_HEIGHT * k).round()),
            (&right_side, h!("h"), (painting::STATUS_HEIGHT * k).round()),
            (&right_side, h!("r"), amb.corner(17.0, painting::STATUS_HEIGHT)),
            (&tag, h!("h"), (28.0 * k).round()),
            (&tag, h!("r"), amb.corner(9.0, 28.0)),
        ] {
            v.props.InsertScalar(n, x)?;
        }
        tag.root.SetOpacity(0.0)?;

        let mark = gfx.layer()?;
        let d = (5.0 * k).round();
        mark.paint(d, d, 1.0, |q| q.circle(d / 2.0, d / 2.0, d / 2.0, p.text))?;

        let grip = gfx.layer()?;
        let (w, h) = (m.grip, (18.0 * k).round());
        if amb.grips {
            grip.paint(w / k, h / k, k, |q| painting::grip(q, q.area(), false, &p))?;
        }
        let e =
            c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3({}, {}, 0)", calc::formula(&format!("(l.a + {})", m.indent)), (m.background - (m.island + h) / 2.0).round())))?;
        e.SetReferenceParameter(h!("l"), &lens)?;
        grip.visual.StartAnimation(h!("Offset"), &e)?;

        let highlighter = Frame::new(gfx, (m.width, m.island), 0.0, p.text.alpha(0.10))?;
        let (status_sheet, tag_sheet) = (gfx.layer()?, gfx.layer()?);
        // Always painted whole: collapsing and opening just slides it behind the pane, with no repaint or flicker.
        let (run_on, status_foot, tag_foot) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        status_foot.SetTransformMatrix(side::unflip(amb.side, (painting::STATUS_HEIGHT * k).round()))?;
        status_foot.Children()?.InsertAtTop(&status_sheet.visual)?;
        run_on.Children()?.InsertAtTop(&status_foot)?;
        // The grip dots stay still at the end, and what slides fades before reaching them.
        let (h, grip_w) = ((painting::STATUS_HEIGHT * k).round(), (painting::TO_THE_GRIP * k).round());
        let (crop, grip_foot, clock_grip) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, gfx.layer()?);
        crop.SetClip(&c.CreateInsetClip()?)?;
        crop.Children()?.InsertAtTop(&run_on)?;
        let where_to = side::to_screen(amb.side, h / k, rect(painting::TO_THE_GRIP - 14.0, 0.0, 14.0, h / k));
        let (lw, lh) = if amb.upright() { (h / k, grip_w / k) } else { (grip_w / k, h / k) };
        clock_grip.paint(lw, lh, k, |q| painting::grip(q, where_to, amb.upright(), &p))?;
        grip_foot.SetIsVisible(amb.grips)?;
        grip_foot.SetTransformMatrix(side::unflip(amb.side, h))?;
        grip_foot.Children()?.InsertAtTop(&clock_grip.visual)?;
        for v in [&highlighter.visual.cast::<Visual>()?, &crop.cast()?, &grip_foot.cast()?] {
            right_side.window.Children()?.InsertAtTop(v)?;
        }
        for (v, n, f) in [(&run_on, h!("Offset"), "Vector3(g.o - g.i, 0, 0)"), (&crop, h!("Offset"), "Vector3(g.i, 0, 0)"), (&crop, h!("Size"), "Vector2(Max(g.w - g.i - g.f, 0), g.h)")] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("g"), &right_side.props)?;
            v.StartAnimation(n, &e)?;
        }
        right_side.props.InsertScalar(h!("i"), grip_w)?;
        let boundary = c.CreateSpriteVisual()?;
        boundary.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.soft(0.20)))?)?;
        boundary.SetOpacity(0.0)?;
        right_side.contents.Children()?.InsertAtTop(&boundary)?;
        tag_foot.Children()?.InsertAtTop(&tag_sheet.visual)?;
        tag.contents.Children()?.InsertAtTop(&tag_foot)?;

        let stage = c.CreateContainerVisual()?;
        let turns_into = c.CreateContainerVisual()?;
        turns_into.SetTransformMatrix(side::turns_into(amb.side, amb.height as f32))?;
        turns_into.Children()?.InsertAtTop(&stage)?;
        let ghost = Frame::new(gfx, (m.width, amb.height as f32), 0.0, p.accent.alpha(0.28))?;
        stage.Children()?.InsertAtBottom(&ghost.visual)?;
        let (icons, dots) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        // The preview goes underneath so its shadow doesn't darken the icons.
        let (middle_point, corner) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        for v in [&island.root.cast::<Visual>()?, &grip.visual.cast()?, &dots.cast()?, &icons.cast()?] {
            middle_point.Children()?.InsertAtTop(v)?;
        }
        corner.Children()?.InsertAtTop(&right_side.root)?;
        // The stage slides off screen; this one takes everything to the chosen height.
        let height = c.CreateContainerVisual()?;
        stage.Children()?.InsertAtTop(&height)?;
        let bars = [c.CreateContainerVisual()?, c.CreateContainerVisual()?];
        bars[0].Children()?.InsertAtTop(&middle_point)?;
        bars[1].Children()?.InsertAtTop(&corner)?;
        let clock_height = c.CreateContainerVisual()?;
        // Between the icon pane, which may be its own too, and the label.
        let tag_height = c.CreateContainerVisual()?;
        stage.Children()?.InsertAtTop(&clock_height)?;
        stage.Children()?.InsertAtTop(&tag_height)?;
        tag_height.Children()?.InsertAtTop(&tag.root)?;
        clock_height.Children()?.InsertAtTop(&bars[1])?;
        for v in [preview.root(), &bars[0]] {
            height.Children()?.InsertAtTop(v)?;
        }
        // While resizing, each island grows from the edge it is on; rebuilt, it stays in the same place.
        middle_point.SetCenterPoint(v3(m.width / 2.0, m.height))?;
        // Stuck, the clock bar grows around the same point as the icon bar, also while it moves.
        let corner_point = format!("Vector3(l.cm * ({} + l.dx) + l.cx, l.cy, 0)", m.width / 2.0);
        for (v, n, f) in [
            (&corner, h!("CenterPoint"), corner_point.as_str()),
            (&height, h!("Offset"), "Vector3(0, l.t, 0)"),
            (&tag_height, h!("Offset"), "Vector3(0, l.t, 0)"),
            (&clock_height, h!("Offset"), "Vector3(0, l.u - l.v * l.k * l.z, 0)"),
            (&middle_point, h!("Offset"), "Vector3(l.dx, 0, 0)"),
            (&icons, h!("Offset"), "Vector3(0, l.dy, 0)"),
            (&middle_point, h!("Scale"), "Vector3(l.s, l.s, 1)"),
            (&corner, h!("Scale"), "Vector3(l.s, l.s, 1)"),
        ] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("l"), &lens)?;
            v.StartAnimation(n, &e)?;
        }
        Ok(Scene {
            gfx: gfx.clone(),
            m,
            amb,
            motion,
            p,
            cover_color: None,
            screen: turns_into,
            ghost,
            stage,
            lens,
            wallpaper,
            bars,
            icons,
            dots,
            mark,
            island,
            right_side,
            middle_point,
            status_sheet,
            highlighter,
            _grip: [grip, clock_grip],
            clock_grip: grip_foot,
            margin: grip_w,
            boundary,
            tag,
            tag_sheet,
            tag_foot,
            hint_width: 0.0,
            runs: 0.0,
            spare: 0.0,
            preview,
            _styles: styles,
            elems: vec![],
            a: m.width / 2.0,
            b: m.width / 2.0,
            fits: 1.0,
            compact: false,
            goes_down: 0.0,
            pieces: vec![],
            status_rect: Rect::default(),
            hour_only: false,
            logical_clock: 0.0,
            whole: Rect::default(),
            clock_where: WhereTo::Column(2),
            raise_clock: 0,
            joined: true,
            reservation: (m.gap, m.gap),
            clock_top: 0.0,
            joint: Joint::Absent,
            near: None,
            held: (0.0, 0.0, 0.0),
            plate: [0.0; 6],
            normal: m.width / 2.0,
            where_to: WhereTo::Column(0),
            island_center: m.width / 2.0,
            limits: (m.width / 2.0, m.width / 2.0),
            half: 0.0,
            half_collapsed: 0.0,
            only_the_first: false,
            over: false,
            left_already: None,
            eye: 0.0,
            focused: None,
            did_open: None,
            loose: None,
            dx: 0.0,
            point: 0.0,
            hand: 0.0,
            top_y: 0.0,
            s: 1.0,
            hint: None,
        })
    }

    fn elem(&self, key_id: &str, kind: Kind, c0: f32) -> Result<Elem> {
        let c = &self.gfx.compositor;
        let m = &self.m;
        let props = c.CreatePropertySet()?;
        for (n, v) in [(h!("c"), c0), (h!("w"), 0.0), (h!("i"), 0.0), (h!("j"), 0.0), (h!("z"), 0.0)] {
            props.InsertScalar(n, v)?;
        }
        let turns_on = |o: &CompositionObject, name: &HSTRING, f: &str| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("e"), &props)?;
            e.SetReferenceParameter(h!("l"), &self.lens)?;
            o.StartAnimation(name, &e)
        };
        for (n, u) in [(h!("i"), "(e.c - e.w / 2)"), (h!("j"), "(e.c + e.w / 2)")] {
            turns_on(&props.cast()?, n, &calc::formula(u))?;
        }
        let (home, inside) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        home.Children()?.InsertAtTop(&inside)?;
        let foot = c.CreateContainerVisual()?;
        foot.SetTransformMatrix(side::unflip(self.amb.side, m.larger))?;
        inside.Children()?.InsertAtTop(&foot)?;
        let mut made = Elem {
            key_id: key_id.into(),
            kind,
            props: props.clone(),
            home: home.clone(),
            inside: inside.clone(),
            foot: foot.clone(),
            layer_view: None,
            mark: None,
            point: None,
            is_dark: None,
            c: c0,
            w: 0.0,
            leaving: None,
        };
        if kind == Kind::Dash {
            let (w, h) = ((1.0 * self.amb.scale).round(), (34.0 * self.amb.scale).round());
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: w, Y: h })?;
            v.SetBrush(&c.CreateColorBrushWithColor(ui_color(self.p.soft(0.20)))?)?;
            inside.Children()?.InsertAtTop(&v)?;
            turns_on(&home.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {} - l.z / 2, 0)", (w / 2.0).floor(), m.ground - (h / 2.0).round()))?;
            home.SetCenterPoint(v3(0.0, h / 2.0))?;
            turns_on(&home.cast()?, h!("Scale"), &format!("Vector3(1, l.z / {} * Min((e.j - e.i) / {}, 1), 1)", m.icon, m.dash * 0.8))?;
        } else {
            let s = m.larger;
            for v in [&home, &inside] {
                v.SetSize(Vector2 { X: s, Y: s })?;
                v.SetCenterPoint(v3(s / 2.0, s))?;
            }
            turns_on(&home.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {}, 0)", s / 2.0, m.ground - s))?;
            let f = m.icon / m.cell_size / s;
            turns_on(&home.cast()?, h!("Scale"), &format!("Vector3((e.j - e.i) * {f} * (1 + e.z), (e.j - e.i) * {f} * (1 + e.z), 1)"))?;
            let l = self.gfx.layer()?;
            foot.Children()?.InsertAtTop(&l.visual)?;
            let black = c.CreateMaskBrush()?;
            black.SetMask(l.brush())?;
            black.SetSource(&c.CreateColorBrushWithColor(ui_color(Color::BLACK.alpha(0.34)))?)?;
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: s, Y: s })?;
            v.SetBrush(&black)?;
            v.SetOpacity(0.0)?;
            foot.Children()?.InsertAtTop(&v)?;
            made.is_dark = Some(v);
            let d = (5.0 * self.amb.scale).round();
            let v = c.CreateSpriteVisual()?;
            v.SetSize(Vector2 { X: d, Y: d })?;
            v.SetCenterPoint(v3(d / 2.0, d / 2.0))?;
            v.SetBrush(self.mark.brush())?;
            v.SetOpacity(0.0)?;
            turns_on(&v.cast()?, h!("Offset"), &format!("Vector3((e.i + e.j) / 2 - {}, {}, 0)", d / 2.0, (m.background - 6.5 * self.amb.scale - d / 2.0).round()))?;
            self.dots.Children()?.InsertAtTop(&v)?;
            made.layer_view = Some(l);
            made.point = Some(v);
        }
        self.icons.Children()?.InsertAtTop(&home)?;
        Ok(made)
    }

    /// Takes the island to the new list. `before` is the list on screen.
    pub fn items(&mut self, before: &[ItemDock], items: &[ItemDock], animate: bool) -> Result<()> {
        let mut wants: Vec<(&str, Kind, Option<&ItemDock>)> = vec![(LAUNCHER, Kind::Launcher, None)];
        for (i, it) in items.iter().enumerate() {
            if !it.pinned && items[..i].iter().all(|a| a.pinned) {
                wants.push((DASH, Kind::Dash, None));
            }
            wants.push((&it.app.id, Kind::App, Some(it)));
        }
        let order: Vec<String> = self.elems.iter().map(|e| e.key_id.clone()).collect();
        let mut stale = std::mem::take(&mut self.elems);
        let mut fresh_ones: Vec<Elem> = Vec::with_capacity(wants.len());
        for (key_id, kind, item) in wants {
            let e = match stale.iter().position(|e| e.key_id == key_id) {
                Some(i) => {
                    let mut e = stale.remove(i);
                    if e.leaving.take().is_some() {
                        fade(&e.home, None, 1.0, self.motion.content_in(), Duration::ZERO)?;
                    }
                    let was = before.iter().find(|a| a.app.id == key_id);
                    if let (Some(l), Some(it)) = (&e.layer_view, item) {
                        if !was.is_some_and(|a| a.app.name == it.app.name && same_icon(a, it)) {
                            self.paints(l, it)?;
                        }
                        if was.map(lit) != Some(lit(it)) {
                            self.light_up(&e, lit(it), animate)?;
                        }
                    }
                    if let Some(it) = item.filter(|it| was.is_none_or(|a| a.mark != it.mark)) {
                        self.paint_mark(&mut e, &it.mark)?;
                    }
                    e
                }
                None => {
                    let c0 = fresh_ones.last().map_or(self.a + self.m.indent + self.m.grip, |e| e.c + e.w / 2.0);
                    let mut e = self.elem(key_id, kind, c0)?;
                    match (&e.layer_view, item) {
                        (Some(l), Some(it)) => {
                            self.paints(l, it)?;
                            self.light_up(&e, lit(it), animate)?;
                        }
                        (Some(l), None) => l.paint(self.m.larger, self.m.larger, 1.0, |q| painting::launcher(q, self.amb.is_dark))?,
                        _ => {}
                    }
                    if let Some(it) = item {
                        self.paint_mark(&mut e, &it.mark)?;
                    }
                    if animate {
                        fade(&e.home, Some(0.0), 1.0, self.motion.content_in(), Duration::ZERO)?;
                    }
                    e
                }
            };
            fresh_ones.push(e);
        }
        // Whoever left stays in place, shrinking, until cleanup.
        for mut e in stale {
            let i = order.iter().position(|c| *c == e.key_id).unwrap_or(0);
            let after = order[..i].iter().rev().find_map(|c| fresh_ones.iter().position(|n| n.key_id == *c)).map_or(0, |n| n + 1);
            if e.leaving.is_none() {
                e.leaving = Some(Instant::now() + CLEANUP);
                fade(&e.home, None, 0.0, self.motion.content_in(), Duration::ZERO)?;
                self.light_up(&e, 0, true)?;
            }
            fresh_ones.insert(after, e);
        }
        self.elems = fresh_ones;
        self.arrange(if animate { self.motion.panel() } else { None })
    }

    fn paints(&self, l: &Layer, it: &ItemDock) -> Result<()> {
        l.paint(self.m.larger, self.m.larger, 1.0, |q| painting::icon(q, &it.app, it.icon.as_deref(), self.amb.is_dark))
    }

    fn paint_mark(&self, e: &mut Elem, m: &Mark) -> Result<()> {
        if *m == Mark::default() {
            if let Some(l) = e.mark.take() {
                e.foot.Children()?.Remove(&l.visual)?;
            }
            return Ok(());
        }
        if e.mark.is_none() {
            let l = self.gfx.layer()?;
            e.foot.Children()?.InsertAtTop(&l.visual)?;
            e.mark = Some(l);
        }
        e.mark.as_ref().map_or(Ok(()), |l| l.paint(self.m.larger, self.m.larger, 1.0, |q| painting::mark(q, m, &self.p)))
    }

    fn light_up(&self, e: &Elem, state: u8, animate: bool) -> Result<()> {
        let Some(v) = &e.point else { return Ok(()) };
        let t = if animate { self.motion.content_in() } else { Duration::ZERO };
        fade(v, None, [0.0, 0.6, 1.0][state as usize], t, Duration::ZERO)?;
        scale(v, None, [0.2, 0.8, 1.0][state as usize], if animate { self.motion.follow() } else { None }, Duration::ZERO)
    }

    /// Gives each one its place at rest; only animates what changes.
    pub fn arrange(&mut self, spring: Option<Spring>) -> Result<()> {
        let m = self.m;
        let stays = |e: &&Elem| e.leaving.is_none();
        let dashes = self.elems.iter().filter(stays).filter(|e| e.kind == Kind::Dash).count() as f32 * m.dash;
        let n = self.elems.iter().filter(stays).filter(|e| e.kind != Kind::Dash).count();
        let takes = match self.joint {
            Joint::Absent => self.reservation.0 + self.reservation.1,
            Joint::Above | Joint::Below => 2.0 * m.gap,
            // Counts it as open, or the icons would change size on collapse.
            _ => 2.0 * m.gap + self.whole.w,
        };
        let free = m.width - takes - 2.0 * (m.indent + m.grip) - dashes - self.amb.magnifier() * calc::REACH * m.cell_size;
        let cell_size = calc::cell_size(n, free, m.cell_size);
        let mut widths: Vec<f32> = self
            .elems
            .iter()
            .map(|e| match e.kind {
                _ if e.leaving.is_some() => 0.0,
                Kind::Dash => m.dash,
                _ => cell_size,
            })
            .collect();
        if self.compact {
            widths.iter_mut().zip(&self.elems).filter(|(_, e)| e.kind != Kind::Launcher).for_each(|(w, _)| *w = 0.0);
        }
        self.half_collapsed = (cell_size + 2.0 * (m.indent + m.grip)) / 2.0;
        // Collapsed or open, what is in view is what stays centered on the chosen point.
        self.half = (widths.iter().sum::<f32>() + 2.0 * (m.indent + m.grip)) / 2.0;
        let (centers, a, b) = calc::placements(&widths, m.width / 2.0, m.indent, m.grip);
        for ((e, c), w) in self.elems.iter_mut().zip(centers).zip(widths) {
            if e.c != c && self.loose.as_ref() != Some(&e.key_id) {
                go(&e.props, h!("c"), None, c, spring, Duration::ZERO)?;
            }
            e.c = c;
            if e.w != w {
                go(&e.props, h!("w"), None, w, spring, Duration::ZERO)?;
                e.w = w;
            }
        }
        for (n, was, v) in [(h!("a"), &mut self.a, a), (h!("b"), &mut self.b, b)] {
            if *was != v {
                go(&self.lens, n, None, v, spring, Duration::ZERO)?;
                *was = v;
            }
        }
        let fits = cell_size / m.cell_size;
        if std::mem::replace(&mut self.fits, fits) != fits {
            let z = (m.icon * fits).round();
            self.lens.InsertScalar(h!("r"), calc::REACH * cell_size)?;
            go(&self.lens, h!("z"), None, z, spring, Duration::ZERO)?;
        }
        let goes_down = if self.compact { m.lift_to_middle(fits) } else { 0.0 };
        if std::mem::replace(&mut self.goes_down, goes_down) != goes_down {
            go(&self.lens, h!("dy"), None, goes_down, spring, Duration::ZERO)?;
        }
        self.situate(spring)
    }

    /// Takes the island to `where_to`. Only one number changes, so it can be called on every hand move.
    pub fn situate(&mut self, spring: Option<Spring>) -> Result<()> {
        self.situate_with(1.0, spring)
    }
    fn situate_with(&mut self, s: f32, spring: Option<Spring>) -> Result<()> {
        let m = self.m;
        // On the clock side there is also room for what the magnification widens, so the icons don't go over it.
        let magnifier = self.amb.magnifier() * calc::REACH * m.cell_size / 2.0;
        let with_lens = |r: f32| if self.joint == Joint::Absent && r > m.gap { r + magnifier } else { r };
        let (left_side, right_side) = (with_lens(self.reservation.0), with_lens(self.reservation.1));
        let side_by_side = matches!(self.joint, Joint::Left | Joint::Right);
        // Side by side, the group is what stays in the middle.
        let normal = m.width / 2.0 + if side_by_side { (left_side - right_side) * s / 2.0 } else { 0.0 };
        // Above or below, the clock may be the wider one.
        let minimum_size = if matches!(self.joint, Joint::Above | Joint::Below) { self.whole.w / 2.0 } else { 0.0 };
        let limits = |half: f32| {
            let half = half.max(minimum_size);
            let (smaller, larger) = ((left_side + half) * s, m.width - (right_side + half) * s);
            if smaller <= larger {
                (smaller, larger)
            } else {
                ((smaller + larger) / 2.0, (smaller + larger) / 2.0)
            }
        };
        self.limits = limits(self.half);
        // With no room in the middle, stays as close to it as possible, with the icons the same size.
        let normal = normal.clamp(self.limits.0, self.limits.1);
        self.normal = normal;
        // Open, it centers on the same point it was on when collapsed, as far as the screen allows.
        let dots = limits(if self.only_the_first { self.half_collapsed } else { self.half });
        self.island_center = match self.where_to {
            WhereTo::Column(i) => calc::column(i, dots.0.min(normal), normal, dots.1.max(normal)).clamp(self.limits.0, self.limits.1),
            WhereTo::LetsGo(x) => x.clamp(self.limits.0, self.limits.1),
        }
        .round();
        let dx = self.island_center - m.width / 2.0;
        self.dx = dx;
        let point = if let WhereTo::LetsGo(_) = self.where_to { self.point } else { dx };
        for (n, was, v) in [(h!("dp"), &mut self.point, point), (h!("dm"), &mut self.hand, dx - point)] {
            if std::mem::replace(was, v) != v {
                go(&self.lens, n, None, v, spring, Duration::ZERO)?;
            }
        }
        self.situate_clock(spring)
    }
    /// Where the middle of the collapsed island is with the grab area at `x`.
    pub fn middle_in_hand(&self, x: f32) -> f32 {
        x + self.half_collapsed - self.m.indent - self.m.grip / 2.0
    }
    /// Shrinks to the first icon without the grab area, at `x`, leaving the hand.
    pub fn collapse_by_hand(&mut self, x: f32) -> Result<()> {
        let middle = self.middle_in_hand(x);
        self.where_to = WhereTo::LetsGo(middle);
        // With the same spring as the width, the edge in hand stays put while the other comes.
        self.point = middle - self.m.width / 2.0;
        go(&self.lens, h!("dp"), None, self.point, self.motion.panel(), Duration::ZERO)?;
        self.compact(true, true)
    }
    /// The top of the dock within the monitor.
    pub fn at_top(&mut self, y: f32, spring: Option<Spring>) -> Result<()> {
        if std::mem::replace(&mut self.top_y, y) != y {
            go(&self.lens, h!("t"), None, y, spring, Duration::ZERO)?;
        }
        Ok(())
    }
    /// Shows the dock `s` times larger without repainting anything, until the scene is rebuilt at that size.
    pub fn stretches(&mut self, s: f32, spring: Option<Spring>) -> Result<()> {
        // Asking for the same size again would make the spring stop midway and restart.
        if std::mem::replace(&mut self.s, s) != s {
            go(&self.lens, h!("s"), None, s, spring, Duration::ZERO)?;
        }
        self.situate_with(s, spring)
    }

    /// Removes from the tree whoever just left. Returns whether anyone is still pending.
    pub fn cleanup(&mut self) -> Result<bool> {
        let now = Instant::now();
        let mut missing = false;
        for e in self.elems.extract_if(.., |e| {
            missing |= e.leaving.is_some_and(|t| t > now);
            e.leaving.is_some_and(|t| t <= now)
        }) {
            self.icons.Children()?.Remove(&e.home)?;
            if let Some(p) = &e.point {
                self.dots.Children()?.Remove(p)?;
            }
        }
        Ok(missing)
    }
    pub fn has_leaving(&self) -> bool {
        self.elems.iter().any(|e| e.leaving.is_some())
    }

    /// Shrinks the dock to the first icon, or opens it again. At zero width the others vanish.
    pub fn compact(&mut self, sim: bool, animate: bool) -> Result<()> {
        self.did_open = (!sim && animate && self.compact).then(Instant::now);
        self.compact = sim;
        let t = if animate { self.motion.content_in() } else { Duration::ZERO };
        fade(&self.dots, None, f32::from(!sim), t, Duration::ZERO)?;
        // Doesn't overshoot when shrinking: on the way back, a wobble looks like a bug.
        self.arrange(if !animate {
            None
        } else if sim {
            self.motion.retreat()
        } else {
            self.motion.panel()
        })
    }

    pub(crate) fn strong_palette(&self) -> Palette {
        self.amb.palette_colors(0.2, self.cover_color)
    }

    /// With `spring`, the island stretches or shrinks to the new width.
    pub fn status(&mut self, s: Corner, spring: Option<Spring>) -> Result<()> {
        let cover_color = s.music.and_then(|m| m.cover.as_deref()).and_then(|i| accent_bgra(&i.bgra));
        if self.cover_color != cover_color {
            self.cover_color = cover_color;
            if self.amb.manner.color == ColorChoice::Cover {
                self.p = self.amb.palette_colors(0.0, cover_color);
                let strong = self.amb.palette_colors(0.2, cover_color);
                let c = &self.gfx.compositor;
                self.island.tint_with(c, &self.p)?;
                self.right_side.tint_with(c, &self.p)?;
                self.tag.tint_with(c, &strong)?;
                self.preview.tint_with(c, strong)?;
            }
        }
        let k = self.amb.scale;
        let (side, upright) = (self.amb.side, self.amb.upright());
        let (mut pieces, mut w) = painting::pieces(s, &self.gfx.shared, upright, self.amb.grips);
        let h = (painting::STATUS_HEIGHT * k).round();
        self.whole.w = (w * k).ceil();
        self.logical_clock = w;
        let seen_ones: Vec<_> = pieces.iter().filter(|p| p.0 != Piece::Grip).map(|(p, r)| (*p, side::to_screen(side, h / k, *r))).collect();
        let (lw, lh) = if upright { (h / k, self.whole.w / k) } else { (self.whole.w / k, h / k) };
        self.status_sheet.paint(lw, lh, k, |q| painting::status(q, s, &seen_ones, upright, &self.p, cover_color))?;
        // With only the time, the slack on the right matches the grip dots' and doesn't show the neighbor.
        let (mut runs, mut spare, mut margin) = (0.0, 0.0, (painting::clock_margin(!self.amb.grips) * k).round());
        let held_one = self.joint != Joint::Absent;
        let bare = held_one || !self.amb.grips;
        if self.hour_only {
            margin = (painting::clock_margin(bare) * k).round();
            spare = margin;
            let hour = |v: &[(Piece, Rect)]| v.iter().find(|p| p.0 == Piece::Clock).map_or(0.0, |p| p.1.x);
            let was = hour(&pieces);
            (pieces, w) = painting::hour_only(pieces, bare);
            runs = ((hour(&pieces) - was) * k).round();
        }
        fade(&self.clock_grip, None, f32::from(!(self.hour_only && held_one)), self.motion.content_in(), Duration::ZERO)?;
        let w = (w * k).ceil();
        self.pieces = pieces.into_iter().map(|(p, a)| (p, a.scale(k))).collect();
        self.status_rect.h = h;
        for (n, was, v) in [(h!("w"), &mut self.status_rect.w, w), (h!("o"), &mut self.runs, runs), (h!("f"), &mut self.spare, spare), (h!("i"), &mut self.margin, margin)] {
            if std::mem::replace(was, v) != v {
                go(&self.right_side.props, n, None, v, spring, Duration::ZERO)?;
            }
        }
        self.situate_clock(spring)?;
        self.detour(spring)
    }

    /// The chosen points for the two bars.
    pub fn placements(&mut self, o: &Options) -> Result<()> {
        self.where_to = WhereTo::Column(o.column);
        self.only_the_first = o.mode(false) == Collapse::One;
        self.joins(o.joint)?;
        self.near = None;
        self.joined = o.row == o.clock_row && o.joint == Joint::Absent;
        self.clock_where = WhereTo::Column(calc::column_of_clock(o.clock_column, self.joined));
        self.detour(None)
    }
    /// Snaps the two bars together, or separates them. The clock glass gives way to the icons', which grows up to it.
    pub fn joins(&mut self, how_to: Joint) -> Result<()> {
        if how_to != Joint::Absent && how_to != self.joint {
            let k = self.amb.scale;
            let (t, tall) = (k.round().max(1.0), (34.0 * k).round());
            let lying_one = |y: String| (format!("Vector3({}, {y}, 0)", 14.0 * k), format!("Vector2(Max(g.w - {}, 0), {t})", 28.0 * k));
            let upright = |x: String| (format!("Vector3({x}, (g.h - {tall}) / 2, 0)"), format!("Vector2({t}, {tall})"));
            let (where_to, measurement) = match how_to {
                Joint::Left => upright(format!("g.w - {t}")),
                Joint::Right => upright("0".into()),
                Joint::Above => lying_one(format!("g.h - {}", (3.0 * k).round())),
                _ => lying_one(format!("{}", (3.0 * k).round())),
            };
            for (n, f) in [(h!("Offset"), where_to), (h!("Size"), measurement)] {
                let e = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
                e.SetReferenceParameter(h!("g"), &self.right_side.props)?;
                self.boundary.StartAnimation(n, &e)?;
            }
        }
        self.joint = how_to;
        fade(&self.boundary, None, f32::from(how_to != Joint::Absent), self.motion.content_in(), Duration::ZERO)?;
        self.right_side.vanish(f32::from(how_to == Joint::Absent), self.motion.content_in())
    }
    /// Sees which side the two would snap on, with one of them in hand. The clock glass fades to signal it.
    pub fn dock_edges(&mut self) -> Result<()> {
        let icons = rect(self.a + self.dx, self.island_top(), self.b - self.a, self.m.background - self.island_top());
        let side = calc::side(icons, self.status_rect, 16.0 * self.amb.scale, self.near);
        if side.is_some() != std::mem::replace(&mut self.near, side).is_some() {
            self.right_side.vanish(if side.is_some() { 0.35 } else { 1.0 }, self.motion.content_in())?;
        }
        Ok(())
    }
    /// How much the clock adds to the icon bar's height.
    fn clock_extra(&self) -> f32 {
        self.status_rect.h - (4.0 * self.amb.scale).round()
    }
    /// The smallest `rises` of the icon bar, so the clock fits below it, and what it takes on top.
    pub fn stacks(&self) -> (i32, i32) {
        match self.joint {
            Joint::Below => (self.clock_extra() as i32, 0),
            Joint::Above => (0, self.clock_extra() as i32),
            _ => (0, 0),
        }
    }
    /// The visible glass around the icons, with the clock when they are joined.
    pub fn plate_rect(&self) -> Rect {
        let [y, h, e, d, p, _] = self.plate;
        let w = (self.b - self.a).max(p);
        rect((self.a + self.b - w) / 2.0 + self.dx - e, y, w + e + d, h)
    }
    fn dress_island(&mut self, spring: Option<Spring>) -> Result<()> {
        let m = self.m;
        let h = m.background - self.island_top();
        let (w, clock_extra) = (self.status_rect.w, self.clock_extra());
        let new_one = match self.joint {
            Joint::Absent => [m.background - h, h, 0.0, 0.0, 0.0, 0.0],
            Joint::Left => [m.background - h, h, w, 0.0, 0.0, 0.0],
            Joint::Right => [m.background - h, h, 0.0, w, 0.0, 0.0],
            Joint::Above => [m.background - h - clock_extra, h + clock_extra, 0.0, 0.0, w, 1.0],
            Joint::Below => [m.background - h, h + clock_extra, 0.0, 0.0, w, 0.0],
        };
        let was = std::mem::replace(&mut self.plate, new_one);
        for (i, n) in [h!("y"), h!("h"), h!("e"), h!("d"), h!("p"), h!("v")].into_iter().enumerate() {
            if was[i] != new_one[i] {
                go(if i == 5 { &self.lens } else { &self.island.props }, n, None, new_one[i], spring, Duration::ZERO)?;
            }
        }
        Ok(())
    }
    /// In hand, a bar passes anywhere; it's on release that the icon bar moves aside.
    pub fn release_both(&mut self) -> Result<()> {
        self.joined = false;
        self.detour(None)
    }
    fn detour(&mut self, spring: Option<Spring>) -> Result<()> {
        let f = self.m.gap;
        let reservation = match self.joint {
            // What is in view is what stays in the middle, also with both collapsed.
            Joint::Left => (f + self.status_rect.w, f),
            Joint::Right => (f, f + self.status_rect.w),
            Joint::Absent if self.joined => {
                let takes = self.whole.w + 2.0 * f;
                if matches!(self.clock_where, WhereTo::Column(..0)) {
                    (takes, f)
                } else {
                    (f, takes)
                }
            }
            _ => (f, f),
        };
        if std::mem::replace(&mut self.reservation, reservation) != reservation && !self.elems.is_empty() {
            self.arrange(spring.or(self.motion.panel()))?;
        }
        Ok(())
    }

    /// The smallest, normal and largest middle the clock bar can have.
    pub fn clock_limits(&self) -> (f32, f32, f32) {
        let tip = self.m.gap + self.whole.w / 2.0;
        (tip, self.m.width / 2.0, self.m.width - tip)
    }
    /// Upright, the clock bar, being thinner, moves this much to stay on the same axis as the icon bar.
    fn to_axis(&self) -> f32 {
        if self.amb.upright() {
            ((self.m.island - self.status_rect.h) / 2.0).round()
        } else {
            0.0
        }
    }
    /// How far the clock bar is above its normal place, seen where it is, joined or not.
    pub fn clock_seen(&self) -> i32 {
        self.amb.rises + (self.m.background - self.status_rect.bottom() - self.to_axis()) as i32
    }
    /// Where the clock bar would be in this column, as it is now, open or collapsed.
    pub fn clock_at_column(&self, i: i8) -> Rect {
        let l = self.clock_limits();
        let (w, visible) = (self.whole.w, self.status_rect.w);
        Rect { x: calc::column(i, l.0, l.1, l.2) - w / 2.0 + (w - visible) * support(i), ..self.status_rect }
    }
    /// The largest size, in percent, at which all icons still fit whole on a side with `width` pixels.
    pub fn largest_size(&self, width: i32, scale: f32) -> u8 {
        let calc_of = |t: fn(&Kind) -> bool| self.elems.iter().filter(|e| e.leaving.is_none() && t(&e.kind)).count() as f32;
        let icons = 56.0 * calc_of(|t| *t != Kind::Dash) + 18.0 * calc_of(|t| *t == Kind::Dash) + 36.0 + self.amb.magnifier() * calc::REACH * 56.0;
        let needs = match self.joint {
            Joint::Above | Joint::Below => icons.max(self.logical_clock) + 22.0,
            Joint::Absent if !self.joined => icons + 22.0,
            Joint::Absent => icons + self.logical_clock + 33.0,
            _ => icons + self.logical_clock + 22.0,
        };
        (width as f32 / (scale * needs) * 99.0).clamp(0.0, 255.0) as u8
    }
    /// Takes the clock bar to `clock_where`, at the height of `raise_clock`.
    pub fn situate_clock(&mut self, spring: Option<Spring>) -> Result<()> {
        let (m, w) = (self.m, self.whole.w);
        let l = self.clock_limits();
        // `support`: the edge that stays put when it shrinks to the time.
        let (middle, support) = match self.clock_where {
            WhereTo::Column(i) => (calc::column(i, l.0, l.1, l.2), support(i)),
            // In hand it may be collapsed, and goes as far as what is visible reaches.
            WhereTo::LetsGo(x) => (x.clamp(m.gap + self.status_rect.w / 2.0, m.width - m.gap - self.status_rect.w / 2.0), 0.5),
        };
        let (h, visible) = (self.status_rect.h, self.status_rect.w);
        // Stuck, the position is counted from one edge of the island (`n`: 0 left, 1 right), which moves with the
        // lens.
        let (x, y, gx, held, n, support) = match self.joint {
            // The math starts at the top of the icon bar.
            Joint::Absent => {
                let x = (middle - w / 2.0).round();
                (x, m.background - h - self.to_axis() + (self.amb.rises - self.raise_clock) as f32, (x + (w - visible) * support).round(), 0.0, 0.0, support)
            }
            j => {
                let r = self.stuck(j);
                let (gx, n, support) = match j {
                    Joint::Left => (-visible, 0.0, 1.0),
                    Joint::Right => (0.0, 1.0, 0.0),
                    _ => (-visible / 2.0, 0.5, 0.5),
                };
                (r.x, r.y, gx, 1.0, n, support)
            }
        };
        let middle_point = match support {
            0.5 => middle,
            _ => m.width * support,
        };
        // The bottom of the group stays put; with the clock below, the bottom is its.
        let foot = m.height + self.stacks().0 as f32;
        self.middle_point.SetCenterPoint(v3(m.width / 2.0, foot))?;
        let top_y = self.top_y + y - (m.background - h);
        let (cm, cx, cy) = if held == 1.0 { (1.0, 0.0, foot - (top_y - self.top_y)) } else { (0.0, middle_point, m.height + self.to_axis()) };
        for (n, v) in [(h!("cm"), cm), (h!("cx"), cx), (h!("cy"), cy)] {
            self.lens.InsertScalar(n, v)?;
        }
        let was = std::mem::replace(&mut self.held, (gx, held, n));
        if was.2 != n {
            self.right_side.props.InsertScalar(h!("n"), n)?;
        }
        for (name, was, v) in [(h!("x"), was.0, gx), (h!("m"), was.1, held)] {
            if was != v {
                go(&self.right_side.props, name, None, v, spring, Duration::ZERO)?;
            }
        }
        self.clock_at_top(top_y, spring)?;
        // With the pointer on the icons, what is above them rises.
        let y = if self.over && self.joint == Joint::Above { y - self.amb.magnifier() * m.icon * self.fits } else { y };
        self.whole = rect(x, y, w, h);
        (self.status_rect.x, self.status_rect.y) = (x + (w - visible) * support, y);
        self.dress_island(spring)
    }
    /// The place of the clock bar, open, snapped to this side of the icons.
    pub fn stuck(&self, how_to: Joint) -> Rect {
        let (a, b, top_y) = (self.a + self.dx, self.b + self.dx, self.island_top());
        let (w, h, background) = (self.whole.w, self.status_rect.h, self.m.background);
        let in_the_middle = background - ((background - top_y + h) / 2.0).round();
        let (x, y) = match how_to {
            Joint::Left => (a - w, in_the_middle),
            Joint::Right => (b, in_the_middle),
            Joint::Above => ((a + b - w) / 2.0, top_y - self.clock_extra()),
            _ => ((a + b - w) / 2.0, background - h + self.clock_extra()),
        };
        rect(x, y, w, h)
    }
    /// Shows where the bar in hand will end up, in monitor pixels, or stops showing.
    pub fn destination(&self, r: Option<Rect>) -> Result<()> {
        match r {
            Some(r) => self.ghost.go(r, self.amb.corner(20.0, r.h / self.amb.scale), self.motion.follow(), self.motion.content_in()),
            None => self.ghost.hide(self.motion.content_in()),
        }
    }
    /// The top of the clock bar within the monitor.
    fn clock_at_top(&mut self, y: f32, spring: Option<Spring>) -> Result<()> {
        if std::mem::replace(&mut self.clock_top, y) != y {
            go(&self.lens, h!("u"), None, y, spring, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The stretch of the screen's bottom edge that calls the clock bar.
    pub fn edge_span(&self) -> (f32, f32) {
        let (r, f) = (self.whole, self.m.gap + 1.0);
        (if r.x <= f { 0.0 } else { r.x }, if r.right() >= self.m.width - f { self.m.width } else { r.right() })
    }
    /// Which bars this point calls, the icon one and the clock one.
    pub fn bars_at(&self, x: f32, y: f32, strip: f32) -> [bool; 2] {
        let r = self.status_rect;
        let on_clock = match self.joint {
            Joint::Absent => None,
            Joint::Left => Some(x < r.right()),
            Joint::Right => Some(x >= r.x),
            Joint::Above => Some(y < r.bottom()),
            Joint::Below => Some(y >= r.y),
        };
        if let Some(sim) = on_clock {
            let on_preview = self.preview.owner_window.is_some() && self.preview.ret.contains(x, y);
            return [!sim || on_preview, sim && !on_preview];
        }
        if self.preview.owner_window.is_some() && self.preview.ret.contains(x, y) {
            return [true, false];
        }
        let (de, until) = self.edge_span();
        let in_span = x >= de && x < until;
        if y >= self.m.height + self.amb.rises as f32 - strip {
            // One above the other, the same piece of edge belongs to both.
            return [!in_span || !self.joined, in_span];
        }
        let in_her = in_span && y >= self.whole.y && (self.raise_clock == 0 || y < self.whole.bottom());
        [!in_her, in_her]
    }

    /// The center island that takes the pointer. With the pointer on it, goes up to the top of the magnified icon.
    pub fn target(&self) -> Rect {
        let y = if self.over { self.grown_top() } else { self.island_top() };
        rect(self.a + self.dx, y, self.b - self.a, self.m.background - y)
    }
    /// The middle of the center island.
    pub fn middle(&self) -> f32 {
        (self.a + self.b) / 2.0 + self.dx
    }
    /// The point is on the dock's grab area.
    pub fn on_grip(&self, x: f32) -> bool {
        (self.a + self.m.indent..self.a + self.m.indent + self.m.grip).contains(&(x - self.dx))
    }
    pub fn island_top(&self) -> f32 {
        self.m.background - self.m.island + self.m.icon * (1.0 - self.fits)
    }
    pub fn grown_top(&self) -> f32 {
        self.m.ground - self.m.larger * self.fits
    }
    /// Where icon `i` rests.
    pub fn elem_area(&self, i: usize) -> Rect {
        let (e, y) = (&self.elems[i], self.island_top());
        rect(e.c + self.dx - e.w / 2.0, y, e.w, self.m.background - y)
    }
    pub fn elem_at(&self, x: f32) -> Option<usize> {
        calc::adjustment(x - self.dx, self.elems.iter().map(|e| (e.c, e.w)))
    }
    pub fn part_at(&self, x: f32) -> Option<Piece> {
        let x = x - self.status_rect.x;
        self.pieces.iter().find(|(_, r)| x >= r.x && x < r.right()).map(|p| p.0)
    }
    /// Middle and top of the magnified icon, for the menu.
    pub fn top_y(&self, i: usize) -> (f32, f32) {
        (self.elems[i].c + self.dx, self.grown_top() - 10.0 * self.amb.scale)
    }

    /// The pointer moves over the center island. Returns whether it just entered.
    pub fn lens(&mut self, x: f32) -> Result<bool> {
        let came_in = !std::mem::replace(&mut self.over, true);
        if self.amb.manner.zoom == Zoom::Icon {
            let who = self.elem_at(x).filter(|i| self.elems[*i].kind != Kind::Dash).map(|i| self.elems[i].key_id.clone());
            self.focus(who)?;
            return Ok(came_in);
        }
        let x = x - self.dx;
        let before = std::mem::replace(&mut self.eye, x);
        let near = !came_in || self.left_already.take().is_some_and(|t| t.elapsed() <= SHRINKS);
        // An animation toward the pointer would restart on every mouse message, before the first frame, and the lens
        // would only move when it stopped. It goes directly; only a jump, with the lens still in view, slides.
        if near && (came_in || (x - before).abs() > self.m.cell_size) && !self.motion.reduced {
            go(&self.lens, h!("q"), Some(before - x), 0.0, Some(FOLLOWS), Duration::ZERO)?;
        } else if came_in {
            go(&self.lens, h!("q"), None, 0.0, None, Duration::ZERO)?;
        }
        self.lens.InsertScalar(h!("o"), x)?;
        if came_in {
            // Coming out from behind the first, the icons reach their place before growing: both at once gets muddled.
            let delay = if self.did_open.take().is_some_and(|t| t.elapsed() < OPENS) { OPENS } else { Duration::ZERO };
            go(&self.lens, h!("k"), None, self.amb.magnifier(), lens_spring(&self.motion), delay)?;
            self.situate_clock(None)?;
        }
        Ok(came_in)
    }
    /// The pointer left, or started dragging. Returns whether it was there. Only this icon grows.
    fn focus(&mut self, who: Option<String>) -> Result<()> {
        if self.focused == who {
            return Ok(());
        }
        let was = std::mem::replace(&mut self.focused, who);
        for (key_id, z) in [(&was, 0.0), (&self.focused, self.amb.grows())] {
            if let Some(e) = self.elems.iter().find(|e| Some(&e.key_id) == key_id.as_ref()) {
                go(&e.props, h!("z"), None, z, lens_spring(&self.motion), Duration::ZERO)?;
            }
        }
        Ok(())
    }
    pub fn release_lens(&mut self) -> Result<bool> {
        let was_there = std::mem::replace(&mut self.over, false);
        if was_there {
            self.focus(None)?;
            self.left_already = Some(Instant::now());
            go(&self.lens, h!("k"), None, 0.0, lens_spring(&self.motion), Duration::ZERO)?;
            self.situate_clock(None)?;
        }
        Ok(was_there)
    }

    pub fn highlight(&self, p: Option<Piece>) -> Result<()> {
        // Where the volume is dragged is not a button.
        match p.filter(|p| *p != Piece::Level).and_then(|p| self.pieces.iter().find(|x| x.0 == p)) {
            Some((_, r)) => self.highlighter.go(*r, 11.0 * self.amb.scale, self.motion.follow(), self.motion.content_in()),
            None => self.highlighter.hide(self.motion.content_in()),
        }
    }
    pub fn press_part(&self, sim: bool) -> Result<()> {
        self.highlighter.squeeze(if sim { 2.5 * self.amb.scale } else { 0.0 }, self.motion.feedback())
    }

    /// Shows a name over point `c` at rest, or hides the label.
    pub fn hint(&mut self, new_one: Option<(String, f32, bool)>) -> Result<()> {
        let k = self.amb.scale;
        let Some((text, c, on_icon)) = new_one else {
            if self.hint.take().is_some() {
                fade(&self.tag.root, None, 0.0, self.motion.content_out(), Duration::ZERO)?;
            }
            return Ok(());
        };
        let was = self.hint.replace((text.clone(), c));
        if was.as_ref().is_some_and(|e| e.0 == text && e.1 == c) {
            return Ok(());
        }
        if was.as_ref().is_none_or(|e| e.0 != text) {
            let style_of = TextStyle { size: 13.0, weight: 500, align: Align::Center, color: self.p.text, wrap: false };
            let maximum = if self.amb.upright() { 220.0 } else { 320.0 };
            let w = (((self.gfx.shared.measure(&text, style_of.size, style_of.weight, None).0 + 24.0).min(maximum) * k) / 2.0).ceil() * 2.0;
            self.tag_sheet.paint(w / k, 28.0, k, |q| q.text(&text, rect(8.0, 0.0, q.size.0 - 16.0, 27.0), style_of))?;
            self.hint_width = w;
            let lowers = (28.0 * k).round();
            let (pw, ph) = if self.amb.upright() { (lowers, w) } else { (w, lowers) };
            self.tag.props.InsertScalar(h!("w"), pw)?;
            self.tag.props.InsertScalar(h!("h"), ph)?;
            self.tag_foot.SetTransformMatrix(side::unflip(self.amb.side, ph))?;
        }
        let tall = if self.amb.upright() { self.hint_width } else { 28.0 * k };
        // Docked at the opposite edge, the clock bar has no room above.
        let without_space = !on_icon && self.top_y + self.status_rect.y < tall + 10.0 * k;
        let base = if on_icon { self.grown_top() - self.stacks().1 as f32 } else { self.status_rect.y };
        self.tag.props.InsertScalar(h!("x"), f32::from(on_icon))?;
        // On the icons the expression already adds how far the island is shifted sideways.
        let c = if on_icon { c - self.dx } else { c };
        self.tag.props.InsertScalar(h!("y"), (if without_space { self.status_rect.bottom() + 7.0 * k } else { base - 7.0 * k - tall }).round())?;
        go(&self.tag.props, h!("c"), None, c, (was.is_some() && !self.motion.reduced).then_some(FOLLOWS), Duration::ZERO)?;
        if was.is_none() {
            fade(&self.tag.root, None, 1.0, self.motion.content_out(), Duration::ZERO)?;
        }
        Ok(())
    }

    pub fn press_down(&self, key_id: &str, sim: bool) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.key_id == key_id) else { return Ok(()) };
        scale(&e.inside, None, if sim { 0.88 } else { 1.0 }, if sim { self.motion.feedback() } else { self.motion.bounce() }, Duration::ZERO)?;
        self.darken(e, sim)
    }
    fn darken(&self, e: &Elem, sim: bool) -> Result<()> {
        let Some(v) = &e.is_dark else { return Ok(()) };
        fade(v, None, sim as u8 as f32, self.motion.content_out(), Duration::ZERO)
    }
    pub fn jumps(&self, key_id: &str) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.key_id == key_id) else { return Ok(()) };
        // `inside` is measured at the large size.
        hop(&e.inside.cast()?, 22.0 * self.amb.scale * self.m.larger / self.m.icon, self.motion.hop())
    }

    /// Lifts the icon that is about to be dragged.
    pub fn raises(&self, key_id: &str, sim: bool) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.key_id == key_id) else { return Ok(()) };
        if sim {
            let children = self.icons.Children()?;
            children.Remove(&e.home)?;
            children.InsertAtTop(&e.home)?;
        }
        self.darken(e, false)?;
        scale(&e.inside, None, if sim { 1.14 } else { 1.0 }, self.motion.follow(), Duration::ZERO)?;
        go(&e.inside, h!("Offset.Y"), None, if sim { -10.0 * self.amb.scale } else { 0.0 }, self.motion.follow(), Duration::ZERO)
    }
    pub fn drag_to(&self, key_id: &str, x: f32) -> Result<()> {
        let Some(e) = self.elems.iter().find(|e| e.key_id == key_id) else { return Ok(()) };
        go(&e.props, h!("c"), None, (x - self.dx).clamp(self.a, self.b), None, Duration::ZERO)
    }
    /// Drops the dragged one back into the place that is now its own.
    pub fn settles(&mut self, key_id: &str) -> Result<()> {
        self.loose = None;
        let Some(e) = self.elems.iter().find(|e| e.key_id == key_id) else { return Ok(()) };
        go(&e.props, h!("c"), None, e.c, self.motion.follow(), Duration::ZERO)?;
        self.raises(key_id, false)
    }
    pub fn middle_point(&self, key_id: &str) -> Option<f32> {
        self.elems.iter().find(|e| e.key_id == key_id).map(|e| e.c + self.dx)
    }
    /// Start and width of the pinned cells, which come right after the launcher.
    pub fn cells(&self) -> (f32, f32) {
        self.elems.first().map_or((0.0, 1.0), |e| (e.c + self.dx + e.w / 2.0, e.w))
    }

    pub fn slide(&self, visible: bool) -> Result<()> {
        self.carries(&self.stage, visible, self.amb.rises.max(self.raise_clock))
    }
    /// How far each bar is above its normal place.
    pub fn rises(&self, which: usize) -> i32 {
        if which == 0 || self.joint != Joint::Absent {
            self.amb.rises - self.stacks().0
        } else {
            self.raise_clock
        }
    }
    fn carries(&self, v: &ContainerVisual, visible: bool, rises: i32) -> Result<()> {
        let y = if visible { 0.0 } else { self.depth() };
        // Far from the screen edge there is nowhere to exit to: it vanishes in place.
        let vanish = !visible && rises > 0;
        fade(v, None, f32::from(!vanish), self.motion.content_in(), Duration::ZERO)?;
        go(v, h!("Offset.Y"), None, y, if visible { self.motion.panel() } else { self.motion.retreat() }, Duration::ZERO)
    }
    pub fn outside(&self) -> Result<()> {
        glide(&self.stage, 0.0, self.depth(), None)
    }
    /// The same with only one of the bars.
    pub fn slide_bar(&self, which: usize, visible: bool) -> Result<()> {
        self.carries(&self.bars[which], visible, self.rises(which))
    }
    pub fn bar_out(&self, which: usize) -> Result<()> {
        // Far from the screen edge, moving down isn't enough to make it disappear.
        fade(&self.bars[which], None, f32::from(self.rises(which) == 0), Duration::ZERO, Duration::ZERO)?;
        glide(&self.bars[which], 0.0, self.depth(), None)
    }
    /// How far to move down to leave the screen, with the shadow.
    fn depth(&self) -> f32 {
        let (below, above) = self.stacks();
        self.m.island + self.m.gap + 40.0 * self.amb.scale + (below + above) as f32
    }
}

/// The edge of the clock bar that stays put when it collapses in column `i`: 0 left, 1 right.
fn support(i: i8) -> f32 {
    f32::from(i.clamp(-2, 2) / 2) / 2.0 + 0.5
}

/// No overshoot: a wobbly growth makes the neighbors shake.
fn lens_spring(m: &Motion) -> Option<Spring> {
    (!m.reduced).then_some(Spring::new(24.0, 1.0))
}

/// 0 closed, 1 open, 2 active.
fn lit(i: &ItemDock) -> u8 {
    match (i.is_active, i.windows.is_empty()) {
        (true, _) => 2,
        (_, false) => 1,
        _ => 0,
    }
}

pub fn same_icon(a: &ItemDock, b: &ItemDock) -> bool {
    match (&a.icon, &b.icon) {
        (Some(x), Some(y)) => std::sync::Arc::ptr_eq(x, y) || x == y,
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_monitors_of_different_origin_and_scale() {
        for (x, background, width, height, scale) in [(0, 1080, 1920, 1080, 1.25), (-2560, 1240, 2560, 1440, 1.5), (1920, -40, 1280, 720, 1.0), (-1080, 1500, 1080, 1920, 2.0)] {
            let amb = Ambience {
                x,
                background,
                width,
                height,
                scale,
                is_dark: true,
                transparent: false,
                highlight_text: Color::WHITE,
                contrast: None,
                is_calm: false,
                grips: true,
                rises: 0,
                manner: Appearance::default(),
                side: Side::Bottom,
                screen: (0, 0, 0, 0),
            };
            let m = Metrics::new_ones(width, scale, calc::GROWS, false);
            let y = amb.top_y(48, &m);
            assert_eq!(y + m.height as i32, background - 48);
            assert!(y >= background - height && m.width as i32 == width);
            assert_eq!(m.island, (70.0 * scale).round());
        }
    }
    #[test]
    fn text_is_readable_on_any_glass_color() {
        for is_dark in [true, false] {
            for color in [ColorChoice::Absent, ColorChoice::Cover, ColorChoice::Blue, ColorChoice::Purple, ColorChoice::Pink, ColorChoice::Red, ColorChoice::Orange, ColorChoice::Green] {
                let manner = Appearance { color, pane: Manner::Frosted, ..Default::default() };
                let amb = Ambience {
                    x: 0,
                    background: 1080,
                    width: 1920,
                    height: 1080,
                    scale: 1.0,
                    is_dark,
                    transparent: false,
                    highlight_text: Color::WHITE,
                    contrast: None,
                    is_calm: false,
                    grips: true,
                    rises: 0,
                    manner,
                    side: Side::Bottom,
                    screen: (0, 0, 0, 0),
                };
                for cover in [None, Some(Color::from_hsl(210.0, 0.8, 0.6)), Some(Color::from_hsl(45.0, 0.85, 0.65))] {
                    let p = amb.palette_colors(0.0, cover);
                    for c in [p.tint.0, p.tint.1] {
                        assert!(p.text.contrast(c.alpha(1.0)) > 4.5, "{is_dark} {color:?} {}", p.text.contrast(c.alpha(1.0)));
                    }
                }
            }
        }
    }
    #[test]
    fn same_gap_at_the_edges_and_the_middle_in_the_middle() {
        for side in [Side::Bottom, Side::Left] {
            let mut amb = Ambience {
                x: 0,
                background: 1080,
                width: 1920,
                height: 1080,
                scale: 1.25,
                is_dark: true,
                transparent: false,
                highlight_text: Color::WHITE,
                contrast: None,
                is_calm: false,
                grips: true,
                rises: 0,
                manner: Appearance::default(),
                side,
                screen: (0, 0, 0, 0),
            };
            let m = amb.metrics();
            // The top and bottom of the icon glass, on the monitor.
            let pane = |a: &Ambience| (a.top_y(0, &m) as f32 + m.background - m.island, a.top_y(0, &m) as f32 + m.background);
            assert_eq!(1080.0 - pane(&amb).1, m.gap);
            amb.rises = calc::row(4, amb.filled());
            assert!((pane(&amb).0 - m.gap).abs() <= 1.0);
            amb.rises = calc::row(2, amb.filled());
            assert!(((pane(&amb).0 + pane(&amb).1) / 2.0 - 540.0).abs() <= 1.0);
        }
    }

    #[test]
    fn collapsed_the_icon_sits_in_the_middle_of_the_glass() {
        for k in [0.7, 0.85, 1.0, 1.0625, 1.25, 1.5, 2.0] {
            for upright in [false, true] {
                let m = Metrics::new_ones(1920, k, 0.6, upright);
                let foot = m.ground + m.lift_to_middle(1.0);
                let (above, below) = (foot - m.icon - (m.background - m.island), m.background - foot);
                assert!((above - below).abs() <= 1.0, "{k} {upright}: {above} and {below}");
            }
        }
    }
}
