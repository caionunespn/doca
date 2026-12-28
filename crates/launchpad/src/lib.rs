//! A tela cheia de aplicativos, com busca.
mod ambiente;
mod cena;
mod faixa;
mod fundo;
mod grade;
mod modelo;
mod pastas;
mod roda;

use ambiente::{em_pixels, Ambiente};
use cena::Cena;
use doca_idioma::t;
use doca_tipos::{AcaoLaunchpad, Achado, Edicao, ItemLaunchpad, PastaLaunchpad};
use modelo::{Coisa, Modelo, Seta};
use pastas::Pastas;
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
const PARADO: usize = 3;
const POUSAR: usize = 4;
/// Segurar um app sobre outro, ou na beira da tela, em ms.
const SEGURAR: u32 = 350;
const VIRAR: u32 = 600;
/// Em pixels lógicos: a mão treme num clique, e treme parada.
const COMECA_ARRASTE: f32 = 10.0;
const TREMIDA: f32 = 6.0;
const BEIRA: f32 = 28.0;
const AVISAR: u32 = WM_APP + 1;

pub struct Launchpad {
    dentro: Rc<Dentro>,
}

/// O que há sob o ponteiro.
#[derive(Clone, Debug, PartialEq)]
enum Alvo {
    App(String),
    Pasta(String),
    Achado(String),
    Pagina(usize),
    /// O nome da pasta aberta, o resto do cartão dela, e fora dele.
    Nome,
    Cartao,
    Fora,
    Busca,
    Vazio,
}

/// Um app com o botão apertado em cima, e depois arrastado.
struct Arraste {
    id: String,
    inicio: (i32, i32),
    ponteiro: (i32, i32),
    andando: bool,
    sobre: Option<Sobre>,
    /// Onde o ponteiro parou, e se já ficou lá o bastante.
    parou: (i32, i32),
    pronto: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Sobre {
    /// Outro app ou uma pasta.
    Coisa(String),
    /// Uma beira que vira a página; verdadeiro para a frente.
    Beira(bool),
    ForaDoCartao,
}

struct Dentro {
    dock: Cell<(i32, i32)>,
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
    arraste: RefCell<Option<Arraste>>,
    /// O ponteiro desceu na busca e, enquanto não sobe, estica a seleção.
    marcando: Cell<bool>,
    /// A primeira metade de um caractere que chega em duas mensagens.
    metade: Cell<u16>,
    roda: Cell<roda::Roda>,
    /// Enter antes de os achados chegarem: abre o primeiro assim que vierem.
    enter: Cell<bool>,
}

impl Launchpad {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar o launchpad de volta na hora.
    pub fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoLaunchpad)>) -> Result<Launchpad> {
        let amb = Ambiente::ler(gfx.generation(), (0, 0));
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
            arraste: Default::default(),
            marcando: Cell::new(false),
            metade: Cell::new(0),
            roda: Default::default(),
            enter: Cell::new(false),
            dock: Cell::default(),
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
    /// As pastas salvas, antes dos itens. Não emite ação, e as mesmas de novo não mudam nada.
    pub fn pastas(&self, pastas: &[PastaLaunchpad]) {
        let d = &self.dentro;
        {
            let (mut m, mut c) = (d.modelo.borrow_mut(), d.cena.borrow_mut());
            if !m.mudar_pastas(&c.grade, |p| p.trocar(pastas)) {
                return;
            }
            let _ = c.arrumar(&m, true, d.aberto.get());
        }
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
        // Um arquivo só abre depois de ter aparecido: quem apertou Enter ainda não sabia qual seria.
        let arquivo = {
            let m = d.modelo.borrow();
            m.achado.and_then(|a| m.achados.get(a)).is_some_and(|a| a.tipo == doca_tipos::TipoAchado::Arquivo)
        };
        if d.enter.take() && !arquivo {
            d.abrir_escolhido();
        }
    }
    /// Deixa livres para a dock estes pixels, embaixo e no alto.
    pub fn abrir(&self, dock: (i32, i32)) {
        let d = &self.dentro;
        if d.aberto.get() {
            return;
        }
        d.dock.set(dock);
        if d.cena.borrow().amb != Ambiente::ler(d.gfx.generation(), d.dock.get()) {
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
            style: CS_DBLCLKS,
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
        self.largar();
        let amb = Ambiente::ler(self.gfx.generation(), self.dock.get());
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
        if m.busca.texto.is_empty() && m.pagina == 0 && m.escolhido.is_none() && m.aberta.is_none() {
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
        self.parar_de_marcar();
        self.largar();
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
        let app = match &m.aberta {
            Some(a) => a.escolhido.and_then(|e| m.instalados(&a.id).nth(e)).map(|i| i.app.id.clone()),
            None => m.escolhido.and_then(|e| m.id(e)).map(Into::into),
        };
        let pasta = app.clone().filter(|id| m.pastas.uma(id).is_some());
        // Um achado do texto anterior pode ser outra conta; espera o certo.
        let achado = m.achado.filter(|_| m.em_dia).and_then(|a| m.achados.get(a)).cloned();
        let esperar = m.buscando() && !m.em_dia;
        drop(m);
        if let Some(id) = pasta {
            return self.abrir_pasta(&id, true, false);
        }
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
        let atual = self.modelo.borrow().pagina_atual();
        let foi = pagina.is_some_and(|p| self.modelo.borrow_mut().ir_para(p, &self.cena.borrow().grade));
        if foi {
            self.mostrar();
            self.seguir_ponteiro();
        } else if pagina != Some(atual) {
            let _ = self.cena.borrow().ceder(pagina.is_some());
        }
    }
    fn andar(&self, frente: bool) {
        let p = self.modelo.borrow().pagina_atual();
        self.ir_para(if frente { Some(p + 1) } else { p.checked_sub(1) });
    }

    fn abrir_pasta(&self, id: &str, escolher: bool, renomear: bool) {
        let abriu = self.modelo.borrow_mut().abrir_pasta(id, escolher);
        if abriu {
            self.mostrar();
        }
        if abriu && renomear {
            self.renomear();
        }
    }
    fn fechar_pasta(&self) {
        self.modelo.borrow_mut().aberta = None;
        self.mostrar();
    }
    fn renomear(&self) {
        {
            let mut m = self.modelo.borrow_mut();
            let nome = m.aberta.as_ref().and_then(|a| m.pastas.uma(&a.id)).map(|p| p.dados.nome.clone());
            let (Some(a), Some(texto)) = (&mut m.aberta, nome) else { return };
            a.edicao.get_or_insert_with(|| {
                let mut e = Edicao::nova(texto);
                e.selecionar_tudo();
                e
            });
        }
        self.mostrar();
    }
    fn renomeando(&self) -> bool {
        self.modelo.borrow().aberta.as_ref().is_some_and(|a| a.edicao.is_some())
    }
    fn terminar_nome(&self, vale: bool) {
        let feito = self.modelo.borrow_mut().aberta.as_mut().and_then(|a| Some((a.id.clone(), a.edicao.take()?.texto.clone())));
        let Some((id, nome)) = feito else { return };
        if !vale || !self.mudar_pastas(|p| p.renomear(&id, &nome)) {
            self.mostrar();
        }
    }
    /// Muda as pastas, mostra e avisa.
    fn mudar_pastas(&self, f: impl FnOnce(&mut Pastas) -> bool) -> bool {
        let conjunto = {
            let (mut m, mut c) = (self.modelo.borrow_mut(), self.cena.borrow_mut());
            if !m.mudar_pastas(&c.grade, f) {
                return false;
            }
            let _ = c.arrumar(&m, true, true);
            m.pastas.conjunto()
        };
        self.varrer_logo();
        self.agir(AcaoLaunchpad::Pastas(conjunto));
        true
    }

    /// A ordem é alfabética: quem mudou de lugar pode ter ido parar longe. Vai até lá e o realça.
    fn ir_ate(&self, id: &str) {
        self.modelo.borrow_mut().mostrar(id, &self.cena.borrow().grade);
        self.mostrar();
    }

    /// Verdadeiro enquanto um app segue o ponteiro.
    fn arrastando(&self) -> bool {
        self.arraste.borrow().as_ref().is_some_and(|a| a.andando)
    }
    fn longe(&self, a: (i32, i32), b: (i32, i32), limite: f32) -> bool {
        ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32) > limite * self.cena.borrow().amb.escala
    }
    fn pegar(&self, id: &str, inicio: (i32, i32)) {
        self.pousar();
        self.apertado.take();
        {
            let m = self.modelo.borrow();
            let Some(item) = m.itens.iter().find(|i| i.app.id == id) else { return };
            let _ = self.cena.borrow_mut().pegar(&Coisa::app(item), (inicio.0 as f32, inicio.1 as f32));
        }
        // Para soltar fora da janela, em outro monitor, também chegar aqui.
        unsafe { SetCapture(self.janela.get()) };
    }
    fn sobre(&self, id: &str, p: (i32, i32)) -> Option<Sobre> {
        let alvo = self.em(p);
        let (c, m) = (self.cena.borrow(), self.modelo.borrow());
        if m.aberta.is_some() {
            return (alvo == Alvo::Fora).then_some(Sobre::ForaDoCartao);
        }
        let x = p.0 as f32 / c.amb.escala;
        match alvo {
            _ if x < BEIRA => (m.pagina > 0).then_some(Sobre::Beira(false)),
            _ if x > c.grade.w - BEIRA => (m.pagina + 1 < c.grade.paginas(m.lista.len())).then_some(Sobre::Beira(true)),
            Alvo::App(outro) | Alvo::Pasta(outro) if outro != id => Some(Sobre::Coisa(outro)),
            _ => None,
        }
    }
    fn levar(&self, p: (i32, i32)) {
        let Some((id, antes, parou, pronto)) = self.arraste.borrow_mut().as_mut().map(|a| {
            a.ponteiro = p;
            (a.id.clone(), a.sobre.clone(), a.parou, a.pronto)
        }) else {
            return;
        };
        let _ = self.cena.borrow().levar((p.0 as f32, p.1 as f32));
        let sobre = self.sobre(&id, p);
        let mudou = sobre != antes;
        if !mudou && (pronto || !self.longe(parou, p, TREMIDA)) {
            return;
        }
        if mudou {
            let mut c = self.cena.borrow_mut();
            let _ = c.mirar(None);
            let fora = Some(Sobre::ForaDoCartao);
            if sobre == fora || antes == fora {
                let _ = c.sair_do_cartao(sobre == fora);
            }
        }
        let espera = match sobre {
            Some(Sobre::Coisa(_)) => Some(SEGURAR),
            Some(Sobre::Beira(_)) => Some(VIRAR),
            _ => None,
        };
        if let Some(a) = self.arraste.borrow_mut().as_mut() {
            (a.sobre, a.parou, a.pronto) = (sobre, p, false);
        }
        unsafe {
            match espera {
                Some(ms) => _ = SetTimer(Some(self.janela.get()), PARADO, ms, None),
                None => _ = KillTimer(Some(self.janela.get()), PARADO),
            }
        }
    }
    /// A página virou debaixo do app arrastado: sob o ponteiro há outra coisa.
    fn seguir_ponteiro(&self) {
        let p = self.arraste.borrow_mut().as_mut().filter(|a| a.andando).map(|a| {
            a.sobre = None;
            a.ponteiro
        });
        if let Some(p) = p {
            let _ = self.cena.borrow_mut().mirar(None);
            self.levar(p);
        }
    }
    fn parado(&self) {
        unsafe {
            let _ = KillTimer(Some(self.janela.get()), PARADO);
        }
        let sobre = self.arraste.borrow_mut().as_mut().and_then(|a| {
            a.pronto = true;
            a.sobre.clone()
        });
        match sobre {
            Some(Sobre::Coisa(id)) => _ = self.cena.borrow_mut().mirar(Some(&id)),
            Some(Sobre::Beira(frente)) => self.andar(frente),
            _ => {}
        }
    }
    fn soltar(&self, p: (i32, i32)) {
        self.levar(p);
        let Some(a) = self.parar_arraste() else { return };
        match a.sobre {
            Some(Sobre::Coisa(alvo)) if a.pronto => {
                let mut pasta = None;
                self.mudar_pastas(|p| {
                    pasta = p.juntar(&a.id, &alvo);
                    pasta.is_some()
                });
                let Some(pasta) = pasta else { return self.devolver() };
                self.ir_ate(&pasta);
                let _ = self.cena.borrow_mut().engolir(&pasta);
            }
            Some(Sobre::ForaDoCartao) => {
                self.modelo.borrow_mut().aberta = None;
                self.mudar_pastas(|p| p.tirar(&a.id));
                self.ir_ate(&a.id);
                self.devolver();
            }
            _ => self.devolver(),
        }
    }
    /// Tira o arraste do ar; o app solto continua onde estava.
    fn parar_arraste(&self) -> Option<Arraste> {
        // Antes de soltar o ponteiro, que avisa com `WM_CAPTURECHANGED` na hora.
        let a = self.arraste.take().filter(|a| a.andando)?;
        unsafe {
            let _ = KillTimer(Some(self.janela.get()), PARADO);
            let _ = ReleaseCapture();
        }
        let _ = self.cena.borrow_mut().mirar(None);
        Some(a)
    }
    fn devolver(&self) {
        let c = self.cena.borrow();
        let _ = c.devolver();
        let parado = c.amb.movimento.reduced;
        drop(c);
        if parado {
            self.pousar();
        } else {
            unsafe { SetTimer(Some(self.janela.get()), POUSAR, 320, None) };
        }
    }
    fn pousar(&self) {
        unsafe {
            let _ = KillTimer(Some(self.janela.get()), POUSAR);
        }
        let _ = self.cena.borrow_mut().pousar();
    }
    fn desistir(&self) {
        if self.parar_arraste().is_some() {
            let _ = self.cena.borrow().sair_do_cartao(false);
            self.devolver();
        }
    }
    /// Desiste sem animar.
    fn largar(&self) {
        self.parar_arraste();
        self.pousar();
    }

    /// Mexe no nome da pasta, se está sendo escrito, ou na busca. `f` recebe também o máximo de letras.
    fn editar(&self, f: impl FnOnce(&mut Edicao, usize) -> bool) {
        let renomeando = self.renomeando();
        let mut m = self.modelo.borrow_mut();
        let antes = m.busca.texto.clone();
        let mudou = match m.aberta.as_mut().and_then(|a| a.edicao.as_mut()) {
            Some(e) => f(e, 40),
            // 64 letras já não cabem em nome nenhum.
            None => m.editar(|e| f(e, 64)),
        };
        if !mudou {
            return;
        }
        if renomeando {
            drop(m);
            return self.mostrar();
        }
        let mut c = self.cena.borrow_mut();
        let _ = c.pintar_busca(&m);
        if m.busca.texto == antes {
            return;
        }
        let _ = c.apontar(None).and_then(|_| c.arrumar(&m, true, true));
        let texto = m.texto().to_string();
        drop((m, c));
        self.varrer_logo();
        self.enter.set(false);
        if texto != antes.trim() {
            self.agir(AcaoLaunchpad::Buscar(texto));
        }
    }
    /// O texto que está sendo escrito.
    fn escrito<T>(&self, f: impl FnOnce(&Edicao) -> T) -> T {
        let m = self.modelo.borrow();
        f(m.aberta.as_ref().and_then(|a| a.edicao.as_ref()).unwrap_or(&m.busca))
    }
    fn escrever(&self, unidade: u16) {
        // O Windows já traduz Ctrl+letra, e AltGr não se confunde com ele.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const APAGAR: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const APAGAR_PALAVRA: u16 = 127;
        if self.arrastando() {
            return;
        }
        match unidade {
            CTRL_A => self.editar(|e, _| e.selecionar_tudo()),
            CTRL_Z => self.editar(|e, _| e.desfazer()),
            CTRL_C | CTRL_X => {
                let s = self.escrito(|e| e.selecionado().to_string());
                if !s.is_empty() && doca_busca::copiar(&s).is_ok() && unidade == CTRL_X {
                    self.editar(|e, _| e.apagar(false, false));
                }
            }
            CTRL_V => {
                if let Some(s) = doca_busca::copiado() {
                    self.editar(|e, maximo| e.colar(s, maximo));
                }
            }
            APAGAR | APAGAR_PALAVRA => self.editar(|e, _| e.apagar(false, unidade == APAGAR_PALAVRA)),
            0xD800..=0xDBFF => self.metade.set(unidade),
            _ => {
                let antes = self.metade.take();
                let par = [antes, unidade];
                let c = char::decode_utf16(par.into_iter().skip((antes == 0) as usize)).next();
                if let Some(Ok(c)) = c {
                    self.editar(|e, maximo| e.inserir(c.encode_utf8(&mut [0; 4]), maximo));
                }
            }
        }
    }
    /// As teclas que andam pelo texto. Falso deixa a tecla para a grade.
    fn tecla_de_texto(&self, vk: VIRTUAL_KEY) -> bool {
        let apertada = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, marcar) = (apertada(VK_CONTROL), apertada(VK_SHIFT));
        let (vazio, no_fim) = self.escrito(|e| (e.texto.is_empty(), e.no_fim()));
        match vk {
            _ if vazio => return false,
            // Com o cursor no fim da busca, os lados escolhem na grade.
            VK_LEFT | VK_RIGHT if no_fim && !ctrl && !marcar && !self.renomeando() => return false,
            VK_LEFT | VK_RIGHT => self.editar(|e, _| e.andar(vk == VK_RIGHT, ctrl, marcar)),
            VK_HOME => self.editar(|e, _| e.ir(0, marcar)),
            VK_END => self.editar(|e, _| e.ir(e.texto.len(), marcar)),
            VK_DELETE => self.editar(|e, _| e.apagar(true, ctrl)),
            _ => return false,
        }
        true
    }
    /// Põe o cursor da busca sob o ponteiro.
    fn cursor_em(&self, p: (i32, i32), marcar: bool) {
        let i = {
            let c = self.cena.borrow();
            c.letra_em(&self.modelo.borrow(), p.0 as f32 / c.amb.escala)
        };
        self.editar(|e, _| e.ir(i, marcar));
    }
    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        if self.arrastando() {
            if vk == VK_ESCAPE {
                self.desistir();
            }
            return true;
        }
        if self.renomeando() {
            match vk {
                VK_ESCAPE | VK_RETURN => self.terminar_nome(vk == VK_RETURN),
                _ => return self.tecla_de_texto(vk),
            }
            return true;
        }
        if self.tecla_de_texto(vk) {
            return true;
        }
        let seta = match vk {
            VK_LEFT => Seta::Esquerda,
            VK_RIGHT => Seta::Direita,
            VK_UP => Seta::Cima,
            VK_DOWN => Seta::Baixo,
            VK_ESCAPE => {
                let pasta = self.modelo.borrow().aberta.is_some();
                if pasta {
                    self.fechar_pasta();
                } else {
                    self.fechar(None);
                }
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
        // Quem foi para a grade segue nela com as setas dos lados.
        self.editar(|e, _| e.ir(e.texto.len(), false));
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
        if let Some(a) = &m.aberta {
            let apps = m.instalados(&a.id).count();
            let (r, g) = c.grade.pasta(apps);
            if !r.contains(x, y) {
                return Alvo::Fora;
            }
            let (x, y) = (x - r.x, y - r.y);
            let app = g.lugar_em(x, y).and_then(|l| m.instalados(&a.id).nth(a.pagina * g.por_pagina() + l));
            return if let Some(i) = app {
                Alvo::App(i.app.id.clone())
            } else if let Some(p) = g.ponto_em(x, y, g.paginas(apps)) {
                Alvo::Pagina(p)
            } else if grade::Grade::titulo(r.w).contains(x, y) {
                Alvo::Nome
            } else {
                Alvo::Cartao
            };
        }
        if let Some(i) = c.grade.lugar_em(x, y).and_then(|l| m.coisa(m.pagina * c.grade.por_pagina() + l)) {
            if i.pasta {
                Alvo::Pasta(i.id.into())
            } else {
                Alvo::App(i.id.into())
            }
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
            Alvo::App(id) | Alvo::Pasta(id) | Alvo::Achado(id) => Some(id.as_str()),
            _ => None,
        };
        let _ = self.cena.borrow_mut().apontar(id);
    }
    fn parar_de_marcar(&self) {
        if self.marcando.replace(false) {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }
    fn mover_ponteiro(&self, p: (i32, i32)) {
        if self.marcando.get() {
            return self.cursor_em(p, true);
        }
        let pronto = self.arraste.borrow().as_ref().filter(|a| !a.andando).map(|a| (a.id.clone(), a.inicio));
        if let Some((id, inicio)) = pronto.filter(|(_, inicio)| self.longe(*inicio, p, COMECA_ARRASTE)) {
            if let Some(a) = self.arraste.borrow_mut().as_mut() {
                a.andando = true;
            }
            self.pegar(&id, inicio);
        }
        if self.arrastando() {
            return self.levar(p);
        }
        self.apontar(&self.em(p));
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela.get(), dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn descer(&self, p: (i32, i32)) {
        let alvo = self.em(p);
        if alvo != Alvo::Nome {
            self.terminar_nome(true);
        }
        if let Alvo::App(id) | Alvo::Pasta(id) | Alvo::Achado(id) = &alvo {
            let _ = self.cena.borrow_mut().apertar(Some(id));
        }
        if let Alvo::App(id) = &alvo {
            // Na busca não há pastas onde soltar.
            let pode = !self.modelo.borrow().buscando();
            self.arraste.replace(pode.then(|| Arraste { id: id.clone(), inicio: p, ponteiro: p, andando: false, sobre: None, parou: p, pronto: false }));
        }
        if alvo == Alvo::Busca {
            self.cursor_em(p, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
            self.marcando.set(true);
            unsafe { SetCapture(self.janela.get()) };
        }
        self.apertado.replace(Some(alvo));
    }
    fn subir(&self, p: (i32, i32)) {
        self.parar_de_marcar();
        if self.arrastando() {
            return self.soltar(p);
        }
        self.arraste.take();
        let _ = self.cena.borrow_mut().apertar(None);
        let antes = self.apertado.take();
        let alvo = self.em(p);
        if antes.as_ref() != Some(&alvo) {
            return;
        }
        match alvo {
            Alvo::App(id) => self.abrir_app(id),
            Alvo::Pasta(id) => self.abrir_pasta(&id, false, false),
            Alvo::Fora => self.fechar_pasta(),
            Alvo::Nome => self.renomear(),
            Alvo::Achado(id) => {
                let achado = self.modelo.borrow().achados.iter().find(|a| a.id == id).cloned();
                if let Some(a) = achado {
                    self.abrir_achado(a);
                }
            }
            Alvo::Pagina(p) => self.ir_para(Some(p)),
            Alvo::Vazio => self.fechar(None),
            Alvo::Busca | Alvo::Cartao => {}
        }
    }
    fn menu(&self, p: (i32, i32)) -> Result<()> {
        const ABRIR: usize = 1;
        const FIXAR: usize = 2;
        const ADMINISTRADOR: usize = 3;
        const PASTA: usize = 4;
        const DESINSTALAR: usize = 5;
        const TIRAR: usize = 6;
        if self.arrastando() {
            return Ok(());
        }
        let id = match self.em(p) {
            Alvo::App(id) => id,
            Alvo::Pasta(id) => return self.menu_da_pasta(&id, p),
            _ => return Ok(()),
        };
        self.terminar_nome(true);
        let na_pasta = self.modelo.borrow().aberta.is_some();
        let (fixado, tem_exe, do_windows) = self.modelo.borrow().itens.iter().find(|i| i.app.id == id).map_or((false, false, true), |i| (i.fixado, i.app.exe.is_some(), i.app.do_windows()));
        // Zero separa.
        let mut opcoes = vec![(ABRIR, t("Abrir")), (FIXAR, if fixado { t("Tirar da Doca") } else { t("Fixar na Doca") })];
        if na_pasta {
            opcoes.push((TIRAR, t("Tirar da pasta")));
        }
        if tem_exe {
            opcoes.extend([(0, ""), (ADMINISTRADOR, t("Executar como administrador")), (PASTA, t("Mostrar na pasta"))]);
        }
        if !do_windows {
            opcoes.extend([(0, ""), (DESINSTALAR, t("Desinstalar…"))]);
        }
        let escolha = self.escolher(p, &opcoes)?;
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
            TIRAR => _ = self.mudar_pastas(|p| p.tirar(&id)),
            _ => {}
        }
        Ok(())
    }
    fn menu_da_pasta(&self, id: &str, p: (i32, i32)) -> Result<()> {
        match self.escolher(p, &[(1, t("Abrir")), (2, t("Renomear")), (4, t("Fixar na Doca")), (0, ""), (3, t("Desfazer pasta"))])? {
            1 => self.abrir_pasta(id, false, false),
            2 => self.abrir_pasta(id, false, true),
            3 => _ = self.mudar_pastas(|p| p.desfazer(id)),
            4 => {
                let nome = self.modelo.borrow().pastas.uma(id).map(|p| p.dados.nome.clone());
                if let Some(n) = nome {
                    self.agir(AcaoLaunchpad::FixarGrupo(n));
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// Um menu com a primeira opção em negrito. Zero se nada foi escolhido.
    fn escolher(&self, p: (i32, i32), opcoes: &[(usize, &str)]) -> Result<usize> {
        unsafe {
            let m = CreatePopupMenu()?;
            let montado = opcoes.iter().try_for_each(|&(id, nome)| if id == 0 { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, MF_STRING, id, &HSTRING::from(nome)) });
            let _ = SetMenuDefaultItem(m, 0, 1);
            let mut t = POINT { x: p.0, y: p.1 };
            let _ = ClientToScreen(self.janela.get(), &mut t);
            let e = if montado.is_ok() { TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, t.x, t.y, None, self.janela.get(), None).0 } else { 0 };
            let _ = DestroyMenu(m);
            Ok(e as usize)
        }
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
            WM_TIMER if w.0 == PARADO => self.parado(),
            WM_TIMER if w.0 == POUSAR => self.pousar(),
            WM_CAPTURECHANGED => {
                self.marcando.set(false);
                self.desistir();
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
            WM_LBUTTONDBLCLK => {
                self.descer(ponto);
                // Sem esticar: o próximo tremor do ponteiro desfaria a seleção.
                if self.marcando.get() {
                    self.parar_de_marcar();
                    self.editar(|e, _| e.selecionar_tudo());
                }
            }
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
