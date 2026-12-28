//! Caixinha de vidro para digitar um timer com tempo livre ou o nome de um espaço.
use crate::cena::Ambiente;
use crate::Dpi;
use doca_idioma::t;
use doca_tipos::{formatar_tempo, ler_tempo, AcaoDock, App, PedidoEspaco, PedidoTimer};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::parts::Caret;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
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
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::{Vector2, Vector3};

pub const LARGURA: f32 = 252.0;
pub const ALTURA: f32 = 90.0;
const MARGEM: f32 = 36.0;
const CAMPO: Rect = rect(12.0, 42.0, LARGURA - 24.0, 36.0);
const BOTAO: Rect = rect(LARGURA - 44.0, 46.0, 28.0, 28.0);
const JA: Duration = Duration::ZERO;

pub struct PedirTempo {
    d: Rc<Interno>,
}

struct Interno {
    gfx: Rc<Gfx>,
    ao_pedir: Rc<dyn Fn(AcaoDock)>,
    janela: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    aberto: Cell<bool>,
    antes: Cell<HWND>,
    /// A primeira metade de um emoji, que chega em duas mensagens.
    metade: Cell<u16>,
    est: RefCell<Estado>,
}

struct Estado {
    escala: f32,
    p: Palette,
    mov: Motion,
    palco: Option<ContainerVisual>,
    camada: Option<Layer>,
    cursor: Option<Caret>,
    _estilo: Option<GlassStyle>,
    _vidro: Option<Glass>,
    texto: String,
    /// O espaço que está ganhando nome; `None` é o timer.
    espaco: Option<App>,
    /// O nome de antes está todo marcado: a primeira letra entra no lugar dele.
    marcado: bool,
    sobre_botao: bool,
}

impl PedirTempo {
    pub fn novo(gfx: &Rc<Gfx>, ao_pedir: Rc<dyn Fn(AcaoDock)>) -> Result<PedirTempo> {
        let _dpi = Dpi::novo();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("DocaTempo");
            let c = WNDCLASSW { lpfnWndProc: Some(recebe), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let janela = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, w!("Timer da Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(janela, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(janela, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let monta = || -> Result<PedirTempo> {
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let est = Estado {
                    escala: 1.0,
                    p: Palette::new(true, Color::WHITE, 0.7),
                    mov: Motion::default(),
                    palco: None,
                    camada: None,
                    cursor: None,
                    _estilo: None,
                    _vidro: None,
                    texto: String::new(),
                    espaco: None,
                    marcado: false,
                    sobre_botao: false,
                };
                Ok(PedirTempo {
                    d: Rc::new(Interno {
                        gfx: gfx.clone(),
                        ao_pedir,
                        janela,
                        raiz,
                        _alvo: alvo,
                        aberto: Cell::new(false),
                        antes: Cell::new(HWND::default()),
                        metade: Cell::new(0),
                        est: RefCell::new(est),
                    }),
                })
            };
            let pt = monta().inspect_err(|_| {
                let _ = DestroyWindow(janela);
            })?;
            SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&pt.d) as isize);
            Ok(pt)
        }
    }

    pub fn aberto(&self) -> bool {
        self.d.aberto.get()
    }

    /// Abre acima de `canto` (direita e topo da ilha de status), em pixels físicos.
    pub fn abrir(&self, amb: Ambiente, canto: (i32, i32), p: Palette, espaco: Option<App>) -> Result<()> {
        let k = amb.escala;
        let area = (((LARGURA + 2.0 * MARGEM) * k).round(), ((ALTURA + 2.0 * MARGEM) * k).round());
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        let c = &self.d.gfx.compositor;
        let palco = c.CreateContainerVisual()?;
        palco.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        palco.SetCenterPoint(Vector3 { X: (MARGEM + LARGURA) * k, Y: (MARGEM + ALTURA) * k, Z: 0.0 })?;
        let fundo = if amb.transparente { Backdrop::Live } else { Backdrop::Solid };
        let forca = if amb.escuro { 0.85 } else { 0.5 };
        let estilo = GlassStyle::new(&self.d.gfx, fundo, k, forca)?;
        let vidro = Glass::new(&self.d.gfx, area)?;
        vidro.style(&estilo, &p)?;
        vidro.show()?;
        vidro.move_to(Shape { rect: rect(MARGEM, MARGEM, LARGURA, ALTURA).scale(k), radius: amb.canto(18.0, ALTURA) }, None)?;
        let dentro = c.CreateContainerVisual()?;
        dentro.SetOffset(Vector3 { X: (MARGEM * k).round(), Y: (MARGEM * k).round(), Z: 0.0 })?;
        let camada = self.d.gfx.layer()?;
        let cursor = Caret::new(&self.d.gfx, p.text)?;
        dentro.Children()?.InsertAtTop(&camada.visual)?;
        dentro.Children()?.InsertAtTop(&cursor.visual)?;
        vidro.content.Children()?.InsertAtTop(&dentro)?;
        palco.Children()?.InsertAtTop(&vidro.root)?;
        let filhos = self.d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&palco)?;

        {
            let e = &mut *self.d.est.borrow_mut();
            e.escala = k;
            e.p = p;
            e.mov = mov;
            e.palco = Some(palco.clone());
            e.camada = Some(camada);
            e.cursor = Some(cursor);
            e._estilo = Some(estilo);
            e._vidro = Some(vidro);
            e.texto = espaco.as_ref().map_or_else(String::new, |a| a.nome.clone());
            e.marcado = espaco.is_some();
            e.espaco = espaco;
            e.sobre_botao = false;
            e.pintar(&self.d.gfx)?;
        }

        let _dpi = Dpi::novo();
        let m = (MARGEM * k).round() as i32;
        let (lw, lh) = ((LARGURA * k).round() as i32, (ALTURA * k).round() as i32);
        let x = (canto.0 - lw).clamp(amb.x + 8, (amb.x + amb.largura - lw - 8).max(amb.x)) - m;
        let topo_mon = amb.fundo - amb.altura;
        let y = (canto.1 - (10.0 * k).round() as i32 - lh).clamp(topo_mon + 8, (amb.fundo - lh - 8).max(topo_mon)) - m;
        self.d.aberto.set(true);
        unsafe {
            let _ = SetWindowTextW(self.d.janela, &HSTRING::from(if self.d.est.borrow().espaco.is_some() { t("Renomear espaço") } else { t("Timer") }));
            self.d.antes.set(GetForegroundWindow());
            let _ = SetWindowPos(self.d.janela, Some(HWND_TOPMOST), x, y, area.0 as i32, area.1 as i32, SWP_NOOWNERZORDER);
            let _ = ShowWindow(self.d.janela, SW_SHOW);
            let _ = SetForegroundWindow(self.d.janela);
            let _ = SetFocus(Some(self.d.janela));
        }
        if self.d.aberto.get() {
            let mola = mov.panel();
            let _ = go(&palco, h!("Offset.Y"), Some(16.0 * k), 0.0, mola, JA);
            let _ = scale(&palco, Some(0.94), 1.0, mola, JA);
            let _ = fade(&palco, Some(0.0), 1.0, mov.popover(), JA);
        }
        Ok(())
    }
}

impl Drop for PedirTempo {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.janela);
        }
    }
}

impl Estado {
    /// O que o texto de agora pede, se vale.
    fn pedido(&self) -> Option<AcaoDock> {
        match &self.espaco {
            Some(a) => Some(self.texto.trim()).filter(|n| !n.is_empty()).map(|n| AcaoDock::Espaco(PedidoEspaco::Renomear(a.id.clone(), n.into()))),
            None => ler_tempo(&self.texto).map(|s| AcaoDock::Timer(PedidoTimer::Comecar(s))),
        }
    }

    fn pintar(&self, gfx: &Gfx) -> Result<()> {
        let Some(camada) = &self.camada else { return Ok(()) };
        let (p, k) = (self.p, self.escala);
        let vale = self.pedido().is_some();
        let nomeia = self.espaco.is_some();
        let vazio = self.texto.trim().is_empty();
        let estilo = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        let texto_x = CAMPO.x + 11.0;
        let texto_max = BOTAO.x - texto_x - 8.0;
        let w_texto = gfx.shared.measure(&self.texto, 15.0, 500, None).0;
        let desloca = (w_texto - texto_max).max(0.0);
        camada.paint(LARGURA, ALTURA, k, |q| {
            q.icon(if nomeia { '\u{E8AC}' } else { '\u{E916}' }, rect(12.0, 11.0, 20.0, 20.0), 14.0, p.text);
            q.text(if nomeia { t("Renomear espaço") } else { t("Timer") }, rect(35.0, 11.0, if nomeia { LARGURA - 47.0 } else { 64.0 }, 20.0), estilo(13.0, 600, Align::Left, p.text));
            let (dica, cor_dica, peso) = match ler_tempo(&self.texto) {
                _ if nomeia => (String::new(), p.faint, 400),
                Some(s) => (formatar_tempo(s), p.accent, 600),
                None if vazio => ("min · 1h30 · 90s".into(), p.faint, 400),
                None => (t("Formato inválido").into(), p.bad, 500),
            };
            q.text(&dica, rect(96.0, 11.0, LARGURA - 108.0, 20.0), estilo(11.5, peso, Align::Right, cor_dica));

            q.fill(CAMPO, 10.0, p.well);
            let borda = if !vazio && !vale { p.bad.alpha(0.75) } else { p.accent.alpha(0.65) };
            q.stroke(CAMPO, 10.0, 1.3, borda);
            q.clip(rect(texto_x, CAMPO.y, texto_max, CAMPO.h));
            if vazio {
                q.text(if nomeia { t("Nome do espaço") } else { t("Ex: 12, 1h30, 90s") }, rect(texto_x, CAMPO.y, texto_max, CAMPO.h), estilo(13.5, 400, Align::Left, p.faint));
            } else {
                if self.marcado {
                    q.fill(rect(texto_x - desloca - 1.0, CAMPO.cy() - 10.0, w_texto + 2.0, 20.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&self.texto, rect(texto_x - desloca, CAMPO.y - 0.5, w_texto + 6.0, CAMPO.h), estilo(15.0, 500, Align::Left, p.text));
            }
            q.unclip();

            let (fundo_btn, cor_btn) = match (vale, self.sobre_botao) {
                (true, true) => (p.accent.mix(Color::WHITE, 0.14), p.on_accent),
                (true, false) => (p.accent, p.on_accent),
                (false, _) => (p.track, p.faint),
            };
            q.fill(BOTAO, 8.0, fundo_btn);
            q.icon(if nomeia { '\u{E73E}' } else { '\u{E768}' }, BOTAO.offset(0.5, 0.0), 11.5, cor_btn);
        })?;
        if let Some(cursor) = &self.cursor {
            let cx = (texto_x + (w_texto - desloca).max(0.0) + 1.0).min(BOTAO.x - 6.0);
            cursor.place(rect(cx * k, (CAMPO.cy() - 9.0) * k, 1.5 * k, 18.0 * k))?;
        }
        Ok(())
    }
}

impl Interno {
    fn fechar(&self, pedido: Option<AcaoDock>) {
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
        if let Some(a) = pedido {
            (self.ao_pedir)(a);
        }
    }

    fn logico(&self, lp: LPARAM) -> (f32, f32) {
        let (x, y) = ((lp.0 & 0xffff) as i16 as f32, (lp.0 >> 16 & 0xffff) as i16 as f32);
        let k = self.est.borrow().escala;
        (x / k - MARGEM, y / k - MARGEM)
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_CLOSE => self.fechar(None),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.antes.take();
                self.fechar(None);
            }
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => self.fechar(None),
                VK_RETURN => {
                    let pedido = self.est.borrow().pedido();
                    if pedido.is_some() {
                        self.fechar(pedido);
                    }
                }
                VK_BACK => {
                    let tudo = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                    let e = &mut *self.est.borrow_mut();
                    let mudou = if std::mem::take(&mut e.marcado) || tudo {
                        let tinha = !e.texto.is_empty();
                        e.texto.clear();
                        tinha
                    } else {
                        e.texto.pop().is_some()
                    };
                    if mudou {
                        let _ = e.pintar(&self.gfx);
                    }
                }
                VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                    let e = &mut *self.est.borrow_mut();
                    if std::mem::take(&mut e.marcado) {
                        let _ = e.pintar(&self.gfx);
                    }
                }
                _ => return None,
            },
            WM_CHAR => {
                let unidade = wp.0 as u16;
                if (0xD800..=0xDBFF).contains(&unidade) {
                    self.metade.set(unidade);
                    return Some(LRESULT(0));
                }
                let antes = self.metade.take();
                let c = char::decode_utf16([antes, unidade].into_iter().skip((antes == 0) as usize)).next();
                let Some(c) = c.and_then(|c| c.ok()).filter(|c| !c.is_control()) else { return Some(LRESULT(0)) };
                let e = &mut *self.est.borrow_mut();
                if std::mem::take(&mut e.marcado) {
                    e.texto.clear();
                }
                if e.texto.chars().count() < if e.espaco.is_some() { 40 } else { 24 } {
                    e.texto.push(c);
                    let _ = e.pintar(&self.gfx);
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.logico(lp);
                let e = &mut *self.est.borrow_mut();
                let sobre = BOTAO.contains(x, y);
                if std::mem::replace(&mut e.sobre_botao, sobre) != sobre {
                    let _ = e.pintar(&self.gfx);
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = self.logico(lp);
                if !rect(0.0, 0.0, LARGURA, ALTURA).contains(x, y) {
                    self.fechar(None);
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = self.logico(lp);
                if BOTAO.contains(x, y) {
                    let pedido = self.est.borrow().pedido();
                    if pedido.is_some() {
                        self.fechar(pedido);
                    }
                }
            }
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
