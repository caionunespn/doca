//! The cards next to the dock for a few seconds: the screenshot just taken, to drag, copy the text or close; and a tip,
//! which says something that happened and offers what to do with it.
//! Two windows, like the dock: the one that shows has the shadow around it and the one that receives the pointer
//! doesn't.
use crate::scene::Ambience;
use crate::{default_one, side, window, Dock, Dpi, Internal};
use doca_access::{Kind as Heard, Part, View as Hears};
use doca_clipboard::{copy_text, zero_out, Capture, ReadResult};
use doca_i18n::t;
use doca_types::{DockAction, Look, Side, Tip};
use smooth_compose::{Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const WIDTH: f32 = 252.0;
const HEIGHT: f32 = 186.0;
const MARGIN: f32 = 36.0;
const PHOTO: Rect = rect(8.0, 8.0, WIDTH - 16.0, 132.0);
const BUTTON: Rect = rect(8.0, 148.0, WIDTH - 16.0, 30.0);
const CLOSE_BOX: Rect = rect(WIDTH - 36.0, 14.0, 22.0, 22.0);
/// Between the thumbnail and the dock, or the screen edge.
const GAP: f32 = 10.0;

/// The tip: its size with buttons and without, and where things go.
const TIP: (f32, f32, f32) = (300.0, 104.0, 62.0);
/// The one with a QR code, and where the code goes.
const QR_TIP: (f32, f32) = (252.0, 292.0);
const QR: Rect = rect(14.0, 40.0, 224.0, 224.0);
const TIP_ICON: Rect = rect(12.0, 13.0, 36.0, 36.0);

const LIVES: usize = 1;
const VANISH: usize = 2;
const TIME: u32 = 6000;
/// A tip is there to be read and acted on.
const TIP_TIME: u32 = 12000;
/// The phone has to be picked up and unlocked.
const QR_TIME: u32 = 60000;
const DID_READ: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Piece {
    Photo,
    /// Of a tip, its place among them; the screenshot only has the first.
    Button(usize),
    CloseBox,
}

/// Where the text reading stands; it's what the button says.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Speaks {
    Ready,
    IsReading,
    Clip,
    NoText,
    NoLanguage,
    Failed,
    BusyOne,
}

impl Speaks {
    fn text(self) -> &'static str {
        match self {
            Speaks::Ready => t("Copiar texto"),
            Speaks::IsReading => t("Lendo o texto…"),
            Speaks::Clip => t("Texto copiado"),
            Speaks::NoText => t("Nenhum texto na imagem"),
            Speaks::NoLanguage => t("O Windows não tem leitor de texto"),
            Speaks::Failed => t("Não deu para ler. Tentar de novo"),
            Speaks::BusyOne => t("Não deu para copiar. Tentar de novo"),
        }
    }
    fn clickable(self) -> bool {
        matches!(self, Speaks::Ready | Speaks::Failed | Speaks::BusyOne)
    }
}

/// The thumbnail's corner, which is `(w, h)`: toward the inside of the screen, at the dock's right end or, upright, at
/// the bottom one.
fn placement(side: Side, dock: Rect, screen: Rect, (w, h): (f32, f32), gap: f32) -> (f32, f32) {
    let (x, y) = match side {
        Side::Bottom => (dock.right() - w, dock.y - gap - h),
        Side::Top => (dock.right() - w, dock.bottom() + gap),
        Side::Left => (dock.right() + gap, dock.bottom() - h),
        Side::Right => (dock.x - gap - w, dock.bottom() - h),
    };
    let holds = |v: f32, de: f32, until: f32| v.min(until - gap).max(de + gap).round();
    (holds(x, screen.x, screen.right() - w), holds(y, screen.y, screen.bottom() - h))
}

/// What the card shows.
enum Content {
    Photo { capture: Arc<Capture>, photo: Rc<Bitmap>, speaks: Speaks, is_reading: Option<Receiver<ReadResult>> },
    Tip(Tip),
}

impl Content {
    fn photo(capture: Capture) -> Content {
        let (w, h, px) = capture.thumbnail();
        let photo = Bitmap::new(w, h, px.to_vec());
        Content::Photo { capture: Arc::new(capture), photo, speaks: Speaks::Ready, is_reading: None }
    }
    fn dimension(&self) -> (f32, f32) {
        match self {
            Content::Photo { .. } => (WIDTH, HEIGHT),
            Content::Tip(Tip { look: Look::Qr(..), .. }) => QR_TIP,
            Content::Tip(t) => (TIP.0, if t.buttons.is_empty() { TIP.2 } else { TIP.1 }),
        }
    }
    fn close_box(&self) -> Rect {
        match self {
            Content::Photo { .. } => CLOSE_BOX,
            Content::Tip(_) => rect(self.dimension().0 - 32.0, 10.0, 22.0, 22.0),
        }
    }
    fn parts(&self) -> Vec<(Rect, Piece)> {
        // The X sits on top of the picture.
        let mut v = vec![(self.close_box(), Piece::CloseBox)];
        match self {
            Content::Photo { .. } => v.extend([(PHOTO, Piece::Photo), (BUTTON, Piece::Button(0))]),
            Content::Tip(t) => v.extend(rect(8.0, TIP.1 - 38.0, TIP.0 - 16.0, 30.0).columns(t.buttons.len(), 6.0).into_iter().enumerate().map(|(i, r)| (r, Piece::Button(i)))),
        }
        v
    }
    fn part_at(&self, x: f32, y: f32) -> Option<Piece> {
        self.parts().into_iter().find(|(r, _)| r.contains(x, y)).map(|(_, p)| p)
    }
    fn time(&self) -> u32 {
        match self {
            Content::Photo { .. } => TIME,
            Content::Tip(Tip { look: Look::Qr(..), .. }) => QR_TIME,
            Content::Tip(_) => TIP_TIME,
        }
    }
}

impl Drop for Content {
    fn drop(&mut self) {
        if let Content::Photo { photo, .. } = self {
            if let Some(b) = Rc::get_mut(photo) {
                zero_out(&mut b.bgra);
            }
        }
    }
}

pub struct CardView {
    d: Rc<Inside>,
}

struct Inside {
    gfx: Rc<Gfx>,
    view: HWND,
    input_window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    /// None of this stays borrowed while calling something in Windows that may come back here.
    st: RefCell<Option<State>>,
    action: Rc<dyn Fn(DockAction)>,
}

struct State {
    what: Content,
    k: f32,
    p: Palette,
    motion: Motion,
    layer_view: Layer,
    pane: Glass,
    _style_of: GlassStyle,
    under_pointer: Option<Piece>,
    did_press: Option<(Piece, f32, f32)>,
    hearing_leave: bool,
    dragging: bool,
}

impl CardView {
    fn fresh(gfx: &Rc<Gfx>, action: &Rc<dyn Fn(DockAction)>) -> Result<CardView> {
        let _dpi = Dpi::fresh();
        unsafe {
            let view = window(w!("DocaVista"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let input_window = window(w!("DocaCaptura"), Some(receives), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(view);
            })?;
            let assembles = || -> Result<CardView> {
                // Neither in the next screenshot nor in a screen recording.
                SetWindowDisplayAffinity(view, WDA_EXCLUDEFROMCAPTURE)?;
                let sim = BOOL(1);
                DwmSetWindowAttribute(view, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(view, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                Ok(CardView { d: Rc::new(Inside { gfx: gfx.clone(), view, input_window, root, _target: target, st: RefCell::new(None), action: action.clone() }) })
            };
            let c = assembles().inspect_err(|_| {
                let _ = DestroyWindow(view);
                let _ = DestroyWindow(input_window);
            })?;
            SetWindowLongPtrW(input_window, GWLP_USERDATA, Rc::as_ptr(&c.d) as isize);
            let d = Rc::downgrade(&c.d);
            doca_access::attach(input_window, doca_access::Finger::Drags, move || d.upgrade()?.heard());
            Ok(c)
        }
    }

    /// `dock` is its place on screen, in physical pixels.
    fn open(&self, amb: Ambience, side: Side, dock: Rect, p: Palette, what: Content) -> Result<()> {
        let d = &self.d;
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (dw, dh) = what.dimension();
        let (w, h, m) = (q(dw), q(dh), q(MARGIN));
        let area = (w + 2.0 * m, h + 2.0 * m);
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let background = if amb.transparent { Backdrop::Live } else { Backdrop::Solid };
        let style_of = GlassStyle::new(&d.gfx, background, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&d.gfx, area)?;
        pane.style(&style_of, &p)?;
        pane.move_to(Shape { rect: rect(m, m, w, h), radius: amb.corner(18.0, dh) }, None)?;
        let layer_view = d.gfx.layer()?;
        layer_view.visual.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
        pane.content.Children()?.InsertAtTop(&layer_view.visual)?;
        let time = what.time();
        let e = State { what, k, p, motion, layer_view, pane, _style_of: style_of, under_pointer: None, did_press: None, hearing_leave: false, dragging: false };
        e.paint()?;
        d.root.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        let children = d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&e.pane.root)?;
        e.pane.pop_in((m + w / 2.0, m + h / 2.0), motion.popover())?;
        d.st.replace(Some(e));

        let (tx, ty, tw, th) = amb.screen;
        let (x, y) = placement(side, dock, rect(tx as f32, ty as f32, tw as f32, th as f32), (w, h), q(GAP));
        let _dpi = Dpi::fresh();
        unsafe {
            let _ = KillTimer(Some(d.input_window), VANISH);
            SetTimer(Some(d.input_window), LIVES, time, None);
            for (j, x, y, w, h) in [(d.view, x - m, y - m, area.0, area.1), (d.input_window, x, y, w, h)] {
                SetWindowPos(j, Some(HWND_TOPMOST), x as i32, y as i32, w as i32, h as i32, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            }
        }
        Ok(())
    }
    /// Its place on screen, while it's open.
    fn place(&self) -> Option<Rect> {
        let _dpi = Dpi::fresh();
        let mut r = RECT::default();
        unsafe {
            (IsWindowVisible(self.d.input_window).as_bool() && GetWindowRect(self.d.input_window, &mut r).is_ok())
                .then(|| rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32))
        }
    }
}

/// The space the two take.
fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

impl Drop for CardView {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.input_window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.input_window);
            let _ = DestroyWindow(self.d.view);
        }
    }
}

impl State {
    fn paint(&self) -> Result<()> {
        let p = self.p;
        let (w, h) = self.what.dimension();
        let (photo, speaks) = match &self.what {
            Content::Photo { photo, speaks, .. } => (photo, *speaks),
            Content::Tip(t) => return self.layer_view.paint(w, h, self.k, |q| self.paint_tip(q, t)),
        };
        self.layer_view.paint(w, h, self.k, |q| {
            q.fill(PHOTO, 10.0, p.text.alpha(0.07));
            let (w, h) = (photo.w as f32, photo.h as f32);
            // A small one doesn't grow: it would look blurry.
            let k = (PHOTO.w / w).min(PHOTO.h / h).min(1.0 / self.k);
            q.image(photo, PHOTO.center(w * k, h * k), 6.0, 1.0);

            let on_close = self.under_pointer == Some(Piece::CloseBox);
            q.circle(CLOSE_BOX.cx(), CLOSE_BOX.cy(), CLOSE_BOX.w / 2.0, if on_close { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { Color::BLACK.alpha(0.6) });
            q.icon('\u{E711}', CLOSE_BOX, 9.0, Color::WHITE);

            if speaks.clickable() {
                q.fill(BUTTON, 9.0, p.text.alpha(if self.under_pointer == Some(Piece::Button(0)) { 0.16 } else { 0.09 }));
            }
            q.text(speaks.text(), BUTTON, TextStyle { size: 12.5, weight: 500, align: Align::Center, color: p.text, wrap: false });
        })
    }
    fn paint_tip(&self, q: &mut Painter, t: &Tip) {
        let p = self.p;
        let style = |size, weight, color| TextStyle { size, weight, align: Align::Left, color, wrap: false };
        match &t.look {
            Look::Icon(glyph) => {
                q.fill(TIP_ICON, 11.0, p.accent.alpha(0.18));
                q.icon(*glyph, TIP_ICON, 17.0, p.accent);
            }
            Look::Color(c) => {
                q.fill(TIP_ICON, 11.0, rgb(*c));
                q.stroke(TIP_ICON, 11.0, 1.0, p.text.alpha(0.2));
            }
            Look::Qr(n, dark) => paint_qr(q, *n, dark, self.k),
        }
        if let Look::Qr(..) = t.look {
            q.text(&t.title, rect(16.0, 11.0, QR_TIP.0 - 56.0, 20.0), style(13.0, 600, p.text));
            q.text(&t.text, rect(16.0, QR.bottom() + 5.0, QR_TIP.0 - 32.0, 18.0), style(11.5, 400, p.dim));
        } else {
            let x = TIP_ICON.right() + 11.0;
            q.text(&t.title, rect(x, 11.0, TIP.0 - x - 40.0, 18.0), style(12.0, 500, p.dim));
            q.text(&t.text, rect(x, 28.0, TIP.0 - x - 14.0, 22.0), style(14.5, 600, p.text));
        }
        for (r, piece) in self.what.parts() {
            let over = self.under_pointer == Some(piece);
            match piece {
                Piece::CloseBox => {
                    if over {
                        q.fill(r, r.w / 2.0, p.text.alpha(0.12));
                    }
                    q.icon('\u{E711}', r, 9.0, if over { p.text } else { p.dim });
                }
                Piece::Button(i) => {
                    q.fill(r, 9.0, p.text.alpha(if over { 0.16 } else { 0.09 }));
                    q.text(t.buttons[i].0, r, TextStyle { size: 12.5, weight: 500, align: Align::Center, color: p.text, wrap: false });
                }
                Piece::Photo => {}
            }
        }
    }
}

/// Always dark on white, which is what every reader understands, with whole screen pixels in each dot.
fn paint_qr(q: &Painter, n: usize, dark: &[bool], k: f32) {
    q.fill(QR, 12.0, Color::WHITE);
    // Four dots of white around are part of the code.
    let dot = (QR.w * k / (n + 8) as f32).floor().max(1.0) / k;
    let size = dot * n as f32;
    let snap = |v: f32| (v * k).round() / k;
    let (x, y) = (snap(QR.cx() - size / 2.0), snap(QR.cy() - size / 2.0));
    for (row, dots) in dark.chunks(n.max(1)).enumerate() {
        // Each run in one go: fewer shapes, and no line between the dots.
        let mut i = 0;
        for run in dots.chunk_by(|a, b| a == b) {
            if run[0] {
                q.fill(rect(x + i as f32 * dot, y + row as f32 * dot, run.len() as f32 * dot, dot), 0.0, Color::BLACK);
            }
            i += run.len();
        }
    }
}

impl Inside {
    /// For the screen reader.
    fn heard(&self) -> Option<Hears> {
        let e = self.st.try_borrow().ok()?;
        let e = e.as_ref()?;
        let (title, text) = match &e.what {
            Content::Photo { .. } => (t("Captura de tela").to_string(), None),
            Content::Tip(t) => (t.title.clone(), Some(&t.text)),
        };
        let mut parts: Vec<_> = text.into_iter().map(|s| Part::new(Heard::Text, s.as_str(), rect(16.0, 8.0, TIP.0 - 60.0, 46.0))).collect();
        parts.extend(e.what.parts().into_iter().map(|(r, p)| {
            let name = match (p, &e.what) {
                (Piece::CloseBox, _) => t("Fechar"),
                (Piece::Photo, _) => t("Captura de tela"),
                (Piece::Button(i), Content::Tip(t)) => t.buttons[i].0,
                (_, Content::Photo { speaks, .. }) => speaks.text(),
            };
            Part::new(Heard::Button, name, r)
        }));
        parts.iter_mut().for_each(|p| p.area = p.area.scale(e.k));
        Some(Hears { title, parts, focus: None })
    }
    fn close(&self) {
        let _ = unsafe { KillTimer(Some(self.input_window), LIVES) };
        let time = {
            let mut e = self.st.borrow_mut();
            let Some(e) = e.as_mut() else { return };
            // Closed, it no longer touches what's copied.
            if let Content::Photo { is_reading, .. } = &mut e.what {
                *is_reading = None;
            }
            let _ = e.pane.pop_out(e.motion.content_out());
            e.motion.content_out()
        };
        unsafe {
            let _ = ShowWindow(self.input_window, SW_HIDE);
            if SetTimer(Some(self.input_window), VANISH, time.as_millis() as u32 + 20, None) == 0 {
                self.vanish();
            }
        }
    }
    /// The image leaves memory here.
    fn vanish(&self) {
        unsafe {
            let _ = KillTimer(Some(self.input_window), VANISH);
            let _ = ShowWindow(self.view, SW_HIDE);
        }
        let _ = self.root.Children().and_then(|f| f.RemoveAll());
        self.st.take();
        self.gfx.trim();
    }
    fn count_again(&self) {
        if let Some(time) = self.st.borrow().as_ref().map(|e| e.what.time()) {
            unsafe { SetTimer(Some(self.input_window), LIVES, time, None) };
        }
    }
    /// Time's up; with the pointer on top, during a drag or while text is being read, it waits longer.
    fn ran_out(&self) {
        let _dpi = Dpi::fresh();
        let (mut p, mut r) = (POINT::default(), RECT::default());
        let on_top = unsafe { GetCursorPos(&mut p).is_ok() && GetWindowRect(self.input_window, &mut r).is_ok() };
        let on_top = on_top && (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y);
        if !on_top && self.st.borrow().as_ref().is_none_or(|e| !matches!(e.what, Content::Photo { is_reading: Some(_), .. }) && !e.dragging) {
            self.close();
        }
    }

    fn says(&self, now: Speaks) {
        if let Some(e) = self.st.borrow_mut().as_mut() {
            if let Content::Photo { speaks, .. } = &mut e.what {
                *speaks = now;
            }
            let _ = e.paint();
        }
    }
    fn read(&self) {
        {
            let mut e = self.st.borrow_mut();
            let Some(Content::Photo { capture, speaks, is_reading, .. }) = e.as_mut().map(|e| &mut e.what) else { return };
            if !speaks.clickable() {
                return;
            }
            *is_reading = Some(capture.read_text(self.input_window, DID_READ));
        }
        self.says(Speaks::IsReading);
    }
    fn did_read(&self) {
        // The message may be about a screenshot already replaced by another.
        let Some(read_result) = self.st.borrow_mut().as_mut().and_then(|e| {
            let Content::Photo { is_reading, .. } = &mut e.what else { return None };
            let r = is_reading.as_ref()?.try_recv().ok()?;
            *is_reading = None;
            Some(r)
        }) else {
            return;
        };
        self.says(match read_result {
            ReadResult::Text(t) if copy_text(self.input_window, &t) => Speaks::Clip,
            ReadResult::Text(_) => Speaks::BusyOne,
            ReadResult::Nothing => Speaks::NoText,
            ReadResult::NoLanguage => Speaks::NoLanguage,
            ReadResult::Failed => Speaks::Failed,
        });
        self.count_again();
    }

    fn point_at(&self, x: f32, y: f32) {
        let drag_to = {
            let mut e = self.st.borrow_mut();
            let Some(e) = e.as_mut() else { return };
            if !std::mem::replace(&mut e.hearing_leave, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input_window, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            let under_pointer = e.what.part_at(x, y);
            if std::mem::replace(&mut e.under_pointer, under_pointer) != under_pointer {
                let _ = e.paint();
            }
            let far = matches!(e.did_press, Some((Piece::Photo, x0, y0)) if (x - x0).hypot(y - y0) > 5.0);
            match &e.what {
                Content::Photo { capture, .. } if far => {
                    (e.did_press, e.dragging) = (None, true);
                    Some(capture.clone())
                }
                _ => None,
            }
        };
        let Some(c) = drag_to else { return };
        unsafe {
            let _ = ReleaseCapture();
            let _ = KillTimer(Some(self.input_window), LIVES);
        }
        let went = c.drag(self.input_window);
        if let Some(e) = self.st.borrow_mut().as_mut() {
            e.dragging = false;
        }
        if went {
            self.close();
        } else {
            self.count_again();
        }
    }
    fn lets_go(&self, x: f32, y: f32) {
        let did_press = self.st.borrow_mut().as_mut().and_then(|e| e.did_press.take().map(|a| a.0).filter(|a| e.what.part_at(x, y) == Some(*a)));
        let _ = unsafe { ReleaseCapture() };
        match did_press {
            Some(Piece::Button(i)) => {
                let act = match self.st.borrow().as_ref().map(|e| &e.what) {
                    Some(Content::Tip(t)) => t.buttons.get(i).map(|b| b.1.clone()),
                    _ => None,
                };
                let Some(act) = act else { return self.read() };
                self.close();
                (self.action)(DockAction::Tip(act));
            }
            Some(Piece::CloseBox) => self.close(),
            _ => {}
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let k = self.st.borrow().as_ref().map_or(1.0, |e| e.k);
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32 / k, (lp.0 >> 16 & 0xffff) as i16 as f32 / k);
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => self.point_at(x, y),
            WM_LBUTTONDOWN => {
                if let Some(e) = self.st.borrow_mut().as_mut() {
                    e.did_press = e.what.part_at(x, y).map(|p| (p, x, y));
                }
                unsafe { SetCapture(self.input_window) };
            }
            WM_LBUTTONUP => self.lets_go(x, y),
            WM_CAPTURECHANGED => {
                if let Some(e) = self.st.try_borrow_mut().ok().as_mut().and_then(|e| e.as_mut()) {
                    e.did_press = None;
                }
            }
            WM_MOUSELEAVE => {
                if let Some(e) = self.st.borrow_mut().as_mut() {
                    (e.hearing_leave, e.under_pointer) = (false, None);
                    let _ = e.paint();
                }
                self.count_again();
            }
            WM_TIMER if wp.0 == LIVES => self.ran_out(),
            WM_TIMER if wp.0 == VANISH => self.vanish(),
            DID_READ => self.did_read(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        // The drag has its own message loop; this copy holds the card until it ends.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

impl Dock {
    /// Shows the screenshot for a few seconds in place of the previous one.
    pub fn capture(&self, c: Capture) {
        let _ = self.d.shows_card(Content::photo(c));
    }
    /// Says something for a few seconds, in place of the previous one.
    pub fn tip(&self, t: Tip) {
        let _ = self.d.shows_card(Content::Tip(t));
    }
    pub fn drop_tip(&self) {
        if let Some(c) = self.d.tip.borrow().as_ref() {
            c.d.close();
        }
    }
    /// Removes whatever screenshot is showing.
    pub fn drop_capture(&self) {
        if let Some(c) = self.d.capture.borrow().as_ref() {
            c.d.close();
        }
    }
    /// Only for the example: the window that shows the screenshot, now visible in recordings, and the one that
    /// receives the pointer.
    #[doc(hidden)]
    pub fn capture_windows(&self) -> Option<[isize; 2]> {
        let (c, t) = (self.d.capture.borrow(), self.d.tip.borrow());
        let d = &c.as_ref().or(t.as_ref())?.d;
        for d in [&c, &t].into_iter().filter_map(|c| c.as_ref()) {
            let _ = unsafe { SetWindowDisplayAffinity(d.d.view, WDA_NONE) };
        }
        Some([d.view.0 as isize, d.input_window.0 as isize])
    }
}

impl Internal {
    fn shows_card(&self, what: Content) -> Result<()> {
        let (mine, other) = if matches!(what, Content::Tip(_)) { (&self.tip, &self.capture) } else { (&self.capture, &self.tip) };
        if mine.borrow().is_none() {
            let fresh = CardView::fresh(&self.gfx, &self.action)?;
            mine.replace(Some(fresh));
        }
        let (amb, p) = self.for_small_window();
        let (side, dock) = self.plate_on_screen();
        // With the other card open, beyond it.
        let dock = other.borrow().as_ref().and_then(CardView::place).map_or(dock, |o| around(dock, o));
        mine.borrow().as_ref().map_or(Ok(()), |c| c.open(amb, side, dock, p, what))
    }
    /// The side and place of the icon bar on screen, with the space they grow into. Hidden, the place it returns to.
    fn plate_on_screen(&self) -> (Side, Rect) {
        let (e, a) = (self.st.borrow(), self.amb.get());
        let r = e.scene.plate_rect();
        let top_y = r.y.min(e.scene.grown_top() - e.scene.stacks().1 as f32);
        let r = rect(r.x, top_y + self.origin.get() as f32, r.w, r.bottom() - top_y);
        (a.side, side::to_screen(a.side, a.height as f32, r).offset(a.screen.0 as f32, a.screen.1 as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::OleInitialize;

    #[test]
    fn next_to_the_dock_on_each_edge() {
        let (screen, dimension) = (rect(0.0, 0.0, 1920.0, 1080.0), (300.0, 200.0));
        let at_place = |side, dock| {
            let (x, y) = placement(side, dock, screen, dimension, 10.0);
            let r = rect(x, y, dimension.0, dimension.1);
            assert!(r.x >= 10.0 && r.y >= 10.0 && r.right() <= 1910.0 && r.bottom() <= 1070.0, "{side:?} {r:?}");
            assert!(r.right() <= dock.x || r.x >= dock.right() || r.bottom() <= dock.y || r.y >= dock.bottom(), "{side:?} on top of the dock");
            (x, y)
        };
        assert_eq!(at_place(Side::Bottom, rect(600.0, 980.0, 700.0, 90.0)), (1000.0, 770.0));
        assert_eq!(at_place(Side::Top, rect(600.0, 10.0, 700.0, 90.0)), (1000.0, 110.0));
        assert_eq!(at_place(Side::Left, rect(10.0, 200.0, 90.0, 700.0)), (110.0, 700.0));
        assert_eq!(at_place(Side::Right, rect(1820.0, 200.0, 90.0, 700.0)), (1510.0, 700.0));
        // Hidden into a single icon, in the screen corner.
        assert_eq!(at_place(Side::Bottom, rect(10.0, 980.0, 80.0, 90.0)), (10.0, 770.0));
        assert_eq!(at_place(Side::Right, rect(1820.0, 10.0, 90.0, 80.0)), (1510.0, 10.0));
        // On a second monitor, to the left of the primary.
        assert_eq!(placement(Side::Top, rect(-1800.0, 10.0, 100.0, 90.0), rect(-1920.0, 0.0, 1920.0, 1080.0), dimension, 10.0), (-1910.0, 110.0));
    }

    #[test]
    fn each_point_in_its_part() {
        // Opening an image needs COM.
        let _ = unsafe { OleInitialize(None) };
        let c = Content::photo(Capture::fictitious_one(doca_types::Image { width: 1, height: 1, bgra: vec![0; 4] }).unwrap());
        assert_eq!(c.part_at(CLOSE_BOX.cx(), CLOSE_BOX.cy()), Some(Piece::CloseBox));
        assert_eq!(c.part_at(PHOTO.cx(), PHOTO.cy()), Some(Piece::Photo));
        assert_eq!(c.part_at(BUTTON.cx(), BUTTON.cy()), Some(Piece::Button(0)));
        assert_eq!(c.part_at(2.0, 2.0), None);
        let open = |l| ("Abrir", doca_types::TipAction::OpenDrive(l));
        let tip = |buttons| Content::Tip(Tip { look: Look::Icon('a'), title: String::new(), text: String::new(), buttons });
        let c = tip(vec![open('D'), open('E')]);
        assert_eq!((c.part_at(80.0, 80.0), c.part_at(220.0, 80.0)), (Some(Piece::Button(0)), Some(Piece::Button(1))));
        assert_eq!((c.part_at(TIP.0 - 20.0, 20.0), c.part_at(80.0, 30.0)), (Some(Piece::CloseBox), None));
        assert!(tip(vec![]).dimension().1 < c.dimension().1);
    }
}
