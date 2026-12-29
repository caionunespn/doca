//! Uma janela ao vivo, pequena, por cima de tudo: a que fica no canto da tela e a que vai com o ponteiro ao se levar
//! uma prévia. Duas janelas, como a dock: a que mostra tem a sombra em volta e a que recebe o ponteiro, não.
use crate::cena::Ambiente;
use crate::{janela, padrao, Alvo, Dock, Dpi, Interno};
use doca_idioma::t;
use doca_tipos::{AcaoDock, Janela};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle, Thumbs};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::Vector3;

const MARGEM: f32 = 36.0;
const BORDA: f32 = 7.0;
const TITULO: f32 = 30.0;
const XIS: f32 = 22.0;
/// A largura com que a miniatura nasce, a menor e a maior.
const LARGURA: f32 = 340.0;
const MENOR: f32 = 170.0;
const MAIOR: f32 = 1100.0;
/// De uma janela em pé, a altura é que nasce limitada.
const ALTURA: f32 = 380.0;
/// Quanto de cada canto serve para mudar o tamanho.
const PONTA: f32 = 16.0;
const FOLGA: f32 = 12.0;
const CONFERE: usize = 1;

/// O cartão e a miniatura dentro dele, a partir da largura dela.
fn medidas(larga: f32, prop: f32) -> ((f32, f32), Rect) {
    let foto = rect(BORDA, TITULO, larga, larga * prop);
    ((larga + 2.0 * BORDA, TITULO + foto.h + BORDA), foto)
}

/// O canto livre mais perto da direita e do fundo da área: sobe e, sem lugar, vai para a esquerda.
fn livre(area: Rect, (w, h): (f32, f32), folga: f32, ocupados: &[Rect]) -> (f32, f32) {
    let de = (area.right() - w - folga, area.bottom() - h - folga);
    let bate = |x: f32, y: f32| ocupados.iter().find(|o| x < o.right() && o.x < x + w && y < o.bottom() && o.y < y + h);
    let (mut x, mut y) = de;
    while let Some(o) = bate(x, y) {
        y = o.y - h - folga;
        if y < area.y {
            (x, y) = (x - w - folga, de.1);
        }
        if x < area.x {
            return de;
        }
    }
    (x, y)
}

/// Quanto a miniatura cresce com a mão andando `(dx, dy)` a partir de um canto que cresce para `sentido`.
fn cresce((dx, dy): (f32, f32), sentido: (f32, f32), prop: f32) -> f32 {
    let (a, b) = (dx * sentido.0, dy * sentido.1 / prop);
    if a.abs() > b.abs() {
        a
    } else {
        b
    }
}

/// A janela que só mostra.
struct Vista {
    h: HWND,
    gfx: Rc<Gfx>,
    k: f32,
    p: Palette,
    raio: f32,
    vidro: Glass,
    camada: Layer,
    imagem: Thumbs,
    _estilo: GlassStyle,
    _alvo: DesktopWindowTarget,
}

impl Vista {
    fn nova(gfx: &Rc<Gfx>, amb: Ambiente, p: Palette) -> Result<Vista> {
        let _dpi = Dpi::novo();
        unsafe {
            // Com o nome da prévia da barra do Windows, o Chrome e os parentes dele continuam desenhando a janela que
            // está coberta; com outro, a miniatura deles congelaria.
            let h = janela(w!("TaskListThumbnailWnd"), Some(padrao), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let monta = || -> Result<Vista> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                // Embaixo: a camada de cima da janela é da miniatura.
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let k = amb.escala;
                let raiz: ContainerVisual = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let estilo = GlassStyle::new(gfx, if amb.transparente { Backdrop::Live } else { Backdrop::Solid }, k, if amb.escuro { 0.85 } else { 0.5 })?;
                let vidro = Glass::new(gfx, (1.0, 1.0))?;
                vidro.style(&estilo, &p)?;
                let camada = gfx.layer()?;
                let m = (MARGEM * k).round();
                camada.visual.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
                vidro.content.Children()?.InsertAtTop(&camada.visual)?;
                raiz.Children()?.InsertAtTop(&vidro.root)?;
                vidro.show()?;
                Ok(Vista { h, gfx: gfx.clone(), k, p, raio: amb.canto(14.0, 100.0), vidro, camada, imagem: Thumbs::new(h.0 as isize), _estilo: estilo, _alvo: alvo })
            };
            monta().inspect_err(|_| {
                let _ = DestroyWindow(h);
            })
        }
    }

    /// O tamanho do cartão em pixels.
    fn tamanho(&self, larga: f32, prop: f32) -> (i32, i32) {
        let (w, h) = medidas(larga, prop).0;
        ((w * self.k).round() as i32, (h * self.k).round() as i32)
    }

    /// Com `None` no lugar da janela, diz que ela está minimizada.
    fn pinta(&mut self, quem: Option<Janela>, titulo: &str, larga: f32, prop: f32, no_xis: bool) -> Result<()> {
        let (k, p) = (self.k, self.p);
        let ((w, h), foto) = medidas(larga, prop);
        self.camada.paint(w, h, k, |q| {
            q.text(titulo, rect(BORDA + 6.0, 0.0, w - 2.0 * BORDA - XIS - 12.0, TITULO), TextStyle { size: 12.0, weight: 500, align: Align::Left, color: p.text, wrap: false });
            let x = xis(w);
            q.circle(x.cx(), x.cy(), XIS / 2.0 - 1.0, if no_xis { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { p.text.alpha(0.12) });
            q.icon('\u{E711}', x, 8.5, if no_xis { Color::WHITE } else { p.text });
            if quem.is_none() {
                q.fill(foto, 8.0, p.text.alpha(0.07));
                q.text(t("Minimizada. Clique para abrir"), foto.inset(10.0, 0.0), TextStyle { size: 12.5, weight: 400, align: Align::Center, color: p.dim, wrap: false });
            }
        })?;
        let m = (MARGEM * k).round();
        let (cw, ch) = self.tamanho(larga, prop);
        self.vidro.resize_overlay(cw as f32 + 2.0 * m, ch as f32 + 2.0 * m)?;
        self.vidro.move_to(Shape { rect: rect(m, m, cw as f32, ch as f32), radius: self.raio }, None)?;
        let lugar = foto.scale(k).offset(m, m);
        match quem {
            None => self.imagem.clear(),
            // Recomeçar a cada passo do ponteiro faria a miniatura piscar.
            Some(_) if self.imagem.any() && self.imagem.healthy() => self.imagem.stretch(lugar, 8.0 * k),
            Some(j) => self.imagem.show(&[(j, lugar)], 8.0 * k),
        }
        Ok(())
    }

    fn por(&self, (x, y): (i32, i32), (w, h): (i32, i32)) {
        let _dpi = Dpi::novo();
        let m = (MARGEM * self.k).round() as i32;
        unsafe {
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), x - m, y - m, w + 2 * m, h + 2 * m, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
    }
}

impl Drop for Vista {
    fn drop(&mut self) {
        self.imagem.clear();
        unsafe {
            let _ = DestroyWindow(self.h);
        }
        self.gfx.trim();
    }
}

fn xis(w: f32) -> Rect {
    rect(w - BORDA - XIS, (TITULO - XIS) / 2.0, XIS, XIS)
}

/// Altura sobre largura.
fn proporcao((w, h): (f32, f32)) -> f32 {
    (h / w).clamp(0.1, 4.0)
}

/// A largura com que a miniatura nasce, sem o cartão passar de `alto`.
fn de_inicio(prop: f32, alto: f32) -> f32 {
    LARGURA.min(ALTURA / prop).max(MENOR).min(((alto - TITULO - BORDA) / prop).max(XIS * 2.0))
}

fn titulo(j: Janela) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(j as _), &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

pub struct Flutuante {
    d: Rc<Dentro>,
}

struct Dentro {
    acao: Rc<dyn Fn(AcaoDock)>,
    janela: Janela,
    entrada: HWND,
    est: RefCell<Estado>,
}

#[derive(Clone, Copy, PartialEq)]
enum Parte {
    Xis,
    /// Um canto, e para onde ele cresce.
    Ponta(f32, f32),
    Resto,
}

struct Mao {
    parte: Parte,
    /// Onde começou, na tela, com o lugar e a largura de então.
    de: (i32, i32),
    canto: (i32, i32),
    larga: f32,
    andou: bool,
}

struct Estado {
    vista: Vista,
    titulo: String,
    /// A última conhecida, para o cartão não mudar de forma ao minimizar.
    prop: f32,
    /// O tamanho da janela de verdade; `None` se ela está minimizada ou não tem miniatura.
    fonte: Option<(f32, f32)>,
    larga: f32,
    canto: (i32, i32),
    no_xis: bool,
    mao: Option<Mao>,
    ouvindo_saida: bool,
}

impl Estado {
    fn pinta(&mut self, j: Janela) {
        let _ = self.vista.pinta(self.fonte.map(|_| j), &self.titulo, self.larga, self.prop, self.no_xis);
    }
}

impl Flutuante {
    fn nova(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>, j: Janela, amb: Ambiente, p: Palette, area: Rect, ocupados: &[Rect]) -> Result<Flutuante> {
        let vista = Vista::nova(gfx, amb, p)?;
        let fonte = crate::tamanho(vista.h, j);
        let prop = fonte.map_or(0.6, proporcao);
        let larga = de_inicio(prop, area.h / vista.k - 2.0 * FOLGA);
        let (w, h) = vista.tamanho(larga, prop);
        let (x, y) = livre(area, (w as f32, h as f32), (FOLGA * vista.k).round(), ocupados);
        let _dpi = Dpi::novo();
        let entrada = janela(w!("DocaFlutuante"), Some(recebe), WINDOW_EX_STYLE(0))?;
        let mut est = Estado { vista, titulo: titulo(j), prop, fonte, larga, canto: (x as i32, y as i32), no_xis: false, mao: None, ouvindo_saida: false };
        est.pinta(j);
        let f = Flutuante { d: Rc::new(Dentro { acao, janela: j, entrada, est: RefCell::new(est) }) };
        unsafe {
            SetWindowLongPtrW(entrada, GWLP_USERDATA, Rc::as_ptr(&f.d) as isize);
            SetTimer(Some(entrada), CONFERE, 400, None);
        }
        f.d.situa();
        Ok(f)
    }

    pub fn janela(&self) -> Janela {
        self.d.janela
    }
    /// O lugar dela na tela, em pixels físicos.
    pub fn lugar(&self) -> Rect {
        let e = self.d.est.borrow();
        let (w, h) = e.vista.tamanho(e.larga, e.prop);
        rect(e.canto.0 as f32, e.canto.1 as f32, w as f32, h as f32)
    }
    /// Volta para dentro da tela, se o monitor em que estava se foi.
    pub fn acomodar(&self) {
        self.d.puxa_para_dentro();
    }
    /// Só para o exemplo: a que recebe o ponteiro.
    #[doc(hidden)]
    pub fn entrada(&self) -> isize {
        self.d.entrada.0 as isize
    }
}

impl Drop for Flutuante {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.entrada, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.entrada);
        }
    }
}

impl Dentro {
    fn situa(&self) {
        let _dpi = Dpi::novo();
        let e = self.est.borrow();
        let ((x, y), (w, h)) = (e.canto, e.vista.tamanho(e.larga, e.prop));
        e.vista.por(e.canto, (w, h));
        unsafe {
            let _ = SetWindowPos(self.entrada, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
    }

    fn puxa_para_dentro(&self) {
        let _dpi = Dpi::novo();
        {
            let e = &mut *self.est.borrow_mut();
            let (w, h) = e.vista.tamanho(e.larga, e.prop);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let meio = POINT { x: e.canto.0 + w / 2, y: e.canto.1 + h / 2 };
            if !unsafe { GetMonitorInfoW(MonitorFromPoint(meio, MONITOR_DEFAULTTONEAREST), &mut i) }.as_bool() {
                return;
            }
            let a = i.rcMonitor;
            e.canto = (e.canto.0.min(a.right - w).max(a.left), e.canto.1.min(a.bottom - h).max(a.top));
        }
        self.situa();
    }

    /// A janela pode ter fechado, mudado de tamanho ou de título, ou se minimizado.
    fn confere(&self) {
        if !unsafe { IsWindow(Some(HWND(self.janela as _))) }.as_bool() {
            return (self.acao)(AcaoDock::PararDeFlutuar(self.janela));
        }
        let mudou = {
            let e = &mut *self.est.borrow_mut();
            if e.mao.is_some() {
                return;
            }
            let (fonte, titulo) = (crate::tamanho(e.vista.h, self.janela), titulo(self.janela));
            let mudou = e.fonte != fonte;
            if !mudou && e.titulo == titulo {
                return;
            }
            (e.fonte, e.prop, e.titulo) = (fonte, fonte.map_or(e.prop, proporcao), titulo);
            if mudou {
                // De outro tamanho, a miniatura recomeça.
                e.vista.imagem.clear();
            }
            e.pinta(self.janela);
            mudou
        };
        if mudou {
            self.puxa_para_dentro();
        }
    }

    fn em(&self, x: f32, y: f32) -> Parte {
        let e = self.est.borrow();
        let (w, h) = medidas(e.larga, e.prop).0;
        if xis(w).contains(x, y) {
            return Parte::Xis;
        }
        let ponta = |v: f32, ate: f32| if v < PONTA { -1.0 } else { f32::from(v > ate - PONTA) };
        match (ponta(x, w), ponta(y, h)) {
            (a, b) if a != 0.0 && b != 0.0 => Parte::Ponta(a, b),
            _ => Parte::Resto,
        }
    }

    fn move_ponteiro(&self, x: f32, y: f32) {
        let _dpi = Dpi::novo();
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let no_xis = self.em(x, y) == Parte::Xis;
        {
            let e = &mut *self.est.borrow_mut();
            if !std::mem::replace(&mut e.ouvindo_saida, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.entrada, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            let Some(m) = &mut e.mao else {
                if std::mem::replace(&mut e.no_xis, no_xis) != no_xis {
                    e.pinta(self.janela);
                }
                return;
            };
            let andou = (p.x - m.de.0, p.y - m.de.1);
            m.andou |= f64::from(andou.0).hypot(f64::from(andou.1)) > f64::from(5.0 * e.vista.k);
            if !m.andou || m.parte == Parte::Xis {
                return;
            }
            if let Parte::Ponta(sx, sy) = m.parte {
                let k = e.vista.k;
                let era = e.vista.tamanho(m.larga, e.prop);
                e.larga = (m.larga + cresce((andou.0 as f32 / k, andou.1 as f32 / k), (sx, sy), e.prop)).clamp(MENOR, MAIOR);
                let (w, h) = e.vista.tamanho(e.larga, e.prop);
                // O canto oposto fica parado.
                e.canto = (if sx < 0.0 { m.canto.0 + era.0 - w } else { m.canto.0 }, if sy < 0.0 { m.canto.1 + era.1 - h } else { m.canto.1 });
                e.pinta(self.janela);
            } else {
                e.canto = (m.canto.0 + andou.0, m.canto.1 + andou.1);
            }
        }
        self.situa();
    }

    fn aperta(&self, x: f32, y: f32) {
        let _dpi = Dpi::novo();
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let parte = self.em(x, y);
        let e = &mut *self.est.borrow_mut();
        e.mao = Some(Mao { parte, de: (p.x, p.y), canto: e.canto, larga: e.larga, andou: false });
        unsafe { SetCapture(self.entrada) };
    }

    fn solta(&self, x: f32, y: f32) {
        let mao = self.est.borrow_mut().mao.take();
        let _ = unsafe { ReleaseCapture() };
        let j = self.janela;
        match mao {
            Some(Mao { parte: Parte::Xis, .. }) if self.em(x, y) == Parte::Xis => (self.acao)(AcaoDock::PararDeFlutuar(j)),
            Some(Mao { parte: Parte::Xis, .. }) | None => {}
            Some(m) if m.andou => {
                if let Parte::Ponta(..) = m.parte {
                    let e = &mut *self.est.borrow_mut();
                    e.vista.imagem.sharpen(8.0 * e.vista.k);
                }
                self.puxa_para_dentro()
            }
            Some(_) => {
                (self.acao)(AcaoDock::PararDeFlutuar(j));
                (self.acao)(AcaoDock::IrPara(j));
            }
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let k = self.est.try_borrow().ok()?.vista.k;
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32 / k, (lp.0 >> 16 & 0xffff) as i16 as f32 / k);
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_SETCURSOR => {
                let _dpi = Dpi::novo();
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p).map(|()| ScreenToClient(self.entrada, &mut p)) };
                let qual = match self.em(p.x as f32 / k, p.y as f32 / k) {
                    Parte::Ponta(a, b) if a == b => IDC_SIZENWSE,
                    Parte::Ponta(..) => IDC_SIZENESW,
                    _ => IDC_ARROW,
                };
                let _ = unsafe { LoadCursorW(None, qual).map(|c| SetCursor(Some(c))) };
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => self.move_ponteiro(x, y),
            WM_LBUTTONDOWN => self.aperta(x, y),
            WM_LBUTTONUP => self.solta(x, y),
            WM_CAPTURECHANGED => self.est.borrow_mut().mao = None,
            WM_MOUSELEAVE => {
                let e = &mut *self.est.borrow_mut();
                e.ouvindo_saida = false;
                if std::mem::take(&mut e.no_xis) {
                    e.pinta(self.janela);
                }
            }
            WM_TIMER if wp.0 == CONFERE => self.confere(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Dentro;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

/// A miniatura na mão.
pub(crate) struct Levada {
    janela: Janela,
    vista: Vista,
    tamanho: (i32, i32),
}

impl Levada {
    fn segue(&self) {
        let _dpi = Dpi::novo();
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_ok() {
            let (w, h) = self.tamanho;
            self.vista.por((p.x - w / 2, p.y - h / 2), self.tamanho);
        }
    }
}

impl Dock {
    /// Põe a janela ao vivo no canto da tela, fora dos lugares já `ocupados` por outras.
    pub fn flutuar(&self, j: Janela, ocupados: &[Rect]) -> Option<Flutuante> {
        let d = &self.d;
        let (amb, p) = d.para_janelinha();
        let (x, y, w, h) = amb.tela;
        let fundo = self.topo().min(y + h);
        let area = rect(x as f32, y as f32, w as f32, (fundo - y) as f32);
        Flutuante::nova(&d.gfx, d.acao.clone(), j, amb, p, area, ocupados).ok()
    }
}

impl Interno {
    /// Leva a janela da miniatura que está apertada; `false` se não há nenhuma na mão.
    pub(crate) fn leva(&self, x: f32, y: f32) -> bool {
        if let Some(l) = self.levada.borrow().as_ref() {
            l.segue();
            return true;
        }
        let j = {
            let e = &mut *self.est.borrow_mut();
            let Some((Alvo::Miniatura(j, false), (x0, y0), WM_LBUTTONDOWN)) = e.apertado else { return false };
            if (x - x0).hypot(y - y0) <= 6.0 * e.cena.amb.escala {
                return false;
            }
            let _ = e.aperta(&Alvo::Miniatura(j, false), false);
            let _ = e.fecha_previa();
            let _ = e.aponta(None, 0.0);
            j
        };
        self.espiar(None);
        self.regiao();
        let (amb, p) = self.para_janelinha();
        let levada = Vista::nova(&self.gfx, amb, p).and_then(|mut vista| {
            let prop = crate::tamanho(vista.h, j).map(proporcao);
            let (larga, titulo) = ((240.0f32).min(200.0 / prop.unwrap_or(0.6)), titulo(j));
            vista.pinta(prop.map(|_| j), &titulo, larga, prop.unwrap_or(0.6), false)?;
            let tamanho = vista.tamanho(larga, prop.unwrap_or(0.6));
            Ok(Levada { janela: j, vista, tamanho })
        });
        if let Ok(l) = levada {
            l.segue();
            self.levada.replace(Some(l));
        }
        true
    }

    /// Solta a janela onde o ponteiro está; sobre a dock, desiste.
    pub(crate) fn entrega(&self, x: f32, y: f32) {
        let _dpi = Dpi::novo();
        let j = self.levada.borrow().as_ref().map(|l| l.janela);
        let na_dock = self.est.borrow().alvo_em(x, y).is_some();
        let mut p = POINT::default();
        let sabe = unsafe { GetCursorPos(&mut p) }.is_ok();
        self.larga();
        if let Some(j) = j.filter(|_| sabe && !na_dock) {
            (self.acao)(AcaoDock::LevarJanela(j, p.x, p.y));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nasce_inteira_na_tela() {
        assert_eq!(de_inicio(0.6, 1000.0), LARGURA);
        for (prop, alto) in [(4.0, 640.0), (4.0, 300.0), (1.5, 400.0)] {
            assert!(medidas(de_inicio(prop, alto), prop).0 .1 <= alto, "{prop} em {alto}");
        }
    }

    #[test]
    fn empilha_sem_cobrir() {
        let area = rect(0.0, 0.0, 1000.0, 500.0);
        let um = livre(area, (200.0, 200.0), 10.0, &[]);
        assert_eq!(um, (790.0, 290.0));
        let r1 = rect(um.0, um.1, 200.0, 200.0);
        let dois = livre(area, (200.0, 200.0), 10.0, &[r1]);
        assert_eq!(dois, (790.0, 80.0));
        let r2 = rect(dois.0, dois.1, 200.0, 200.0);
        assert_eq!(livre(area, (200.0, 200.0), 10.0, &[r1, r2]), (580.0, 290.0));
        // Sem lugar nenhum, no canto mesmo.
        assert_eq!(livre(area, (200.0, 200.0), 10.0, &[area]), (790.0, 290.0));
    }

    #[test]
    fn cresce_para_fora() {
        assert_eq!(cresce((30.0, 2.0), (1.0, 1.0), 0.5), 30.0);
        assert_eq!(cresce((-30.0, 2.0), (-1.0, 1.0), 0.5), 30.0);
        assert_eq!(cresce((1.0, -20.0), (1.0, -1.0), 0.5), 40.0);
    }
}
