//! A dock de vidro e a ilha de status de um monitor.
mod ajustes;
mod captura;
mod cena;
mod conta;
mod espacos;
mod espia;
mod flutua;
mod lado;
mod menu;
mod papel;
mod pesos;
mod pintura;
mod previa;
mod roda;
mod soltar;
mod tempo;
mod trocador;
mod vidro;

use ajustes::Ajustes;
use cena::{mesmo_icone, Ambiente, Cena, Onde, Tipo};
use doca_idioma::{t, tf};
use doca_tipos::{
    Aberta, AcaoDock, Aparencia, App, Atualizacao, Controle, DoApp, Encaixe, Energia, ItemDock, Janela, Juncao, Lado, Musica, Opcoes, PedidoTimer, Recente, Recolher, Status, Tema, Timer, Volume,
    TAMANHOS,
};
use espia::Espia;
pub use flutua::Flutuante;
use menu::Linha;
use pintura::{Canto, Parte};
use previa::Mini;
use smooth_compose::{Gfx, Thumbs};
use smooth_motion::Spring;
use smooth_shapes::color::{rgb, vivid, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tempo::PedirTempo;
use trocador::Trocador;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, RegisterDragDrop, RevokeDragDrop};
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
const ABRE_PREVIA: usize = 4;
const FECHA_PREVIA: usize = 5;
const RECOLHE: usize = 6;
/// As duas barras, onde há um valor para cada.
const ICONES: usize = 0;
const RELOGIO: usize = 1;
/// A faixa que chama a dock recolhida de volta, em pixels físicos.
const FAIXA: f32 = 2.0;
const ENTRE_PULOS: u32 = 640;
const PEGA: i8 = 2;
/// O lugar de pegar da barra do relógio.
const PEGA_RELOGIO: i8 = 3;
/// Hora de repintar no tamanho novo, com a dock já parada nele.
const REPINTA: usize = 7;
/// Segurar um arquivo sobre um app traz a janela dele.
const TRAZ: usize = 8;
/// Parar numa miniatura mostra a janela no lugar e no tamanho dela.
const ESPIA: usize = 9;
/// Fecha o volume da barra depois que o ponteiro sai.
const FECHA_NIVEL: usize = 10;
/// Abre a barra recolhida, se o ponteiro não estava só a caminho dos pontinhos.
const ABRE: usize = 11;
/// Tira o volume do programa da etiqueta.
const SOME_VOLUME: usize = 20;
const DESISTE: Duration = Duration::from_secs(8);

pub struct Dock {
    d: Rc<Interno>,
}

/// Os arquivos recentes e as tarefas de um app, ou o que há numa pasta.
type QuemDiz = Rc<dyn Fn(&App) -> DoApp>;

struct Interno {
    gfx: Rc<Gfx>,
    acao: Rc<dyn Fn(AcaoDock)>,
    /// A que mostra e a que recebe o ponteiro.
    vista: HWND,
    entrada: HWND,
    /// `None` é o principal, seja qual for ele na hora.
    monitor: Option<isize>,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    tema: Cell<Option<bool>>,
    do_app: RefCell<Option<QuemDiz>>,
    /// Só existe depois de usada, e a janela que está mostrando.
    espia: RefCell<Option<Espia>>,
    espiada: Cell<Option<Janela>>,
    /// Caixinha de tempo livre do timer, criada na primeira vez.
    tempo: RefCell<Option<PedirTempo>>,
    /// A janela de configurações, também só quando pedida.
    ajustes: RefCell<Option<Ajustes>>,
    pesos: RefCell<Option<pesos::Cartao>>,
    /// A miniatura que vai com o ponteiro para outro lugar da tela.
    levada: RefCell<Option<flutua::Levada>>,
    trocador: RefCell<Option<Trocador>>,
    captura: RefCell<Option<captura::Cartao>>,
    /// Já tem hora para sumir; os movimentos seguintes não a adiam.
    sumindo: Cell<bool>,
    /// O mesmo para a barra recolhida abrir.
    abrindo: Cell<bool>,
    /// Onde, na janela que recebe o ponteiro, começam as contas da cena: o topo da barra dos ícones.
    origem: Cell<i32>,
    amb: Cell<Ambiente>,
    est: RefCell<Estado>,
}

enum Escolha {
    Acao(AcaoDock),
    OutroTempo,
    /// O espaço com este ícone.
    Renomear(App),
    Ajustes,
    Sobre,
    /// Com o resultado à vista, no Sobre.
    Procurar,
}

#[derive(Clone, PartialEq, Debug)]
enum Alvo {
    Elem(String),
    Parte(Parte),
    /// O vidro entre os ícones.
    Fundo,
    /// O que se puxa: -1 e 1 são as pontas da ilha e 0 o separador, que mudam o tamanho; `PEGA` e
    /// `PEGA_RELOGIO` levam cada barra.
    Borda(i8),
    /// Uma janela na prévia, e se é no X dela.
    Miniatura(Janela, bool),
    /// O vidro em volta das miniaturas.
    Cartao,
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

/// Arquivos vindos de outro programa, ainda na mão.
struct Trazidos {
    arquivos: Vec<PathBuf>,
    /// São todos pastas, que também podem ficar na dock.
    pastas: bool,
}

/// A dock mudando de tamanho ou de lugar na mão.
struct Puxada {
    lado: i8,
    /// Onde começou, na tela.
    x: f32,
    y: f32,
    antes: Opcoes,
    /// O meio da ilha e a altura da dock quando começou, em pixels.
    lugar: (f32, i32),
    /// A largura, ou a altura para o separador, quando começou.
    medida: f32,
}

struct Estado {
    /// Pixels livres pedidos embaixo da dock.
    folga: i32,
    puxada: Option<Puxada>,
    /// O tamanho em que a cena foi pintada; até ser refeita, o de agora é uma escala por cima dela.
    pintada: u8,
    cena: Cena,
    /// Fora da cena porque a janela só aceita um dono de miniaturas por vez.
    miniaturas: Thumbs,
    /// Clicou no app: a prévia só volta quando o ponteiro sair dele e voltar.
    dispensada: bool,
    opcoes: Opcoes,
    /// Fora da tela, à espera do ponteiro na borda: a dos ícones e a do relógio.
    escondida: [bool; 2],
    /// O último lugar do ponteiro.
    ponto: (f32, f32),
    itens: Vec<ItemDock>,
    /// Chegou no meio de um arraste.
    espera: Option<Vec<ItemDock>>,
    recebeu: bool,
    titulos: Vec<(Janela, String)>,
    /// Todos, também os que não estão na dock.
    espacos: Vec<App>,
    status: Status,
    musica: Option<Musica>,
    timer: Option<Timer>,
    atualizacao: Atualizacao,
    trazidos: Option<Trazidos>,
    visivel: bool,
    sob: Option<Alvo>,
    apertado: Option<(Alvo, (f32, f32), u32)>,
    arraste: Option<Arraste>,
    pulos: Vec<Pulo>,
    no_menu: bool,
    ouvindo_saida: bool,
    /// O nível já pedido, enquanto o status não o confirma.
    volume: Option<f32>,
    /// O volume de um programa que a roda acabou de mudar, na etiqueta dele.
    volume_app: Option<(String, Volume)>,
    /// O volume está aberto na barra, para ser arrastado.
    nivel: bool,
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

/// Os monitores ligados, o principal primeiro.
pub fn monitores() -> Vec<isize> {
    unsafe extern "system" fn junta(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        (*(v.0 as *mut Vec<isize>)).push(m.0 as isize);
        TRUE
    }
    let mut v: Vec<isize> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(junta), LPARAM(&mut v as *mut _ as isize));
        let principal = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY).0 as isize;
        v.sort_by_key(|m| *m != principal);
    }
    v
}

fn ambiente(tema: Option<bool>, jeito: Aparencia, lado: Lado, monitor: Option<isize>) -> Result<Ambiente> {
    let _dpi = Dpi::novo();
    let cores = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe {
        let mon = monitor.map_or_else(|| MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), |m| HMONITOR(m as _));
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(mon, &mut i).ok()?;
        let (mut dpi, mut y) = (96, 96);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
        let mut anima = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        // ABGR.
        let c = numero(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
        let r = i.rcMonitor;
        let tela = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        let (x, fundo, largura, altura) = if lado.em_pe() { (0, tela.2, tela.3, tela.2) } else { (r.left, r.bottom, tela.2, tela.3) };
        Ok(Ambiente {
            x,
            fundo,
            largura,
            altura,
            lado,
            tela,
            escala: dpi as f32 / 96.0,
            escuro: match (tema, jeito.tema) {
                (Some(t), _) => t,
                (_, Tema::Automatico) => numero(cores, h!("SystemUsesLightTheme")) == Some(0),
                (_, t) => t == Tema::Escuro,
            },
            transparente: numero(cores, h!("EnableTransparency")) != Some(0),
            destaque: vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))),
            calmo: !anima.as_bool(),
            sobe: 0,
            jeito,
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
    /// No monitor principal, na thread da interface. As ações saem por `acao`, que não pode chamar a dock
    /// de volta na hora.
    pub fn nova(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Dock> {
        Dock::em(gfx, None, acao)
    }
    /// Como `nova`, num dos `monitores`.
    pub fn no_monitor(gfx: &Rc<Gfx>, monitor: isize, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Dock> {
        Dock::em(gfx, Some(monitor), acao)
    }
    fn em(gfx: &Rc<Gfx>, monitor: Option<isize>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Dock> {
        let amb = ambiente(None, Aparencia::default(), Lado::Embaixo, monitor)?;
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
                // Embaixo: a camada de cima da janela é das miniaturas.
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(vista, false)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let mut cena = Cena::nova(gfx, amb, None)?;
                let status = Status::default();
                cena.status(Canto { s: &status, musica: None, timer: None, nivel: false, nova: false }, None)?;
                cena.itens(&[], &[], false)?;
                cena.fora()?;
                raiz.Children()?.InsertAtTop(&cena.tela)?;
                let est = Estado {
                    folga: 0,
                    puxada: None,
                    pintada: 100,
                    cena,
                    miniaturas: Thumbs::new(vista.0 as isize),
                    dispensada: false,
                    opcoes: Opcoes::default(),
                    escondida: [false; 2],
                    ponto: (0.0, 0.0),
                    itens: vec![],
                    espera: None,
                    recebeu: false,
                    titulos: vec![],
                    espacos: vec![],
                    status,
                    musica: None,
                    timer: None,
                    atualizacao: Atualizacao::default(),
                    nivel: false,
                    trazidos: None,
                    visivel: false,
                    sob: None,
                    apertado: None,
                    arraste: None,
                    pulos: vec![],
                    no_menu: false,
                    ouvindo_saida: false,
                    volume: None,
                    volume_app: None,
                };
                Ok(Dock {
                    d: Rc::new(Interno {
                        gfx: gfx.clone(),
                        acao: acao.clone(),
                        vista,
                        entrada,
                        monitor,
                        raiz,
                        _alvo: alvo,
                        tema: Cell::new(None),
                        do_app: RefCell::new(None),
                        pesos: RefCell::new(None),
                        levada: RefCell::new(None),
                        espia: RefCell::new(None),
                        espiada: Cell::new(None),
                        tempo: RefCell::new(None),
                        ajustes: RefCell::new(None),
                        trocador: RefCell::new(None),
                        captura: RefCell::new(None),
                        sumindo: Cell::new(false),
                        abrindo: Cell::new(false),
                        origem: Cell::new(0),
                        amb: Cell::new(amb),
                        est: RefCell::new(est),
                    }),
                })
            };
            let dock = monta().inspect_err(|_| {
                let _ = DestroyWindow(vista);
                let _ = DestroyWindow(entrada);
            })?;
            SetWindowLongPtrW(entrada, GWLP_USERDATA, Rc::as_ptr(&dock.d) as isize);
            // Sem isto a dock só não recebe arquivos.
            let _ = OleInitialize(None).and_then(|_| RegisterDragDrop(entrada, &soltar::Recebe::novo(&dock.d)));
            // Do tamanho do monitor, ela pareceria um programa em tela cheia, e o Windows calaria os avisos.
            for w in [vista, entrada] {
                let _ = SetPropW(w, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            }
            dock.d.posiciona(false);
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
            let _ = e.troca(itens.to_vec(), d.vista);
        }
        d.depois_de_trocar();
    }

    /// Os títulos das janelas, para o menu e a prévia de cada app.
    pub fn titulos(&self, titulos: &[(Janela, String)]) {
        {
            let e = &mut *self.d.est.borrow_mut();
            e.titulos = titulos.to_vec();
            if e.cena.previa.dona.is_none() {
                return;
            }
            let _ = e.previa_de_novo(self.d.vista);
        }
        self.d.regiao();
    }

    /// Os ícones dos espaços guardados, para o menu do fundo.
    pub fn espacos(&self, espacos: Vec<App>) {
        self.d.est.borrow_mut().espacos = espacos;
    }

    pub fn status(&self, s: &Status) {
        {
            let e = &mut *self.d.est.borrow_mut();
            if e.status == *s {
                e.volume = None;
                return;
            }
            // O uso muda toda hora, também no meio de um giro da roda.
            if e.status.volume != s.volume {
                e.volume = None;
            }
            // Com a mão no volume vale a mão: o que chega agora ainda é o eco de onde ela estava.
            let na_mao = e.status.volume.filter(|_| e.no_nivel());
            e.status = Status { volume: na_mao.or(s.volume), ..s.clone() };
            let _ = e.pinta_canto();
            let _ = e.rotula();
        }
        self.d.regiao();
    }

    /// O que está tocando, para a ilha da direita.
    pub fn musica(&self, m: Option<&Musica>) {
        self.d.est.borrow_mut().musica = m.cloned();
        self.d.canto_novo();
    }
    /// O timer que está contando.
    pub fn timer(&self, t: Option<Timer>) {
        let era = std::mem::replace(&mut self.d.est.borrow_mut().timer, t);
        self.d.canto_novo();
        // Quem recolheu a barra também precisa saber que acabou.
        if t.is_some_and(|t| t.acabou) && !era.is_some_and(|t| t.acabou) {
            self.d.abre(RELOGIO);
            self.d.agenda_recolher();
        }
    }

    pub fn atualizacao(&self, a: &Atualizacao) {
        self.d.est.borrow_mut().atualizacao = a.clone();
        self.d.canto_novo();
        if let Some(j) = self.d.ajustes.borrow().as_ref() {
            j.atualizacao(a);
        }
    }

    /// Quem diz o que o menu de um app oferece para abrir. Chamado na hora do menu, tem de responder logo.
    pub fn do_app(&self, f: impl Fn(&App) -> DoApp + 'static) {
        *self.d.do_app.borrow_mut() = Some(Rc::new(f));
    }

    /// Dá o pulinho no ícone enquanto o app abre.
    pub fn abrindo(&self, id: &str) {
        let e = &mut *self.d.est.borrow_mut();
        let Some(i) = e.itens.iter().find(|i| i.app.id == id) else { return };
        let janelas = i.janelas.len();
        // Destes a janela é do Explorador: não haveria o que esperar.
        if i.app.pasta().is_some() || i.app.grupo().is_some() || i.app.espaco() || i.app.lixeira() {
            let _ = e.cena.pula(id);
            return;
        }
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
            // Volta de uma tela cheia já recolhida.
            if visivel {
                for q in [ICONES, RELOGIO] {
                    if e.modo(q) == Recolher::Esconder {
                        e.escondida[q] = true;
                        let _ = e.cena.barra_fora(q);
                    }
                }
            }
            let _ = e.cena.desliza(visivel);
        }
        unsafe {
            if visivel {
                d.posiciona(false);
                d.regiao();
                if d.est.borrow().escondida != [true; 2] {
                    d.mostra_vista();
                }
                let _ = ShowWindow(d.entrada, SW_SHOWNOACTIVATE);
                d.agenda_recolher();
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
        self.d.larga();
        self.sem_captura();
        self.d.gfx.recover();
        self.d.est.borrow_mut().cena.papel = None;
        self.d.refaz();
    }

    /// O que está ligado, para o menu do fundo e para a dock se esconder sozinha.
    pub fn opcoes(&self, o: &Opcoes) {
        let d = &self.d;
        let jeito;
        let volta = {
            let e = &mut *d.est.borrow_mut();
            jeito = (e.opcoes.aparencia, e.opcoes.lado) != (o.aparencia, o.lado);
            let era = [e.modo(ICONES), e.modo(RELOGIO)];
            e.opcoes = *o;
            let _ = e.cena.lugares(o).and_then(|_| e.ajeita_canto());
            if e.recebeu {
                let _ = e.estica(e.cena.mov.panel());
            }
            [ICONES, RELOGIO].map(|q| e.modo(q) != era[q])
        };
        // Quem mudou de jeito abre, e daqui a pouco se recolhe no jeito novo.
        for q in [ICONES, RELOGIO] {
            if volta[q] {
                d.abre(q);
            }
        }
        if jeito {
            d.refaz();
        }
        d.confere_tamanho();
        d.posiciona(true);
        d.regiao();
        d.agenda_recolher();
        if !o.mostrar_captura {
            self.sem_captura();
        }
        if let Some(a) = d.ajustes.borrow().as_ref() {
            let (amb, p) = d.para_janelinha();
            let maximo = d.est.borrow().maximo();
            a.atualizar(amb, p, *o, maximo);
        }
    }
    /// Volta para cima de uma janela nossa que acabou de abrir, para o clique na dock não cair nela.
    pub fn por_cima(&self) {
        self.d.posiciona(false);
    }
    /// A janela de configurações, a mesma do menu do fundo.
    pub fn abrir_ajustes(&self) {
        self.d.abrir_ajustes(false);
    }
    /// Só para o exemplo: as configurações, sem tomar o teclado.
    #[doc(hidden)]
    pub fn mostrar_ajustes(&self, sobre: bool) {
        self.d.prepara_ajustes();
        if let Some(a) = self.d.ajustes.borrow().as_ref() {
            a.d.discreto.set(true);
        }
        self.d.abrir_ajustes(sobre);
    }
    /// Começa o Alt+Tab com estas janelas, a de uso mais recente primeiro.
    pub fn trocar(&self, janelas: Vec<Aberta>, inicio: usize) {
        let d = &self.d;
        if d.trocador.borrow().is_none() {
            *d.trocador.borrow_mut() = Trocador::novo(&d.gfx, d.acao.clone()).ok();
        }
        if let Some(t) = d.trocador.borrow().as_ref() {
            let (amb, p) = d.para_janelinha();
            t.abrir(amb, p, janelas, inicio);
        }
    }
    pub fn trocando(&self) -> bool {
        self.d.trocador.borrow().as_ref().is_some_and(Trocador::aberto)
    }
    pub fn tecla_da_troca(&self, vk: u16, shift: bool) {
        if let Some(t) = self.d.trocador.borrow().as_ref() {
            t.tecla(vk, shift);
        }
    }
    pub fn escolhida_da_troca(&self) -> Option<Janela> {
        self.d.trocador.borrow().as_ref().filter(|t| t.aberto()).and_then(Trocador::escolhida)
    }
    pub fn fim_da_troca(&self) {
        if let Some(t) = self.d.trocador.borrow().as_ref() {
            t.fechar();
        }
    }

    /// O topo da barra dos ícones, em pixels físicos da tela, ou o fundo dela se acima não há espaço.
    pub fn topo(&self) -> i32 {
        self.d.acima(self.d.est.borrow().cena.ret_placa().y)
    }
    /// Onde encosta o que abre da barra do relógio, em pixels físicos da tela: a borda direita, e o topo da barra, ou o
    /// pé dela, com `true`, se ela está no alto e o que abre desce.
    pub fn canto(&self) -> (i32, i32, bool) {
        self.d.canto(372.0)
    }
    /// O HWND que recebe o ponteiro.
    pub fn janela(&self) -> Janela {
        self.d.entrada.0 as Janela
    }

    /// Pixels físicos que a dock ocupa embaixo, com o respiro abaixo da ilha, sem a `folga` pedida.
    pub fn altura(&self) -> i32 {
        let e = self.d.est.borrow();
        let m = e.cena.m;
        let (abaixo, acima) = e.cena.empilha();
        ((m.ilha + m.folga + (abaixo + acima) as f32) * f32::from(e.tamanho()) / f32::from(e.pintada)) as i32
    }

    /// Pixels físicos a deixar livres embaixo da dock.
    pub fn folga(&self, px: i32) {
        let era = std::mem::replace(&mut self.d.est.borrow_mut().folga, px);
        if era != px {
            self.d.posiciona(false);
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
        let na_janela = |x: f32, y: f32| {
            let p = lado::para_tela(c.amb.lado, c.amb.altura as f32, rect(x, y + self.d.origem.get() as f32, 0.0, 0.0));
            (p.x as i32, p.y as i32)
        };
        let y = c.m.altura - c.m.folga - c.m.ilha / 2.0;
        // Uma miniatura da prévia aberta, em fração do cartão.
        if let Some((a, b)) = id.strip_prefix('%').and_then(|n| n.split_once('x')) {
            let (r, a, b) = (c.previa.ret, a.parse::<f32>().ok()?, b.parse::<f32>().ok()?);
            return Some(na_janela(r.x + r.w * a, r.y + r.h * b));
        }
        if id == "#pega" {
            return Some(na_janela(c.ret_status.right() - c.ret_status.w + 13.0 * c.amb.escala, c.ret_status.cy()));
        }
        if let Some(n) = id.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
            let r = c.partes.iter().filter(|p| p.0 != Parte::Pega).nth(n)?.1.offset(c.ret_status.x, c.ret_status.y);
            return Some(na_janela(r.cx(), r.cy()));
        }
        c.centro(if id.is_empty() { cena::LANCADOR } else { id }).map(|x| na_janela(x, y))
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.entrada, GWLP_USERDATA, 0);
            let _ = RevokeDragDrop(self.d.entrada);
            let _ = DestroyWindow(self.d.entrada);
            let _ = DestroyWindow(self.d.vista);
        }
    }
}

fn iguais(a: &[ItemDock], b: &[ItemDock]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.app == b.app && a.fixado == b.fixado && a.janelas == b.janelas && a.ativo == b.ativo && a.marca == b.marca && mesmo_icone(a, b))
}

fn ordem_de(itens: &[ItemDock]) -> Vec<String> {
    itens.iter().filter(|i| i.fixado).map(|i| i.app.id.clone()).collect()
}

impl Estado {
    fn pinta_canto(&mut self) -> Result<()> {
        self.cena.status(Canto { s: &self.status, musica: self.musica.as_ref(), timer: self.timer.as_ref(), nivel: self.nivel, nova: self.ha_nova() }, None)
    }

    fn modo(&self, qual: usize) -> Recolher {
        self.opcoes.modo(qual == RELOGIO)
    }
    /// O mesmo canto, com ou sem os pontinhos dele: depende de estar grudado.
    fn ajeita_canto(&mut self) -> Result<()> {
        let mola = self.cena.mov.panel();
        self.cena.status(Canto { s: &self.status, musica: self.musica.as_ref(), timer: self.timer.as_ref(), nivel: self.nivel, nova: self.ha_nova() }, mola)
    }
    /// Quais barras este ponto chama. Escondidas juntas, voltam juntas.
    fn chamadas(&self, x: f32, y: f32) -> [bool; 2] {
        if self.cena.juncao != Juncao::Nenhuma && self.modo(ICONES) == Recolher::Esconder {
            [true; 2]
        } else {
            self.cena.barras_em(x, y, FAIXA)
        }
    }
    /// O volume está na mão.
    fn no_nivel(&self) -> bool {
        matches!(self.apertado, Some((Alvo::Parte(Parte::Nivel), _, WM_LBUTTONDOWN)))
    }
    fn fechada(&self, qual: usize) -> bool {
        self.escondida[qual] || if qual == ICONES { self.cena.compacta } else { self.cena.so_a_hora }
    }
    /// Deixa a barra só com um ícone, ou a abre de novo.
    fn encolhe(&mut self, qual: usize, sim: bool) -> Result<()> {
        if qual == ICONES {
            return if self.cena.compacta == sim { Ok(()) } else { self.cena.compacta(sim, true) };
        }
        if std::mem::replace(&mut self.cena.so_a_hora, sim) == sim {
            return Ok(());
        }
        self.nivel &= !sim;
        let mola = if sim { self.cena.mov.retreat() } else { self.cena.mov.panel() };
        self.cena.status(Canto { s: &self.status, musica: self.musica.as_ref(), timer: self.timer.as_ref(), nivel: self.nivel, nova: self.ha_nova() }, mola)
    }
    fn aperta(&self, alvo: &Alvo, sim: bool) -> Result<()> {
        let c = &self.cena;
        match alvo {
            Alvo::Elem(id) => c.aperta(id, sim),
            Alvo::Parte(_) => c.aperta_parte(sim),
            Alvo::Miniatura(..) => c.previa.aperta(sim, c.amb.escala, &c.mov),
            Alvo::Fundo | Alvo::Borda(_) | Alvo::Cartao => Ok(()),
        }
    }

    /// As opções com a barra que está na mão solta onde ela está agora.
    fn soltaria(&self, lado: i8) -> Opcoes {
        let (c, mut o) = (&self.cena, self.opcoes);
        if lado >= PEGA {
            o.juncao = c.perto.unwrap_or(c.juncao);
        }
        if lado == PEGA_RELOGIO && c.juncao == Juncao::Nenhuma {
            (o.relogio_coluna, o.relogio_linha) = conta::mais_perto(c.ret_status.cx(), c.sobe_relogio, c.limites_relogio(), c.amb.cheio_do_relogio());
        }
        if lado == PEGA {
            let (abaixo, acima) = c.empilha();
            (o.coluna, o.linha) = conta::mais_perto(c.centro_da_ilha, c.amb.sobe - abaixo, (c.limites.0, c.normal, c.limites.1), c.amb.cheio() - abaixo - acima);
        }
        o.encostar();
        o
    }
    /// Desenha onde ela iria parar.
    fn mostra_destino(&self, lado: i8) {
        let (c, o) = (&self.cena, self.soltaria(lado));
        let (alta, topo) = (c.amb.altura as f32, (c.amb.topo(self.folga, &c.m) - (c.amb.fundo - c.amb.altura)) as f32);
        let r = if lado == PEGA {
            let (abaixo, acima) = c.empilha();
            let x = conta::coluna(o.coluna, c.limites.0, c.normal, c.limites.1) - c.centro_da_ilha;
            let placa = c.ret_placa();
            // O pé do conjunto, contado da borda em que ele vai ficar.
            let pe = c.m.folga + (self.folga + conta::linha(o.linha, c.amb.cheio() - abaixo - acima)) as f32;
            let y = if o.lado == c.amb.lado { alta - pe - placa.h } else { pe };
            Rect { x: placa.x + x, y, ..placa }
        } else if o.juncao != Juncao::Nenhuma {
            c.grudado(o.juncao).offset(0.0, topo)
        } else {
            let r = c.relogio_na_coluna(conta::coluna_do_relogio(o.relogio_coluna, o.linha == o.relogio_linha));
            r.offset(0.0, topo + (c.sobe_relogio - c.amb.sobe_do_relogio(&o)) as f32)
        };
        let _ = c.destino(Some(r));
    }

    /// O maior tamanho em que os ícones cabem sem encolher; nunca menor que o mínimo.
    fn maximo(&self) -> u8 {
        let a = self.cena.amb;
        self.maximo_em(a.largura, a.escala * 100.0 / f32::from(self.pintada))
    }
    fn maximo_em(&self, largura: i32, escala: f32) -> u8 {
        self.cena.maior_tamanho(largura, escala).clamp(*TAMANHOS.start(), *TAMANHOS.end())
    }
    /// O escolhido, dentro do que cabe agora.
    fn tamanho(&self) -> u8 {
        self.opcoes.tamanho.clamp(*TAMANHOS.start(), self.maximo())
    }
    fn tamanho_em(&self, largura: i32, escala: f32) -> u8 {
        self.opcoes.tamanho.clamp(*TAMANHOS.start(), self.maximo_em(largura, escala))
    }

    /// Mostra o tamanho pedido por cima da cena pintada em outro.
    fn estica(&mut self, mola: Option<Spring>) -> Result<()> {
        self.cena.estica(f32::from(self.tamanho()) / f32::from(self.pintada), mola)
    }

    /// Abre a prévia deste app, ou a leva até ele.
    fn mostra_previa(&mut self, chave: &str, vista: HWND) -> Result<()> {
        let item = self.itens.iter().find(|i| i.app.id == chave && !i.janelas.is_empty());
        // Com a dock perto do alto da tela, a prévia ficaria do lado de fora.
        let acima = self.cena.empilha().1;
        let cabe = self.cena.amb.sobe + self.cena.m.altura as i32 + acima <= self.cena.amb.altura;
        let (Some(i), Some(centro)) = (item.filter(|_| cabe), self.cena.centro(chave)) else { return self.fecha_previa() };
        let titulo = |j: Janela| self.titulos.iter().find(|t| t.0 == j).map(|t| t.1.clone()).unwrap_or_default();
        let minis = i.janelas.iter().map(|j| Mini { janela: *j, titulo: titulo(*j), tamanho: tamanho(vista, *j) }).collect();
        let c = &mut self.cena;
        let base = c.topo_crescido() - acima as f32 - 9.0 * c.amb.escala;
        if let Some(lugares) = c.previa.abre(&c.m, &c.amb, &c.mov, (centro, base), i, minis)? {
            // As contas da cena partem do topo da dock, e a janela que mostra, do topo do monitor.
            let topo = c.amb.topo(self.folga, &c.m) - (c.amb.fundo - c.amb.altura);
            let lugares: Vec<_> = lugares.into_iter().map(|(j, r)| (j, lado::para_tela(c.amb.lado, c.amb.altura as f32, r.offset(0.0, topo as f32)))).collect();
            self.miniaturas.show(&lugares, previa::CANTO * c.amb.escala);
        }
        self.rotula()
    }
    fn fecha_previa(&mut self) -> Result<()> {
        self.miniaturas.clear();
        if self.cena.previa.fecha(&self.cena.mov)? {
            self.rotula()?;
        }
        Ok(())
    }
    /// As janelas do app da prévia podem ter mudado.
    fn previa_de_novo(&mut self, vista: HWND) -> Result<()> {
        let Some(chave) = self.cena.previa.dona.clone() else { return Ok(()) };
        self.mostra_previa(&chave, vista)?;
        if matches!(self.sob, Some(Alvo::Miniatura(..) | Alvo::Cartao)) {
            // O que está sob o ponteiro parado pode ser outra coisa agora.
            let sob = self.alvo_em(self.ponto.0, self.ponto.1);
            self.aponta(sob, self.ponto.0)?;
            self.rotula()?;
        }
        Ok(())
    }

    fn troca(&mut self, novos: Vec<ItemDock>, vista: HWND) -> Result<()> {
        let anima = std::mem::replace(&mut self.recebeu, true);
        self.pulos.retain(|p| novos.iter().any(|i| i.app.id == p.chave && i.janelas.len() <= p.janelas));
        let r = self.cena.itens(&self.itens, &novos, anima);
        self.itens = novos;
        // O ícone sob a etiqueta pode ter ido embora ou mudado de lugar.
        r.and_then(|_| self.rotula()).and_then(|_| self.previa_de_novo(vista))
    }

    fn alvo_em(&self, x: f32, y: f32) -> Option<Alvo> {
        let previa = &self.cena.previa;
        if let Some(j) = previa.em(x, y, self.cena.amb.escala) {
            return Some(j.map_or(Alvo::Cartao, |(j, no_x)| Alvo::Miniatura(j, no_x)));
        }
        // No caminho até o cartão, passar pela ponta de um vizinho crescido não troca de app.
        let r = previa.ret;
        if previa.dona.is_some() && x >= r.x && x < r.right() && y >= r.y && y < self.cena.topo_ilha() {
            return self.sob.clone();
        }
        // Juntas, as pontas que mudam o tamanho são as do conjunto.
        let placa = self.cena.ret_placa();
        if self.cena.juncao != Juncao::Nenhuma && !self.escondida[ICONES] && placa.contains(x, y) {
            let ponta = 7.0 * self.cena.amb.escala;
            if x < placa.x + ponta || x >= placa.right() - ponta {
                return Some(Alvo::Borda(if x < placa.cx() { -1 } else { 1 }));
            }
        }
        if !self.escondida[RELOGIO] && self.cena.ret_status.contains(x, y) {
            return Some(match self.cena.parte_em(x) {
                Some(Parte::Pega) => Alvo::Borda(PEGA_RELOGIO),
                p => p.map_or(Alvo::Fundo, Alvo::Parte),
            });
        }
        (!self.escondida[ICONES] && self.cena.alvo().contains(x, y))
            .then(|| match self.cena.elem_em(x) {
                Some(i) if self.cena.elems[i].tipo != Tipo::Traco => Alvo::Elem(self.cena.elems[i].chave.clone()),
                Some(_) => Alvo::Borda(0),
                None if self.cena.na_pega(x) => Alvo::Borda(PEGA),
                None if x < self.cena.meio() => Alvo::Borda(-1),
                None => Alvo::Borda(1),
            })
            .or_else(|| (self.cena.juncao != Juncao::Nenhuma && !self.escondida[ICONES] && self.cena.ret_placa().contains(x, y)).then_some(Alvo::Fundo))
    }

    /// Etiqueta e realce de acordo com o que está sob o ponteiro.
    fn rotula(&mut self) -> Result<()> {
        let quieto = self.no_menu || self.arraste.is_some();
        let sob = self.sob.as_ref().filter(|_| !quieto);
        let parte = if let Some(Alvo::Parte(p)) = sob { Some(*p) } else { None };
        let texto = match sob {
            Some(a) if self.trazidos.is_some() => {
                let x = if let Alvo::Elem(c) = a { self.cena.centro(c) } else { None };
                self.ao_soltar(a).map(|t| (t, x.unwrap_or(self.ponto.0), true))
            }
            Some(Alvo::Elem(c)) => self.cena.centro(c).and_then(|x| {
                let nome = if c == cena::LANCADOR { "Launchpad".into() } else { self.itens.iter().find(|i| i.app.id == *c)?.app.nome.clone() };
                let volume = self.volume_app.as_ref().filter(|v| v.0 == *c).map(|v| roda::texto(&nome, v.1));
                Some((volume.unwrap_or(nome), x, true))
            }),
            Some(Alvo::Parte(p)) => pintura::dica(*p, Canto { s: &self.status, musica: self.musica.as_ref(), timer: self.timer.as_ref(), nivel: self.nivel, nova: self.ha_nova() }).and_then(|t| {
                let r = self.cena.partes.iter().find(|x| x.0 == *p)?.1;
                Some((t, self.cena.ret_status.x + r.cx(), false))
            }),
            _ => None,
        };
        let mini = if let Some(Alvo::Miniatura(j, no_x)) = sob { Some((*j, *no_x)) } else { None };
        self.cena.previa.aponta(mini, self.cena.amb.escala, &self.cena.mov)?;
        self.cena.realca(parte)?;
        self.cena.dica(texto.filter(|_| self.cena.previa.dona.is_none()))
    }

    /// Devolve se a região que recebe o ponteiro mudou.
    fn aponta(&mut self, sob: Option<Alvo>, x: f32) -> Result<bool> {
        // O separador também é da lupa: sem ele, tudo encolhia e crescia de novo a cada passagem.
        // Recolhida ela não vale: cresceria um ícone só, e a barra abriria no meio disso.
        let na_ilha = !self.cena.compacta && matches!(sob, Some(Alvo::Elem(_) | Alvo::Borda(0)));
        // Com o ponteiro no cartão, o ícone dele continua crescido.
        let mudou = if matches!(sob, Some(Alvo::Miniatura(..) | Alvo::Cartao)) {
            false
        } else if na_ilha {
            self.cena.lente(x)?
        } else {
            self.cena.solta_lente()?
        };
        if self.sob != sob {
            if !matches!(sob, Some(Alvo::Miniatura(..) | Alvo::Cartao)) {
                self.dispensada = false;
            }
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
        let Some(de) = self.itens.iter().position(|i| i.app.id == a.chave) else { return Ok(()) };
        // Um que só está aberto passa a fixado quando entra no meio dos fixados, e volta se sai de lá.
        let era_fixado = a.antes.iter().any(|i| i.fixado && i.app.id == a.chave);
        let outros = self.itens.iter().filter(|i| i.fixado && i.app.id != a.chave).count();
        let fixado = era_fixado || x < inicio + celula * (outros as f32 + 0.5);
        let para = if fixado {
            conta::destino(x, inicio, celula, outros + 1)
        } else {
            let antes = a.antes.iter().position(|i| i.app.id == a.chave).unwrap_or(de);
            antes.min(self.itens.len() - 1)
        };
        if de != para || self.itens[de].fixado != fixado {
            let antes = self.itens.clone();
            self.itens[de].fixado = fixado;
            conta::mover(&mut self.itens, de, para);
            self.cena.itens(&antes, &self.itens, true)?;
        }
        Ok(())
    }

    /// O que acontece com os arquivos soltos aqui, ou `None` se nada.
    fn ao_soltar(&self, alvo: &Alvo) -> Option<String> {
        let trazidos = self.trazidos.as_ref()?;
        match alvo {
            Alvo::Elem(c) if c != cena::LANCADOR => {
                let a = &self.itens.iter().find(|i| i.app.id == *c)?.app;
                if a.grupo().is_some() || a.espaco() {
                    return None;
                }
                Some(match a.pasta() {
                    _ if a.lixeira() => t("Mover para a Lixeira").into(),
                    Some(_) => tf("Mover para {}", &[&a.nome]),
                    None => tf("Abrir com {}", &[&a.nome]),
                })
            }
            Alvo::Elem(_) | Alvo::Borda(_) if trazidos.pastas => Some(t("Fixar na dock").into()),
            _ => None,
        }
    }

    fn ha_nova(&self) -> bool {
        matches!(self.atualizacao, Atualizacao::Ha(_))
    }

    fn do_timer(&self) -> Vec<Linha<Escolha>> {
        let op = |nome: &str, p| Linha::Opcao(nome.into(), Escolha::Acao(AcaoDock::Timer(p)));
        let mut v = vec![];
        if let Some(timer) = self.timer {
            if !timer.acabou {
                v.push(op(if timer.pausado { t("Continuar") } else { t("Pausar") }, PedidoTimer::PausarContinuar));
            }
            v.extend([op(t("Parar"), PedidoTimer::Parar), Linha::Traco]);
        }
        v.extend([5, 10, 15, 30, 60].map(|m| op(&tf("{} minutos", &[&m]), PedidoTimer::Comecar(m * 60))));
        v.push(op(t("Pomodoro (25 e 5)"), PedidoTimer::Pomodoro));
        v.push(Linha::Traco);
        v.push(Linha::Opcao(t("Outro tempo…").into(), Escolha::OutroTempo));
        v
    }

    fn linhas(&self, sobre: &Alvo, DoApp { recentes, tarefas }: DoApp) -> Vec<Linha<Escolha>> {
        let acao = |v: Vec<Linha<AcaoDock>>| v.into_iter().map(|l| l.map(&Escolha::Acao)).collect();
        let mut v = vec![];
        if let Alvo::Miniatura(j, _) = sobre {
            v = encaixes(*j);
            v.push(Linha::Opcao(t("Janela flutuante").into(), AcaoDock::Flutuar(*j)));
            v.push(Linha::Traco);
            v.push(Linha::Opcao(t("Fechar janela").into(), AcaoDock::FecharJanela(*j)));
            return acao(v);
        }
        if let Alvo::Parte(Parte::Timer | Parte::Relogio) = sobre {
            return self.do_timer();
        }
        if let (Alvo::Parte(Parte::Teclado), Some(teclado)) = (sobre, &self.status.teclado) {
            v.extend(teclado.todos.iter().enumerate().map(|(i, e)| Linha::Marca(e.nome.clone(), i == teclado.atual, AcaoDock::UsarTeclado(e.id))));
            v.extend([Linha::Traco, Linha::Opcao(t("Idioma e região").into(), AcaoDock::AbrirConfiguracao("ms-settings:regionlanguage"))]);
            return acao(v);
        }
        let Alvo::Elem(id) = sobre else {
            let o = self.opcoes;
            let mut out = vec![Linha::Opcao(t("Configurações…").into(), Escolha::Ajustes), Linha::Sub(t("Timer").into(), self.do_timer()), self.dos_espacos()];
            if (o.coluna, o.linha, o.relogio_coluna, o.relogio_linha, o.juncao) != (0, 0, 2, 0, Juncao::Nenhuma) {
                v.push(Linha::Opcao(t("Voltar ao lugar normal").into(), AcaoDock::Opcoes(Opcoes { coluna: 0, linha: 0, relogio_coluna: 2, relogio_linha: 0, juncao: Juncao::Nenhuma, ..o })));
            }
            v.push(Linha::Traco);
            v.push(Linha::Opcao(t("Mostrar a área de trabalho").into(), AcaoDock::AreaDeTrabalho));
            v.push(Linha::Marca(t("Lixeira na dock").into(), self.itens.iter().any(|i| i.app.lixeira()), AcaoDock::AlternarLixeira));
            let downloads = self.itens.iter().any(|i| i.app.pasta().is_some_and(|p| p.ends_with("Downloads")));
            v.push(Linha::Marca(t("Downloads na dock").into(), downloads, AcaoDock::AlternarDownloads));
            v.push(Linha::Traco);
            if o.guardar_copiados {
                v.push(Linha::Opcao(t("Copiados").into(), AcaoDock::AbrirCopiados));
            }
            v.push(Linha::Opcao(t("Gerenciador de Tarefas").into(), AcaoDock::AbrirTarefas));
            v.push(Linha::Traco);
            out.extend(acao(v));
            if let Atualizacao::Ha(versao) = &self.atualizacao {
                out.push(Linha::Opcao(tf("Atualizar para a {}", &[versao]), Escolha::Acao(AcaoDock::Atualizar)));
            } else {
                out.push(Linha::Opcao(t("Procurar atualização").into(), Escolha::Procurar));
            }
            out.push(Linha::Opcao(t("Sobre a Doca").into(), Escolha::Sobre));
            out.push(Linha::Opcao(t("Sair da Doca").into(), Escolha::Acao(AcaoDock::Sair)));
            return out;
        };
        let Some(i) = self.itens.iter().find(|i| i.app.id == *id) else {
            let op = |nome: &str, a| Linha::Opcao(nome.into(), a);
            return acao(vec![
                op(t("Abrir Launchpad"), AcaoDock::AbrirLaunchpad),
                Linha::Traco,
                op(t("Configurações"), AcaoDock::AbrirConfiguracao("ms-settings:")),
                op(t("Aplicativos instalados"), AcaoDock::AbrirConfiguracao("ms-settings:appsfeatures")),
                op(t("Gerenciador de Tarefas"), AcaoDock::AbrirTarefas),
                Linha::Traco,
                op(t("Bloquear"), AcaoDock::Energia(Energia::Bloquear)),
                op(t("Suspender"), AcaoDock::Energia(Energia::Suspender)),
                op(t("Reiniciar…"), AcaoDock::Energia(Energia::Reiniciar)),
                op(t("Desligar…"), AcaoDock::Energia(Energia::Desligar)),
                Linha::Traco,
                op(t("Sair da Doca"), AcaoDock::Sair),
            ]);
        };
        if i.app.espaco() {
            return espacos::linhas(&i.app, true);
        }
        if i.app.grupo().is_some() {
            v.push(Linha::Opcao(t("Abrir todos").into(), AcaoDock::Clicou(id.clone())));
            v.push(Linha::Traco);
            v.extend(recentes.into_iter().map(|r| Linha::Opcao(r.nome, AcaoDock::Clicou(r.alvo))));
            v.push(Linha::Traco);
            v.push(Linha::Opcao(t("Tirar da dock").into(), AcaoDock::Desafixar(id.clone())));
            return acao(v);
        }
        let abrir = |r: Recente| Linha::Opcao(doca_tipos::nome_de_arquivo(&r.nome, 60), AcaoDock::AbrirRecente(id.clone(), r));
        if i.app.pasta().is_some() || i.app.lixeira() {
            v.extend(recentes.into_iter().map(abrir));
            if !v.is_empty() {
                v.push(Linha::Traco);
            }
            v.push(Linha::Opcao(t("Abrir").into(), AcaoDock::Clicou(id.clone())));
            if i.app.lixeira() {
                v.push(Linha::Opcao(t("Esvaziar Lixeira…").into(), AcaoDock::EsvaziarLixeira));
            }
            v.push(Linha::Opcao(t("Tirar da dock").into(), AcaoDock::Desafixar(id.clone())));
            return acao(v);
        }
        for j in &i.janelas {
            let t = self.titulos.iter().find(|t| t.0 == *j).map(|t| t.1.trim()).filter(|t| !t.is_empty());
            v.push(Linha::Opcao(t.unwrap_or(&i.app.nome).into(), AcaoDock::IrPara(*j)));
        }
        if !v.is_empty() {
            v.push(Linha::Traco);
        }
        if !recentes.is_empty() {
            v.push(Linha::Titulo(t("Recentes").into()));
            v.extend(recentes.into_iter().map(abrir));
            v.push(Linha::Traco);
        }
        // O nome é o programa que escolhe: igual ao nosso, um dos dois sobraria.
        if !tarefas.iter().any(|x| x.nome == t("Nova janela")) {
            v.push(Linha::Opcao(t("Nova janela").into(), AcaoDock::NovaJanela(id.clone())));
        }
        if !tarefas.is_empty() {
            v.extend(tarefas.into_iter().map(|t| Linha::Opcao(t.nome.clone(), AcaoDock::AbrirTarefa(t))));
            v.push(Linha::Traco);
        }
        v.push(if i.fixado { Linha::Opcao(t("Desafixar").into(), AcaoDock::Desafixar(id.clone())) } else { Linha::Opcao(t("Fixar").into(), AcaoDock::Fixar(id.clone())) });
        v.push(Linha::Traco);
        if i.app.exe.is_some() {
            v.push(Linha::Opcao(t("Executar como administrador").into(), AcaoDock::ComoAdministrador(id.clone())));
            v.push(Linha::Opcao(t("Mostrar na pasta").into(), AcaoDock::MostrarPasta(id.clone())));
        }
        if !i.app.do_windows() {
            v.push(Linha::Opcao(t("Desinstalar…").into(), AcaoDock::Desinstalar(id.clone())));
        }
        if !i.janelas.is_empty() {
            v.push(Linha::Traco);
            if let [j] = i.janelas[..] {
                v.push(Linha::Sub(t("Encaixar janela").into(), encaixes(j)));
                v.push(Linha::Opcao(t("Janela flutuante").into(), AcaoDock::Flutuar(j)));
            }
            let fechar = if i.janelas.len() > 1 { t("Fechar janelas") } else { t("Fechar janela") };
            v.push(Linha::Opcao(fechar.into(), AcaoDock::FecharJanelas(id.clone())));
            if !i.app.do_windows() {
                v.push(Linha::Opcao(t("Forçar fechamento…").into(), AcaoDock::ForcarFechar(id.clone())));
            }
        }
        acao(v)
    }
}

fn encaixes(j: Janela) -> Vec<Linha<AcaoDock>> {
    let op = |nome: &str, e| Linha::Opcao(nome.into(), AcaoDock::Encaixar(j, e));
    let mut v = vec![op(t("Metade esquerda"), Encaixe::Esquerda), op(t("Metade direita"), Encaixe::Direita), op(t("Maximizar"), Encaixe::Maximizada)];
    if monitores().len() > 1 {
        v.push(op(t("Outro monitor"), Encaixe::OutroMonitor));
    }
    v
}

/// O tamanho da miniatura que o Windows tem desta janela.
fn tamanho(vista: HWND, j: Janela) -> Option<(f32, f32)> {
    unsafe {
        let j = HWND(j as _);
        // De uma minimizada viria só a barra de título.
        if IsIconic(j).as_bool() {
            return None;
        }
        let id = DwmRegisterThumbnail(vista, j).ok()?;
        let t = DwmQueryThumbnailSourceSize(id);
        let _ = DwmUnregisterThumbnail(id);
        t.ok().filter(|t| t.cx > 0 && t.cy > 0).map(|t| (t.cx as f32, t.cy as f32))
    }
}

impl Interno {
    /// O ponto da janela que recebe o ponteiro, nas contas da cena.
    fn na_cena(&self, x: i32, y: i32) -> (f32, f32) {
        let a = self.amb.get();
        let (x, y) = lado::ponto_da_tela(a.lado, a.altura as f32, (x as f32, y as f32));
        (x, y - self.origem.get() as f32)
    }
    /// A volta: um ponto da cena, em pixels da tela.
    fn na_tela(&self, x: f32, y: f32) -> (i32, i32) {
        let a = self.amb.get();
        let p = lado::para_tela(a.lado, a.altura as f32, rect(x, y + self.origem.get() as f32, 0.0, 0.0));
        (a.tela.0 + p.x as i32, a.tela.1 + p.y as i32)
    }

    /// Onde encosta a borda direita e o fundo do que abre da barra do relógio, com `larga` pixels lógicos.
    fn canto(&self, larga: f32) -> (i32, i32, bool) {
        let e = self.est.borrow();
        let c = &e.cena;
        let r = if c.juncao == Juncao::Nenhuma { c.ret_status } else { c.ret_placa() };
        if !c.amb.em_pe() {
            let direita = c.amb.x + c.ret_status.right() as i32;
            let (pe, fim) = (self.na_tela(0.0, r.y).1, c.amb.tela.1 + c.amb.tela.3);
            let desce = c.amb.lado == Lado::Cima && fim - pe > (560.0 * c.amb.escala) as i32;
            return (direita, if desce { pe } else { self.acima(r.y) }, desce);
        }
        // Em pé, abre ao lado dela, com os fundos alinhados e longe do alto da tela.
        let k = c.amb.escala * 100.0 / f32::from(e.pintada);
        let vao = 10.0 * k;
        let (x, fundo) = self.na_tela(r.right(), r.y - vao);
        let x = if c.amb.lado == Lado::Esquerda { x + (larga * k) as i32 } else { x };
        let (_, y, _, h) = c.amb.tela;
        (x, (fundo + vao as i32).clamp((y + (640.0 * k) as i32).min(y + h), y + h), false)
    }
    /// Esta altura da cena, em pixels da tela.
    fn acima(&self, y: f32) -> i32 {
        let e = self.est.borrow();
        let c = &e.cena;
        if c.amb.lado != Lado::Embaixo {
            return c.amb.tela.1 + c.amb.tela.3;
        }
        let topo = c.amb.topo(e.folga, &c.m) + y as i32;
        // Com a barra lá em cima, o que abre sobre ela não caberia: vai para o canto de baixo.
        let cabe = topo - (c.amb.fundo - c.amb.altura) > (560.0 * c.amb.escala) as i32;
        if cabe {
            topo
        } else {
            c.amb.fundo
        }
    }

    /// O que as janelinhas daqui usam: a escala do monitor, não a da dock encolhida, e as cores de agora.
    fn para_janelinha(&self) -> (Ambiente, Palette) {
        let e = self.est.borrow();
        let mut amb = e.cena.amb;
        amb.escala *= 100.0 / f32::from(e.pintada);
        if amb.escala < 0.5 {
            amb.escala = 1.0;
        }
        (amb.deitado(), e.cena.cores_fortes())
    }

    fn prepara_ajustes(&self) {
        if self.ajustes.borrow().is_none() {
            *self.ajustes.borrow_mut() = Ajustes::novo(&self.gfx, self.acao.clone()).ok();
        }
    }
    /// `sobre`: já na parte que diz a versão e quem fez.
    fn abrir_ajustes(&self, sobre: bool) {
        self.prepara_ajustes();
        let ((amb, p), o, maximo) = (self.para_janelinha(), self.est.borrow().opcoes, self.est.borrow().maximo());
        if let Some(a) = self.ajustes.borrow().as_ref() {
            let topo = self.acima(self.est.borrow().cena.ret_placa().y);
            a.atualizacao(&self.est.borrow().atualizacao);
            let _ = a.abrir(amb, topo, p, o, maximo, sobre);
        }
        self.posiciona(false);
    }

    fn pedir_tempo(&self) {
        let (direita, y, desce) = self.canto(252.0);
        // Descendo da barra: a caixinha tem 90 de altura.
        let desce = if desce { (110.0 * self.para_janelinha().0.escala) as i32 } else { 0 };
        self.abrir_caixinha((direita, y + desce), None);
    }
    /// Para o timer ou, com o ícone de um espaço, para o nome dele.
    fn abrir_caixinha(&self, canto: (i32, i32), espaco: Option<App>) {
        let (amb, p) = self.para_janelinha();
        let mut slot = self.tempo.borrow_mut();
        if slot.is_none() {
            *slot = PedirTempo::novo(&self.gfx, self.acao.clone()).ok();
        }
        if let Some(pt) = slot.as_ref() {
            let _ = pt.abrir(amb, canto, p, espaco);
        }
        self.posiciona(false);
    }

    /// A cena de novo, com as medidas de agora, sem mexer no que o ponteiro está fazendo.
    fn refaz(&self) {
        let d = self;
        {
            let e = &mut *d.est.borrow_mut();
            // Se algo falhar, a cena antiga continua na tela.
            let nova = (|| -> Result<(Cena, u8)> {
                let mut amb = ambiente(d.tema.get(), e.opcoes.aparencia, e.opcoes.lado, d.monitor)?;
                let tamanho = e.tamanho_em(amb.largura, amb.escala);
                amb.escala *= f32::from(tamanho) / 100.0;
                amb.sobe = conta::linha(e.opcoes.linha, amb.cheio());
                let sobe_relogio = amb.sobe_do_relogio(&e.opcoes);
                let mut c = Cena::nova(&d.gfx, amb, e.cena.papel.clone())?;
                c.sobe_relogio = sobe_relogio;
                c.lugares(&e.opcoes)?;
                c.so_a_hora = e.cena.so_a_hora;
                c.status(Canto { s: &e.status, musica: e.musica.as_ref(), timer: e.timer.as_ref(), nivel: e.nivel, nova: e.ha_nova() }, None)?;
                c.itens(&[], &e.itens, false)?;
                if e.cena.compacta {
                    c.compacta(true, false)?;
                }
                for q in [ICONES, RELOGIO] {
                    if e.escondida[q] {
                        c.barra_fora(q)?;
                    }
                }
                if !e.visivel {
                    c.fora()?;
                }
                let filhos = d.raiz.Children()?;
                filhos.RemoveAll()?;
                filhos.InsertAtTop(&c.tela)?;
                Ok((c, tamanho))
            })();
            if let Ok((c, tamanho)) = nova {
                e.cena = c;
                e.pintada = tamanho;
            }
        }
        d.para(REPINTA);
        d.posiciona(false);
        d.regiao();
        d.confere_tamanho();
    }
    /// Com mais ícones pode caber menos: a cena estica na hora e é repintada logo depois.
    fn confere_tamanho(&self) {
        let falta = {
            let e = &mut *self.est.borrow_mut();
            let falta = e.puxada.is_none() && e.tamanho() != e.pintada;
            if falta {
                let _ = e.estica(e.cena.mov.panel());
            }
            falta
        };
        if falta {
            self.relogio(REPINTA, 500);
        }
    }

    fn para(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.entrada), id);
        }
    }

    fn mostra_vista(&self) {
        self.para(ESCONDER);
        unsafe {
            let _ = ShowWindow(self.vista, SW_SHOWNOACTIVATE);
        }
    }

    /// Abre o que este ponto chama.
    fn chama(&self, x: f32, y: f32) {
        let (quais, na_mao) = {
            let e = self.est.borrow();
            // Recolhida, os pontinhos servem para levá-la assim mesmo, sem abrir.
            (e.chamadas(x, y), matches!(e.alvo_em(x, y), Some(Alvo::Borda(_))))
        };
        if na_mao {
            return self.nao_abre();
        }
        for q in [ICONES, RELOGIO].into_iter().filter(|q| quais[*q]) {
            // A que saiu da tela volta na hora: não há pontinhos dela à vista para se ir buscar.
            let recolhida = {
                let e = self.est.borrow();
                e.fechada(q) && !e.escondida[q]
            };
            if !recolhida {
                self.abre(q);
            } else if !self.abrindo.replace(true) {
                self.relogio(ABRE, 300);
            }
        }
    }
    fn nao_abre(&self) {
        self.abrindo.set(false);
        self.para(ABRE);
    }
    /// Traz de volta a barra que se recolheu sozinha.
    fn abre(&self, qual: usize) {
        {
            let e = &mut *self.est.borrow_mut();
            if !e.visivel || !e.fechada(qual) {
                return;
            }
            if std::mem::take(&mut e.escondida[qual]) {
                let _ = e.cena.desliza_barra(qual, true);
            }
            let _ = e.encolhe(qual, false);
        }
        self.mostra_vista();
        self.regiao();
    }

    fn agenda_recolher(&self) {
        let e = self.est.borrow();
        if !e.visivel {
            return;
        }
        let falta = |f: &dyn Fn(usize) -> bool| [ICONES, RELOGIO].into_iter().any(|q| e.modo(q) != Recolher::Nunca && !e.fechada(q) && f(q));
        // Chamada pela borda da tela, a dock que foi levada para cima dá tempo de chegar até ela.
        if falta(&|q| e.modo(q) == Recolher::Esconder && e.cena.sobe(q) > 0) {
            self.relogio(RECOLHE, 2000);
        } else if falta(&|_| true) {
            self.relogio(RECOLHE, 600);
        }
    }

    fn recolhe(&self) {
        let _dpi = Dpi::novo();
        let mut falta = false;
        {
            let e = &mut *self.est.borrow_mut();
            if !e.visivel {
                return;
            }
            let ocupada = e.puxada.is_some() || e.no_menu || e.apertado.is_some() || e.arraste.is_some() || e.trazidos.is_some();
            let mut p = POINT::default();
            // Depois de um menu o ponteiro pode estar parado aqui sem ter avisado.
            let parado = unsafe { GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == self.entrada && ScreenToClient(self.entrada, &mut p).as_bool() };
            let sob = match (e.ouvindo_saida, parado) {
                (true, _) => e.chamadas(e.ponto.0, e.ponto.1),
                (_, true) => {
                    let (x, y) = self.na_cena(p.x, p.y);
                    e.chamadas(x, y)
                }
                _ => [false; 2],
            };
            // Cada uma tem a caixinha ou a prévia que nasce dela.
            let presa = [e.cena.previa.dona.is_some(), self.tempo.borrow().as_ref().is_some_and(PedirTempo::aberto) || self.pesos.borrow().as_ref().is_some_and(pesos::Cartao::aberto)];
            // Juntas, uma encolher tiraria a outra de baixo do ponteiro.
            let as_duas = e.cena.juncao != Juncao::Nenhuma && (0..2).any(|q| presa[q] || sob[q]);
            for q in [ICONES, RELOGIO] {
                if e.modo(q) == Recolher::Nunca || e.fechada(q) {
                    continue;
                }
                if ocupada || as_duas || presa[q] || sob[q] {
                    falta = true;
                } else if e.modo(q) == Recolher::Esconder {
                    e.escondida[q] = true;
                    let _ = e.cena.desliza_barra(q, false);
                } else {
                    let _ = e.encolhe(q, true);
                }
            }
        }
        self.regiao();
        if falta {
            self.relogio(RECOLHE, 600);
        }
        if self.est.borrow().escondida == [true; 2] {
            self.relogio(ESCONDER, 400);
        }
    }

    /// Abre, troca ou marca a hora da prévia conforme o que está sob o ponteiro.
    fn segue_previa(&self, mudou: bool) {
        let regiao = {
            let e = &mut *self.est.borrow_mut();
            let aberta = e.cena.previa.dona.clone();
            match e.sob.clone() {
                Some(Alvo::Miniatura(..) | Alvo::Cartao) => {
                    self.para(FECHA_PREVIA);
                    false
                }
                Some(Alvo::Elem(c)) if !e.dispensada && e.apertado.is_none() && e.itens.iter().any(|i| i.app.id == c && !i.janelas.is_empty()) => {
                    self.para(FECHA_PREVIA);
                    match aberta {
                        Some(a) if a == c => false,
                        Some(_) => {
                            let _ = e.mostra_previa(&c, self.vista);
                            true
                        }
                        // Cada movimento recomeça a espera: ela é por um ponteiro parado.
                        None => {
                            self.relogio(ABRE_PREVIA, 350);
                            false
                        }
                    }
                }
                Some(Alvo::Fundo | Alvo::Borda(_)) | None => {
                    self.para(ABRE_PREVIA);
                    if aberta.is_some() && mudou {
                        self.relogio(FECHA_PREVIA, 200);
                    }
                    false
                }
                _ => {
                    self.para(ABRE_PREVIA);
                    let _ = e.fecha_previa();
                    aberta.is_some()
                }
            }
        };
        if regiao {
            self.regiao();
        }
    }

    fn relogio(&self, id: usize, ms: u32) {
        unsafe {
            SetTimer(Some(self.entrada), id, ms, None);
        }
    }

    /// As duas janelas são o monitor inteiro e não saem do lugar: quem anda é o desenho dentro da que mostra,
    /// no ritmo da tela, e a região da que recebe o ponteiro, de uma vez.
    fn posiciona(&self, anima: bool) {
        let a = {
            let e = &mut *self.est.borrow_mut();
            let mut a = e.cena.amb;
            if e.puxada.is_none() {
                // Do tamanho para onde ela vai, ou ao ser repintada ela daria um salto.
                let vai = Ambiente { escala: a.escala * f32::from(e.tamanho()) / f32::from(e.pintada), ..a };
                let k = vai.escala / a.escala;
                let (abaixo, acima) = e.cena.empilha();
                let (abaixo, acima) = ((abaixo as f32 * k) as i32, (acima as f32 * k) as i32);
                a.sobe = abaixo + conta::linha(e.opcoes.linha, vai.cheio() - abaixo - acima);
                e.cena.amb.sobe = a.sobe;
                e.cena.sobe_relogio = vai.sobe_do_relogio(&e.opcoes);
            }
            let y = a.topo(e.folga, &e.cena.m);
            let mola = if anima { e.cena.mov.panel() } else { None };
            let topo = y - (a.fundo - a.altura);
            let c = &mut e.cena;
            let _ = c.no_topo(topo as f32, mola).and_then(|_| c.situa_relogio(mola));
            if e.puxada.is_none() {
                self.origem.set(topo);
            }
            self.amb.set(a);
            a
        };
        let _dpi = Dpi::novo();
        for w in [self.vista, self.entrada] {
            unsafe {
                let (x, y, larga, alta) = a.tela;
                let _ = SetWindowPos(w, Some(HWND_TOPMOST), x, y, larga, alta, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
    }

    /// Só o vidro recebe o ponteiro; o resto da janela nem existe para ele.
    fn regiao(&self) {
        let (partes, r) = {
            let e = self.est.borrow();
            let c = &e.cena;
            let m = c.m;
            let r = 2.0 * c.amb.canto(22.0, 70.0);
            // Onde o ponteiro na borda da tela chama cada barra.
            let faixa = |q: usize| {
                let (de, ate) = c.trecho();
                let trechos = match q {
                    _ if c.juncao != Juncao::Nenhuma => [(0.0, m.largura), (0.0, 0.0)],
                    RELOGIO => [(de, ate), (0.0, 0.0)],
                    _ if c.juntas => [(0.0, de), (ate, m.largura)],
                    _ => [(0.0, m.largura), (0.0, 0.0)],
                };
                trechos.into_iter().filter(|(de, ate)| de < ate).map(|(de, ate)| (rect(de, m.altura + c.amb.sobe as f32 - FAIXA, ate - de, FAIXA), 0.0))
            };
            let mut partes = vec![];
            for (q, mut ret) in [(ICONES, c.alvo()), (RELOGIO, c.ret_status)] {
                if e.escondida[q] {
                    partes.extend(faixa(q));
                    continue;
                }
                if e.modo(q) == Recolher::Esconder && c.sobe(q) == 0 {
                    // Sem isto a barra fugiria do ponteiro que a chamou, ainda encostado na borda.
                    ret.h = m.altura + c.amb.sobe as f32 - ret.y;
                    partes.extend(faixa(q));
                }
                partes.push((ret, r));
            }
            if c.juncao != Juncao::Nenhuma && !e.escondida[ICONES] {
                partes.push((c.ret_placa(), r));
            }
            if c.previa.dona.is_some() {
                // Até a ilha, para o ponteiro atravessar.
                let q = c.previa.ret;
                partes.push((rect(q.x, q.y, q.w, c.topo_ilha() - q.y), r));
            }
            (partes, r as i32)
        };
        unsafe {
            let tudo = CreateRectRgn(0, 0, 0, 0);
            let (origem, a) = (self.origem.get() as f32, self.amb.get());
            for (q, canto) in partes {
                let q = lado::para_tela(a.lado, a.altura as f32, q.offset(0.0, origem));
                let canto = if canto > 0.0 { r } else { 0 };
                let uma = CreateRoundRectRgn(q.x as i32, q.y as i32, q.right() as i32 + 1, q.bottom() as i32 + 1, canto, canto);
                CombineRgn(Some(tudo), Some(tudo), Some(uma), RGN_OR);
                let _ = DeleteObject(uma.into());
            }
            // Aceita, a região passa a ser do sistema.
            if SetWindowRgn(self.entrada, Some(tudo), false) == 0 {
                let _ = DeleteObject(tudo.into());
            }
        }
    }

    /// A ilha da direita mudou de conteúdo, e talvez de largura.
    fn canto_novo(&self) {
        {
            let e = &mut *self.est.borrow_mut();
            let _ = e.pinta_canto();
            // O que está sob o ponteiro parado pode ter andado.
            if matches!(e.sob, Some(Alvo::Parte(_))) {
                let _ = e.aponta(e.alvo_em(e.ponto.0, e.ponto.1), e.ponto.0);
            }
            let _ = e.rotula();
        }
        self.regiao();
    }

    /// Mostra ou esconde a janela da miniatura sob o ponteiro, com uma espera para quem só passa.
    fn segue_espia(&self) {
        let quer = self.a_espiar();
        if quer == self.espiada.get() {
            self.sumindo.set(false);
            self.para(ESPIA);
        } else if quer.is_some() && self.espiada.get().is_some() {
            self.espiar(quer);
        } else if quer.is_some() {
            self.relogio(ESPIA, 400);
        } else if !self.sumindo.replace(true) {
            // Ao clicar, a espera cobre o tempo de a janela de verdade chegar à frente.
            self.relogio(ESPIA, 150);
        }
    }
    fn a_espiar(&self) -> Option<Janela> {
        let e = self.est.borrow();
        match e.sob {
            Some(Alvo::Miniatura(j, _)) if e.cena.previa.tem(j) => Some(j),
            _ => None,
        }
    }
    fn espiar(&self, quem: Option<Janela>) {
        self.sumindo.set(false);
        self.para(ESPIA);
        let e = &mut *self.espia.borrow_mut();
        if quem.is_some() && e.is_none() {
            *e = Espia::nova(&self.gfx).ok();
        }
        let amb = self.est.borrow().cena.amb;
        let (x, y, w, h) = amb.tela;
        let monitor = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let mostrou = e.as_mut().is_some_and(|e| e.mostra(quem, monitor, self.vista));
        self.espiada.set(quem.filter(|_| mostrou));
    }

    fn depois_de_trocar(&self) {
        if self.est.borrow().cena.tem_saindo() {
            self.relogio(FAXINA, 550);
        }
        self.segue_espia();
        self.regiao();
        self.confere_tamanho();
    }

    /// Muda o tamanho ou o lugar na hora, conforme a mão; `false` se ninguém está puxando.
    fn puxa(&self, x: f32, y: f32) -> bool {
        let e = &mut *self.est.borrow_mut();
        let Some(p) = &e.puxada else { return false };
        if p.lado == PEGA || p.lado == PEGA_RELOGIO {
            // A origem fica parada até soltar, então as contas são todas na mesma régua.
            let (mut meio, sobe) = (p.lugar.0 + x - p.x, p.lugar.1 + (p.y - y) as i32);
            let c = &mut e.cena;
            if c.juncao == Juncao::Nenhuma {
                let _ = c.solta_as_duas();
            }
            if p.lado == PEGA_RELOGIO {
                if c.juncao != Juncao::Nenhuma {
                    // Um clique nos pontinhos não separa.
                    if (x - p.x).hypot(y - p.y) < 6.0 * c.amb.escala {
                        return true;
                    }
                    let _ = c.junta(Juncao::Nenhuma).and_then(|_| c.solta_as_duas());
                }
                c.onde_relogio = Onde::Solta(meio);
                c.sobe_relogio = sobe.clamp(0, c.amb.cheio_do_relogio());
                let _ = c.situa_relogio(None).and_then(|_| c.encosta());
                e.mostra_destino(PEGA_RELOGIO);
                return true;
            }
            if c.so_o_primeiro {
                if !c.compacta {
                    if (x - p.x).hypot(y - p.y) < 4.0 {
                        return true;
                    }
                    let _ = c.recolhe_na_mao(p.x);
                }
                meio = c.meio_na_mao(x);
            }
            c.onde = Onde::Solta(meio);
            let (abaixo, acima) = c.empilha();
            c.amb.sobe = sobe.clamp(abaixo, (c.amb.cheio() - acima).max(abaixo));
            let topo = c.amb.topo(e.folga, &c.m) - (c.amb.fundo - c.amb.altura);
            let _ = c.no_topo(topo as f32, None).and_then(|_| c.situa(None));
            if c.juncao == Juncao::Nenhuma {
                let _ = c.encosta();
            }
            e.mostra_destino(PEGA);
            return true;
        }
        // A ilha fica no meio: puxar uma ponta anda com as duas.
        let andou = if p.lado == 0 { p.y - y } else { (x - p.x) * f32::from(p.lado) * 2.0 };
        let novo = conta::puxado(p.antes.tamanho, andou, p.medida).min(e.maximo());
        if std::mem::replace(&mut e.opcoes.tamanho, novo) != novo {
            let _ = e.estica(e.cena.mov.feedback());
        }
        true
    }

    /// Leva a dock ao ponto e ao tamanho escolhidos, de onde a mão a deixou.
    fn assenta(&self) {
        let repinta = {
            let e = &mut *self.est.borrow_mut();
            let _ = e.cena.destino(None).and_then(|_| e.cena.lugares(&e.opcoes)).and_then(|_| e.ajeita_canto());
            let _ = e.estica(e.cena.mov.panel());
            e.pintada != e.tamanho()
        };
        if repinta {
            self.relogio(REPINTA, 500);
        }
        self.posiciona(true);
        self.regiao();
    }

    /// Esquece o ponteiro: nada sob ele, nada apertado, nada na mão.
    fn larga(&self) {
        self.levada.take();
        let desiste = {
            let e = &mut *self.est.borrow_mut();
            e.puxada.take().is_some_and(|p| std::mem::replace(&mut e.opcoes, p.antes) != p.antes || p.lado >= PEGA)
        };
        if desiste {
            self.assenta();
        }
        let (solta, espera) = {
            let e = &mut *self.est.borrow_mut();
            let apertado = e.apertado.take();
            if let Some((alvo, ..)) = &apertado {
                let _ = e.aperta(alvo, false);
            }
            if let Some(a) = e.arraste.take() {
                let _ = e.cena.assenta(&a.chave);
                // Interrompido não vale: volta à ordem de antes.
                e.espera.get_or_insert(a.antes);
            }
            let _ = e.fecha_previa();
            let _ = e.aponta(None, 0.0);
            (apertado.is_some(), e.espera.take())
        };
        if solta {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.para(ABRE_PREVIA);
        self.para(FECHA_PREVIA);
        self.nao_abre();
        self.segue_espia();
        self.regiao();
        if self.est.borrow().nivel {
            self.relogio(FECHA_NIVEL, 900);
        }
        if let Some(i) = espera {
            let _ = self.est.borrow_mut().troca(i, self.vista);
            self.depois_de_trocar();
        }
        self.agenda_recolher();
    }

    fn move_ponteiro(&self, x: f32, y: f32) {
        if self.puxa(x, y) || self.nivela(x) || self.leva(x, y) {
            return;
        }
        self.chama(x, y);
        let (mut regiao, mut mudou) = (false, false);
        {
            let e = &mut *self.est.borrow_mut();
            if e.no_menu {
                return;
            }
            e.ponto = (x, y);
            if !std::mem::replace(&mut e.ouvindo_saida, true) {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.entrada, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            if let Some((Alvo::Elem(c), (x0, _), WM_LBUTTONDOWN)) = &e.apertado {
                let longe = (x - x0).abs() > 6.0 * e.cena.amb.escala;
                if e.arraste.is_none() && longe && e.itens.iter().any(|i| i.app.id == *c) {
                    // O ícone pode ter crescido, mas o ponto sob o ponteiro é o mesmo em repouso.
                    e.arraste = e.cena.centro(c).map(|m| Arraste { chave: c.clone(), pega: x0 - m, antes: e.itens.clone() });
                    let c = c.clone();
                    e.cena.solto = Some(c.clone());
                    let _ = e.cena.ergue(&c, true);
                    let _ = e.cena.solta_lente();
                    let _ = e.rotula();
                }
            }
            if e.arraste.is_some() {
                let _ = e.arrasta(x);
            } else {
                let sob = e.alvo_em(x, y);
                mudou = e.sob != sob || sob.is_none();
                if e.nivel && mudou && !matches!(sob, Some(Alvo::Parte(_))) {
                    self.relogio(FECHA_NIVEL, 900);
                }
                regiao = e.aponta(sob, x).unwrap_or(true);
            }
        }
        if self.est.borrow().cena.tem_saindo() {
            self.relogio(FAXINA, 550);
        }
        if regiao {
            self.regiao();
        }
        self.segue_previa(mudou);
        self.segue_espia();
    }

    /// Arquivos de outro programa passam sobre a dock, em pixels da tela. Devolve se ela os quer ali.
    fn sobrevoa(&self, x: i32, y: i32) -> bool {
        let mut p = POINT { x, y };
        unsafe {
            let _dpi = Dpi::novo();
            let _ = ScreenToClient(self.entrada, &mut p);
        }
        let (x, y) = self.na_cena(p.x, p.y);
        self.chama(x, y);
        let (regiao, quer) = {
            let e = &mut *self.est.borrow_mut();
            e.ponto = (x, y);
            let sob = e.alvo_em(x, y);
            if e.sob != sob {
                self.para(TRAZ);
                if matches!(&sob, Some(Alvo::Elem(c)) if e.itens.iter().any(|i| i.app.id == *c && !i.janelas.is_empty())) {
                    self.relogio(TRAZ, 700);
                }
            }
            let mudou = e.aponta(sob, x).unwrap_or(true);
            (mudou, e.sob.as_ref().is_some_and(|a| e.ao_soltar(a).is_some()))
        };
        if regiao {
            self.regiao();
        }
        quer
    }
    fn chegam(&self, arquivos: Vec<PathBuf>) {
        self.larga();
        self.para(RECOLHE);
        let pastas = arquivos.iter().all(|a| a.is_dir());
        self.est.borrow_mut().trazidos = (!arquivos.is_empty()).then_some(Trazidos { arquivos, pastas });
    }
    fn vao_embora(&self) {
        self.para(TRAZ);
        self.est.borrow_mut().trazidos = None;
        self.larga();
    }
    fn recebe_arquivos(&self) {
        let acoes = {
            let e = self.est.borrow();
            match (&e.sob, &e.trazidos) {
                (Some(a), Some(t)) if e.ao_soltar(a).is_some() => match a {
                    Alvo::Elem(c) if c != cena::LANCADOR => vec![AcaoDock::Soltou(c.clone(), t.arquivos.clone())],
                    _ => t.arquivos.iter().cloned().map(AcaoDock::FixarPasta).collect(),
                },
                _ => vec![],
            }
        };
        self.vao_embora();
        acoes.into_iter().for_each(|a| (self.acao)(a));
    }

    fn aperta(&self, x: f32, y: f32, botao: u32) {
        {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.is_some() || e.no_menu {
                return;
            }
            let Some(alvo) = e.alvo_em(x, y) else { return };
            if botao == WM_LBUTTONDOWN {
                let _ = e.aperta(&alvo, true);
            }
            if let Alvo::Elem(_) = &alvo {
                e.dispensada = true;
                self.para(ABRE_PREVIA);
                let _ = e.fecha_previa();
            }
            if let (Alvo::Borda(lado), WM_LBUTTONDOWN) = (&alvo, botao) {
                e.opcoes.tamanho = e.tamanho();
                let _ = e.cena.solta_lente();
                let c = &e.cena;
                let medida = if *lado == 0 {
                    c.m.ilha
                } else if c.juncao == Juncao::Nenhuma {
                    c.alvo().w
                } else {
                    c.ret_placa().w
                };
                e.puxada =
                    Some(Puxada { lado: *lado, x, y, antes: e.opcoes, lugar: if *lado == PEGA_RELOGIO { (c.ret_status.cx(), c.relogio_visto()) } else { (c.centro_da_ilha, c.amb.sobe) }, medida });
            }
            e.apertado = Some((alvo, (x, y), botao));
        }
        self.nivela(x);
        unsafe {
            SetCapture(self.entrada);
        }
        self.regiao();
    }

    fn solta(self: &Rc<Self>, x: f32, y: f32, botao: u32) {
        let puxou = {
            let e = &mut *self.est.borrow_mut();
            if e.apertado.as_ref().is_none_or(|a| a.2 != botao) {
                return;
            }
            e.puxada.take().map(|p| {
                e.opcoes = e.soltaria(p.lado);
                (p.antes != e.opcoes, e.opcoes)
            })
        };
        if let Some((mudou, opcoes)) = puxou {
            // De uma borda para a outra a cena inteira vira.
            if self.amb.get().lado == opcoes.lado {
                self.assenta()
            } else {
                self.refaz()
            }
            self.larga();
            if mudou {
                (self.acao)(AcaoDock::Opcoes(opcoes));
            }
            return;
        }
        if self.levada.borrow().is_some() {
            return self.entrega(x, y);
        }
        let (alvo, valeu, ordem, espera) = {
            let e = &mut *self.est.borrow_mut();
            let Some((alvo, ..)) = e.apertado.take() else { return };
            let mut ordem = None;
            if let Some(a) = e.arraste.take() {
                let _ = e.cena.assenta(&a.chave);
                let nova = ordem_de(&e.itens);
                ordem = Some((ordem_de(&a.antes) != nova, nova));
            } else if botao == WM_LBUTTONDOWN {
                let _ = e.aperta(&alvo, false);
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
                    let _ = e.troca(novos, self.vista);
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
            (_, Alvo::Cartao) => return,
            (WM_RBUTTONDOWN, a @ Alvo::Miniatura(..)) => return self.menu(a, x),
            (WM_LBUTTONDOWN, Alvo::Miniatura(j, false)) => {
                self.larga();
                AcaoDock::IrPara(j)
            }
            (_, Alvo::Miniatura(j, _)) => AcaoDock::FecharJanela(j),
            (WM_RBUTTONDOWN, alvo) => return self.menu(alvo, x),
            (WM_LBUTTONDOWN, Alvo::Elem(c)) if c == cena::LANCADOR => AcaoDock::AbrirLaunchpad,
            (WM_LBUTTONDOWN, Alvo::Elem(c)) => AcaoDock::Clicou(c),
            (WM_MBUTTONDOWN, Alvo::Elem(c)) if c != cena::LANCADOR => AcaoDock::NovaJanela(c),
            (WM_MBUTTONDOWN, Alvo::Parte(Parte::Som)) => AcaoDock::AlternarMudo,
            (WM_LBUTTONDOWN, Alvo::Parte(p)) => match p {
                Parte::Pega | Parte::Nivel => return,
                Parte::Capa => AcaoDock::AbrirPainel,
                Parte::Tocar => AcaoDock::Musica(Controle::TocarPausar),
                Parte::Proxima => AcaoDock::Musica(Controle::Proxima),
                Parte::Mesa => AcaoDock::AreaDeTrabalho,
                Parte::Timer if self.est.borrow().timer.is_some_and(|t| t.acabou) => AcaoDock::Timer(PedidoTimer::Parar),
                Parte::Timer => AcaoDock::Timer(PedidoTimer::PausarContinuar),
                Parte::Nova => return self.abrir_ajustes(true),
                Parte::Uso => return self.alternar_pesos(),
                Parte::Microfone => match &self.est.borrow().status.microfone {
                    Some(m) => AcaoDock::CalarMicrofone(!m.mudo),
                    None => return,
                },
                Parte::Camera => AcaoDock::AbrirConfiguracao("ms-settings:privacy-webcam"),
                Parte::Teclado => match &self.est.borrow().status.teclado {
                    Some(t) => AcaoDock::UsarTeclado(t.todos[(t.atual + 1) % t.todos.len()].id),
                    None => return,
                },
                Parte::Rede => AcaoDock::AbrirRede,
                // O primeiro clique abre o volume ali mesmo; o seguinte tira e devolve o som.
                Parte::Som if !std::mem::replace(&mut self.est.borrow_mut().nivel, true) => return self.canto_novo(),
                Parte::Som => AcaoDock::AlternarMudo,
                Parte::Bateria => AcaoDock::AbrirPainel,
                Parte::Relogio => AcaoDock::AbrirAvisos,
            },
            _ => return,
        };
        (self.acao)(acao);
    }

    fn menu(&self, alvo: Alvo, x: f32) {
        let app = match &alvo {
            Alvo::Elem(id) => self.est.borrow().itens.iter().find(|i| i.app.id == *id).map(|i| i.app.clone()),
            _ => None,
        };
        let quem = self.do_app.borrow().clone();
        let do_app = app.zip(quem).map(|(a, f)| f(&a)).unwrap_or_default();
        let (linhas, x, y, escuro) = {
            let e = &mut *self.est.borrow_mut();
            let c = &e.cena;
            let (mx, my) = match &alvo {
                Alvo::Elem(id) => c.elems.iter().position(|e| e.chave == *id).map_or((x, 0.0), |i| c.topo(i)),
                Alvo::Miniatura(..) => (x, c.previa.ret.y - 8.0),
                Alvo::Parte(_) | Alvo::Fundo | Alvo::Borda(PEGA_RELOGIO) => (x, c.ret_status.y - 8.0),
                _ => (x, c.alvo().y - 8.0),
            };
            let (px, py) = self.na_tela(mx, my);
            let r = (e.linhas(&alvo, do_app), px, py, e.cena.amb.escuro);
            e.no_menu = true;
            let _ = e.rotula();
            r
        };
        let escolha = menu::abrir(self.entrada, linhas, (x, y), self.amb.get().lado, escuro);
        self.est.borrow_mut().no_menu = false;
        self.larga();
        match escolha {
            Some(Escolha::Acao(a)) => (self.acao)(a),
            Some(Escolha::OutroTempo) => self.pedir_tempo(),
            Some(Escolha::Renomear(a)) => self.pedir_nome(a, (x, y)),
            Some(Escolha::Ajustes) => self.abrir_ajustes(false),
            Some(Escolha::Sobre) => self.abrir_ajustes(true),
            Some(Escolha::Procurar) => {
                self.abrir_ajustes(true);
                (self.acao)(AcaoDock::ProcurarAtualizacao);
            }
            None => {}
        }
    }

    /// Leva o volume para onde a mão está; `false` se ela não está nele.
    fn nivela(&self, x: f32) -> bool {
        let nivel = {
            let e = &mut *self.est.borrow_mut();
            if !e.no_nivel() {
                return false;
            }
            let Some((_, a)) = e.cena.partes.iter().find(|p| p.0 == Parte::Nivel) else { return true };
            let k = e.cena.amb.escala;
            let nivel = pintura::nivel_em((x - e.cena.ret_status.x) / k, a.scale(1.0 / k), e.cena.amb.em_pe());
            if e.status.volume.is_some_and(|v| v.nivel == nivel && !v.mudo) {
                return true;
            }
            e.status.volume = Some(Volume { nivel, mudo: false });
            let _ = e.pinta_canto().and_then(|_| e.rotula());
            nivel
        };
        (self.acao)(AcaoDock::MudarVolume(nivel));
        true
    }

    fn roda(&self, x: f32, y: f32, passos: f32) {
        if self.roda_no_app(x, y, passos) {
            return;
        }
        let nivel = {
            let e = &mut *self.est.borrow_mut();
            let Some(v) = e.status.volume.filter(|_| matches!(e.alvo_em(x, y), Some(Alvo::Parte(Parte::Som | Parte::Nivel)))) else { return };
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
            ABRE_PREVIA => {
                mata(ABRE_PREVIA);
                {
                    let e = &mut *self.est.borrow_mut();
                    let Some(Alvo::Elem(c)) = e.sob.clone() else { return };
                    let _ = e.mostra_previa(&c, self.vista);
                }
                self.regiao();
            }
            FECHA_PREVIA => {
                mata(FECHA_PREVIA);
                if self.est.borrow().ouvindo_saida {
                    let _ = self.est.borrow_mut().fecha_previa();
                    self.regiao();
                } else {
                    self.larga();
                }
            }
            REPINTA => {
                mata(REPINTA);
                // Com a mão na dock ou o ponteiro nela, trocar o desenho agora se notaria.
                if self.est.borrow().puxada.is_some() || self.est.borrow().cena.sobre {
                    return self.relogio(REPINTA, 500);
                }
                self.refaz();
            }
            ESPIA => self.espiar(self.a_espiar()),
            ABRE => {
                self.nao_abre();
                let quais = {
                    let e = self.est.borrow();
                    // Com um botão apertado ou um menu aberto, o próximo movimento recomeça a espera.
                    if e.apertado.is_some() || e.no_menu {
                        return;
                    }
                    e.chamadas(e.ponto.0, e.ponto.1)
                };
                [ICONES, RELOGIO].into_iter().filter(|q| quais[*q]).for_each(|q| self.abre(q));
                {
                    let e = &mut *self.est.borrow_mut();
                    let (x, y) = e.ponto;
                    let _ = e.aponta(e.alvo_em(x, y), x);
                }
                self.regiao();
            }
            FECHA_NIVEL => {
                mata(FECHA_NIVEL);
                let fecha = {
                    let e = &mut *self.est.borrow_mut();
                    let fica = e.no_nivel() || e.ouvindo_saida && matches!(e.sob, Some(Alvo::Parte(_)));
                    !fica && std::mem::take(&mut e.nivel)
                };
                if fecha {
                    self.canto_novo();
                }
            }
            SOME_VOLUME => {
                mata(SOME_VOLUME);
                let e = &mut *self.est.borrow_mut();
                e.volume_app = None;
                let _ = e.rotula();
            }
            TRAZ => {
                mata(TRAZ);
                let janela = {
                    let e = self.est.borrow();
                    match (&e.sob, &e.trazidos) {
                        (Some(Alvo::Elem(c)), Some(_)) => e.itens.iter().find(|i| i.app.id == *c).and_then(|i| i.janelas.first().copied()),
                        _ => None,
                    }
                };
                if let Some(j) = janela {
                    (self.acao)(AcaoDock::IrPara(j));
                }
            }
            RECOLHE => {
                mata(RECOLHE);
                self.recolhe();
            }
            _ => {}
        }
    }
    /// O ponteiro saiu com um botão apertado, e agora o botão subiu lá fora.
    fn solta_fora(&self) {
        let fora = {
            let e = self.est.borrow();
            !e.ouvindo_saida && !e.no_menu && e.sob.is_some()
        };
        if fora {
            self.larga();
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
    let (fx, fy) = d.na_cena(x.into(), y.into());
    match m {
        WM_SETCURSOR => {
            let Some(Alvo::Borda(lado)) = d.est.try_borrow().ok().and_then(|e| e.sob.clone()) else { return DefWindowProcW(w, m, wp, lp) };
            let _ = LoadCursorW(
                None,
                match lado {
                    PEGA | PEGA_RELOGIO => IDC_SIZEALL,
                    0 if !d.amb.get().em_pe() => IDC_SIZENS,
                    0 => IDC_SIZEWE,
                    _ if d.amb.get().em_pe() => IDC_SIZENS,
                    _ => IDC_SIZEWE,
                },
            )
            .map(|c| SetCursor(Some(c)));
            return LRESULT(1);
        }
        WM_MOUSEMOVE => d.move_ponteiro(fx, fy),
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => d.aperta(fx, fy, m),
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            d.solta(fx, fy, m - 1);
            d.solta_fora();
        }
        WM_MOUSELEAVE => {
            let (fica, previa) = {
                let mut e = d.est.borrow_mut();
                e.ouvindo_saida = false;
                (e.no_menu || e.apertado.is_some() || e.trazidos.is_some(), e.cena.previa.dona.is_some())
            };
            // Com a prévia aberta, um deslize para fora ainda pode voltar.
            if previa && !fica {
                d.relogio(FECHA_PREVIA, 200);
            } else if !fica {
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
            let (x, y) = d.na_cena(p.x, p.y);
            d.roda(x, y, (wp.0 >> 16 & 0xffff) as i16 as f32 / WHEEL_DELTA as f32);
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
        ItemDock { app: doca_tipos::App { id: id.into(), nome: id.into(), exe: None }, fixado, janelas: vec![], ativo: false, icone: None, marca: Default::default() }
    }
    #[test]
    fn a_ordem_conta() {
        let v = vec![item("a", true), item("b", true), item("x", false)];
        assert_eq!(ordem_de(&v), ["a", "b"]);
        assert!(iguais(&v, &v.clone()) && !iguais(&v, &v[1..]));
    }
}
