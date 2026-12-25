//! A dock de vidro e a ilha de status, no monitor principal.
mod cena;
mod conta;
mod menu;
mod papel;
mod pintura;
mod vidro;

use cena::{mesmo_icone, Ambiente, Cena, Tipo};
use doca_tipos::{Opcoes, AcaoDock, ItemDock, Janela, Status};
use menu::Linha;
use pintura::Parte;
use smooth_compose::Gfx;
use smooth_shapes::color::{rgb, vivid};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const FAXINA: usize = 1;
const PULO: usize = 2;
const ESCONDER: usize = 3;
const ENTRE_PULOS: u32 = 640;
const DESISTE: Duration = Duration::from_secs(8);

pub struct Dock {
    d: Rc<Interno>,
}

struct Interno {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoDock)>,
    /// A que mostra e a que recebe o ponteiro.
    vista: HWND,
    entrada: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    folga: Cell<i32>,
    tema: Cell<Option<bool>>,
    est: RefCell<Estado>,
}

#[derive(Clone, PartialEq, Debug)]
enum Alvo {
    Elem(String),
    Parte(Parte),
    /// O vidro entre os ícones.
    Fundo,
}

struct Pulo {
    chave: String,
    janelas: usize,
    ate: Instant,
}

struct Arraste {
    chave: String,
    /// Do ponteiro ao meio do ícone.
    pega: f32,
    /// A ordem dos fixados quando começou, para desistir ou saber se mudou.
    antes: Vec<ItemDock>,
}

struct Estado {
    cena: Cena,
    itens: Vec<ItemDock>,
    /// Chegou no meio de um arraste.
    espera: Option<Vec<ItemDock>>,
    recebeu: bool,
    titulos: Vec<(Janela, String)>,
    status: Status,
    visivel: bool,
    sob: Option<Alvo>,
    apertado: Option<(Alvo, f32, u32)>,
    arraste: Option<Arraste>,
    pulos: Vec<Pulo>,
    no_menu: bool,
    ouvindo_saida: bool,
    /// O nível já pedido, enquanto o status não o confirma.
    volume: Option<f32>,
}

/// As contas são em pixels de verdade, seja qual for o manifesto do programa.
struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    fn novo() -> Dpi {
        Dpi(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

fn numero(chave: &HSTRING, nome: &HSTRING) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, chave, nome, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

fn ambiente(tema: Option<bool>) -> Result<Ambiente> {
    let _dpi = Dpi::novo();
    let cores = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe {
        let mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(mon, &mut i).ok()?;
        let (mut dpi, mut y) = (96, 96);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
        let mut anima = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        // ABGR.
        let c = numero(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
        Ok(Ambiente {
            x: i.rcMonitor.left,
            fundo: i.rcMonitor.bottom,
            largura: i.rcMonitor.right - i.rcMonitor.left,
            altura: i.rcMonitor.bottom - i.rcMonitor.top,
            escala: dpi as f32 / 96.0,
            escuro: tema.unwrap_or_else(|| numero(cores, h!("SystemUsesLightTheme")) == Some(0)),
            transparente: numero(cores, h!("EnableTransparency")) != Some(0),
            destaque: vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))),
            calmo: !anima.as_bool(),
        })
    }
}

fn janela(classe: PCWSTR, proc: WNDPROC, estilo: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW { lpfnWndProc: proc, hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        let estilo = estilo | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        CreateWindowExW(estilo, classe, w!("Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)
    }
}

impl Dock {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar a dock de volta na hora.
    pub fn nova(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Dock> {
        let amb = ambiente(None)?;
        let _dpi = Dpi::novo();
        unsafe {
            // WS_EX_LAYERED é o que faz o clique passar também para janelas de outros programas.
            let vista = janela(w!("DocaVista"), Some(padrao), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let entrada = janela(w!("DocaEntrada"), Some(recebe), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(vista);
            })?;
            let monta = || -> Result<Dock> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(vista, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(vista, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let mut cena = Cena::nova(gfx, amb)?;
                let status = Status::default();
                cena.status(&status)?;
                cena.itens(&[], &[], false)?;
                cena.fora()?;
                raiz.Children()?.InsertAtTop(&cena.palco)?;
                let est = Estado {
                    cena,
                    itens: vec![],
                    espera: None,
                    recebeu: false,
                    titulos: vec![],
                    status,
                    visivel: false,
                    sob: None,
                    apertado: None,
                    arraste: None,
                    pulos: vec![],
                    no_menu: false,
                    ouvindo_saida: false,
                    volume: None,
                };
                Ok(Dock { d: Rc::new(Interno { gfx: gfx.clone(), acao: acao.clone(), vista, entrada, raiz, _alvo: alvo, folga: Cell::new(0), tema: Cell::new(None), est: RefCell::new(est) }) })
            };
            let dock = monta().inspect_err(|_| {
                let _ = DestroyWindow(vista);
                let _ = DestroyWindow(entrada);
            })?;
            SetWindowLongPtrW(entrada, GWLP_USERDATA, Rc::as_ptr(&dock.d) as isize);
            dock.d.posiciona();
            dock.d.regiao();
            dock.mostrar(true);
            Ok(dock)
        }
    }

    pub fn itens(&self, itens: &[ItemDock]) {
        let d = &self.d;
        {
            let e = &mut *d.est.borrow_mut();
            if e.arraste.is_some() {
                e.espera = Some(itens.to_vec());
                return;
            }
            if e.recebeu && iguais(&e.itens, itens) {
                return;
            }
            let _ = e.troca(itens.to_vec());
        }
        d.depois_de_trocar();
    }

    /// Os títulos das janelas, para o menu de cada app.
    pub fn titulos(&self, titulos: &[(Janela, String)]) {
        self.d.est.borrow_mut().titulos = titulos.to_vec();
    }

    pub fn status(&self, s: &Status) {
        {
            let e = &mut *self.d.est.borrow_mut();
            e.volume = None;
            if e.status == *s {
                return;
            }
            e.status = s.clone();
            let _ = e.cena.status(s);
            let _ = e.rotula();
        }
        self.d.regiao();
    }

    /// Dá o pulinho no ícone enquanto o app abre.
    pub fn abrindo(&self, id: &str) {
        let e = &mut *self.d.est.borrow_mut();
        let Some(i) = e.itens.iter().find(|i| i.app.id == id) else { return };
        let janelas = i.janelas.len();
        if e.cena.mov.reduced || e.pulos.iter().any(|p| p.chave == id) {
            return;
        }
        e.pulos.push(Pulo { chave: id.into(), janelas, ate: Instant::now() + DESISTE });
        let _ = e.cena.pula(id);
        self.d.relogio(PULO, ENTRE_PULOS);
    }

    pub fn mostrar(&self, visivel: bool) {
        let d = &self.d;
        {
            let e = &mut *d.est.borrow_mut();
            if e.visivel == visivel {
                return;
            }
            e.visivel = visivel;
            let _ = e.cena.desliza(visivel);
        }
        unsafe {
            if visivel {
                let _ = KillTimer(Some(d.entrada), ESCONDER);
                d.posiciona();
                let _ = ShowWindow(d.vista, SW_SHOWNOACTIVATE);
                let _ = ShowWindow(d.entrada, SW_SHOWNOACTIVATE);
            } else {
                d.larga();
                let _ = ShowWindow(d.entrada, SW_HIDE);
                // Escondida de vez, a janela não custa nada nem atrapalha um jogo em tela cheia.
                d.relogio(ESCONDER, 400);
            }
        }
    }

    /// O monitor, a escala ou o tema mudaram: refaz medidas, vidro e pintura.
    pub fn refazer(&self) {
        let d = &self.d;
        d.larga();
        d.gfx.recover();
        {
            let e = &mut *d.est.borrow_mut();
            // Se algo falhar, a cena antiga continua na tela.
            let nova = (|| -> Result<Cena> {
                let mut c = Cena::nova(&d.gfx, ambiente(d.tema.get())?)?;
                c.status(&e.status)?;
                c.itens(&[], &e.itens, false)?;
                if !e.visivel {
                    c.fora()?;
                }
                let filhos = d.raiz.Children()?;
                filhos.RemoveAll()?;
                filhos.InsertAtTop(&c.palco)?;
                Ok(c)
            })();
            if let Ok(c) = nova {
                e.cena = c;
            }
        }
        d.posiciona();
        d.regiao();
    }

    /// O HWND que recebe o ponteiro.
    pub fn opcoes(&self, _o: &Opcoes) {}
    /// O canto da ilha da direita: a borda direita e o topo dela, em pixels físicos da tela.
    pub fn canto(&self) -> (i32, i32) {
        (0, 0)
    }
    pub fn janela(&self) -> Janela {
        self.d.entrada.0 as Janela
    }

    /// Pixels físicos que a dock ocupa embaixo, com o respiro abaixo da ilha, sem a `folga` pedida.
    pub fn altura(&self) -> i32 {
        let m = self.d.est.borrow().cena.m;
        (m.ilha + m.folga) as i32
    }

    /// Pixels físicos a deixar livres embaixo da dock.
    pub fn folga(&self, px: i32) {
        if self.d.folga.replace(px) != px {
            self.d.posiciona();
        }
    }

    /// Só para o exemplo: vê os dois temas sem mexer no do sistema.
    #[doc(hidden)]
    pub fn forcar_tema(&self, escuro: bool) {
        self.d.tema.set(Some(escuro));
        self.refazer();
    }
    /// Só para o exemplo: o meio de um ícone em repouso, ou da parte `n` do status, na janela de entrada.
    #[doc(hidden)]
    pub fn meio(&self, id: &str) -> Option<(i32, i32)> {
        let c = &self.d.est.borrow().cena;
        let y = c.m.altura - c.m.folga - c.m.ilha / 2.0;
        if let Some(n) = id.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
            let r = c.partes.get(n)?.1.offset(c.ret_status.x, c.ret_status.y);
            return Some((r.cx() as i32, r.cy() as i32));
        }
        c.centro(if id.is_empty() { cena::LANCADOR } else { id }).map(|x| (x as i32, y as i32))
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.entrada, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.entrada);
            let _ = DestroyWindow(self.d.vista);
        }
    }
}

fn iguais(a: &[ItemDock], b: &[ItemDock]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.app == b.app && a.fixado == b.fixado && a.janelas == b.janelas && a.ativo == b.ativo && mesmo_icone(a, b))
}

fn ordem_de(itens: &[ItemDock]) -> Vec<String> {
    itens.iter().filter(|i| i.fixado).map(|i| i.app.id.clone()).collect()
}

/// Põe o fixado `chave` na posição `para` entre os fixados. Devolve se mudou.
fn reordena(itens: &mut Vec<ItemDock>, chave: &str, para: usize) -> bool {
    let Some(de) = itens.iter().position(|i| i.app.id == chave) else { return false };
    if de != para {
        conta::mover(itens, de, para);
    }
    de != para
}

impl Estado {
    fn troca(&mut self, novos: Vec<ItemDock>) -> Result<()> {
        let anima = std::mem::replace(&mut self.recebeu, true);
        self.pulos.retain(|p| novos.iter().any(|i| i.app.id == p.chave && i.janelas.len() <= p.janelas));
        let r = self.cena.itens(&self.itens, &novos, anima);
        self.itens = novos;
        // O ícone sob a etiqueta pode ter ido embora ou mudado de lugar.
        r.and_then(|_| self.rotula())
    }

    fn alvo_em(&self, x: f32, y: f32) -> Option<Alvo> {
        if self.cena.ret_status.contains(x, y) {
            return Some(self.cena.parte_em(x).map_or(Alvo::Fundo, Alvo::Parte));
        }
        self.cena.alvo().contains(x, y).then(|| match self.cena.elem_em(x) {
            Some(i) if self.cena.elems[i].tipo != Tipo::Traco => Alvo::Elem(self.cena.elems[i].chave.clone()),
            _ => Alvo::Fundo,
        })
    }

    /// Etiqueta e realce de acordo com o que está sob o ponteiro.
    fn rotula(&mut self) -> Result<()> {
        let quieto = self.no_menu || self.arraste.is_some();
        let sob = self.sob.as_ref().filter(|_| !quieto);
        let parte = if let Some(Alvo::Parte(p)) = sob { Some(*p) } else { None };
        let texto = match sob {
            Some(Alvo::Elem(c)) => self.cena.centro(c).and_then(|x| {
                let nome = if c == cena::LANCADOR { "Launchpad".into() } else { self.itens.iter().find(|i| i.app.id == *c)?.app.nome.clone() };
                Some((nome, x, true))
            }),
            Some(Alvo::Parte(p)) => pintura::dica(*p, &self.status).and_then(|t| {
                let r = self.cena.partes.iter().find(|x| x.0 == *p)?.1;
                Some((t, self.cena.ret_status.x + r.cx(), false))
            }),
            _ => None,
        };
        self.cena.realca(parte)?;
        self.cena.dica(texto)
    }

    /// Devolve se a região que recebe o ponteiro mudou.
    fn aponta(&mut self, sob: Option<Alvo>, x: f32) -> Result<bool> {
        let na_ilha = matches!(sob, Some(Alvo::Elem(_))) || (sob == Some(Alvo::Fundo) && x < self.cena.ret_status.x);
        let mudou = if na_ilha { self.cena.lente(x)? } else { self.cena.solta_lente()? };
        if self.sob != sob {
            self.sob = sob;
            self.rotula()?;
        }
        Ok(mudou)
    }

    fn arrasta(&mut self, x: f32) -> Result<()> {
        let Some(a) = &self.arraste else { return Ok(()) };
        let x = x - a.pega;
        self.cena.arrasta(&a.chave, x)?;
        let (inicio, celula) = self.cena.celulas();
        let fixados = self.itens.iter().filter(|i| i.fixado).count();
        let para = conta::destino(x, inicio, celula, fixados);
        if reordena(&mut self.itens, &a.chave, para) {
            if let Some(de) = self.cena.elems.iter().position(|e| e.chave == a.chave) {
                // O lançador é o primeiro elemento. Quem está saindo tem largura zero e não conta.
                let depois_de = para.checked_sub(1).map_or(cena::LANCADOR, |i| &self.itens[i].app.id).to_owned();
                let e = self.cena.elems.remove(de);
                let i = self.cena.elems.iter().position(|e| e.chave == depois_de).map_or(0, |i| i + 1);
                self.cena.elems.insert(i, e);
                self.cena.arruma(self.cena.mov.follow(), Some(&a.chave))?;
            }
        }
        Ok(())
    }


    fn linhas(&self, sobre: &Alvo) -> Vec<Linha<AcaoDock>> {
        let mut v = vec![];
        let Alvo::Elem(id) = sobre else {
            return vec![Linha::Opcao("Sair da Doca".into(), AcaoDock::Sair)];
        };
        let Some(i) = self.itens.iter().find(|i| i.app.id == *id) else {
            return vec![Linha::Opcao("Abrir Launchpad".into(), AcaoDock::AbrirLaunchpad), Linha::Traco, Linha::Opcao("Sair da Doca".into(), AcaoDock::Sair)];
        };
        for j in &i.janelas {
            let t = self.titulos.iter().find(|t| t.0 == *j).map(|t| t.1.trim()).filter(|t| !t.is_empty());
            v.push(Linha::Opcao(t.unwrap_or(&i.app.nome).into(), AcaoDock::IrPara(*j)));
        }
        if !v.is_empty() {
            v.push(Linha::Traco);
        }
        v.push(Linha::Opcao("Nova janela".into(), AcaoDock::NovaJanela(id.clone())));
        v.push(if i.fixado { Linha::Opcao("Desafixar".into(), AcaoDock::Desafixar(id.clone())) } else { Linha::Opcao("Fixar".into(), AcaoDock::Fixar(id.clone())) });
        if !i.janelas.is_empty() {
            v.push(Linha::Traco);
            let t = if i.janelas.len() > 1 { "Fechar janelas" } else { "Fechar janela" };
            v.push(Linha::Opcao(t.into(), AcaoDock::FecharJanelas(id.clone())));
        }
        v
    }
}

impl Interno {
    fn relogio(&self, id: usize, ms: u32) {
        unsafe {
            SetTimer(Some(self.entrada), id, ms, None);
        }
    }

    fn posiciona(&self) {
        let (a, m) = {
            let e = self.est.borrow();
            (e.cena.amb, e.cena.m)
        };
        let _dpi = Dpi::novo();
        let y = a.fundo - self.folga.get() - m.altura as i32;
        for w in [self.vista, self.entrada] {
            unsafe {
                let _ = SetWindowPos(w, Some(HWND_TOPMOST), a.x, y, a.largura, m.altura as i32, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
    }

    /// Só as ilhas recebem o ponteiro; o resto da janela nem existe para ele.
    fn regiao(&self) {
        let (a, s, r) = {
            let e = self.est.borrow();
            (e.cena.alvo(), e.cena.ret_status, (44.0 * e.cena.amb.escala) as i32)
        };
        unsafe {
            let faz = |q: smooth_shapes::Rect| CreateRoundRectRgn(q.x as i32, q.y as i32, q.right() as i32 + 1, q.bottom() as i32 + 1, r, r);
            let (ilha, status) = (faz(a), faz(s));
            CombineRgn(Some(ilha), Some(ilha), Some(status), RGN_OR);
            let _ = DeleteObject(status.into());
            // Aceita, a região passa a ser do sistema.
            if SetWindowRgn(self.entrada, Some(ilha), false) == 0 {
                let _ = DeleteObject(ilha.into());
            }
        }
    }

    fn depois_de_trocar(&self) {
        if self.est.borrow().cena.tem_saindo() {
            self.relogio(FAXINA, 550);
        }
        self.regiao();
    }

    /// Esquece o ponteiro: nada sob ele, nada apertado, nada na mão.
    fn larga(&self) {
        let (solta, espera) = {
            let e = &mut *self.est.borrow_mut();
            let apertado = e.apertado.take();
            if let Some((alvo, ..)) = &apertado {
                let _ = match alvo {
                    Alvo::Elem(c) => e.cena.aperta(c, false),
                    _ => e.cena.aperta_parte(false),
                };
            }
            if let Some(a) = e.arraste.take() {
                let _ = e.cena.assenta(&a.chave);
                // Interrompido não vale: volta à ordem de antes.
                e.espera.get_or_insert(a.antes);
            }
            let _ = e.aponta(None, 0.0);
            (apertado.is_some(), e.espera.take())
        };
        if solta {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.regiao();
        if let Some(i) = espera {
            let _ = self.est.borrow_mut().troca(i);
            self.depois_de_trocar();
        }
    }

    fn move_ponteiro(&self, x: f32, y: f32) {
        let mut regiao = false;
        {
            let e = &mut *self.est.borrow_mut();
            if e.no_menu {
                return;
            }
            if !std::mem::replace(&mut e.ouvindo_saida, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.entrada, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            if let Some((Alvo::Elem(c), x0, WM_LBUTTONDOWN)) = &e.apertado {
                let longe = (x - x0).abs() > 6.0 * e.cena.amb.escala;
                if e.arraste.is_none() && longe && e.itens.iter().any(|i| i.fixado && i.app.id == *c) {
                    // O ícone pode ter crescido, mas o ponto sob o ponteiro é o mesmo em repouso.
                    e.arraste = e.cena.centro(c).map(|m| Arraste { chave: c.clone(), pega: x0 - m, antes: e.itens.clone() });
                    let c = c.clone();
                    let _ = e.cena.ergue(&c, true);
                    let _ = e.cena.solta_lente();
                    let _ = e.rotula();
                }
            }
            if e.arraste.is_some() {
                let _ = e.arrasta(x);
            } else {
                let sob = e.alvo_em(x, y);
                regiao = e.aponta(sob, x).unwrap_or(true);
            }
        }
        if regiao {
            self.regiao();
        }
    }

    fn aperta(&self, x: f32, y: f32, botao: u32) {
        {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.is_some() || e.no_menu {
                return;
            }
            let Some(alvo) = e.alvo_em(x, y) else { return };
            if botao == WM_LBUTTONDOWN {
                let _ = match &alvo {
                    Alvo::Elem(c) => e.cena.aperta(c, true),
                    Alvo::Parte(_) => e.cena.aperta_parte(true),
                    Alvo::Fundo => Ok(()),
                };
            }
            e.apertado = Some((alvo, x, botao));
        }
        unsafe {
            SetCapture(self.entrada);
        }
    }

    fn solta(self: &Rc<Self>, x: f32, y: f32, botao: u32) {
        let (alvo, valeu, ordem, espera) = {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.as_ref().is_none_or(|a| a.2 != botao) {
                return;
            }
            let Some((alvo, ..)) = e.apertado.take() else { return };
            let mut ordem = None;
            if let Some(a) = e.arraste.take() {
                let _ = e.cena.assenta(&a.chave);
                let nova = ordem_de(&e.itens);
                ordem = Some((ordem_de(&a.antes) != nova, nova));
            } else if botao == WM_LBUTTONDOWN {
                let _ = match &alvo {
                    Alvo::Elem(c) => e.cena.aperta(c, false),
                    _ => e.cena.aperta_parte(false),
                };
            }
            let valeu = ordem.is_none() && e.alvo_em(x, y).as_ref() == Some(&alvo);
            (alvo, valeu, ordem, e.espera.take())
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if let Some((mudou, ordem)) = ordem {
            {
                let e = &mut *self.est.borrow_mut();
                if let Some(mut novos) = espera {
                    // O que chegou no meio ainda não sabe da ordem nova.
                    novos.sort_by_key(|i| if i.fixado { ordem.iter().position(|o| *o == i.app.id).unwrap_or(ordem.len()) } else { usize::MAX });
                    let _ = e.troca(novos);
                }
            }
            self.depois_de_trocar();
            self.move_ponteiro(x, y);
            if mudou {
                (self.acao)(AcaoDock::Reordenou(ordem));
            }
            return;
        }
        if !valeu {
            return;
        }
        let acao = match (botao, alvo) {
            (WM_RBUTTONDOWN, alvo) => return self.menu(alvo, x),
            (WM_LBUTTONDOWN, Alvo::Elem(c)) if c == cena::LANCADOR => AcaoDock::AbrirLaunchpad,
            (WM_LBUTTONDOWN, Alvo::Elem(c)) => AcaoDock::Clicou(c),
            (WM_MBUTTONDOWN, Alvo::Elem(c)) if c != cena::LANCADOR => AcaoDock::NovaJanela(c),
            (WM_MBUTTONDOWN, Alvo::Parte(Parte::Som)) => AcaoDock::AlternarMudo,
            (WM_LBUTTONDOWN, Alvo::Parte(p)) => match p {
                Parte::Rede => AcaoDock::AbrirRede,
                Parte::Som => AcaoDock::AbrirPainel,
                Parte::Bateria => AcaoDock::AbrirPainel,
                Parte::Relogio => AcaoDock::AbrirAvisos,
            },
            _ => return,
        };
        (self.acao)(acao);
    }

    fn menu(&self, alvo: Alvo, x: f32) {
        let (linhas, x, y, escuro) = {
            let e = &mut *self.est.borrow_mut();
            let c = &e.cena;
            let (mx, my) = match &alvo {
                Alvo::Elem(id) => c.elems.iter().position(|e| e.chave == *id).map_or((x, 0.0), |i| c.topo(i)),
                _ if x >= c.ret_status.x => (x, c.ret_status.y - 8.0),
                _ => (x, c.alvo().y - 8.0),
            };
            let (tx, ty) = (c.amb.x + mx as i32, c.amb.fundo - self.folga.get() - c.m.altura as i32 + my as i32);
            let r = (e.linhas(&alvo), tx, ty, e.cena.amb.escuro);
            e.no_menu = true;
            let _ = e.rotula();
            r
        };
        let escolha = menu::abrir(self.entrada, linhas, x, y, escuro);
        self.est.borrow_mut().no_menu = false;
        self.larga();
        if let Some(a) = escolha {
            (self.acao)(a);
        }
    }

    fn roda(&self, x: f32, y: f32, passos: f32) {
        let nivel = {
            let e = &mut *self.est.borrow_mut();
            let Some(v) = e.status.volume.filter(|_| e.alvo_em(x, y) == Some(Alvo::Parte(Parte::Som))) else { return };
            let nivel = (e.volume.unwrap_or(v.nivel) + passos * 0.02).clamp(0.0, 1.0);
            e.volume = Some(nivel);
            nivel
        };
        (self.acao)(AcaoDock::MudarVolume(nivel));
    }

    fn tempo(&self, id: usize) {
        let mata = |id| unsafe {
            let _ = KillTimer(Some(self.entrada), id);
        };
        match id {
            FAXINA => {
                if !self.est.borrow_mut().cena.faxina().unwrap_or(false) {
                    mata(FAXINA);
                }
            }
            PULO => {
                let e = &mut *self.est.borrow_mut();
                let agora = Instant::now();
                e.pulos.retain(|p| p.ate > agora);
                for p in &e.pulos {
                    let _ = e.cena.pula(&p.chave);
                }
                if e.pulos.is_empty() {
                    mata(PULO);
                }
            }
            ESCONDER => {
                mata(ESCONDER);
                unsafe {
                    let _ = ShowWindow(self.vista, SW_HIDE);
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn padrao(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(w, m, wp, lp)
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Interno;
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if p.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    // Uma ação pode soltar a dock; esta cópia a segura até o fim da mensagem.
    Rc::increment_strong_count(p);
    let d = Rc::from_raw(p);
    let (x, y) = ((lp.0 & 0xffff) as i16, (lp.0 >> 16 & 0xffff) as i16);
    let (fx, fy) = (x as f32, y as f32);
    match m {
        WM_MOUSEMOVE => d.move_ponteiro(fx, fy),
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => d.aperta(fx, fy, m),
        WM_LBUTTONUP => d.solta(fx, fy, WM_LBUTTONDOWN),
        WM_MBUTTONUP => d.solta(fx, fy, WM_MBUTTONDOWN),
        WM_RBUTTONUP => d.solta(fx, fy, WM_RBUTTONDOWN),
        WM_MOUSELEAVE => {
            let fica = {
                let mut e = d.est.borrow_mut();
                e.ouvindo_saida = false;
                e.no_menu || e.apertado.is_some()
            };
            if !fica {
                d.larga();
            }
        }
        // Só chega com algo ainda apertado se outro tomou o ponteiro no meio.
        WM_CAPTURECHANGED => {
            if d.est.try_borrow().is_ok_and(|e| e.apertado.is_some()) {
                d.larga();
            }
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x: x as i32, y: y as i32 };
            let _ = ScreenToClient(w, &mut p);
            d.roda(p.x as f32, p.y as f32, (wp.0 >> 16 & 0xffff) as i16 as f32 / WHEEL_DELTA as f32);
        }
        WM_TIMER => d.tempo(wp.0),
        _ => return DefWindowProcW(w, m, wp, lp),
    }
    LRESULT(0)
}

#[cfg(test)]
mod testes {
    use super::*;
    fn item(id: &str, fixado: bool) -> ItemDock {
        ItemDock { app: doca_tipos::App { id: id.into(), nome: id.into(), exe: None }, fixado, janelas: vec![], ativo: false, icone: None }
    }
    #[test]
    fn reordena_so_quando_muda() {
        let mut v = vec![item("a", true), item("b", true), item("c", true), item("x", false)];
        assert!(!reordena(&mut v, "a", 0));
        assert!(reordena(&mut v, "a", 2));
        assert!(!reordena(&mut v, "sumiu", 0));
        assert_eq!(v.iter().map(|i| i.app.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a", "x"]);
        assert!(iguais(&v, &v.clone()) && !iguais(&v, &v[1..]));
    }
}
