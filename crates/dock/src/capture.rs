//! A miniatura da captura de tela que acabou de ser feita, junto da dock por uns segundos: para arrastar, copiar o
//! texto ou fechar. Duas janelas, como a dock: a que mostra tem a sombra em volta e a que recebe o ponteiro, não.
use crate::scene::Ambience;
use crate::{default_one, side, window, Dock, Dpi, Internal};
use doca_clipboard::{copy_text, zero_out, Capture, ReadResult};
use doca_i18n::t;
use doca_types::Side;
use smooth_compose::{Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
use smooth_motion::Motion;
use smooth_shapes::color::{Color, Palette};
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
/// Entre a miniatura e a dock, ou a borda da tela.
const GAP: f32 = 10.0;

const LIVES: usize = 1;
const VANISH: usize = 2;
const TIME: u32 = 6000;
const DID_READ: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Piece {
    Photo,
    Button,
    CloseBox,
}

/// Onde a leitura do texto está; é o que o botão diz.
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

/// O canto da miniatura, que é `(w, h)`: para dentro da tela, na ponta da direita da dock ou, em pé, na de baixo.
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

fn part_at(x: f32, y: f32) -> Option<Piece> {
    // O X fica por cima da foto.
    [(CLOSE_BOX, Piece::CloseBox), (PHOTO, Piece::Photo), (BUTTON, Piece::Button)].into_iter().find(|(r, _)| r.contains(x, y)).map(|(_, p)| p)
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
    /// Nada disto fica emprestado enquanto se chama algo do Windows que possa voltar para cá.
    st: RefCell<Option<State>>,
}

struct State {
    capture: Arc<Capture>,
    photo: Rc<Bitmap>,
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
    speaks: Speaks,
    is_reading: Option<Receiver<ReadResult>>,
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(b) = Rc::get_mut(&mut self.photo) {
            zero_out(&mut b.bgra);
        }
    }
}

impl CardView {
    fn fresh(gfx: &Rc<Gfx>) -> Result<CardView> {
        let _dpi = Dpi::fresh();
        unsafe {
            let view = window(w!("DocaVista"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let input_window = window(w!("DocaCaptura"), Some(receives), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(view);
            })?;
            let assembles = || -> Result<CardView> {
                // Nem na próxima captura, nem numa gravação da tela.
                SetWindowDisplayAffinity(view, WDA_EXCLUDEFROMCAPTURE)?;
                let sim = BOOL(1);
                DwmSetWindowAttribute(view, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(view, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                Ok(CardView { d: Rc::new(Inside { gfx: gfx.clone(), view, input_window, root, _target: target, st: RefCell::new(None) }) })
            };
            let c = assembles().inspect_err(|_| {
                let _ = DestroyWindow(view);
                let _ = DestroyWindow(input_window);
            })?;
            SetWindowLongPtrW(input_window, GWLP_USERDATA, Rc::as_ptr(&c.d) as isize);
            Ok(c)
        }
    }

    /// `dock` é o lugar dela na tela, em pixels físicos.
    fn open(&self, amb: Ambience, side: Side, dock: Rect, p: Palette, capture: Arc<Capture>) -> Result<()> {
        let d = &self.d;
        let k = amb.scale;
        let q = |v: f32| (v * k).round();
        let (w, h, m) = (q(WIDTH), q(HEIGHT), q(MARGIN));
        let area = (w + 2.0 * m, h + 2.0 * m);
        let motion = Motion { reduced: amb.is_calm, ..Default::default() };
        let background = if amb.transparent { Backdrop::Live } else { Backdrop::Solid };
        let style_of = GlassStyle::new(&d.gfx, background, k, if amb.is_dark { 0.85 } else { 0.5 })?;
        let pane = Glass::new(&d.gfx, area)?;
        pane.style(&style_of, &p)?;
        pane.move_to(Shape { rect: rect(m, m, w, h), radius: amb.corner(18.0, HEIGHT) }, None)?;
        let layer_view = d.gfx.layer()?;
        layer_view.visual.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
        pane.content.Children()?.InsertAtTop(&layer_view.visual)?;
        let (fw, fh, px) = capture.thumbnail();
        let photo = Bitmap::new(fw, fh, px.to_vec());
        let e = State {
            capture,
            photo,
            k,
            p,
            motion,
            layer_view,
            pane,
            _style_of: style_of,
            under_pointer: None,
            did_press: None,
            hearing_leave: false,
            dragging: false,
            speaks: Speaks::Ready,
            is_reading: None,
        };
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
            SetTimer(Some(d.input_window), LIVES, TIME, None);
            for (j, x, y, w, h) in [(d.view, x - m, y - m, area.0, area.1), (d.input_window, x, y, w, h)] {
                SetWindowPos(j, Some(HWND_TOPMOST), x as i32, y as i32, w as i32, h as i32, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            }
        }
        Ok(())
    }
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
        self.layer_view.paint(WIDTH, HEIGHT, self.k, |q| {
            q.fill(PHOTO, 10.0, p.text.alpha(0.07));
            let (w, h) = (self.photo.w as f32, self.photo.h as f32);
            // Uma pequena não cresce: ficaria borrada.
            let k = (PHOTO.w / w).min(PHOTO.h / h).min(1.0 / self.k);
            q.image(&self.photo, PHOTO.center(w * k, h * k), 6.0, 1.0);

            let on_close = self.under_pointer == Some(Piece::CloseBox);
            q.circle(CLOSE_BOX.cx(), CLOSE_BOX.cy(), CLOSE_BOX.w / 2.0, if on_close { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { Color::BLACK.alpha(0.6) });
            q.icon('\u{E711}', CLOSE_BOX, 9.0, Color::WHITE);

            if self.speaks.clickable() {
                q.fill(BUTTON, 9.0, p.text.alpha(if self.under_pointer == Some(Piece::Button) { 0.16 } else { 0.09 }));
            }
            q.text(self.speaks.text(), BUTTON, TextStyle { size: 12.5, weight: 500, align: Align::Center, color: p.text, wrap: false });
        })
    }
}

impl Inside {
    fn close(&self) {
        let _ = unsafe { KillTimer(Some(self.input_window), LIVES) };
        let time = {
            let mut e = self.st.borrow_mut();
            let Some(e) = e.as_mut() else { return };
            // Fechada, não mexe mais no que está copiado.
            e.is_reading = None;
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
    /// A imagem sai da memória aqui.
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
        unsafe {
            SetTimer(Some(self.input_window), LIVES, TIME, None);
        }
    }
    /// Acabou o tempo; com o ponteiro em cima, num arraste ou com o texto sendo lido, espera mais.
    fn ran_out(&self) {
        let _dpi = Dpi::fresh();
        let (mut p, mut r) = (POINT::default(), RECT::default());
        let on_top = unsafe { GetCursorPos(&mut p).is_ok() && GetWindowRect(self.input_window, &mut r).is_ok() };
        let on_top = on_top && (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y);
        if !on_top && self.st.borrow().as_ref().is_none_or(|e| e.is_reading.is_none() && !e.dragging) {
            self.close();
        }
    }

    fn says(&self, speaks: Speaks) {
        if let Some(e) = self.st.borrow_mut().as_mut() {
            e.speaks = speaks;
            let _ = e.paint();
        }
    }
    fn read(&self) {
        {
            let mut e = self.st.borrow_mut();
            let Some(e) = e.as_mut().filter(|e| e.speaks.clickable()) else { return };
            e.is_reading = Some(e.capture.read_text(self.input_window, DID_READ));
        }
        self.says(Speaks::IsReading);
    }
    fn did_read(&self) {
        // O aviso pode ser de uma captura que já foi trocada por outra.
        let Some(read_result) = self.st.borrow_mut().as_mut().and_then(|e| {
            let r = e.is_reading.as_ref()?.try_recv().ok()?;
            e.is_reading = None;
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
            let under_pointer = part_at(x, y);
            if std::mem::replace(&mut e.under_pointer, under_pointer) != under_pointer {
                let _ = e.paint();
            }
            let far = matches!(e.did_press, Some((Piece::Photo, x0, y0)) if (x - x0).hypot(y - y0) > 5.0);
            far.then(|| {
                (e.did_press, e.dragging) = (None, true);
                e.capture.clone()
            })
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
        let did_press = self.st.borrow_mut().as_mut().and_then(|e| e.did_press.take());
        let _ = unsafe { ReleaseCapture() };
        match did_press.map(|a| a.0).filter(|a| part_at(x, y) == Some(*a)) {
            Some(Piece::Button) => self.read(),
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
                    e.did_press = part_at(x, y).map(|p| (p, x, y));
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
        // O arraste tem o próprio laço de mensagens; esta cópia segura o cartão até o fim dele.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

impl Dock {
    /// Mostra a captura por uns segundos no lugar da anterior.
    pub fn capture(&self, c: Capture) {
        let _ = self.d.shows_capture(c);
    }
    /// Tira a captura que estiver à mostra.
    pub fn drop_capture(&self) {
        if let Some(c) = self.d.capture.borrow().as_ref() {
            c.d.close();
        }
    }
    /// Só para o exemplo: a janela que mostra a captura, agora visível em gravações, e a que recebe o ponteiro.
    #[doc(hidden)]
    pub fn capture_windows(&self) -> Option<[isize; 2]> {
        let c = self.d.capture.borrow();
        let d = &c.as_ref()?.d;
        let _ = unsafe { SetWindowDisplayAffinity(d.view, WDA_NONE) };
        Some([d.view.0 as isize, d.input_window.0 as isize])
    }
}

impl Internal {
    fn shows_capture(&self, capture: Capture) -> Result<()> {
        if self.capture.borrow().is_none() {
            let fresh = CardView::fresh(&self.gfx)?;
            self.capture.replace(Some(fresh));
        }
        let (amb, p) = self.for_small_window();
        let (side, dock) = self.plate_on_screen();
        self.capture.borrow().as_ref().map_or(Ok(()), |c| c.open(amb, side, dock, p, Arc::new(capture)))
    }
    /// O lado e o lugar da barra dos ícones na tela, com o espaço em que eles crescem. Escondida, o lugar para onde ela volta.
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

    #[test]
    fn next_to_the_dock_on_each_edge() {
        let (screen, dimension) = (rect(0.0, 0.0, 1920.0, 1080.0), (300.0, 200.0));
        let at_place = |side, dock| {
            let (x, y) = placement(side, dock, screen, dimension, 10.0);
            let r = rect(x, y, dimension.0, dimension.1);
            assert!(r.x >= 10.0 && r.y >= 10.0 && r.right() <= 1910.0 && r.bottom() <= 1070.0, "{side:?} {r:?}");
            assert!(r.right() <= dock.x || r.x >= dock.right() || r.bottom() <= dock.y || r.y >= dock.bottom(), "{side:?} por cima da dock");
            (x, y)
        };
        assert_eq!(at_place(Side::Bottom, rect(600.0, 980.0, 700.0, 90.0)), (1000.0, 770.0));
        assert_eq!(at_place(Side::Top, rect(600.0, 10.0, 700.0, 90.0)), (1000.0, 110.0));
        assert_eq!(at_place(Side::Left, rect(10.0, 200.0, 90.0, 700.0)), (110.0, 700.0));
        assert_eq!(at_place(Side::Right, rect(1820.0, 200.0, 90.0, 700.0)), (1510.0, 700.0));
        // Recolhida num ícone só, no canto da tela.
        assert_eq!(at_place(Side::Bottom, rect(10.0, 980.0, 80.0, 90.0)), (10.0, 770.0));
        assert_eq!(at_place(Side::Right, rect(1820.0, 10.0, 90.0, 80.0)), (1510.0, 10.0));
        // Num segundo monitor, à esquerda do principal.
        assert_eq!(placement(Side::Top, rect(-1800.0, 10.0, 100.0, 90.0), rect(-1920.0, 0.0, 1920.0, 1080.0), dimension, 10.0), (-1910.0, 110.0));
    }

    #[test]
    fn each_point_in_its_part() {
        assert_eq!(part_at(CLOSE_BOX.cx(), CLOSE_BOX.cy()), Some(Piece::CloseBox));
        assert_eq!(part_at(PHOTO.cx(), PHOTO.cy()), Some(Piece::Photo));
        assert_eq!(part_at(BUTTON.cx(), BUTTON.cy()), Some(Piece::Button));
        assert_eq!(part_at(2.0, 2.0), None);
    }
}
