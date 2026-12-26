//! O painel de vidro acima da ilha da direita: controles, segundo plano e avisos.
mod ambiente;
mod calendario;
mod cena;
mod mao;
mod papel;
mod pintura;
mod plano;

use ambiente::{Ambiente, Dpi};
use cena::Cena;
use doca_tipos::{AcaoPainel, Aviso, Botao, Controle, Controles, IconeBandeja, Janela, RedeWifi};
use mao::Maos;
use plano::{Ctl, Dados, Id, Modo, Plano, SemFio, Zona};
use smooth_compose::Gfx;
use smooth_shapes::Rect;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const ESCONDER: usize = 1;
const FAXINA: usize = 2;
const TEMPO: usize = 3;
const MAO: usize = 4;
const AVISAR: u32 = WM_APP + 1;
/// Por passo da roda ou da seta.
const PASSO: f32 = 0.02;
const ROLA: f32 = 60.0;
const PRIVACIDADE: &str = "ms-settings:privacy-notifications";
const LOCAL: &str = "ms-settings:privacy-location";
/// A lista do próprio Windows, que é quem pede a senha.
const REDES: &str = "ms-availablenetworks:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aba {
    /// Música, volumes, brilho e os ícones de segundo plano.
    Controles,
    /// Calendário do mês e notificações.
    Avisos,
}

pub struct Painel {
    d: Rc<Interno>,
}

struct Interno {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoPainel)>,
    /// A que mostra, atravessada pelo ponteiro, e a que recebe ponteiro e teclado, do tamanho do vidro.
    vista: HWND,
    entrada: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    tema: Cell<Option<bool>>,
    /// Só para o exemplo: aparece sem tomar o teclado de quem está usando o computador.
    discreto: Cell<bool>,
    /// Quem estava na frente, para devolver o lugar.
    antes: Cell<HWND>,
    /// Falta mandar o `Fechou`.
    avisar: Cell<bool>,
    aberto: Cell<Option<Aba>>,
    /// Nunca emprestado enquanto se chama `acao` ou o que o Windows responde com mensagens.
    est: RefCell<Estado>,
}

struct Estado {
    cena: Cena,
    canto: (i32, i32, bool),
    aba: Aba,
    dados: Dados,
    /// Posição da música e quando ela valia.
    musica: (f32, Instant),
    /// Um pulo pedido há pouco: até lá, a posição velha não vale.
    pulou: Option<Instant>,
    saidas: bool,
    entradas: bool,
    sem_fio: Option<SemFio>,
    /// Meses a partir do atual.
    mes: i32,
    inicio: u32,
    plano: Plano,
    rol: plano::Rolagem,
    /// Último aviso de touchpad ou roda fina, que já vem suavizado pelo Windows.
    fino: Option<Instant>,
    maos: Maos,
    ponteiro: Option<(f32, f32)>,
    apertado: Option<(Id, u32)>,
    foco: Option<Id>,
    /// O segundo clique já saiu como `Duplo`.
    engole: bool,
}

impl Estado {
    fn posicao(&self, agora: Instant) -> f32 {
        let Some(m) = &self.dados.controles.musica else { return 0.0 };
        let (p, desde) = self.musica;
        let p = if m.tocando { p + agora.saturating_duration_since(desde).as_secs_f32() } else { p };
        if m.duracao > 0.0 {
            p.min(m.duracao)
        } else {
            p
        }
    }
    fn planejar(&self) -> Plano {
        let hoje = calendario::hoje();
        let modo = Modo { saidas: self.saidas, entradas: self.entradas, sem_fio: self.sem_fio, mes: hoje.0.andar(self.mes), hoje, inicio: self.inicio, posicao: self.posicao(Instant::now()) };
        match self.aba {
            Aba::Controles => plano::controles(&self.dados, &modo, &|c| self.maos.valor(c), self.cena.maximo()),
            Aba::Avisos => plano::avisos(&self.dados, &modo, &self.cena.gfx.shared, self.cena.maximo()),
        }
    }
    fn refaz(&mut self, anima: bool) -> Result<()> {
        self.plano = self.planejar();
        self.rol = (self.rol.0.min(self.plano.corpo.sobra()), self.rol.1.min(self.plano.lista.sobra()));
        let n = self.dados.avisos.as_ref().map_or(0, Vec::len);
        self.cena.aplicar(self.aba, n, &self.plano, self.rol, anima)?;
        self.aponta()
    }
    /// Realce, etiqueta e anel de acordo com o ponteiro e o teclado.
    fn aponta(&mut self) -> Result<()> {
        let sob = match &self.apertado {
            Some((id, _)) => self.plano.peca(id),
            None => self.ponteiro.and_then(|(x, y)| self.plano.em(x, y, self.rol)),
        };
        self.cena.realca(sob)?;
        let foco = self.foco.as_ref().and_then(|f| self.plano.peca(f)).filter(|p| p.alvo.is_some());
        self.cena.anela(foco)?;
        let dica = sob.or(foco).and_then(|p| {
            let Id::Icone(id) = &p.id else { return None };
            let t = &self.dados.bandeja.iter().find(|b| b.id == *id)?.dica;
            let t = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
            let topo = self.cena.ret(self.plano.altura);
            (!t.is_empty()).then(|| (t, p.area.offset(0.0, self.plano.desloca(p.zona, self.rol)).scale(self.cena.amb.escala).offset(topo.x, topo.y)))
        });
        self.cena.dica(dica)
    }
    fn rola(&mut self, z: Zona, por: f32, anima: bool) -> Result<()> {
        let (c, l) = (self.plano.corpo, self.plano.lista);
        // No fim da lista, a roda passa a mexer no miolo.
        let antes = self.rol;
        if z == Zona::Lista {
            self.rol.1 = (self.rol.1 + por).clamp(0.0, l.sobra());
        }
        if self.rol == antes {
            self.rol.0 = (self.rol.0 + por).clamp(0.0, c.sobra());
        }
        if self.rol == antes {
            return Ok(());
        }
        // Enquanto a lista anda sob o ponteiro parado, o realce não deve correr de cartão em cartão.
        self.ponteiro = None;
        self.mostra_rolagem(anima)
    }
    fn mostra_rolagem(&mut self, anima: bool) -> Result<()> {
        self.cena.rolar(&self.plano, self.rol, if anima { cena::mola_rolagem(&self.cena.mov) } else { None })?;
        self.cena.pecas(&self.plano, self.rol, None, false)?;
        self.aponta()
    }
    /// Dá o teclado a uma peça e a traz para a vista.
    fn foca(&mut self, id: Id) -> Result<()> {
        if let Some(p) = self.plano.peca(&id) {
            let (z, a) = (p.zona, p.area);
            let (c, l) = (self.plano.corpo, self.plano.lista);
            if z == Zona::Lista {
                self.rol.1 = l.mostrar(self.rol.1, a.y, a.h);
                self.rol.0 = c.mostrar(self.rol.0, l.y + a.y - self.rol.1, a.h);
            } else if z == Zona::Corpo {
                self.rol.0 = c.mostrar(self.rol.0, a.y, a.h);
            }
        }
        self.ponteiro = None;
        self.foco = Some(id);
        self.mostra_rolagem(true)
    }
    /// O valor que está à mostra.
    fn valor(&self, c: &Ctl) -> Option<f32> {
        match &self.plano.peca(&Id::Ctl(c.clone()))?.desenho {
            plano::Desenho::Deslizante { valor, .. } => Some(*valor),
            _ => None,
        }
    }
    /// O pedido a mandar. O pulo da música já vale aqui, para a barra seguir dali.
    fn pedido(&mut self, c: Ctl, v: f32) -> AcaoPainel {
        AcaoPainel::Controle(match c {
            Ctl::Volume => Controle::Volume(v),
            Ctl::Microfone => Controle::Microfone(v),
            Ctl::Brilho => Controle::Brilho(v),
            Ctl::Programa(id) => Controle::VolumePrograma(id, v),
            Ctl::Tempo => {
                let s = v * self.dados.controles.musica.as_ref().map_or(0.0, |m| m.duracao);
                self.musica = (s, Instant::now());
                self.pulou = Some(Instant::now());
                self.maos.esquecer(&Ctl::Tempo);
                Controle::IrPara(s)
            }
        })
    }
}

fn janela(classe: PCWSTR, proc: WNDPROC, estilo: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: proc, hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        let h = CreateWindowExW(estilo | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, w!("Painel da Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Painel {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar o painel de volta na hora.
    pub fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoPainel)>) -> Result<Painel> {
        let amb = Ambiente::ler((0, 0), None, gfx.generation())?;
        let _dpi = Dpi::novo();
        unsafe {
            // WS_EX_LAYERED é o que faz o clique passar também para janelas de outros programas.
            let vista = janela(w!("DocaPainelVista"), Some(padrao), WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)?;
            let entrada = janela(w!("DocaPainel"), Some(recebe), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(vista);
            })?;
            let monta = || -> Result<Painel> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(vista, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(vista, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let cena = Cena::nova(gfx, amb)?;
                raiz.Children()?.InsertAtTop(&cena.palco)?;
                let est = Estado {
                    cena,
                    canto: (0, 0, false),
                    aba: Aba::Controles,
                    dados: Dados { avisos: Some(vec![]), ..Default::default() },
                    musica: (0.0, Instant::now()),
                    pulou: None,
                    saidas: false,
                    entradas: false,
                    sem_fio: None,
                    mes: 0,
                    inicio: 0,
                    plano: Plano::default(),
                    rol: (0.0, 0.0),
                    fino: None,
                    maos: Maos::default(),
                    ponteiro: None,
                    apertado: None,
                    foco: None,
                    engole: false,
                };
                Ok(Painel {
                    d: Rc::new(Interno {
                        gfx: gfx.clone(),
                        acao: acao.clone(),
                        vista,
                        entrada,
                        raiz,
                        _alvo: alvo,
                        tema: Cell::new(None),
                        discreto: Cell::new(false),
                        antes: Cell::new(HWND::default()),
                        avisar: Cell::new(false),
                        aberto: Cell::new(None),
                        est: RefCell::new(est),
                    }),
                })
            };
            let painel = monta().inspect_err(|_| {
                let _ = DestroyWindow(vista);
                let _ = DestroyWindow(entrada);
            })?;
            SetWindowLongPtrW(entrada, GWLP_USERDATA, Rc::as_ptr(&painel.d) as isize);
            Ok(painel)
        }
    }

    /// Os dados podem chegar com ele aberto ou fechado.
    pub fn controles(&self, c: &Controles) {
        {
            let e = &mut *self.d.est.borrow_mut();
            if e.dados.controles == *c {
                return;
            }
            let agora = Instant::now();
            // Só a música que mudou traz uma posição nova; igual, ela continua andando sozinha.
            if e.dados.controles.musica != c.musica {
                if let Some(m) = &c.musica {
                    let mesma = e.dados.controles.musica.as_ref().is_some_and(|v| v.titulo == m.titulo && v.artista == m.artista);
                    let pulando = e.pulou.is_some_and(|t| agora < t + Duration::from_millis(1500));
                    let atual = e.posicao(agora);
                    e.musica = (if mesma && pulando && (m.posicao - atual).abs() > 2.0 { atual } else { m.posicao }, agora);
                }
            }
            if let Some(v) = c.volume {
                e.maos.chegou(&Ctl::Volume, v.nivel);
            }
            if let Some(m) = c.microfone {
                e.maos.chegou(&Ctl::Microfone, m.nivel);
            }
            if let Some(b) = c.brilho {
                e.maos.chegou(&Ctl::Brilho, b);
            }
            for p in &c.programas {
                e.maos.chegou(&Ctl::Programa(p.id.clone()), p.nivel);
            }
            e.dados.controles = c.clone();
        }
        self.d.chegaram(Aba::Controles);
    }
    pub fn bandeja(&self, icones: &[IconeBandeja]) {
        {
            let d = &mut self.d.est.borrow_mut().dados;
            if d.bandeja == icones {
                return;
            }
            d.bandeja = icones.to_vec();
        }
        self.d.chegaram(Aba::Controles);
    }
    /// `None`: o Windows não deixou ler as notificações.
    pub fn avisos(&self, avisos: Option<&[Aviso]>) {
        {
            let d = &mut self.d.est.borrow_mut().dados;
            if d.avisos.as_deref() == avisos {
                return;
            }
            d.avisos = avisos.map(<[_]>::to_vec);
        }
        self.d.chegaram(Aba::Avisos);
    }

    /// Mostra a lista do Wi-Fi, no painel já aberto nos controles. Devolve se ela já não estava à vista.
    pub fn mostrar_wifi(&self) -> bool {
        let era = self.d.est.borrow_mut().sem_fio.replace(SemFio::Wifi);
        self.d.arruma(true);
        era != Some(SemFio::Wifi)
    }
    /// Encosta neste canto da tela, em pixels físicos: a direita, e o fundo do painel, ou o topo se ele `desce`.
    pub fn abrir(&self, aba: Aba, canto: (i32, i32, bool)) {
        let d = &self.d;
        let ja = d.aberto.get().is_some();
        if ja && self.d.est.borrow().canto == canto {
            return d.troca(aba);
        }
        {
            let e = &mut *d.est.borrow_mut();
            e.canto = canto;
            if !ja {
                (e.saidas, e.entradas, e.sem_fio, e.mes, e.rol, e.foco, e.ponteiro) = (false, false, None, 0, (0.0, 0.0), None, None);
                e.inicio = calendario::inicio();
            }
            if e.aba != aba {
                (e.aba, e.rol, e.foco) = (aba, (0.0, 0.0), None);
            }
        }
        d.avisar.set(false);
        d.aberto.set(Some(aba));
        d.confere_ambiente(false);
        d.arruma(ja);
        if ja {
            return;
        }
        let do_zero = unsafe { !IsWindowVisible(d.vista).as_bool() };
        unsafe {
            let _ = KillTimer(Some(d.entrada), ESCONDER);
            let _ = ShowWindow(d.vista, SW_SHOWNOACTIVATE);
            if d.discreto.get() {
                let _ = ShowWindow(d.entrada, SW_SHOWNOACTIVATE);
            } else {
                d.antes.set(GetForegroundWindow());
                let _ = ShowWindow(d.entrada, SW_SHOW);
                let _ = SetForegroundWindow(d.entrada);
                let _ = SetFocus(Some(d.entrada));
            }
        }
        // Se o foco escapou enquanto a janela aparecia, ele já está fechando.
        if d.aberto.get().is_some() {
            let _ = d.est.borrow().cena.entrar(do_zero);
        }
    }
    pub fn fechar(&self) {
        self.d.fechar();
    }
    pub fn aberto(&self) -> Option<Aba> {
        self.d.aberto.get()
    }
    /// O monitor, a escala ou o tema mudaram: refaz medidas, vidro e pintura.
    pub fn refazer(&self) {
        let d = &self.d;
        d.larga();
        d.gfx.recover();
        d.confere_ambiente(true);
        if d.aberto.get().is_some() {
            d.arruma(false);
            let _ = d.est.borrow().cena.entrar(false);
        }
    }

    /// Só para o exemplo: escolhe o tema sem mexer no do sistema e, se `discreto`, não toma o teclado.
    #[doc(hidden)]
    pub fn forcar(&self, escuro: Option<bool>, discreto: bool) {
        self.d.tema.set(escuro);
        self.d.discreto.set(discreto);
        self.refazer();
    }
    /// Só para o exemplo: a janela que recebe o ponteiro e o retângulo do painel na tela.
    #[doc(hidden)]
    pub fn janela(&self) -> (Janela, RECT) {
        let mut r = RECT::default();
        let _dpi = Dpi::novo();
        let _ = unsafe { GetWindowRect(self.d.entrada, &mut r) };
        (self.d.entrada.0 as Janela, r)
    }
    /// Só para o exemplo: o meio de uma peça, pelo nome de depuração, na janela que recebe o ponteiro.
    #[doc(hidden)]
    pub fn meio(&self, nome: &str) -> Option<(i32, i32)> {
        let e = self.d.est.borrow();
        let p = e.plano.pecas.iter().find(|p| format!("{:?}", p.id) == nome)?;
        let a: Rect = p.area.offset(0.0, e.plano.desloca(p.zona, e.rol)).scale(e.cena.amb.escala);
        Some((a.cx() as i32, a.cy() as i32))
    }
    /// Só para o exemplo: quantas peças já foram pintadas.
    #[doc(hidden)]
    pub fn pinturas(&self) -> u32 {
        self.d.est.borrow().cena.pinturas
    }
}

impl Drop for Painel {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.entrada, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.entrada);
            let _ = DestroyWindow(self.d.vista);
        }
    }
}

impl Interno {
    fn agir(&self, a: AcaoPainel) {
        (self.acao)(a)
    }
    fn relogio(&self, id: usize, ms: Option<u32>) {
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(self.entrada), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.entrada), id);
                }
            }
        }
    }

    /// Troca a cena se o monitor, a escala, o tema ou a placa mudaram, ou se `sempre`.
    fn confere_ambiente(&self, sempre: bool) {
        let e = &mut *self.est.borrow_mut();
        let Ok(amb) = Ambiente::ler((e.canto.0 - 1, e.canto.1 - 1), self.tema.get(), self.gfx.generation()) else { return };
        if !sempre && amb == e.cena.amb {
            return;
        }
        // Se algo falhar, a cena antiga continua.
        let nova = Cena::nova(&self.gfx, amb).and_then(|c| {
            let filhos = self.raiz.Children()?;
            filhos.RemoveAll()?;
            filhos.InsertAtTop(&c.palco)?;
            Ok(c)
        });
        if let Ok(c) = nova {
            e.cena = c;
        }
    }

    /// Refaz o plano e põe as janelas no lugar dele.
    fn arruma(&self, anima: bool) {
        let (vista, r, raio, falta) = {
            let e = &mut *self.est.borrow_mut();
            let vista = e.cena.encosta(e.canto).unwrap_or_default();
            let _ = e.refaz(anima);
            let toca = e.aba == Aba::Controles && e.dados.controles.musica.as_ref().is_some_and(|m| m.tocando && m.duracao > 0.0);
            self.relogio(TEMPO, toca.then_some(500));
            (vista, e.cena.ret(e.plano.altura), (plano::RAIO * 2.0 * e.cena.amb.escala) as i32, e.cena.tem_restos())
        };
        if falta {
            self.relogio(FAXINA, Some(300));
        }
        let _dpi = Dpi::novo();
        let (x, y, w, h) = (vista.0 + r.x as i32, vista.1 + r.y as i32, r.w as i32, r.h as i32);
        unsafe {
            let modo = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let mut era = RECT::default();
            let _ = GetWindowRect(self.vista, &mut era);
            if (era.left, era.top, era.right - era.left, era.bottom - era.top) != vista || !IsWindowVisible(self.vista).as_bool() {
                let _ = SetWindowPos(self.vista, Some(HWND_TOPMOST), vista.0, vista.1, vista.2, vista.3, modo);
            }
            let _ = GetWindowRect(self.entrada, &mut era);
            if era == (RECT { left: x, top: y, right: x + w, bottom: y + h }) {
                return;
            }
            let _ = SetWindowPos(self.entrada, Some(HWND_TOPMOST), x, y, w, h, modo);
            // Os cantos de fora do vidro não são dele. Aceita, a região passa a ser do sistema.
            let g = CreateRoundRectRgn(0, 0, w + 1, h + 1, raio, raio);
            if SetWindowRgn(self.entrada, Some(g), false) == 0 {
                let _ = DeleteObject(g.into());
            }
        }
    }

    fn chegaram(&self, aba: Aba) {
        // O número de avisos aparece nas duas abas.
        if self.aberto.get().is_some_and(|a| a == aba || aba == Aba::Avisos) {
            self.arruma(true);
        }
    }

    fn troca(&self, aba: Aba) {
        if self.aberto.replace(Some(aba)) == Some(aba) {
            return;
        }
        self.larga();
        {
            let e = &mut *self.est.borrow_mut();
            (e.aba, e.rol, e.saidas, e.entradas, e.mes) = (aba, (0.0, 0.0), false, false, 0);
            // As abas existem nas duas folhas; o resto, não.
            e.foco = e.foco.take().filter(|f| matches!(f, Id::Aba(_)));
        }
        self.arruma(true);
    }

    fn fechar(&self) {
        if self.aberto.take().is_none() {
            return;
        }
        self.larga();
        self.avisar.set(true);
        let tempo = {
            let e = &mut *self.est.borrow_mut();
            (e.ponteiro, e.foco) = (None, None);
            let _ = e.cena.dica(None);
            e.cena.sair().unwrap_or_default()
        };
        self.relogio(TEMPO, None);
        // Uns quadros a mais, para a janela não sumir antes do fim.
        self.relogio(ESCONDER, Some(tempo.as_millis() as u32 + 20));
        unsafe {
            let antes = self.antes.take();
            if GetForegroundWindow() == self.entrada && !antes.is_invalid() {
                let _ = SetForegroundWindow(antes);
            }
            let _ = ShowWindow(self.entrada, SW_HIDE);
            // Pelo correio: quem chamou `fechar` pode estar com o próprio estado emprestado.
            let _ = PostMessageW(Some(self.entrada), AVISAR, WPARAM(0), LPARAM(0));
        }
    }
    fn esconder(&self) {
        self.relogio(ESCONDER, None);
        if self.aberto.get().is_some() {
            return;
        }
        self.relogio(FAXINA, None);
        unsafe {
            let _ = ShowWindow(self.vista, SW_HIDE);
        }
        self.est.borrow_mut().cena.esvaziar();
        self.gfx.trim();
    }

    /// Solta o que estiver apertado. O último valor de um arraste interrompido ainda sai.
    fn larga(&self) {
        let (solta, fim) = {
            let e = &mut *self.est.borrow_mut();
            let solta = e.apertado.take().is_some();
            let _ = e.cena.aperta(false);
            let fim = e.maos.soltar(Instant::now());
            (solta, fim.map(|(c, v)| e.pedido(c, v)))
        };
        if solta {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if let Some(a) = fim {
            self.agir(a);
        }
    }

    fn muda(&self, c: &Ctl, v: f32) {
        let sai = {
            let e = &mut *self.est.borrow_mut();
            let v = v.clamp(0.0, 1.0);
            let sai = e.maos.mover(c, v, Instant::now());
            let _ = e.refaz(true);
            sai.then(|| e.pedido(c.clone(), v))
        };
        self.relogio(MAO, Some(mao::ENTRE.as_millis() as u32));
        if let Some(a) = sai {
            self.agir(a);
        }
    }
    /// Um passo de roda ou de seta.
    fn passo(&self, c: &Ctl, n: f32) {
        let v = {
            let e = self.est.borrow();
            let passo = match (c, &e.dados.controles.musica) {
                (Ctl::Tempo, Some(m)) if m.duracao > 0.0 => 5.0 / m.duracao,
                _ => PASSO,
            };
            e.valor(c).map(|v| v + n * passo)
        };
        if let Some(v) = v {
            self.muda(c, v);
        }
    }
    fn arrasta(&self, c: &Ctl, x: f32) {
        let v = {
            let e = self.est.borrow();
            let fino = !matches!(c, Ctl::Volume | Ctl::Microfone | Ctl::Brilho);
            e.plano.peca(&Id::Ctl(c.clone())).map(|p| plano::valor_em(p.area, fino, x))
        };
        if let Some(v) = v {
            self.muda(c, v);
        }
    }

    fn logico(&self, p: (i32, i32)) -> (f32, f32) {
        let k = self.est.borrow().cena.amb.escala;
        (p.0 as f32 / k, p.1 as f32 / k)
    }
    fn move_ponteiro(&self, p: (i32, i32)) {
        let (x, y) = self.logico(p);
        let preso = {
            let e = &mut *self.est.borrow_mut();
            e.ponteiro = Some((x, y));
            match &e.apertado {
                Some((Id::Ctl(c), _)) => Some(c.clone()),
                Some(_) => None,
                None => {
                    e.foco = None;
                    let _ = e.aponta();
                    None
                }
            }
        };
        if let Some(c) = preso {
            return self.arrasta(&c, x);
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.entrada, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn desce(&self, p: (i32, i32), botao: u32) {
        let (x, y) = self.logico(p);
        let ctl = {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.is_some() {
                return;
            }
            let Some(id) = e.plano.em(x, y, e.rol).map(|p| p.id.clone()) else { return };
            e.foco = None;
            e.engole = false;
            let ctl = match &id {
                Id::Ctl(c) if botao == WM_LBUTTONDOWN => Some(c.clone()),
                _ => None,
            };
            e.maos.presa = ctl.clone();
            e.apertado = Some((id, botao));
            let _ = e.aponta().and_then(|_| e.cena.aperta(true));
            ctl
        };
        unsafe {
            SetCapture(self.entrada);
        }
        if let Some(c) = ctl {
            self.arrasta(&c, x);
        }
    }
    fn sobe(&self, p: (i32, i32), botao: u32) {
        let (x, y) = self.logico(p);
        let id = {
            let e = self.est.borrow();
            let Some((id, _)) = e.apertado.as_ref().filter(|a| a.1 == botao) else { return };
            let mesmo = e.plano.em(x, y, e.rol).is_some_and(|p| p.id == *id);
            (mesmo && !e.engole).then(|| id.clone())
        };
        self.larga();
        {
            let e = &mut *self.est.borrow_mut();
            e.engole = false;
            let _ = e.aponta();
        }
        match id {
            Some(Id::Icone(i)) => self.bandeja(i, if botao == WM_RBUTTONDOWN { Botao::Direito } else { Botao::Esquerdo }, p),
            Some(id) if botao == WM_LBUTTONDOWN => self.ativa(id),
            _ => {}
        }
    }
    fn duplo(&self, p: (i32, i32)) {
        self.desce(p, WM_LBUTTONDOWN);
        let i = {
            let e = &mut *self.est.borrow_mut();
            let Some((Id::Icone(i), _)) = &e.apertado else { return };
            e.engole = true;
            i.clone()
        };
        self.bandeja(i, Botao::Duplo, p);
    }
    /// O programa pode tomar o foco dentro desta chamada, o que fecha o painel no meio dela; nada está emprestado.
    fn bandeja(&self, id: String, b: Botao, p: (i32, i32)) {
        let mut t = POINT { x: p.0, y: p.1 };
        unsafe {
            let _ = ClientToScreen(self.entrada, &mut t);
        }
        self.agir(AcaoPainel::Bandeja(id, b, t.x, t.y));
    }

    fn ativa(&self, id: Id) {
        let controle = |c| self.agir(AcaoPainel::Controle(c));
        match id {
            Id::Aba(a) => self.troca(a),
            Id::Anterior => controle(Controle::Anterior),
            Id::Tocar => controle(Controle::TocarPausar),
            Id::Proxima => controle(Controle::Proxima),
            Id::Mudo => controle(Controle::AlternarMudo),
            Id::MudoMicrofone => controle(Controle::AlternarMudoMicrofone),
            Id::MudoPrograma(p) => controle(Controle::MudoPrograma(p)),
            Id::SaidaAtual => {
                let e = &mut *self.est.borrow_mut();
                e.saidas = !e.saidas;
            }
            Id::Saida(s) => {
                {
                    let e = &mut *self.est.borrow_mut();
                    e.saidas = false;
                    e.foco = e.foco.take().map(|_| Id::SaidaAtual);
                }
                controle(Controle::UsarSaida(s));
            }
            Id::EntradaAtual => {
                let e = &mut *self.est.borrow_mut();
                e.entradas = !e.entradas;
            }
            Id::Entrada(s) => {
                {
                    let e = &mut *self.est.borrow_mut();
                    e.entradas = false;
                    e.foco = e.foco.take().map(|_| Id::EntradaAtual);
                }
                controle(Controle::UsarEntrada(s));
            }
            Id::Mes | Id::MesAntes | Id::MesDepois => {
                let e = &mut *self.est.borrow_mut();
                e.mes = match id {
                    Id::MesAntes => e.mes - 1,
                    Id::MesDepois => e.mes + 1,
                    _ => 0,
                };
            }
            Id::Limpar => self.agir(AcaoPainel::LimparAvisos),
            Id::Tirar(n) => self.agir(AcaoPainel::TirarAviso(n)),
            Id::Aviso(n) => {
                let a = self.est.borrow().dados.avisos.iter().flatten().find(|a| a.id == n).cloned();
                if let Some(a) = a {
                    self.agir(AcaoPainel::AbrirAviso(a));
                    self.fechar();
                }
            }
            Id::Abrir(r) => {
                let e = &mut *self.est.borrow_mut();
                e.sem_fio = (e.sem_fio != Some(r)).then_some(r);
            }
            Id::Ligar(r) => {
                // Já vale aqui: a leitura de verdade chega em seguida.
                let sim = {
                    let c = &mut self.est.borrow_mut().dados.controles;
                    let ligado = match r {
                        SemFio::Wifi => c.wifi.as_mut().map(|w| &mut w.ligado),
                        SemFio::Bluetooth => c.bluetooth.as_mut().map(|b| &mut b.ligado),
                    };
                    let Some(ligado) = ligado else { return };
                    *ligado = !*ligado;
                    *ligado
                };
                controle(if r == SemFio::Wifi { Controle::LigarWifi(sim) } else { Controle::LigarBluetooth(sim) });
            }
            Id::Rede(nome) => {
                let rede = self.est.borrow().dados.controles.wifi.iter().flat_map(|w| w.redes.iter().flatten()).find(|r| r.nome == nome).cloned();
                match rede {
                    Some(r) if r.conectada => controle(Controle::DesconectarWifi),
                    Some(RedeWifi { perfil: Some(p), .. }) => controle(Controle::ConectarWifi(p)),
                    _ => {
                        self.agir(AcaoPainel::AbrirConfiguracao(REDES));
                        self.fechar();
                    }
                }
            }
            Id::Aparelho(id) => {
                let conectado = self.est.borrow().dados.controles.bluetooth.iter().flat_map(|b| &b.aparelhos).find(|a| a.id == id).is_some_and(|a| a.conectado);
                controle(Controle::ConectarBluetooth(id, !conectado));
            }
            Id::Mais(r) => {
                self.agir(AcaoPainel::AbrirConfiguracao(if r == SemFio::Wifi { "ms-settings:network-wifi" } else { "ms-settings:bluetooth" }));
                self.fechar();
            }
            Id::PermitirLocal => {
                self.agir(AcaoPainel::AbrirConfiguracao(LOCAL));
                self.fechar();
            }
            Id::Atalho(i) => {
                self.agir(AcaoPainel::AbrirConfiguracao(plano::ATALHOS[i].2));
                self.fechar();
            }
            Id::Permitir => {
                self.agir(AcaoPainel::AbrirConfiguracao(PRIVACIDADE));
                self.fechar();
            }
            _ => return,
        }
        if self.aberto.get().is_some() {
            self.arruma(true);
        }
    }

    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        let foco = self.est.borrow().foco.clone();
        let preso = self.est.borrow().apertado.is_some();
        match vk {
            VK_ESCAPE => self.fechar(),
            _ if preso => {}
            VK_TAB => {
                let volta = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let e = &mut *self.est.borrow_mut();
                if let Some(i) = e.plano.seguinte(foco.as_ref(), volta) {
                    let _ = e.foca(i);
                }
            }
            VK_LEFT | VK_RIGHT if matches!(foco, Some(Id::Ctl(_))) => {
                if let Some(Id::Ctl(c)) = &foco {
                    self.passo(c, if vk == VK_LEFT { -1.0 } else { 1.0 });
                }
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let (dx, dy) = match vk {
                    VK_LEFT => (-1.0, 0.0),
                    VK_RIGHT => (1.0, 0.0),
                    VK_UP => (0.0, -1.0),
                    _ => (0.0, 1.0),
                };
                let e = &mut *self.est.borrow_mut();
                let vai = match &foco {
                    Some(f) if e.plano.peca(f).is_some() => e.plano.vizinho(f, dx, dy),
                    _ => e.plano.seguinte(None, false),
                };
                if let Some(i) = vai {
                    let _ = e.foca(i);
                }
            }
            VK_PRIOR | VK_NEXT => {
                let falta = {
                    let e = &mut *self.est.borrow_mut();
                    let z = if e.plano.lista.sobra() > 0.0 { Zona::Lista } else { Zona::Corpo };
                    let por = if z == Zona::Lista { e.plano.lista.h } else { e.plano.corpo.h } * 0.85;
                    let _ = e.rola(z, if vk == VK_PRIOR { -por } else { por }, true);
                    e.cena.tem_restos()
                };
                if falta {
                    self.relogio(FAXINA, Some(300));
                }
            }
            VK_RETURN | VK_SPACE | VK_APPS => {
                let Some(f) = foco else { return true };
                let Id::Icone(i) = f else {
                    if vk != VK_APPS {
                        self.ativa(f);
                    }
                    return true;
                };
                let p = {
                    let e = self.est.borrow();
                    let Some(p) = e.plano.peca(&Id::Icone(i.clone())) else { return true };
                    let a = p.area.offset(0.0, e.plano.desloca(p.zona, e.rol)).scale(e.cena.amb.escala);
                    (a.cx() as i32, a.cy() as i32)
                };
                self.bandeja(i, if vk == VK_APPS { Botao::Direito } else { Botao::Esquerdo }, p);
            }
            VK_DELETE => {
                if let Some(Id::Aviso(n) | Id::Tirar(n)) = foco {
                    self.agir(AcaoPainel::TirarAviso(n));
                }
            }
            _ => return false,
        }
        true
    }

    fn roda(&self, tela: (i32, i32), delta: i32) {
        let n = delta as f32 / WHEEL_DELTA as f32;
        let mut p = POINT { x: tela.0, y: tela.1 };
        unsafe {
            let _ = ScreenToClient(self.entrada, &mut p);
        }
        let (x, y) = self.logico((p.x, p.y));
        let (ctl, falta) = {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.is_some() {
                return;
            }
            match e.plano.em(x, y, e.rol).map(|p| &p.id) {
                Some(Id::Ctl(c)) => (Some(c.clone()), false),
                _ => {
                    let agora = Instant::now();
                    if delta % WHEEL_DELTA as i32 != 0 {
                        e.fino = Some(agora);
                    }
                    let fino = e.fino.is_some_and(|t| agora.saturating_duration_since(t) < Duration::from_millis(150));
                    let z = e.plano.zona_em(y, e.rol);
                    let _ = e.rola(z, -n * ROLA, !fino);
                    (None, e.cena.tem_restos())
                }
            }
        };
        if falta {
            self.relogio(FAXINA, Some(300));
        }
        if let Some(ctl) = ctl {
            self.passo(&ctl, n);
        }
    }

    fn tempo(&self, id: usize) {
        match id {
            ESCONDER => self.esconder(),
            FAXINA => {
                self.relogio(FAXINA, None);
                self.est.borrow_mut().cena.faxina();
            }
            TEMPO => {
                let _ = self.est.borrow_mut().refaz(true);
            }
            MAO => {
                let agora = Instant::now();
                let (acoes, vazio) = {
                    let e = &mut *self.est.borrow_mut();
                    let v = e.maos.vencidos(agora);
                    let acoes: Vec<_> = v.into_iter().map(|(c, v)| e.pedido(c, v)).collect();
                    // Sem confirmação, volta a valer o que o sistema diz.
                    if e.maos.vencer(agora) && self.aberto.get().is_some() {
                        let _ = e.refaz(true);
                    }
                    (acoes, e.maos.vazio())
                };
                if vazio {
                    self.relogio(MAO, None);
                }
                acoes.into_iter().for_each(|a| self.agir(a));
            }
            _ => {}
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let ponto = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        match m {
            WM_TIMER => self.tempo(wp.0),
            AVISAR => {
                if self.avisar.replace(false) {
                    self.agir(AcaoPainel::Fechou);
                }
            }
            WM_CLOSE => self.fechar(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                if !self.discreto.get() {
                    // Quem tomou a frente, talvez o menu de um ícone, fica com ela.
                    self.antes.take();
                    self.fechar();
                }
            }
            // Enquanto some, não reage a mais nada.
            _ if self.aberto.get().is_none() => return None,
            WM_KEYDOWN => return self.tecla(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_MOUSEMOVE => self.move_ponteiro(ponto),
            WM_MOUSELEAVE => {
                let e = &mut *self.est.borrow_mut();
                if e.apertado.is_none() {
                    e.ponteiro = None;
                    let _ = e.aponta();
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => self.desce(ponto, m),
            WM_LBUTTONDBLCLK => self.duplo(ponto),
            WM_RBUTTONDBLCLK => self.desce(ponto, WM_RBUTTONDOWN),
            WM_LBUTTONUP => self.sobe(ponto, WM_LBUTTONDOWN),
            WM_RBUTTONUP => self.sobe(ponto, WM_RBUTTONDOWN),
            // Só chega com algo ainda apertado se outro tomou o ponteiro no meio.
            WM_CAPTURECHANGED => {
                if self.est.try_borrow().is_ok_and(|e| e.apertado.is_some()) {
                    self.larga();
                }
            }
            WM_MOUSEWHEEL => self.roda(ponto, (wp.0 >> 16) as i16 as i32),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn padrao(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(w, m, wp, lp)
}

unsafe extern "system" fn recebe(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Interno;
    if !p.is_null() {
        // Uma ação pode soltar o painel; esta cópia o segura até o fim da mensagem.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.mensagem(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}
