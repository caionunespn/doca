//! O cartão de quem está pesando no computador, aberto pelo anel de uso da barra.
use crate::cena::Ambiente;
use crate::{pintura, Dock, Dpi, Interno as DaDock};
use doca_idioma::t;
use doca_tipos::{AcaoDock, App, PedidoPeso, Peso};
use smooth_compose::glass::{fade, go, scale};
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
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

const QUANTOS: usize = 6;
const LARGURA: f32 = 340.0;
const TOPO: f32 = 42.0;
const LINHA: f32 = 46.0;
const PE: f32 = 42.0;
const ALTURA: f32 = TOPO + LINHA * QUANTOS as f32 + PE;
const MARGEM: f32 = 36.0;
const GERENCIADOR: Rect = rect(8.0, ALTURA - PE + 5.0, LARGURA - 16.0, PE - 12.0);
const JA: Duration = Duration::ZERO;

#[derive(Clone, Debug, PartialEq)]
struct Linha {
    peso: Peso,
    /// Já não está rodando; a linha fica para as outras não andarem embaixo do ponteiro.
    saiu: bool,
}

/// Os mais pesados primeiro. `parada`: com o ponteiro em cima, só os números mudam.
fn junta(antes: Vec<Linha>, mut novos: Vec<Peso>, parada: bool) -> Vec<Linha> {
    if parada && !antes.is_empty() {
        return antes
            .into_iter()
            .map(|l| match novos.iter().find(|n| n.id == l.peso.id) {
                Some(n) => Linha { peso: n.clone(), saiu: false },
                None => Linha { saiu: true, ..l },
            })
            .collect();
    }
    // Um gigabyte parado pesa como uns três por cento do processador.
    let quanto = |p: &Peso| p.processador + p.memoria as f32 / (1u64 << 30) as f32 * 0.03;
    novos.sort_by(|a, b| quanto(b).total_cmp(&quanto(a)));
    novos.into_iter().take(QUANTOS).map(|peso| Linha { peso, saiu: false }).collect()
}

fn memoria(bytes: u64) -> String {
    let mb = bytes as f64 / (1u64 << 20) as f64;
    if mb < 1000.0 {
        return format!("{mb:.0} MB");
    }
    let s = format!("{:.1} GB", mb / 1024.0);
    if doca_idioma::virgula() {
        s.replace('.', ",")
    } else {
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Parte {
    Linha(usize),
    Acalmar(usize),
    Fechar(usize),
    Gerenciador,
}

pub(crate) struct Cartao {
    d: Rc<Interno>,
}

struct Interno {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoDock)>,
    janela: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    aberto: Cell<bool>,
    antes: Cell<HWND>,
    est: RefCell<Option<Estado>>,
}

struct Estado {
    k: f32,
    p: Palette,
    escuro: bool,
    camada: Layer,
    _estilo: GlassStyle,
    _vidro: Glass,
    linhas: Vec<Linha>,
    sob: Option<Parte>,
    ouvindo_saida: bool,
}

impl Cartao {
    fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Cartao> {
        let _dpi = Dpi::novo();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("DocaPesos");
            let c = WNDCLASSW { lpfnWndProc: Some(recebe), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let janela = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(janela, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(janela, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let monta = || -> Result<Cartao> {
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                Ok(Cartao { d: Rc::new(Interno { gfx: gfx.clone(), acao, janela, raiz, _alvo: alvo, aberto: Cell::new(false), antes: Cell::new(HWND::default()), est: RefCell::new(None) }) })
            };
            let c = monta().inspect_err(|_| {
                let _ = DestroyWindow(janela);
            })?;
            SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&c.d) as isize);
            Ok(c)
        }
    }

    pub(crate) fn aberto(&self) -> bool {
        self.d.aberto.get()
    }

    /// Acima de `canto` (direita e topo da barra), ou abaixo dele com `desce`, em pixels físicos.
    fn abrir(&self, amb: Ambiente, (direita, borda, desce): (i32, i32, bool), p: Palette) -> Result<()> {
        let d = &self.d;
        let k = amb.escala;
        let area = (((LARGURA + 2.0 * MARGEM) * k).round(), ((ALTURA + 2.0 * MARGEM) * k).round());
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        let palco = d.gfx.compositor.CreateContainerVisual()?;
        palco.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        palco.SetCenterPoint(Vector3 { X: (MARGEM + LARGURA) * k, Y: if desce { MARGEM * k } else { (MARGEM + ALTURA) * k }, Z: 0.0 })?;
        let estilo = GlassStyle::new(&d.gfx, if amb.transparente { Backdrop::Live } else { Backdrop::Solid }, k, if amb.escuro { 0.85 } else { 0.5 })?;
        let vidro = Glass::new(&d.gfx, area)?;
        vidro.style(&estilo, &p)?;
        vidro.show()?;
        vidro.move_to(Shape { rect: rect(MARGEM, MARGEM, LARGURA, ALTURA).scale(k), radius: amb.canto(18.0, 100.0) }, None)?;
        let camada = d.gfx.layer()?;
        camada.visual.SetOffset(Vector3 { X: (MARGEM * k).round(), Y: (MARGEM * k).round(), Z: 0.0 })?;
        vidro.content.Children()?.InsertAtTop(&camada.visual)?;
        palco.Children()?.InsertAtTop(&vidro.root)?;
        let filhos = d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&palco)?;
        let e = Estado { k, p, escuro: amb.escuro, camada, _estilo: estilo, _vidro: vidro, linhas: vec![], sob: None, ouvindo_saida: false };
        e.pintar(&d.gfx)?;
        d.est.replace(Some(e));

        let _dpi = Dpi::novo();
        let m = (MARGEM * k).round() as i32;
        let (lw, lh, vao) = ((LARGURA * k).round() as i32, (ALTURA * k).round() as i32, (10.0 * k).round() as i32);
        let (tx, ty, tw, th) = amb.tela;
        let x = (direita - lw).min(tx + tw - lw - 8).max(tx + 8) - m;
        let y = if desce { borda + vao } else { borda - vao - lh };
        let y = y.min(ty + th - lh - 8).max(ty + 8) - m;
        d.aberto.set(true);
        unsafe {
            let _ = SetWindowTextW(d.janela, &HSTRING::from(t("Quem está pesando")));
            d.antes.set(GetForegroundWindow());
            let _ = SetWindowPos(d.janela, Some(HWND_TOPMOST), x, y, area.0 as i32, area.1 as i32, SWP_NOOWNERZORDER);
            let _ = ShowWindow(d.janela, SW_SHOW);
            let _ = SetForegroundWindow(d.janela);
            let _ = SetFocus(Some(d.janela));
        }
        if d.aberto.get() {
            let mola = mov.panel();
            let _ = go(&palco, h!("Offset.Y"), Some(if desce { -16.0 } else { 16.0 } * k), 0.0, mola, JA);
            let _ = scale(&palco, Some(0.94), 1.0, mola, JA);
            let _ = fade(&palco, Some(0.0), 1.0, mov.popover(), JA);
        }
        Ok(())
    }
}

impl Drop for Cartao {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.janela);
        }
    }
}

impl Estado {
    fn botoes(&self, gfx: &Gfx, i: usize) -> [(Rect, &'static str); 2] {
        let calmo = self.linhas.get(i).is_some_and(|l| l.peso.calmo);
        let (a, f) = (if calmo { t("Soltar") } else { t("Acalmar") }, t("Fechar"));
        let larga = |s: &str| gfx.shared.measure(s, 11.5, 500, None).0.ceil() + 18.0;
        let (wa, wf) = (larga(a), larga(f));
        let y = TOPO + LINHA * i as f32 + (LINHA - 26.0) / 2.0;
        let xf = LARGURA - 16.0 - wf;
        [(rect(xf - 6.0 - wa, y, wa, 26.0), a), (rect(xf, y, wf, 26.0), f)]
    }

    fn mexe(&self, i: usize) -> bool {
        self.linhas.get(i).is_some_and(|l| !l.saiu && !l.peso.do_windows)
    }

    fn em(&self, gfx: &Gfx, x: f32, y: f32) -> Option<Parte> {
        if GERENCIADOR.contains(x, y) {
            return Some(Parte::Gerenciador);
        }
        let i = ((y - TOPO) / LINHA).floor();
        if !(0.0..self.linhas.len() as f32).contains(&i) || !(8.0..LARGURA - 8.0).contains(&x) {
            return None;
        }
        let i = i as usize;
        if self.mexe(i) {
            let [a, f] = self.botoes(gfx, i);
            if a.0.contains(x, y) {
                return Some(Parte::Acalmar(i));
            }
            if f.0.contains(x, y) {
                return Some(Parte::Fechar(i));
            }
        }
        Some(Parte::Linha(i))
    }

    fn pintar(&self, gfx: &Gfx) -> Result<()> {
        let p = self.p;
        let estilo = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        self.camada.paint(LARGURA, ALTURA, self.k, |q: &mut Painter| {
            q.icon('\u{E9D9}', rect(14.0, 11.0, 20.0, 20.0), 14.0, p.text);
            q.text(t("Quem está pesando"), rect(40.0, 11.0, LARGURA - 56.0, 20.0), estilo(13.0, 600, Align::Left, p.text));
            if self.linhas.is_empty() {
                q.text(t("Medindo…"), rect(0.0, TOPO, LARGURA, LINHA * QUANTOS as f32), estilo(12.5, 400, Align::Center, p.dim));
            }
            for (i, l) in self.linhas.iter().enumerate() {
                let a = rect(8.0, TOPO + LINHA * i as f32, LARGURA - 16.0, LINHA);
                let sobre = matches!(self.sob, Some(Parte::Linha(n) | Parte::Acalmar(n) | Parte::Fechar(n)) if n == i);
                if sobre {
                    q.fill(a.inset(0.0, 1.0), 10.0, p.text.alpha(0.07));
                }
                let forte = if l.saiu { p.faint } else { p.text };
                let app = App { id: l.peso.id.clone(), nome: l.peso.nome.clone(), exe: None };
                q.inner(rect(a.x + 9.0, a.cy() - 13.0, 26.0, 26.0), |q| pintura::icone(q, &app, l.peso.icone.as_deref(), self.escuro));
                let botoes = (sobre && self.mexe(i)).then(|| self.botoes(gfx, i));
                let fim = botoes.map_or(LARGURA - 72.0, |b| b[0].0.x - 8.0);
                let x = a.x + 45.0;
                q.text(&l.peso.nome, rect(x, a.y + 6.0, fim - x, 18.0), estilo(13.0, 500, Align::Left, forte));
                let embaixo = match l {
                    Linha { saiu: true, .. } => t("Fechado").to_string(),
                    Linha { peso: Peso { calmo: true, memoria: m, .. }, .. } => format!("{} · {}", memoria(*m), t("Acalmado")),
                    l => memoria(l.peso.memoria),
                };
                q.text(&embaixo, rect(x, a.y + 23.0, fim - x, 16.0), estilo(11.0, 400, Align::Left, if l.peso.calmo && !l.saiu { p.good } else { p.dim }));
                let Some(botoes) = botoes else {
                    if !l.saiu {
                        q.text(&format!("{:.0}%", l.peso.processador * 100.0), rect(LARGURA - 72.0, a.y, 54.0, a.h), estilo(13.0, 600, Align::Right, p.text));
                    }
                    continue;
                };
                for (n, (r, texto)) in botoes.into_iter().enumerate() {
                    let no = self.sob == Some(if n == 0 { Parte::Acalmar(i) } else { Parte::Fechar(i) });
                    q.fill(r, 8.0, if no && n == 1 { Color { r: 0.86, g: 0.22, b: 0.2, a: 1.0 } } else { p.text.alpha(if no { 0.20 } else { 0.10 }) });
                    q.text(texto, r, estilo(11.5, 500, Align::Center, if no && n == 1 { Color::WHITE } else { p.text }));
                }
            }
            if self.sob == Some(Parte::Gerenciador) {
                q.fill(GERENCIADOR, 9.0, p.text.alpha(0.07));
            }
            q.text(t("Gerenciador de Tarefas"), GERENCIADOR.inset(12.0, 0.0), estilo(12.0, 500, Align::Left, p.dim));
            q.icon('\u{E76C}', rect(GERENCIADOR.right() - 26.0, GERENCIADOR.y, 16.0, GERENCIADOR.h), 9.0, p.dim);
        })
    }
}

impl Interno {
    fn fechar(&self) {
        if !self.aberto.replace(false) {
            return;
        }
        unsafe {
            let antes = self.antes.take();
            if GetForegroundWindow() == self.janela && !antes.is_invalid() {
                let _ = SetForegroundWindow(antes);
            }
            let _ = ShowWindow(self.janela, SW_HIDE);
        }
        let _ = self.raiz.Children().and_then(|f| f.RemoveAll());
        self.est.take();
        (self.acao)(AcaoDock::Pesos(PedidoPeso::Fechou));
        self.gfx.trim();
    }

    fn mostra(&self, novos: Vec<Peso>) {
        if let Some(e) = self.est.borrow_mut().as_mut() {
            let parada = e.sob.is_some_and(|s| s != Parte::Gerenciador);
            e.linhas = junta(std::mem::take(&mut e.linhas), novos, parada);
            let _ = e.pintar(&self.gfx);
        }
    }

    fn aponta(&self, novo: impl FnOnce(&Estado) -> Option<Parte>) {
        if let Some(e) = self.est.borrow_mut().as_mut() {
            let sob = novo(e);
            if std::mem::replace(&mut e.sob, sob) != sob {
                let _ = e.pintar(&self.gfx);
            }
        }
    }

    /// Com o teclado: pelas linhas e, dentro delas, pelos botões.
    fn anda(&self, tecla: VIRTUAL_KEY) {
        self.aponta(|e| {
            let n = e.linhas.len();
            let linha = |i: usize| if e.mexe(i) { Parte::Acalmar(i) } else { Parte::Linha(i) };
            let i = match e.sob {
                Some(Parte::Linha(i) | Parte::Acalmar(i) | Parte::Fechar(i)) => Some(i),
                _ => None,
            };
            match (tecla, i) {
                (VK_DOWN, None) if n > 0 && e.sob.is_none() => Some(linha(0)),
                (VK_DOWN, Some(i)) if i + 1 < n => Some(linha(i + 1)),
                (VK_DOWN, _) => Some(Parte::Gerenciador),
                (VK_UP, None) if n > 0 => Some(linha(n - 1)),
                (VK_UP, Some(i)) if i > 0 => Some(linha(i - 1)),
                (VK_RIGHT, Some(i)) if e.mexe(i) => Some(Parte::Fechar(i)),
                (VK_LEFT, Some(i)) if e.mexe(i) => Some(Parte::Acalmar(i)),
                _ => e.sob,
            }
        });
    }

    fn escolhe(&self) {
        let pedido = {
            let e = self.est.borrow();
            let Some(e) = e.as_ref() else { return };
            match e.sob {
                // O que saiu pode ter voltado com outro processo.
                Some(Parte::Acalmar(i) | Parte::Fechar(i)) if !e.mexe(i) => return,
                Some(Parte::Acalmar(i)) => e.linhas.get(i).map(|l| PedidoPeso::Acalmar(l.peso.id.clone(), !l.peso.calmo)),
                Some(Parte::Fechar(i)) => e.linhas.get(i).map(|l| PedidoPeso::Fechar(l.peso.id.clone())),
                Some(Parte::Gerenciador) => None,
                _ => return,
            }
        };
        match pedido {
            Some(p) => (self.acao)(AcaoDock::Pesos(p)),
            None => {
                self.fechar();
                (self.acao)(AcaoDock::AbrirTarefas);
            }
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let ponto = || {
            let k = self.est.borrow().as_ref().map_or(1.0, |e| e.k);
            ((lp.0 & 0xffff) as i16 as f32 / k - MARGEM, (lp.0 >> 16 & 0xffff) as i16 as f32 / k - MARGEM)
        };
        match m {
            WM_CLOSE => self.fechar(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.antes.take();
                self.fechar();
            }
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => self.fechar(),
                VK_RETURN | VK_SPACE => self.escolhe(),
                v @ (VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) => self.anda(v),
                _ => return None,
            },
            WM_MOUSEMOVE => {
                let (x, y) = ponto();
                let gfx = self.gfx.clone();
                self.aponta(|e| e.em(&gfx, x, y));
                if let Some(e) = self.est.borrow_mut().as_mut() {
                    if !std::mem::replace(&mut e.ouvindo_saida, true) {
                        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela, dwHoverTime: 0 };
                        let _ = unsafe { TrackMouseEvent(&mut t) };
                    }
                }
            }
            WM_MOUSELEAVE => {
                self.aponta(|_| None);
                if let Some(e) = self.est.borrow_mut().as_mut() {
                    e.ouvindo_saida = false;
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                if !rect(0.0, 0.0, LARGURA, ALTURA).contains(x, y) {
                    self.fechar();
                }
            }
            WM_LBUTTONUP => self.escolhe(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Interno;
    if !p.is_null() {
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

impl Dock {
    /// Uma medida nova dos programas; só interessa com o cartão aberto.
    pub fn pesos(&self, pesos: &[Peso]) {
        if let Some(c) = self.d.pesos.borrow().as_ref().filter(|c| c.aberto()) {
            c.d.mostra(pesos.to_vec());
        }
    }
    /// Só para o exemplo.
    #[doc(hidden)]
    pub fn abrir_pesos(&self) {
        self.d.alternar_pesos();
    }
}

impl DaDock {
    pub(crate) fn alternar_pesos(&self) {
        if self.pesos.borrow().is_none() {
            *self.pesos.borrow_mut() = Cartao::novo(&self.gfx, self.acao.clone()).ok();
        }
        let canto = self.canto(LARGURA);
        let (amb, p) = self.para_janelinha();
        if let Some(c) = self.pesos.borrow().as_ref() {
            if c.aberto() {
                return c.d.fechar();
            }
            if c.abrir(amb, canto, p).is_ok() {
                (self.acao)(AcaoDock::Pesos(PedidoPeso::Abriu));
            }
        }
        self.posiciona(false);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn peso(id: &str, processador: f32, gb: u64) -> Peso {
        Peso { id: id.into(), processador, memoria: gb << 30, ..Default::default() }
    }
    fn nomes(v: &[Linha]) -> Vec<(&str, bool)> {
        v.iter().map(|l| (l.peso.id.as_str(), l.saiu)).collect()
    }

    #[test]
    fn os_mais_pesados_e_parados_sob_o_ponteiro() {
        let v = junta(vec![], vec![peso("a", 0.01, 0), peso("b", 0.3, 0), peso("c", 0.0, 4)], false);
        assert_eq!(nomes(&v), [("b", false), ("c", false), ("a", false)]);
        let v = junta(v, vec![peso("a", 0.9, 0), peso("c", 0.0, 4), peso("d", 1.0, 0)], true);
        assert_eq!(nomes(&v), [("b", true), ("c", false), ("a", false)]);
        assert_eq!(v[2].peso.processador, 0.9);
        assert_eq!(junta(vec![], (0..9).map(|i| peso(&i.to_string(), 0.1, 0)).collect(), true).len(), QUANTOS);
    }

    #[test]
    fn memoria_curta() {
        assert_eq!([300 << 20, 1 << 30, 5 << 29].map(memoria), ["300 MB", "1,0 GB", "2,5 GB"]);
    }
}
