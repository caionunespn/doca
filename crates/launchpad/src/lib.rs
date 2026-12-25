//! A tela cheia de aplicativos, com busca.
mod ambiente;
mod cena;
mod fundo;
mod grade;
mod modelo;
mod roda;

use ambiente::{em_pixels, Ambiente};
use cena::Cena;
use doca_tipos::{AcaoLaunchpad, Achado, ItemLaunchpad};
use modelo::{Modelo, Seta};
use smooth_compose::Gfx;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const CLASSE: PCWSTR = w!("DocaLaunchpad");
const ESCONDER: usize = 1;
const VARRER: usize = 2;
const AVISAR: u32 = WM_APP + 1;

pub struct Launchpad {
    dentro: Rc<Dentro>,
}

/// O que há sob o ponteiro.
#[derive(Clone, Debug, PartialEq)]
enum Alvo {
    App(String),
    Achado(String),
    Pagina(usize),
    Busca,
    Vazio,
}

struct Dentro {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoLaunchpad)>,
    janela: Cell<HWND>,
    alvo: RefCell<Option<DesktopWindowTarget>>,
    /// Nunca emprestados enquanto se chama o Windows ou `acao`: os dois podem voltar para cá.
    cena: RefCell<Cena>,
    modelo: RefCell<Modelo>,
    aberto: Cell<bool>,
    /// Falta mandar o `Fechou`.
    avisar: Cell<bool>,
    apertado: RefCell<Option<Alvo>>,
    /// A primeira metade de um caractere que chega em duas mensagens.
    metade: Cell<u16>,
    roda: Cell<roda::Roda>,
    /// Enter antes de os achados chegarem: abre o primeiro assim que vierem.
    enter: Cell<bool>,
}

impl Launchpad {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar o launchpad de volta na hora.
    pub fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoLaunchpad)>) -> Result<Launchpad> {
        let amb = Ambiente::ler(gfx.generation());
        let janela = criar_janela(&amb)?;
        let feito = (|| -> Result<_> {
            let alvo = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true)? };
            let cena = Cena::nova(gfx, &alvo, amb)?;
            cena.pintar_busca(&Modelo::default())?;
            Ok((alvo, cena))
        })();
        let (alvo, mut cena) = feito.inspect_err(|_| unsafe {
            let _ = DestroyWindow(janela);
        })?;
        cena.parar()?;
        let dentro = Rc::new(Dentro {
            gfx: gfx.clone(),
            acao,
            janela: Cell::new(janela),
            alvo: RefCell::new(Some(alvo)),
            cena: RefCell::new(cena),
            modelo: Default::default(),
            aberto: Cell::new(false),
            avisar: Cell::new(false),
            apertado: Default::default(),
            metade: Cell::new(0),
            roda: Default::default(),
            enter: Cell::new(false),
        });
        unsafe { SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&dentro) as isize) };
        Ok(Launchpad { dentro })
    }
    /// Pode chegar com ele aberto, por exemplo quando os ícones terminam de carregar.
    pub fn itens(&self, itens: &[ItemLaunchpad]) {
        let d = &self.dentro;
        let mut cena = d.cena.borrow_mut();
        d.modelo.borrow_mut().trocar_itens(itens, &cena.grade);
        let _ = cena.arrumar(&d.modelo.borrow(), true, d.aberto.get());
        drop(cena);
        d.varrer_logo();
    }
    /// Os achados para `texto`; ignora se a busca já é outra.
    pub fn achados(&self, texto: &str, achados: &[Achado]) {
        let d = &self.dentro;
        {
            let (mut m, mut c) = (d.modelo.borrow_mut(), d.cena.borrow_mut());
            if !d.aberto.get() || !m.receber(texto, achados, &c.grade) {
                return;
            }
            let _ = c.arrumar(&m, true, true);
        }
        d.varrer_logo();
        if d.enter.take() {
            d.abrir_escolhido();
        }
    }
    pub fn abrir(&self) {
        let d = &self.dentro;
        if d.aberto.get() {
            return;
        }
        if d.cena.borrow().amb != Ambiente::ler(d.gfx.generation()) {
            self.refazer();
        }
        d.zerar();
        d.avisar.set(false);
        d.metade.set(0);
        d.aberto.set(true);
        let h = d.janela.get();
        // Ainda sumindo, ele mesmo sairia na foto; a que está lá serve.
        if !unsafe { IsWindowVisible(h) }.as_bool() {
            let mut c = d.cena.borrow_mut();
            let foto = fundo::fotografar(&c.amb);
            let _ = c.pintar_fundo(foto);
        }
        unsafe {
            let _ = KillTimer(Some(h), ESCONDER);
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        // Se o foco escapou enquanto a janela aparecia, ela já está fechando.
        if d.aberto.get() {
            let _ = d.cena.borrow().entrar();
        }
    }
    pub fn fechar(&self) {
        self.dentro.fechar(None);
    }
    pub fn aberto(&self) -> bool {
        self.dentro.aberto.get()
    }
    pub fn refazer(&self) {
        let _ = self.dentro.refazer();
    }
}

impl Drop for Launchpad {
    fn drop(&mut self) {
        let h = self.dentro.janela.get();
        self.dentro.alvo.take();
        unsafe {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            let _ = DestroyWindow(h);
        }
    }
}

fn criar_janela(a: &Ambiente) -> Result<HWND> {
    unsafe {
        let modulo = HINSTANCE::from(GetModuleHandleW(None)?);
        let classe = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(processar),
            hInstance: modulo,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASSE,
            ..Default::default()
        };
        // Zero na segunda vez, quando a classe já existe; se for outro erro, criar a janela falha.
        RegisterClassExW(&classe);
        let h = em_pixels(|| CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASSE, w!("Aplicativos"), WS_POPUP, a.x, a.y, a.w, a.h, None, None, Some(modulo), None))?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Dentro {
    fn refazer(&self) -> Result<()> {
        let amb = Ambiente::ler(self.gfx.generation());
        {
            let alvo = self.alvo.borrow();
            let Some(alvo) = alvo.as_ref() else { return Ok(()) };
            let mut nova = Cena::nova(&self.gfx, alvo, amb)?;
            let mut m = self.modelo.borrow_mut();
            nova.medir(&m);
            let pagina = m.pagina.min(nova.grade.paginas(m.lista.len()) - 1);
            m.pagina = pagina;
            nova.pintar_fundo(self.cena.borrow_mut().foto.take())?;
            nova.pintar_busca(&m)?;
            nova.arrumar(&m, true, false)?;
            if self.aberto.get() {
                nova.entrar()?;
            } else {
                nova.parar()?;
            }
            *self.cena.borrow_mut() = nova;
        }
        unsafe { SetWindowPos(self.janela.get(), None, amb.x, amb.y, amb.w, amb.h, SWP_NOZORDER | SWP_NOACTIVATE) }
    }
    /// Busca vazia e primeira página.
    fn zerar(&self) {
        let mut m = self.modelo.borrow_mut();
        if m.busca.is_empty() && m.pagina == 0 && m.escolhido.is_none() {
            return;
        }
        m.limpar();
        let mut c = self.cena.borrow_mut();
        let _ = c.pintar_busca(&m).and_then(|_| c.arrumar(&m, true, false));
    }
    fn fechar(&self, abriu: Option<&str>) {
        if !self.aberto.replace(false) {
            return;
        }
        self.avisar.set(true);
        self.apertado.take();
        self.enter.set(false);
        let tempo = self.cena.borrow().sair(abriu).unwrap_or_default();
        let h = self.janela.get();
        unsafe {
            // Uns quadros a mais, para a janela não sumir antes do fim.
            SetTimer(Some(h), ESCONDER, tempo.as_millis() as u32 + 20, None);
            // Pelo correio: quem chamou `fechar` pode estar com o próprio estado emprestado.
            let _ = PostMessageW(Some(h), AVISAR, WPARAM(0), LPARAM(0));
        }
    }
    fn esconder(&self) {
        let h = self.janela.get();
        unsafe {
            let _ = KillTimer(Some(h), ESCONDER);
            if self.aberto.get() {
                return;
            }
            let _ = ShowWindow(h, SW_HIDE);
        }
        let buscando = self.modelo.borrow().buscando();
        self.zerar();
        if buscando {
            self.agir(AcaoLaunchpad::Buscar(String::new()));
        }
        {
            let mut c = self.cena.borrow_mut();
            let _ = c.varrer().and_then(|_| c.parar());
        }
        self.gfx.trim();
    }
    fn varrer_logo(&self) {
        unsafe { SetTimer(Some(self.janela.get()), VARRER, 700, None) };
    }
    fn agir(&self, a: AcaoLaunchpad) {
        (self.acao)(a)
    }
    fn abrir_app(&self, id: String) {
        self.agir(AcaoLaunchpad::Abrir(id.clone()));
        self.fechar(Some(&id));
    }
    fn abrir_achado(&self, a: Achado) {
        let id = a.id.clone();
        self.agir(AcaoLaunchpad::AbrirAchado(a));
        self.fechar(Some(&id));
    }
    fn abrir_escolhido(&self) {
        let m = self.modelo.borrow();
        let app = m.escolhido.and_then(|e| m.item(e)).map(|i| i.app.id.clone());
        // Um achado do texto anterior pode ser outra conta; espera o certo.
        let achado = m.achado.filter(|_| m.em_dia).and_then(|a| m.achados.get(a)).cloned();
        let esperar = m.buscando() && !m.em_dia;
        drop(m);
        match (app, achado) {
            (Some(id), _) => self.abrir_app(id),
            (_, Some(a)) => self.abrir_achado(a),
            _ => self.enter.set(esperar),
        }
    }
    /// Depois de mexer na página ou na escolha.
    fn mostrar(&self) {
        let mut c = self.cena.borrow_mut();
        let _ = c.apontar(None).and_then(|_| c.arrumar(&self.modelo.borrow(), false, true));
        drop(c);
        self.varrer_logo();
    }
    fn ir_para(&self, pagina: Option<usize>) {
        let atual = self.modelo.borrow().pagina;
        let foi = pagina.is_some_and(|p| self.modelo.borrow_mut().ir_para(p, &self.cena.borrow().grade));
        if foi {
            self.mostrar();
        } else if pagina != Some(atual) {
            let _ = self.cena.borrow().ceder(pagina.is_some());
        }
    }
    fn andar(&self, frente: bool) {
        let p = self.modelo.borrow().pagina;
        self.ir_para(if frente { Some(p + 1) } else { p.checked_sub(1) });
    }
    fn escrever(&self, unidade: u16) {
        let antes = self.modelo.borrow().texto().to_string();
        const APAGAR: u16 = 8;
        const APAGAR_PALAVRA: u16 = 127;
        let mudou = match unidade {
            APAGAR | APAGAR_PALAVRA => self.modelo.borrow_mut().apagar(unidade == APAGAR_PALAVRA),
            0xD800..=0xDBFF => {
                self.metade.set(unidade);
                false
            }
            _ => {
                let antes = self.metade.take();
                let par = [antes, unidade];
                let c = char::decode_utf16(par.into_iter().skip((antes == 0) as usize)).next();
                c.and_then(|c| c.ok()).is_some_and(|c| self.modelo.borrow_mut().digitar(c))
            }
        };
        if mudou {
            let m = self.modelo.borrow();
            let mut c = self.cena.borrow_mut();
            let _ = c.apontar(None).and_then(|_| c.pintar_busca(&m)).and_then(|_| c.arrumar(&m, true, true));
            let texto = m.texto().to_string();
            drop((m, c));
            self.varrer_logo();
            self.enter.set(false);
            if texto != antes {
                self.agir(AcaoLaunchpad::Buscar(texto));
            }
        }
    }
    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        let seta = match vk {
            VK_LEFT => Seta::Esquerda,
            VK_RIGHT => Seta::Direita,
            VK_UP => Seta::Cima,
            VK_DOWN => Seta::Baixo,
            VK_ESCAPE => {
                self.fechar(None);
                return true;
            }
            VK_RETURN => {
                self.abrir_escolhido();
                return true;
            }
            VK_PRIOR | VK_NEXT => {
                self.andar(vk == VK_NEXT);
                return true;
            }
            _ => return false,
        };
        self.enter.set(false);
        self.modelo.borrow_mut().mover(seta, &self.cena.borrow().grade);
        self.mostrar();
        true
    }
    fn rolar(&self, delta: i32) {
        let mut roda = self.roda.get();
        // A hora da mensagem, e não a de agora: virar a página pode atrasar as seguintes.
        let vira = roda.girar(delta, unsafe { GetMessageTime() } as u32);
        self.roda.set(roda);
        if let Some(lado) = vira {
            self.andar(lado > 0);
        }
    }
    fn em(&self, p: (i32, i32)) -> Alvo {
        let (c, m) = (self.cena.borrow(), self.modelo.borrow());
        let (x, y) = (p.0 as f32 / c.amb.escala, p.1 as f32 / c.amb.escala);
        if let Some(i) = c.grade.lugar_em(x, y).and_then(|l| m.item(m.pagina * c.grade.por_pagina() + l)) {
            Alvo::App(i.app.id.clone())
        } else if let Some(i) = m.cartoes(&c.grade).iter().position(|r| r.contains(x, y)) {
            Alvo::Achado(m.achados[i].id.clone())
        } else if let Some(p) = c.grade.ponto_em(x, y, c.grade.paginas(m.lista.len())) {
            Alvo::Pagina(p)
        } else if c.grade.busca().contains(x, y) {
            Alvo::Busca
        } else {
            Alvo::Vazio
        }
    }
    fn apontar(&self, alvo: &Alvo) {
        let id = match alvo {
            Alvo::App(id) | Alvo::Achado(id) => Some(id.as_str()),
            _ => None,
        };
        let _ = self.cena.borrow_mut().apontar(id);
    }
    fn mover_ponteiro(&self, p: (i32, i32)) {
        self.apontar(&self.em(p));
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela.get(), dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn descer(&self, p: (i32, i32)) {
        let alvo = self.em(p);
        if let Alvo::App(id) | Alvo::Achado(id) = &alvo {
            let _ = self.cena.borrow_mut().apertar(Some(id));
        }
        self.apertado.replace(Some(alvo));
    }
    fn subir(&self, p: (i32, i32)) {
        let _ = self.cena.borrow_mut().apertar(None);
        let antes = self.apertado.take();
        let alvo = self.em(p);
        if antes.as_ref() != Some(&alvo) {
            return;
        }
        match alvo {
            Alvo::App(id) => self.abrir_app(id),
            Alvo::Achado(id) => {
                let achado = self.modelo.borrow().achados.iter().find(|a| a.id == id).cloned();
                if let Some(a) = achado {
                    self.abrir_achado(a);
                }
            }
            Alvo::Pagina(p) => self.ir_para(Some(p)),
            Alvo::Vazio => self.fechar(None),
            Alvo::Busca => {}
        }
    }
    fn menu(&self, p: (i32, i32)) -> Result<()> {
        const ABRIR: usize = 1;
        const FIXAR: usize = 2;
        const ADMINISTRADOR: usize = 3;
        const PASTA: usize = 4;
        const DESINSTALAR: usize = 5;
        let Alvo::App(id) = self.em(p) else { return Ok(()) };
        let (fixado, tem_exe, do_windows) = self.modelo.borrow().itens.iter().find(|i| i.app.id == id).map_or((false, false, true), |i| (i.fixado, i.app.exe.is_some(), i.app.do_windows()));
        let escolha = unsafe {
            let m = CreatePopupMenu()?;
            let montado = AppendMenuW(m, MF_STRING, ABRIR, w!("Abrir")).and_then(|_| {
                let _ = SetMenuDefaultItem(m, ABRIR as u32, 0);
                AppendMenuW(m, MF_STRING, FIXAR, if fixado { w!("Tirar da Doca") } else { w!("Fixar na Doca") })?;
                if tem_exe {
                    AppendMenuW(m, MF_SEPARATOR, 0, None)?;
                    AppendMenuW(m, MF_STRING, ADMINISTRADOR, w!("Executar como administrador"))?;
                    AppendMenuW(m, MF_STRING, PASTA, w!("Mostrar na pasta"))?;
                }
                if !do_windows {
                    AppendMenuW(m, MF_SEPARATOR, 0, None)?;
                    AppendMenuW(m, MF_STRING, DESINSTALAR, w!("Desinstalar…"))?;
                }
                Ok(())
            });
            let mut t = POINT { x: p.0, y: p.1 };
            let _ = ClientToScreen(self.janela.get(), &mut t);
            let e = if montado.is_ok() { TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, t.x, t.y, None, self.janela.get(), None).0 } else { 0 };
            let _ = DestroyMenu(m);
            e as usize
        };
        match escolha {
            ABRIR => self.abrir_app(id),
            FIXAR if fixado => self.agir(AcaoLaunchpad::Desafixar(id)),
            FIXAR => self.agir(AcaoLaunchpad::Fixar(id)),
            // A tela cheia ficaria na frente do pedido do Windows e da pasta.
            ADMINISTRADOR => {
                self.agir(AcaoLaunchpad::ComoAdministrador(id.clone()));
                self.fechar(Some(&id));
            }
            PASTA => {
                self.agir(AcaoLaunchpad::MostrarPasta(id));
                self.fechar(None);
            }
            DESINSTALAR => {
                self.agir(AcaoLaunchpad::Desinstalar(id));
                self.fechar(None);
            }
            _ => {}
        }
        Ok(())
    }

    fn mensagem(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ponto = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        match msg {
            WM_TIMER if w.0 == ESCONDER => self.esconder(),
            WM_TIMER if w.0 == VARRER => {
                unsafe {
                    let _ = KillTimer(Some(self.janela.get()), VARRER);
                }
                let _ = self.cena.borrow_mut().varrer();
            }
            AVISAR => {
                if self.avisar.replace(false) {
                    self.agir(AcaoLaunchpad::Fechou);
                }
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CLOSE => self.fechar(None),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => self.fechar(None),
            // Enquanto some, não reage a mais nada.
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => return self.tecla(VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
            WM_CHAR => self.escrever(w.0 as u16),
            WM_MOUSEMOVE => self.mover_ponteiro(ponto),
            WM_MOUSELEAVE => self.apontar(&Alvo::Vazio),
            WM_LBUTTONDOWN => self.descer(ponto),
            WM_LBUTTONUP => self.subir(ponto),
            WM_RBUTTONUP => {
                let _ = self.menu(ponto);
            }
            WM_MOUSEWHEEL => self.rolar((w.0 >> 16) as i16 as i32),
            // Na horizontal, positivo é para a direita.
            WM_MOUSEHWHEEL => self.rolar(-((w.0 >> 16) as i16 as i32)),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn processar(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dentro;
    if !p.is_null() {
        // Uma cópia, para o conteúdo durar até o fim mesmo se o launchpad for solto no caminho.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(msg, w, l) {
            return r;
        }
    }
    DefWindowProcW(h, msg, w, l)
}
