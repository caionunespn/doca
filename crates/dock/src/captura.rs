//! A miniatura da captura de tela que acabou de ser feita, junto da dock por uns segundos: para arrastar, copiar o
//! texto ou fechar. Duas janelas, como a dock: a que mostra tem a sombra em volta e a que recebe o ponteiro, não.
use crate::cena::Ambiente;
use crate::{janela, lado, padrao, Dock, Dpi, Interno};
use doca_copiados::{copiar_texto, zerar, Captura, Lido};
use doca_idioma::t;
use doca_tipos::Lado;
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

const LARGURA: f32 = 252.0;
const ALTURA: f32 = 186.0;
const MARGEM: f32 = 36.0;
const FOTO: Rect = rect(8.0, 8.0, LARGURA - 16.0, 132.0);
const BOTAO: Rect = rect(8.0, 148.0, LARGURA - 16.0, 30.0);
const XIS: Rect = rect(LARGURA - 36.0, 14.0, 22.0, 22.0);
/// Entre a miniatura e a dock, ou a borda da tela.
const FOLGA: f32 = 10.0;

const VIVE: usize = 1;
const SOME: usize = 2;
const TEMPO: u32 = 6000;
const LEU: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Parte {
    Foto,
    Botao,
    Xis,
}

/// Onde a leitura do texto está; é o que o botão diz.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fala {
    Pronto,
    Lendo,
    Copiado,
    SemTexto,
    SemIdioma,
    Falhou,
    Ocupada,
}

impl Fala {
    fn texto(self) -> &'static str {
        match self {
            Fala::Pronto => t("Copiar texto"),
            Fala::Lendo => t("Lendo o texto…"),
            Fala::Copiado => t("Texto copiado"),
            Fala::SemTexto => t("Nenhum texto na imagem"),
            Fala::SemIdioma => t("O Windows não tem leitor de texto"),
            Fala::Falhou => t("Não deu para ler. Tentar de novo"),
            Fala::Ocupada => t("Não deu para copiar. Tentar de novo"),
        }
    }
    fn clicavel(self) -> bool {
        matches!(self, Fala::Pronto | Fala::Falhou | Fala::Ocupada)
    }
}

/// O canto da miniatura, que é `(w, h)`: para dentro da tela, na ponta da direita da dock ou, em pé, na de baixo.
fn lugar(lado: Lado, dock: Rect, tela: Rect, (w, h): (f32, f32), folga: f32) -> (f32, f32) {
    let (x, y) = match lado {
        Lado::Embaixo => (dock.right() - w, dock.y - folga - h),
        Lado::Cima => (dock.right() - w, dock.bottom() + folga),
        Lado::Esquerda => (dock.right() + folga, dock.bottom() - h),
        Lado::Direita => (dock.x - folga - w, dock.bottom() - h),
    };
    let prende = |v: f32, de: f32, ate: f32| v.min(ate - folga).max(de + folga).round();
    (prende(x, tela.x, tela.right() - w), prende(y, tela.y, tela.bottom() - h))
}

fn parte_em(x: f32, y: f32) -> Option<Parte> {
    // O X fica por cima da foto.
    [(XIS, Parte::Xis), (FOTO, Parte::Foto), (BOTAO, Parte::Botao)].into_iter().find(|(r, _)| r.contains(x, y)).map(|(_, p)| p)
}

pub struct Cartao {
    d: Rc<Dentro>,
}

struct Dentro {
    gfx: Rc<Gfx>,
    vista: HWND,
    entrada: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    /// Nada disto fica emprestado enquanto se chama algo do Windows que possa voltar para cá.
    est: RefCell<Option<Estado>>,
}

struct Estado {
    captura: Arc<Captura>,
    foto: Rc<Bitmap>,
    k: f32,
    p: Palette,
    mov: Motion,
    camada: Layer,
    vidro: Glass,
    _estilo: GlassStyle,
    sob: Option<Parte>,
    apertou: Option<(Parte, f32, f32)>,
    ouvindo_saida: bool,
    arrastando: bool,
    fala: Fala,
    lendo: Option<Receiver<Lido>>,
}

impl Drop for Estado {
    fn drop(&mut self) {
        if let Some(b) = Rc::get_mut(&mut self.foto) {
            zerar(&mut b.bgra);
        }
    }
}

impl Cartao {
    fn novo(gfx: &Rc<Gfx>) -> Result<Cartao> {
        let _dpi = Dpi::novo();
        unsafe {
            let vista = janela(w!("DocaVista"), Some(padrao), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let entrada = janela(w!("DocaCaptura"), Some(recebe), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(vista);
            })?;
            let monta = || -> Result<Cartao> {
                // Nem na próxima captura, nem numa gravação da tela.
                SetWindowDisplayAffinity(vista, WDA_EXCLUDEFROMCAPTURE)?;
                let sim = BOOL(1);
                DwmSetWindowAttribute(vista, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(vista, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                Ok(Cartao { d: Rc::new(Dentro { gfx: gfx.clone(), vista, entrada, raiz, _alvo: alvo, est: RefCell::new(None) }) })
            };
            let c = monta().inspect_err(|_| {
                let _ = DestroyWindow(vista);
                let _ = DestroyWindow(entrada);
            })?;
            SetWindowLongPtrW(entrada, GWLP_USERDATA, Rc::as_ptr(&c.d) as isize);
            Ok(c)
        }
    }

    /// `dock` é o lugar dela na tela, em pixels físicos.
    fn abrir(&self, amb: Ambiente, lado: Lado, dock: Rect, p: Palette, captura: Arc<Captura>) -> Result<()> {
        let d = &self.d;
        let k = amb.escala;
        let q = |v: f32| (v * k).round();
        let (w, h, m) = (q(LARGURA), q(ALTURA), q(MARGEM));
        let area = (w + 2.0 * m, h + 2.0 * m);
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        let fundo = if amb.transparente { Backdrop::Live } else { Backdrop::Solid };
        let estilo = GlassStyle::new(&d.gfx, fundo, k, if amb.escuro { 0.85 } else { 0.5 })?;
        let vidro = Glass::new(&d.gfx, area)?;
        vidro.style(&estilo, &p)?;
        vidro.move_to(Shape { rect: rect(m, m, w, h), radius: amb.canto(18.0, ALTURA) }, None)?;
        let camada = d.gfx.layer()?;
        camada.visual.SetOffset(Vector3 { X: m, Y: m, Z: 0.0 })?;
        vidro.content.Children()?.InsertAtTop(&camada.visual)?;
        let (fw, fh, px) = captura.miniatura();
        let foto = Bitmap::new(fw, fh, px.to_vec());
        let e = Estado { captura, foto, k, p, mov, camada, vidro, _estilo: estilo, sob: None, apertou: None, ouvindo_saida: false, arrastando: false, fala: Fala::Pronto, lendo: None };
        e.pintar()?;
        d.raiz.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        let filhos = d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&e.vidro.root)?;
        e.vidro.pop_in((m + w / 2.0, m + h / 2.0), mov.popover())?;
        d.est.replace(Some(e));

        let (tx, ty, tw, th) = amb.tela;
        let (x, y) = lugar(lado, dock, rect(tx as f32, ty as f32, tw as f32, th as f32), (w, h), q(FOLGA));
        let _dpi = Dpi::novo();
        unsafe {
            let _ = KillTimer(Some(d.entrada), SOME);
            SetTimer(Some(d.entrada), VIVE, TEMPO, None);
            for (j, x, y, w, h) in [(d.vista, x - m, y - m, area.0, area.1), (d.entrada, x, y, w, h)] {
                SetWindowPos(j, Some(HWND_TOPMOST), x as i32, y as i32, w as i32, h as i32, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            }
        }
        Ok(())
    }
}

impl Drop for Cartao {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.entrada, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.entrada);
            let _ = DestroyWindow(self.d.vista);
        }
    }
}

impl Estado {
    fn pintar(&self) -> Result<()> {
        let p = self.p;
        self.camada.paint(LARGURA, ALTURA, self.k, |q| {
            q.fill(FOTO, 10.0, p.text.alpha(0.07));
            let (w, h) = (self.foto.w as f32, self.foto.h as f32);
            // Uma pequena não cresce: ficaria borrada.
            let k = (FOTO.w / w).min(FOTO.h / h).min(1.0 / self.k);
            q.image(&self.foto, FOTO.center(w * k, h * k), 6.0, 1.0);

            let no_xis = self.sob == Some(Parte::Xis);
            q.circle(XIS.cx(), XIS.cy(), XIS.w / 2.0, if no_xis { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { Color::BLACK.alpha(0.6) });
            q.icon('\u{E711}', XIS, 9.0, Color::WHITE);

            if self.fala.clicavel() {
                q.fill(BOTAO, 9.0, p.text.alpha(if self.sob == Some(Parte::Botao) { 0.16 } else { 0.09 }));
            }
            q.text(self.fala.texto(), BOTAO, TextStyle { size: 12.5, weight: 500, align: Align::Center, color: p.text, wrap: false });
        })
    }
}

impl Dentro {
    fn fechar(&self) {
        let _ = unsafe { KillTimer(Some(self.entrada), VIVE) };
        let tempo = {
            let mut e = self.est.borrow_mut();
            let Some(e) = e.as_mut() else { return };
            // Fechada, não mexe mais no que está copiado.
            e.lendo = None;
            let _ = e.vidro.pop_out(e.mov.content_out());
            e.mov.content_out()
        };
        unsafe {
            let _ = ShowWindow(self.entrada, SW_HIDE);
            if SetTimer(Some(self.entrada), SOME, tempo.as_millis() as u32 + 20, None) == 0 {
                self.some();
            }
        }
    }
    /// A imagem sai da memória aqui.
    fn some(&self) {
        unsafe {
            let _ = KillTimer(Some(self.entrada), SOME);
            let _ = ShowWindow(self.vista, SW_HIDE);
        }
        let _ = self.raiz.Children().and_then(|f| f.RemoveAll());
        self.est.take();
        self.gfx.trim();
    }
    fn conta_de_novo(&self) {
        unsafe {
            SetTimer(Some(self.entrada), VIVE, TEMPO, None);
        }
    }
    /// Acabou o tempo; com o ponteiro em cima, num arraste ou com o texto sendo lido, espera mais.
    fn venceu(&self) {
        let _dpi = Dpi::novo();
        let (mut p, mut r) = (POINT::default(), RECT::default());
        let em_cima = unsafe { GetCursorPos(&mut p).is_ok() && GetWindowRect(self.entrada, &mut r).is_ok() };
        let em_cima = em_cima && (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y);
        if !em_cima && self.est.borrow().as_ref().is_none_or(|e| e.lendo.is_none() && !e.arrastando) {
            self.fechar();
        }
    }

    fn diz(&self, fala: Fala) {
        if let Some(e) = self.est.borrow_mut().as_mut() {
            e.fala = fala;
            let _ = e.pintar();
        }
    }
    fn ler(&self) {
        {
            let mut e = self.est.borrow_mut();
            let Some(e) = e.as_mut().filter(|e| e.fala.clicavel()) else { return };
            e.lendo = Some(e.captura.ler_texto(self.entrada, LEU));
        }
        self.diz(Fala::Lendo);
    }
    fn leu(&self) {
        // O aviso pode ser de uma captura que já foi trocada por outra.
        let Some(lido) = self.est.borrow_mut().as_mut().and_then(|e| {
            let r = e.lendo.as_ref()?.try_recv().ok()?;
            e.lendo = None;
            Some(r)
        }) else {
            return;
        };
        self.diz(match lido {
            Lido::Texto(t) if copiar_texto(self.entrada, &t) => Fala::Copiado,
            Lido::Texto(_) => Fala::Ocupada,
            Lido::Nada => Fala::SemTexto,
            Lido::SemIdioma => Fala::SemIdioma,
            Lido::Falhou => Fala::Falhou,
        });
        self.conta_de_novo();
    }

    fn aponta(&self, x: f32, y: f32) {
        let arrasta = {
            let mut e = self.est.borrow_mut();
            let Some(e) = e.as_mut() else { return };
            if !std::mem::replace(&mut e.ouvindo_saida, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.entrada, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            let sob = parte_em(x, y);
            if std::mem::replace(&mut e.sob, sob) != sob {
                let _ = e.pintar();
            }
            let longe = matches!(e.apertou, Some((Parte::Foto, x0, y0)) if (x - x0).hypot(y - y0) > 5.0);
            longe.then(|| {
                (e.apertou, e.arrastando) = (None, true);
                e.captura.clone()
            })
        };
        let Some(c) = arrasta else { return };
        unsafe {
            let _ = ReleaseCapture();
            let _ = KillTimer(Some(self.entrada), VIVE);
        }
        let foi = c.arrastar(self.entrada);
        if let Some(e) = self.est.borrow_mut().as_mut() {
            e.arrastando = false;
        }
        if foi {
            self.fechar();
        } else {
            self.conta_de_novo();
        }
    }
    fn solta(&self, x: f32, y: f32) {
        let apertou = self.est.borrow_mut().as_mut().and_then(|e| e.apertou.take());
        let _ = unsafe { ReleaseCapture() };
        match apertou.map(|a| a.0).filter(|a| parte_em(x, y) == Some(*a)) {
            Some(Parte::Botao) => self.ler(),
            Some(Parte::Xis) => self.fechar(),
            _ => {}
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let k = self.est.borrow().as_ref().map_or(1.0, |e| e.k);
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32 / k, (lp.0 >> 16 & 0xffff) as i16 as f32 / k);
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => self.aponta(x, y),
            WM_LBUTTONDOWN => {
                if let Some(e) = self.est.borrow_mut().as_mut() {
                    e.apertou = parte_em(x, y).map(|p| (p, x, y));
                }
                unsafe { SetCapture(self.entrada) };
            }
            WM_LBUTTONUP => self.solta(x, y),
            WM_CAPTURECHANGED => {
                if let Some(e) = self.est.try_borrow_mut().ok().as_mut().and_then(|e| e.as_mut()) {
                    e.apertou = None;
                }
            }
            WM_MOUSELEAVE => {
                if let Some(e) = self.est.borrow_mut().as_mut() {
                    (e.ouvindo_saida, e.sob) = (false, None);
                    let _ = e.pintar();
                }
                self.conta_de_novo();
            }
            WM_TIMER if wp.0 == VIVE => self.venceu(),
            WM_TIMER if wp.0 == SOME => self.some(),
            LEU => self.leu(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Dentro;
    if !p.is_null() {
        // O arraste tem o próprio laço de mensagens; esta cópia segura o cartão até o fim dele.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

impl Dock {
    /// Mostra a captura por uns segundos no lugar da anterior.
    pub fn captura(&self, c: Captura) {
        let _ = self.d.mostra_captura(c);
    }
    /// Tira a captura que estiver à mostra.
    pub fn sem_captura(&self) {
        if let Some(c) = self.d.captura.borrow().as_ref() {
            c.d.fechar();
        }
    }
    /// Só para o exemplo: a janela que mostra a captura, agora visível em gravações, e a que recebe o ponteiro.
    #[doc(hidden)]
    pub fn janelas_da_captura(&self) -> Option<[isize; 2]> {
        let c = self.d.captura.borrow();
        let d = &c.as_ref()?.d;
        let _ = unsafe { SetWindowDisplayAffinity(d.vista, WDA_NONE) };
        Some([d.vista.0 as isize, d.entrada.0 as isize])
    }
}

impl Interno {
    fn mostra_captura(&self, captura: Captura) -> Result<()> {
        if self.captura.borrow().is_none() {
            let novo = Cartao::novo(&self.gfx)?;
            self.captura.replace(Some(novo));
        }
        let (amb, p) = self.para_janelinha();
        let (lado, dock) = self.placa_na_tela();
        self.captura.borrow().as_ref().map_or(Ok(()), |c| c.abrir(amb, lado, dock, p, Arc::new(captura)))
    }
    /// O lado e o lugar da barra dos ícones na tela, com o espaço em que eles crescem. Escondida, o lugar para onde ela volta.
    fn placa_na_tela(&self) -> (Lado, Rect) {
        let (e, a) = (self.est.borrow(), self.amb.get());
        let r = e.cena.ret_placa();
        let topo = r.y.min(e.cena.topo_crescido() - e.cena.empilha().1 as f32);
        let r = rect(r.x, topo + self.origem.get() as f32, r.w, r.bottom() - topo);
        (a.lado, lado::para_tela(a.lado, a.altura as f32, r).offset(a.tela.0 as f32, a.tela.1 as f32))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn junto_da_dock_em_cada_borda() {
        let (tela, tam) = (rect(0.0, 0.0, 1920.0, 1080.0), (300.0, 200.0));
        let em = |lado, dock| {
            let (x, y) = lugar(lado, dock, tela, tam, 10.0);
            let r = rect(x, y, tam.0, tam.1);
            assert!(r.x >= 10.0 && r.y >= 10.0 && r.right() <= 1910.0 && r.bottom() <= 1070.0, "{lado:?} {r:?}");
            assert!(r.right() <= dock.x || r.x >= dock.right() || r.bottom() <= dock.y || r.y >= dock.bottom(), "{lado:?} por cima da dock");
            (x, y)
        };
        assert_eq!(em(Lado::Embaixo, rect(600.0, 980.0, 700.0, 90.0)), (1000.0, 770.0));
        assert_eq!(em(Lado::Cima, rect(600.0, 10.0, 700.0, 90.0)), (1000.0, 110.0));
        assert_eq!(em(Lado::Esquerda, rect(10.0, 200.0, 90.0, 700.0)), (110.0, 700.0));
        assert_eq!(em(Lado::Direita, rect(1820.0, 200.0, 90.0, 700.0)), (1510.0, 700.0));
        // Recolhida num ícone só, no canto da tela.
        assert_eq!(em(Lado::Embaixo, rect(10.0, 980.0, 80.0, 90.0)), (10.0, 770.0));
        assert_eq!(em(Lado::Direita, rect(1820.0, 10.0, 90.0, 80.0)), (1510.0, 10.0));
        // Num segundo monitor, à esquerda do principal.
        assert_eq!(lugar(Lado::Cima, rect(-1800.0, 10.0, 100.0, 90.0), rect(-1920.0, 0.0, 1920.0, 1080.0), tam, 10.0), (-1910.0, 110.0));
    }

    #[test]
    fn cada_ponto_na_sua_parte() {
        assert_eq!(parte_em(XIS.cx(), XIS.cy()), Some(Parte::Xis));
        assert_eq!(parte_em(FOTO.cx(), FOTO.cy()), Some(Parte::Foto));
        assert_eq!(parte_em(BOTAO.cx(), BOTAO.cy()), Some(Parte::Botao));
        assert_eq!(parte_em(2.0, 2.0), None);
    }
}
