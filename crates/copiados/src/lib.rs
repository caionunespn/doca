//! O histórico do que foi copiado, só na memória, e a janela para colar de novo.
//! Nada daqui vai para disco, log ou nome de janela, nem aparece em gravação de tela.
mod ambiente;
mod area;
mod arraste;
mod captura;
mod cena;
mod colar;
mod fundo;
mod historico;
mod imagem;
mod segredo;

use ambiente::{em_pixels, Ambiente};
use area::{Nomes, Quer, Vigia};
pub use captura::{copiar_texto, Captura, Lido};
use cena::{Alvo, Cena};
use colar::Colagem;
use doca_tipos::Edicao;
use historico::Modelo;
pub use segredo::zerar;
use smooth_compose::Gfx;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const CLASSE: PCWSTR = w!("DocaCopiados");
const ESCONDER: usize = 1;
const EXPIRAR: usize = 2;
const RELOGIO: usize = 3;
const COLAR: usize = 4;
/// Letras numa busca.
const MAXIMO: usize = 64;
const CHEGOU: u32 = WM_APP + 1;

pub struct Copiados {
    dentro: Rc<Dentro>,
}

/// Um item inventado, para o exemplo.
#[doc(hidden)]
pub enum Ficticio {
    Texto(&'static str),
    Imagem(doca_tipos::Imagem),
    Arquivos(&'static [&'static str]),
}

struct Dentro {
    gfx: Rc<Gfx>,
    janela: HWND,
    alvo: RefCell<Option<DesktopWindowTarget>>,
    nomes: Nomes,
    /// Nenhum destes fica emprestado enquanto se chama algo do Windows que possa voltar para cá.
    cena: RefCell<Option<Cena>>,
    modelo: RefCell<Modelo>,
    vigia: RefCell<Option<Vigia>>,
    quer: Arc<Quer>,
    ao_capturar: RefCell<Option<Rc<dyn Fn(Captura)>>>,
    colagem: RefCell<Option<Colagem>>,
    aberto: Cell<bool>,
    fundo: Cell<i32>,
    /// Quem estava na frente quando abriu.
    dono: Cell<Option<colar::Alvo>>,
    sob: Cell<Option<Alvo>>,
    apertado: Cell<Option<Alvo>>,
    /// O Windows repete o movimento quando a tela muda sob um ponteiro parado.
    ponteiro: Cell<(i32, i32)>,
    /// A primeira metade de um caractere que chega em duas mensagens.
    metade: Cell<u16>,
    /// Só no exemplo: itens inventados, tema forçado e a área de transferência intocada. Vale "ligado".
    demonstra: Cell<Option<bool>>,
    tema: Cell<Option<bool>>,
}

impl Copiados {
    /// Na thread da interface. Só guarda enquanto `guardar(true)`; começa desligado.
    pub fn novo(gfx: &Rc<Gfx>) -> Result<Copiados> {
        let janela = criar_janela()?;
        // Sem a proteção contra gravação de tela a janela não existe.
        let alvo = unsafe { SetWindowDisplayAffinity(janela, WDA_EXCLUDEFROMCAPTURE) }
            .and_then(|_| unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true) })
            .inspect_err(|_| unsafe {
                let _ = DestroyWindow(janela);
            })?;
        let dentro = Rc::new(Dentro {
            gfx: gfx.clone(),
            janela,
            alvo: RefCell::new(Some(alvo)),
            nomes: Nomes::novos(),
            cena: Default::default(),
            modelo: Default::default(),
            vigia: Default::default(),
            quer: Default::default(),
            ao_capturar: Default::default(),
            colagem: Default::default(),
            aberto: Default::default(),
            fundo: Default::default(),
            dono: Default::default(),
            sob: Default::default(),
            apertado: Default::default(),
            ponteiro: Default::default(),
            metade: Default::default(),
            demonstra: Default::default(),
            tema: Default::default(),
        });
        unsafe { SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&dentro) as isize) };
        Ok(Copiados { dentro })
    }
    /// Desligar apaga tudo.
    pub fn guardar(&self, sim: bool) {
        let d = &self.dentro;
        if d.demonstra.get().is_some() {
            return;
        }
        let era = d.ligado();
        d.quer.guardar.store(sim, Ordering::Relaxed);
        d.vigiar_ou_nao();
        if !sim {
            // O que já vinha a caminho.
            d.chegou();
            d.modelo.borrow_mut().apagar_tudo();
        } else if era {
            return;
        }
        d.mudou();
    }
    /// Quem recebe cada captura de tela, na thread da interface; `None` para não olhar. Não depende de `guardar`.
    pub fn capturar(&self, ao_capturar: Option<Rc<dyn Fn(Captura)>>) {
        let d = &self.dentro;
        if d.demonstra.get().is_some() {
            return;
        }
        d.quer.capturar.store(ao_capturar.is_some(), Ordering::Relaxed);
        d.ao_capturar.replace(ao_capturar);
        d.vigiar_ou_nao();
    }
    /// Abre no centro, embaixo, com o fundo neste ponto da tela em pixels físicos.
    pub fn abrir(&self, fundo: i32) {
        let _ = self.dentro.abrir(fundo);
    }
    pub fn fechar(&self) {
        self.dentro.fechar(true);
    }
    pub fn aberto(&self) -> bool {
        self.dentro.aberto.get()
    }
    /// Relê tema, monitor e escala.
    pub fn refazer(&self) {
        let _ = self.dentro.refazer();
    }
    /// Só para o exemplo: apaga tudo, deixa de ver a área de transferência para sempre, mostra estes itens (com
    /// os minutos de cada um e se está fixado) e deixa a janela sair em prints.
    #[doc(hidden)]
    pub fn demonstrar(&self, escuro: bool, ligado: bool, itens: Vec<(Ficticio, u64, bool)>) -> Result<()> {
        let d = &self.dentro;
        self.guardar(false);
        d.demonstra.set(Some(ligado));
        d.tema.set(Some(escuro));
        let agora = Instant::now();
        for (i, minutos, fixado) in itens.into_iter().rev() {
            let Some(novo) = ficticio(i) else { continue };
            let mut m = d.modelo.borrow_mut();
            m.guardar(novo, agora);
            m.itens[0].fixado = fixado;
            m.itens[0].quando = agora.checked_sub(Duration::from_secs(minutos * 60)).unwrap_or(agora);
        }
        unsafe { SetWindowDisplayAffinity(d.janela, WDA_NONE) }
    }
}

fn ficticio(f: Ficticio) -> Option<historico::Novo> {
    use historico::Tipo;
    let (tipo, dados) = match f {
        Ficticio::Texto(s) => (Tipo::Texto, s.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        Ficticio::Arquivos(v) => {
            let mut b: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
            v.iter().for_each(|c| b.extend(c.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)));
            b.extend([0, 0]);
            (Tipo::Arquivos, b)
        }
        Ficticio::Imagem(i) => {
            let mut b = vec![0; imagem::CABECALHO];
            // Altura negativa: a primeira linha é a de cima.
            for n in [40, i.largura, (i.altura as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
                b.extend(n.to_le_bytes());
            }
            b.extend(i.bgra);
            imagem::cabecalho(&mut b)?;
            (Tipo::Bmp, b)
        }
    };
    area::preparar(tipo, segredo::Segredo::novo(dados))
}

impl Drop for Copiados {
    fn drop(&mut self) {
        let d = &self.dentro;
        d.vigia.take();
        d.colagem.take();
        d.cena.take();
        d.alvo.take();
        let mut m = d.modelo.borrow_mut();
        m.apagar_tudo();
        m.limpar_busca();
        drop(m);
        unsafe {
            SetWindowLongPtrW(d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(d.janela);
        }
    }
}

fn criar_janela() -> Result<HWND> {
    unsafe {
        let modulo = HINSTANCE::from(GetModuleHandleW(None)?);
        let classe = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(processar), hInstance: modulo, hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASSE, ..Default::default() };
        // Zero na segunda vez, quando a classe já existe; se for outro erro, criar a janela falha.
        RegisterClassW(&classe);
        let h = em_pixels(|| CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASSE, w!("Copiados"), WS_POPUP, 0, 0, 0, 0, None, None, Some(modulo), None))?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Dentro {
    fn ligado(&self) -> bool {
        self.demonstra.get().unwrap_or_else(|| self.quer.guardar.load(Ordering::Relaxed) && self.vigia.borrow().is_some())
    }
    /// Sem ninguém querendo, a área de transferência não é vigiada.
    fn vigiar_ou_nao(&self) {
        if !self.quer.guardar.load(Ordering::Relaxed) && !self.quer.capturar.load(Ordering::Relaxed) {
            self.vigia.take();
        } else if self.vigia.borrow().is_none() {
            let v = Vigia::novo(self.janela, CHEGOU, self.quer.clone()).ok();
            self.vigia.replace(v);
        }
    }
    fn relogio(&self, qual: usize, daqui: Option<Duration>) {
        unsafe {
            let _ = match daqui {
                Some(t) => SetTimer(Some(self.janela), qual, t.as_millis() as u32, None) != 0,
                None => KillTimer(Some(self.janela), qual).is_ok(),
            };
        }
    }

    fn abrir(&self, fundo: i32) -> Result<()> {
        if self.aberto.get() {
            return Ok(());
        }
        self.colagem.take();
        self.relogio(COLAR, None);
        self.dono.set(colar::Alvo::da_frente(self.janela));
        self.fundo.set(fundo);
        self.metade.set(0);
        self.sob.set(None);
        self.apertado.set(None);
        {
            let mut m = self.modelo.borrow_mut();
            m.expirar(Instant::now());
            m.limpar_busca();
        }
        self.montar()?;
        self.relogio(ESCONDER, None);
        self.relogio(RELOGIO, Some(Duration::from_secs(30)));
        self.aberto.set(true);
        let h = self.janela;
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            self.ponteiro.set((p.x, p.y));
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        // Se o foco escapou enquanto a janela aparecia, ela já está fechando.
        match &*self.cena.borrow() {
            Some(c) if self.aberto.get() => c.entrar(),
            _ => Ok(()),
        }
    }
    /// A cena nova, no lugar, pintada e ainda invisível. A janela pode estar aberta: ela não sai na foto.
    fn montar(&self) -> Result<()> {
        let amb = Ambiente::ler(self.fundo.get(), self.tema.get());
        let cena = {
            let alvo = self.alvo.borrow();
            let Some(alvo) = alvo.as_ref() else { return Ok(()) };
            let c = Cena::nova(&self.gfx, alvo, amb, self.fundo.get())?;
            c.vestir(fundo::fotografar(c.lugar))?;
            c.pintar(&self.modelo.borrow(), self.ligado(), None)?;
            c
        };
        let (x, y, w, h) = cena.lugar;
        self.cena.replace(Some(cena));
        em_pixels(|| unsafe { SetWindowPos(self.janela, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) })
    }
    fn refazer(&self) -> Result<()> {
        if !self.aberto.get() {
            return Ok(());
        }
        self.montar()?;
        self.cena.borrow().as_ref().map_or(Ok(()), |c| c.entrar())
    }
    /// `devolver`: a pessoa não foi para outra janela, então a de antes volta para a frente.
    fn fechar(&self, devolver: bool) {
        if !self.aberto.replace(false) {
            return;
        }
        self.relogio(RELOGIO, None);
        let tempo = self.cena.borrow().as_ref().and_then(|c| c.sair().ok()).unwrap_or_default();
        // Uns quadros a mais, para a janela não sumir antes do fim.
        self.relogio(ESCONDER, Some(tempo + Duration::from_millis(20)));
        if let Some(a) = self.dono.get().filter(|_| devolver && unsafe { GetForegroundWindow() } == self.janela) {
            a.devolver();
        }
    }
    fn esconder(&self) {
        // Sumir com uma tecla ainda apertada mandaria as repetições dela para outra janela.
        if self.colagem.borrow().as_ref().is_some_and(|c| !c.devolvido) {
            return;
        }
        self.relogio(ESCONDER, None);
        if self.aberto.get() {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.janela, SW_HIDE);
        }
        if let Some(a) = &*self.alvo.borrow() {
            let _ = a.SetRoot(None);
        }
        self.cena.take();
        self.modelo.borrow_mut().limpar_busca();
        self.gfx.trim();
    }

    /// Depois de mexer nos itens.
    fn mudou(&self) {
        let fim = self.modelo.borrow().proximo_fim(Instant::now());
        self.relogio(EXPIRAR, fim.map(|t| t + Duration::from_millis(50)));
        self.mostrar(false);
    }
    fn mostrar(&self, ate_o_escolhido: bool) {
        if !self.aberto.get() {
            return;
        }
        let (mut c, m) = (self.cena.borrow_mut(), self.modelo.borrow());
        if let Some(c) = c.as_mut() {
            let _ = if ate_o_escolhido { c.mostrar_escolhido(&m) } else { c.rolar(&m, 0.0) };
            let _ = c.pintar(&m, self.ligado(), self.sob.get());
        }
    }
    fn chegou(&self) {
        let agora = Instant::now();
        let mut algum = false;
        if let Some(v) = &*self.vigia.borrow() {
            while let Ok(n) = v.chegam.try_recv() {
                // Pode ter sido desligado enquanto este vinha.
                algum |= self.quer.guardar.load(Ordering::Relaxed) && self.modelo.borrow_mut().guardar(n, agora);
            }
            let ao_capturar = self.ao_capturar.borrow().clone();
            while let Ok(c) = v.capturas.try_recv() {
                if let Some(f) = &ao_capturar {
                    f(c);
                }
            }
        }
        if algum {
            self.mudou();
        }
    }
    fn expirar(&self) {
        self.relogio(EXPIRAR, None);
        self.modelo.borrow_mut().expirar(Instant::now());
        self.mudou();
    }

    fn colar(&self, id: u64) {
        let copiado = self.modelo.borrow().item(id).is_some_and(|i| self.demonstra.get().is_some() || area::por(self.janela, &self.nomes, i));
        if !copiado {
            // Continua aberta: outro programa está segurando a área de transferência.
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONWARNING);
            }
            return;
        }
        if let Some(a) = self.dono.get() {
            self.colagem.replace(Some(Colagem::nova(a)));
            self.relogio(COLAR, Some(Duration::from_millis(10)));
        }
        self.fechar(false);
    }
    fn andar_colagem(&self) {
        // Fora do lugar enquanto anda: mudar o foco traz mensagens para cá.
        let Some(mut c) = self.colagem.take() else { return self.relogio(COLAR, None) };
        if c.andar(self.janela) {
            self.colagem.replace(Some(c));
        } else {
            self.relogio(COLAR, None);
        }
    }

    /// Mexe na busca e mostra o que mudou.
    fn editar(&self, f: impl FnOnce(&mut Edicao) -> bool) {
        let antes = self.modelo.borrow().busca.clone();
        if !self.modelo.borrow_mut().editar(f) {
            return;
        }
        if self.modelo.borrow().busca.texto != antes.texto {
            let _ = self.cena.borrow_mut().as_mut().map(Cena::ao_topo);
        }
        self.mostrar(false);
    }
    fn escrever(&self, unidade: u16) {
        // O Windows já traduz Ctrl+letra, e AltGr não se confunde com ele.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const APAGAR: u16 = 8;
        const CTRL_P: u16 = 16;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const APAGAR_PALAVRA: u16 = 127;
        match unidade {
            CTRL_P => {
                let id = self.modelo.borrow().escolhido;
                self.fixar(id);
            }
            CTRL_A => self.editar(Edicao::selecionar_tudo),
            CTRL_Z => self.editar(Edicao::desfazer),
            CTRL_C | CTRL_X => {
                let s = self.modelo.borrow().busca.selecionado().to_string();
                if !s.is_empty() && doca_busca::copiar(&s).is_ok() && unidade == CTRL_X {
                    self.editar(|e| e.apagar(false, false));
                }
                segredo::zerar_texto(s);
            }
            CTRL_V => {
                if let Some(s) = doca_busca::copiado() {
                    self.editar(|e| e.colar(s, MAXIMO));
                }
            }
            APAGAR | APAGAR_PALAVRA => self.editar(|e| e.apagar(false, unidade == APAGAR_PALAVRA)),
            0xD800..=0xDBFF => self.metade.set(unidade),
            _ => {
                let antes = self.metade.take();
                let c = char::decode_utf16([antes, unidade].into_iter().skip((antes == 0) as usize)).next();
                if let Some(Ok(c)) = c {
                    self.editar(|e| e.inserir(c.encode_utf8(&mut [0; 4]), MAXIMO));
                }
            }
        }
    }
    /// Põe o cursor da busca sob o ponteiro.
    fn cursor_em(&self, p: (i32, i32), marcar: bool) {
        let i = self.cena.borrow().as_ref().map_or(0, |c| c.letra_em(&self.modelo.borrow(), p.0));
        self.editar(|e| e.ir(i, marcar));
    }
    fn fixar(&self, id: Option<u64>) {
        if id.is_some_and(|id| self.modelo.borrow_mut().alternar_fixado(id)) {
            // Soltar um que já passou da hora é deixá-lo ir.
            self.expirar();
        }
    }
    fn tecla(&self, vk: VIRTUAL_KEY, repetida: bool) -> bool {
        let apertada = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, marcar) = (apertada(VK_CONTROL), apertada(VK_SHIFT));
        let no_fim = self.modelo.borrow().busca.no_fim();
        match vk {
            VK_LEFT | VK_RIGHT => self.editar(|e| e.andar(vk == VK_RIGHT, ctrl, marcar)),
            VK_HOME => self.editar(|e| e.ir(0, marcar)),
            VK_END => self.editar(|e| e.ir(e.texto.len(), marcar)),
            // No fim da busca não há o que apagar nela: vale para o item escolhido.
            VK_DELETE if !no_fim => self.editar(|e| e.apagar(true, ctrl)),
            VK_ESCAPE => self.fechar(true),
            VK_UP | VK_DOWN => {
                self.modelo.borrow_mut().mover(if vk == VK_UP { -1 } else { 1 });
                self.mostrar(true);
            }
            // Segurar a tecla não cola nem apaga vários.
            VK_RETURN | VK_DELETE if repetida => {}
            VK_RETURN => {
                let id = self.modelo.borrow().escolhido;
                if let Some(id) = id {
                    self.colar(id);
                }
            }
            VK_DELETE => {
                let id = self.modelo.borrow().escolhido;
                if id.is_some_and(|id| self.modelo.borrow_mut().apagar(id)) {
                    self.mudou();
                    self.mostrar(true);
                }
            }
            _ => return false,
        }
        true
    }

    fn em(&self, p: (i32, i32)) -> Alvo {
        self.cena.borrow().as_ref().map_or(Alvo::Fora, |c| c.em(&self.modelo.borrow(), p.0, p.1))
    }
    fn apontar(&self, alvo: Option<Alvo>) {
        if self.sob.replace(alvo) == alvo {
            return;
        }
        if let Some(Alvo::Item(id)) = alvo {
            self.modelo.borrow_mut().escolhido = Some(id);
        }
        self.mostrar(false);
    }
    fn mover_ponteiro(&self, p: (i32, i32)) {
        if self.ponteiro.replace(p) == p {
            return;
        }
        if self.apertado.get() == Some(Alvo::Busca) {
            return self.cursor_em(p, true);
        }
        self.apontar(Some(self.em(p)));
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn descer(&self, p: (i32, i32)) {
        let alvo = self.em(p);
        self.apertado.set(Some(alvo));
        if alvo == Alvo::Fora {
            self.fechar(true);
        }
        if alvo == Alvo::Busca {
            self.cursor_em(p, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
            unsafe { SetCapture(self.janela) };
        }
    }
    fn subir(&self, p: (i32, i32)) {
        let alvo = self.em(p);
        let apertado = self.apertado.take();
        if apertado == Some(Alvo::Busca) {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if apertado != Some(alvo) {
            return;
        }
        let foi = match alvo {
            Alvo::Item(id) => return self.colar(id),
            Alvo::Limpar => self.modelo.borrow_mut().limpar(),
            Alvo::Apagar => self.modelo.borrow_mut().apagar_tudo(),
            Alvo::Busca | Alvo::Vidro | Alvo::Fora => false,
        };
        if foi {
            self.mudou();
        }
    }
    fn rodar(&self, delta: i32) {
        if let Some(c) = self.cena.borrow_mut().as_mut() {
            let _ = c.rolar(&self.modelo.borrow(), -delta as f32 / WHEEL_DELTA as f32 * 96.0);
        }
        self.mostrar(false);
    }

    fn mensagem(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ponto = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        match msg {
            CHEGOU => self.chegou(),
            WM_TIMER => match w.0 {
                ESCONDER => self.esconder(),
                EXPIRAR => self.expirar(),
                RELOGIO => self.mostrar(false),
                COLAR => self.andar_colagem(),
                _ => return None,
            },
            // O relógio da validade não anda com o computador dormindo.
            WM_POWERBROADCAST => {
                self.expirar();
                return None;
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CLOSE => self.fechar(true),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => self.fechar(false),
            // Enquanto some, não reage a mais nada.
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => return self.tecla(VIRTUAL_KEY(w.0 as u16), l.0 >> 30 & 1 == 1).then_some(LRESULT(0)),
            WM_CHAR => self.escrever(w.0 as u16),
            WM_MOUSEMOVE => self.mover_ponteiro(ponto),
            WM_MOUSELEAVE => self.apontar(None),
            WM_LBUTTONDOWN => self.descer(ponto),
            WM_LBUTTONDBLCLK => {
                self.descer(ponto);
                if self.apertado.get() == Some(Alvo::Busca) {
                    // Sem esticar: o próximo tremor do ponteiro desfaria a seleção.
                    self.subir(ponto);
                    self.editar(Edicao::selecionar_tudo);
                }
            }
            WM_LBUTTONUP => self.subir(ponto),
            WM_CAPTURECHANGED => self.apertado.set(None),
            WM_RBUTTONUP => match self.em(ponto) {
                Alvo::Item(id) => self.fixar(Some(id)),
                Alvo::Fora => self.fechar(true),
                _ => {}
            },
            WM_MOUSEWHEEL => self.rodar((w.0 >> 16) as i16 as i32),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn processar(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dentro;
    if !p.is_null() {
        // Uma cópia, para o conteúdo durar até o fim mesmo se a janela for solta no caminho.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(msg, w, l) {
            return r;
        }
    }
    DefWindowProcW(h, msg, w, l)
}
