//! A janela de configurações: cada mudança vale na hora, para ver a dock mudar ao lado.
use crate::cena::{tom, Ambiente};
use crate::Dpi;
use doca_tipos::{Cantos, Cor, Lado, Opcoes, Recolher, Tema, Vidro, TAMANHOS};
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
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::{Vector2, Vector3};

const LARGURA: f32 = 440.0;
const MARGEM: f32 = 36.0;
const M: f32 = 18.0;
const X: Rect = rect(LARGURA - 46.0, 12.0, 32.0, 32.0);
/// Onde começam as linhas de cada parte, e a altura delas.
const PARTES: [(&str, f32, f32); 2] = [("Aparência", 78.0, 40.0), ("Comportamento", 78.0 + DA_APARENCIA as f32 * 40.0 + 38.0, 35.0)];
const DA_APARENCIA: usize = 7;
const ALTURA: f32 = PARTES[1].1 + (LINHAS.len() - DA_APARENCIA) as f32 * PARTES[1].2 + 14.0;
const JA: Duration = Duration::ZERO;

enum Tipo {
    Escolha(&'static [&'static str]),
    Cores,
    /// O menor, o maior, o passo e o valor de agora, em por cento.
    Desliza(u8, u8, u8, fn(&Opcoes) -> u8),
    Liga,
}

/// Cada opção vira um número: a posição da escolha, o passo do deslizante, ou zero e um.
struct Linha {
    nome: &'static str,
    tipo: Tipo,
    ler: fn(&Opcoes) -> usize,
    por: fn(&mut Opcoes, usize),
}

const TEMAS: [Tema; 3] = [Tema::Automatico, Tema::Claro, Tema::Escuro];
const VIDROS: [Vidro; 3] = [Vidro::Transparente, Vidro::Normal, Vidro::Fosco];
const CANTOS: [Cantos; 3] = [Cantos::Retos, Cantos::Normais, Cantos::Redondos];
const CORES: [(Cor, &str); 8] = [
    (Cor::Nenhuma, "Nenhuma"),
    (Cor::Capa, "Capa da música"),
    (Cor::Azul, "Azul"),
    (Cor::Roxo, "Roxo"),
    (Cor::Rosa, "Rosa"),
    (Cor::Vermelho, "Vermelho"),
    (Cor::Laranja, "Laranja"),
    (Cor::Verde, "Verde"),
];
const RECOLHER: [Recolher; 3] = [Recolher::Nunca, Recolher::Um, Recolher::Esconder];
const LADOS: [Lado; 3] = [Lado::Embaixo, Lado::Esquerda, Lado::Direita];
const LUPA: u8 = 10;
const TAMANHO: u8 = 5;

fn lugar<T: PartialEq>(v: &[T], x: &T) -> usize {
    v.iter().position(|y| y == x).unwrap_or(0)
}

const LINHAS: [Linha; 15] = [
    Linha { nome: "Tema", tipo: Tipo::Escolha(&["Automático", "Claro", "Escuro"]), ler: |o| lugar(&TEMAS, &o.aparencia.tema), por: |o, i| o.aparencia.tema = TEMAS[i] },
    Linha { nome: "Vidro", tipo: Tipo::Escolha(&["Transparente", "Normal", "Fosco"]), ler: |o| lugar(&VIDROS, &o.aparencia.vidro), por: |o, i| o.aparencia.vidro = VIDROS[i] },
    Linha { nome: "Cor", tipo: Tipo::Cores, ler: |o| lugar(&CORES.map(|c| c.0), &o.aparencia.cor), por: |o, i| o.aparencia.cor = CORES[i].0 },
    Linha { nome: "Cantos", tipo: Tipo::Escolha(&["Retos", "Normais", "Redondos"]), ler: |o| lugar(&CANTOS, &o.aparencia.cantos), por: |o, i| o.aparencia.cantos = CANTOS[i] },
    Linha {
        nome: "Lupa",
        tipo: Tipo::Desliza(0, 90, LUPA, |o| o.aparencia.lupa),
        ler: |o| usize::from(o.aparencia.lupa / LUPA),
        por: |o, i| o.aparencia.lupa = i as u8 * LUPA,
    },
    Linha {
        nome: "Tamanho",
        tipo: Tipo::Desliza(*TAMANHOS.start(), *TAMANHOS.end(), TAMANHO, |o| o.tamanho),
        ler: |o| usize::from(o.tamanho.saturating_sub(*TAMANHOS.start()) / TAMANHO),
        por: |o, i| o.tamanho = TAMANHOS.start() + i as u8 * TAMANHO,
    },
    Linha { nome: "Posição", tipo: Tipo::Escolha(&["Embaixo", "À esquerda", "À direita"]), ler: |o| lugar(&LADOS, &o.lado), por: |o, i| o.lado = LADOS[i] },
    Linha { nome: "Barra dos ícones", tipo: Tipo::Escolha(&["À vista", "Um ícone", "Esconder"]), ler: |o| lugar(&RECOLHER, &o.icones), por: |o, i| o.icones = RECOLHER[i] },
    Linha { nome: "Barra do relógio", tipo: Tipo::Escolha(&["À vista", "Só a hora", "Esconder"]), ler: |o| lugar(&RECOLHER, &o.relogio), por: |o, i| o.relogio = RECOLHER[i] },
    Linha { nome: "No lugar da barra do Windows", tipo: Tipo::Liga, ler: |o| o.no_lugar_da_barra.into(), por: |o, i| o.no_lugar_da_barra = i > 0 },
    Linha { nome: "Janelas por baixo da dock", tipo: Tipo::Liga, ler: |o| o.janelas_por_baixo.into(), por: |o, i| o.janelas_por_baixo = i > 0 },
    Linha { nome: "Tecla Windows abre os aplicativos", tipo: Tipo::Liga, ler: |o| o.tecla_windows.into(), por: |o, i| o.tecla_windows = i > 0 },
    Linha { nome: "Alt+Tab da Doca", tipo: Tipo::Liga, ler: |o| o.alt_tab.into(), por: |o, i| o.alt_tab = i > 0 },
    Linha { nome: "Iniciar com o Windows", tipo: Tipo::Liga, ler: |o| o.iniciar_com_windows.into(), por: |o, i| o.iniciar_com_windows = i > 0 },
    Linha { nome: "Guardar o que copio", tipo: Tipo::Liga, ler: |o| o.guardar_copiados.into(), por: |o, i| o.guardar_copiados = i > 0 },
];

impl Linha {
    fn quantos(&self) -> usize {
        match self.tipo {
            Tipo::Escolha(v) => v.len(),
            Tipo::Cores => CORES.len(),
            Tipo::Desliza(de, ate, passo, _) => usize::from((ate - de) / passo) + 1,
            Tipo::Liga => 2,
        }
    }
}

fn area(i: usize) -> Rect {
    let (parte, i) = if i < DA_APARENCIA { (0, i) } else { (1, i - DA_APARENCIA) };
    let (_, y, h) = PARTES[parte];
    rect(M, y + i as f32 * h, LARGURA - 2.0 * M, h)
}
/// Onde se mexe na linha `i`.
fn controle(i: usize) -> Rect {
    let a = area(i);
    match LINHAS[i].tipo {
        Tipo::Liga => rect(a.right() - 40.0, a.cy() - 11.0, 40.0, 22.0),
        // À direita fica o valor.
        Tipo::Desliza(..) => rect(a.right() - 272.0, a.cy() - 15.0, 226.0, 30.0),
        _ => rect(a.right() - 272.0, a.cy() - 15.0, 272.0, 30.0),
    }
}

/// O que há sob o ponteiro.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Alvo {
    /// A linha e o valor que ela passaria a ter.
    Valor(usize, usize),
    Fechar,
}

/// O valor do deslizante `i` com o ponteiro em `x`, mesmo fora dele.
fn no_trilho(i: usize, x: f32) -> usize {
    let (c, n) = (controle(i), LINHAS[i].quantos() - 1);
    // O botão não passa das pontas.
    ((x - c.x - 9.0) / (c.w - 18.0) * n as f32).round().clamp(0.0, n as f32) as usize
}

fn em(o: &Opcoes, x: f32, y: f32) -> Option<Alvo> {
    if X.contains(x, y) {
        return Some(Alvo::Fechar);
    }
    let i = (0..LINHAS.len()).find(|&i| area(i).contains(x, y))?;
    let (l, c) = (&LINHAS[i], controle(i));
    let v = match l.tipo {
        Tipo::Liga => 1 - (l.ler)(o),
        _ if !c.contains(x, y) => return None,
        Tipo::Desliza(..) => no_trilho(i, x),
        _ => c.columns(l.quantos(), 0.0).iter().position(|r| r.contains(x, y))?,
    };
    Some(Alvo::Valor(i, v))
}

pub struct Ajustes {
    d: Rc<Interno>,
}

struct Interno {
    gfx: Rc<Gfx>,
    ao_mudar: Rc<dyn Fn(Opcoes)>,
    janela: HWND,
    raiz: ContainerVisual,
    _alvo: DesktopWindowTarget,
    aberto: Cell<bool>,
    antes: Cell<HWND>,
    /// Nunca emprestado enquanto se chama o Windows ou `ao_mudar`.
    est: RefCell<Estado>,
}

struct Estado {
    escala: f32,
    o: Opcoes,
    /// O que está vestido, para só refazer o vidro quando ele muda.
    amb: Option<Ambiente>,
    p: Palette,
    camada: Option<Layer>,
    _estilo: Option<GlassStyle>,
    _vidro: Option<Glass>,
    sob: Option<Alvo>,
    apertado: Option<Alvo>,
    /// A linha em que o teclado mexe.
    foco: Option<usize>,
}

impl Ajustes {
    pub fn novo(gfx: &Rc<Gfx>, ao_mudar: Rc<dyn Fn(Opcoes)>) -> Result<Ajustes> {
        let _dpi = Dpi::novo();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("DocaAjustes");
            let c = WNDCLASSW { lpfnWndProc: Some(recebe), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let janela = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, w!("Configurações da Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(janela, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(janela, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let monta = || -> Result<Ajustes> {
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, true)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let est = Estado { escala: 1.0, o: Opcoes::default(), amb: None, p: Palette::new(true, Color::WHITE, 0.7), camada: None, _estilo: None, _vidro: None, sob: None, apertado: None, foco: None };
                Ok(Ajustes { d: Rc::new(Interno { gfx: gfx.clone(), ao_mudar, janela, raiz, _alvo: alvo, aberto: Cell::new(false), antes: Cell::new(HWND::default()), est: RefCell::new(est) }) })
            };
            let a = monta().inspect_err(|_| {
                let _ = DestroyWindow(janela);
            })?;
            SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&a.d) as isize);
            Ok(a)
        }
    }

    pub fn aberto(&self) -> bool {
        self.d.aberto.get()
    }

    /// Abre no meio do monitor, acima de `topo`, o alto da dock em pixels físicos.
    pub fn abrir(&self, amb: Ambiente, topo: i32, p: Palette, o: Opcoes) -> Result<()> {
        let d = &self.d;
        let teto = amb.fundo - amb.altura;
        // Numa tela baixa ela encolhe inteira.
        let k = amb.escala.min((topo - teto) as f32 / (ALTURA + 24.0));
        {
            let e = &mut *d.est.borrow_mut();
            (e.escala, e.o, e.sob, e.apertado, e.foco) = (k, o, None, None, None);
            e.vestir(d, amb, p)?;
        }
        let _dpi = Dpi::novo();
        let (w, h) = d.tamanho(k);
        let x = amb.x + (amb.largura - w) / 2;
        let y = teto + (topo - teto - h) / 2;
        d.aberto.set(true);
        unsafe {
            d.antes.set(GetForegroundWindow());
            let _ = SetWindowPos(d.janela, Some(HWND_TOPMOST), x, y, w, h, SWP_NOOWNERZORDER);
            let _ = ShowWindow(d.janela, SW_SHOW);
            let _ = SetForegroundWindow(d.janela);
            let _ = SetFocus(Some(d.janela));
        }
        if d.aberto.get() {
            let mov = Motion { reduced: amb.calmo, ..Default::default() };
            d.raiz.SetCenterPoint(Vector3 { X: w as f32 / 2.0, Y: h as f32, Z: 0.0 })?;
            go(&d.raiz, h!("Offset.Y"), Some(16.0 * k), 0.0, mov.panel(), JA)?;
            scale(&d.raiz, Some(0.96), 1.0, mov.panel(), JA)?;
            fade(&d.raiz, Some(0.0), 1.0, mov.popover(), JA)?;
        }
        Ok(())
    }

    /// As opções que passaram a valer, venham daqui ou não.
    pub fn atualizar(&self, amb: Ambiente, p: Palette, o: Opcoes) {
        if !self.aberto() {
            return;
        }
        let e = &mut *self.d.est.borrow_mut();
        e.o = o;
        let igual = e.amb.is_some_and(|a| (a.jeito, a.escuro, a.transparente, a.destaque) == (amb.jeito, amb.escuro, amb.transparente, amb.destaque));
        let _ = if igual { e.pintar() } else { e.vestir(&self.d, amb, p) };
    }
}

impl Drop for Ajustes {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.janela);
        }
    }
}

impl Estado {
    /// O vidro e a pintura de novo, no lugar dos que estavam.
    fn vestir(&mut self, d: &Interno, amb: Ambiente, p: Palette) -> Result<()> {
        let k = self.escala;
        let (w, h) = d.tamanho(k);
        let fundo = if amb.transparente { Backdrop::Live } else { Backdrop::Solid };
        let estilo = GlassStyle::new(&d.gfx, fundo, k, if amb.escuro { 0.85 } else { 0.5 })?;
        let vidro = Glass::new(&d.gfx, (w as f32, h as f32))?;
        vidro.style(&estilo, &p)?;
        vidro.show()?;
        vidro.move_to(Shape { rect: rect(MARGEM, MARGEM, LARGURA, ALTURA).scale(k), radius: Ambiente { escala: k, ..amb }.canto(22.0, ALTURA) }, None)?;
        let camada = d.gfx.layer()?;
        camada.visual.SetOffset(Vector3 { X: (MARGEM * k).round(), Y: (MARGEM * k).round(), Z: 0.0 })?;
        vidro.content.Children()?.InsertAtTop(&camada.visual)?;
        d.raiz.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        let filhos = d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&vidro.root)?;
        (self.amb, self.p) = (Some(amb), p);
        (self.camada, self._estilo, self._vidro) = (Some(camada), Some(estilo), Some(vidro));
        self.pintar()
    }

    fn pintar(&self) -> Result<()> {
        let Some(camada) = &self.camada else { return Ok(()) };
        let p = &self.p;
        camada.paint(LARGURA, ALTURA, self.escala, |q| {
            q.text("Configurações", rect(M, 14.0, 300.0, 28.0), letra(17.0, 600, Align::Left, p.text));
            if self.sob == Some(Alvo::Fechar) {
                q.fill(X, 9.0, p.track);
            }
            q.icon('\u{E711}', X, 11.0, p.dim);
            for (nome, y, _) in PARTES {
                q.text(nome, rect(M, y - 26.0, 300.0, 20.0), letra(12.0, 600, Align::Left, p.dim));
            }
            (0..LINHAS.len()).for_each(|i| self.linha(q, i));
        })
    }

    fn linha(&self, q: &Painter, i: usize) {
        let (p, l, a, c) = (&self.p, &LINHAS[i], area(i), controle(i));
        let agora = (l.ler)(&self.o);
        let sob = match self.sob {
            Some(Alvo::Valor(j, v)) if j == i => Some(v),
            _ => None,
        };
        if self.foco == Some(i) {
            q.stroke(a.inset(-8.0, 2.0), 9.0, 1.5, p.accent);
        }
        q.text(l.nome, rect(a.x, a.y, c.x - a.x - 8.0, a.h), letra(13.0, 400, Align::Left, p.text));
        match l.tipo {
            Tipo::Escolha(nomes) => {
                q.fill(c, 9.0, p.well);
                for (v, (r, nome)) in c.columns(nomes.len(), 0.0).into_iter().zip(nomes).enumerate() {
                    let r = r.inset(2.5, 2.5);
                    if v == agora {
                        q.fill(r, 7.0, p.accent);
                    } else if sob == Some(v) {
                        q.fill(r, 7.0, p.track);
                    }
                    let (peso, cor) = if v == agora { (600, p.on_accent) } else { (400, p.text) };
                    q.text(nome, r, letra(12.0, peso, Align::Center, cor));
                }
            }
            Tipo::Cores => {
                let x = a.x + q.measure(l.nome, 13.0, 400) + 8.0;
                q.text(CORES[sob.unwrap_or(agora)].1, rect(x, a.y, c.x - x - 4.0, a.h), letra(11.0, 400, Align::Left, p.dim));
                for (v, r) in c.columns(CORES.len(), 0.0).into_iter().enumerate() {
                    let (x, y) = r.center_point();
                    match (tom(CORES[v].0), CORES[v].0) {
                        (Some(cor), _) => q.circle(x, y, 9.5, cor),
                        (None, qual) => {
                            q.circle(x, y, 9.5, p.track);
                            q.icon(if qual == Cor::Capa { '\u{EC4F}' } else { '\u{E711}' }, r.center(20.0, 20.0), if qual == Cor::Capa { 11.0 } else { 8.0 }, p.text);
                        }
                    }
                    if v == agora || sob == Some(v) {
                        q.stroke(r.center(27.0, 27.0), 13.5, 2.0, if v == agora { p.text } else { p.faint });
                    }
                }
            }
            Tipo::Desliza(de, ate, _, valor) => {
                let v = valor(&self.o);
                let trilho = rect(c.x, c.cy() - 2.5, c.w, 5.0);
                let x = c.x + 9.0 + (c.w - 18.0) * (f32::from(v.clamp(de, ate) - de) / f32::from(ate - de));
                q.fill(trilho, 2.5, p.text.alpha(if p.dark { 0.17 } else { 0.13 }));
                q.fill(rect(c.x, trilho.y, x - c.x, trilho.h), 2.5, p.accent);
                q.circle(x, c.cy(), 9.0, Color::BLACK.alpha(if p.dark { 0.30 } else { 0.22 }));
                q.circle(x, c.cy(), 8.0, Color::WHITE);
                q.text(&format!("{v}%"), rect(c.right(), c.y, a.right() - c.right(), c.h), letra(12.0, 400, Align::Right, p.dim));
            }
            Tipo::Liga => {
                let ligado = agora == 1;
                q.fill(c, 11.0, if ligado { p.accent } else { p.text.alpha(0.20) });
                if sob.is_some() {
                    q.fill(c, 11.0, p.glow);
                }
                q.circle(if ligado { c.right() - 11.0 } else { c.x + 11.0 }, c.cy(), 8.0, if ligado { p.on_accent } else { Color::WHITE });
            }
        }
    }

    /// As opções com a linha `i` neste valor, se isso muda algo.
    fn por(&mut self, i: usize, v: usize) -> Option<Opcoes> {
        let l = &LINHAS[i];
        if (l.ler)(&self.o) == v {
            return None;
        }
        (l.por)(&mut self.o, v);
        let _ = self.pintar();
        Some(self.o)
    }
}

fn letra(size: f32, weight: u16, align: Align, color: Color) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Interno {
    /// Da janela, com o lugar da sombra.
    fn tamanho(&self, k: f32) -> (i32, i32) {
        (((LARGURA + 2.0 * MARGEM) * k).round() as i32, ((ALTURA + 2.0 * MARGEM) * k).round() as i32)
    }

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
    }

    fn mudar(&self, i: usize, v: usize) {
        let nova = self.est.borrow_mut().por(i, v);
        if let Some(o) = nova {
            (self.ao_mudar)(o);
        }
    }

    fn mover(&self, x: f32, y: f32) {
        let arrasta = {
            let e = &mut *self.est.borrow_mut();
            match e.apertado {
                Some(Alvo::Valor(i, _)) if matches!(LINHAS[i].tipo, Tipo::Desliza(..)) => Some(i),
                _ => {
                    let sob = em(&e.o, x, y);
                    if std::mem::replace(&mut e.sob, sob) != sob {
                        let _ = e.pintar();
                    }
                    None
                }
            }
        };
        if let Some(i) = arrasta {
            return self.mudar(i, no_trilho(i, x));
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.janela, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn descer(&self, x: f32, y: f32) {
        if !rect(0.0, 0.0, LARGURA, ALTURA).contains(x, y) {
            return self.fechar();
        }
        let alvo = {
            let e = &mut *self.est.borrow_mut();
            e.apertado = em(&e.o, x, y);
            e.foco = None;
            let _ = e.pintar();
            e.apertado
        };
        unsafe { SetCapture(self.janela) };
        if let Some(Alvo::Valor(i, v)) = alvo {
            if matches!(LINHAS[i].tipo, Tipo::Desliza(..)) {
                self.mudar(i, v);
            }
        }
    }
    fn subir(&self, x: f32, y: f32) {
        let (era, alvo) = {
            let e = &mut *self.est.borrow_mut();
            (e.apertado.take(), em(&e.o, x, y))
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        match era {
            Some(Alvo::Valor(i, v)) if era == alvo => self.mudar(i, v),
            Some(Alvo::Fechar) if era == alvo => return self.fechar(),
            _ => {}
        }
        // Depois de mudar, sob o ponteiro há outro valor.
        self.mover(x, y);
    }

    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        let volta = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let n = LINHAS.len();
        let (foco, o) = {
            let e = self.est.borrow();
            (e.foco, e.o)
        };
        match vk {
            VK_ESCAPE => self.fechar(),
            VK_TAB | VK_UP | VK_DOWN => {
                let sobe = vk == VK_UP || vk == VK_TAB && volta;
                let e = &mut *self.est.borrow_mut();
                e.foco = Some(match foco {
                    None => if sobe { n - 1 } else { 0 },
                    Some(f) => (f + if sobe { n - 1 } else { 1 }) % n,
                });
                let _ = e.pintar();
            }
            VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN => {
                let Some(i) = foco else { return true };
                let (v, q) = ((LINHAS[i].ler)(&o), LINHAS[i].quantos());
                self.mudar(i, match vk {
                    VK_LEFT => v.saturating_sub(1),
                    VK_RIGHT => (v + 1).min(q - 1),
                    _ if matches!(LINHAS[i].tipo, Tipo::Desliza(..)) => v,
                    _ => (v + 1) % q,
                });
            }
            _ => return false,
        }
        true
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let ponto = || {
            let k = self.est.borrow().escala;
            (lp.0 as i16 as f32 / k - MARGEM, (lp.0 >> 16) as i16 as f32 / k - MARGEM)
        };
        match m {
            WM_CLOSE => self.fechar(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.antes.take();
                self.fechar();
            }
            _ if !self.aberto.get() => return None,
            WM_KEYDOWN => return self.tecla(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_MOUSEMOVE => {
                let (x, y) = ponto();
                self.mover(x, y);
            }
            WM_MOUSELEAVE => {
                let e = &mut *self.est.borrow_mut();
                if e.sob.take().is_some() {
                    let _ = e.pintar();
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                self.descer(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = ponto();
                self.subir(x, y);
            }
            WM_CAPTURECHANGED => self.est.borrow_mut().apertado = None,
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_valor_vai_e_volta() {
        for l in &LINHAS {
            for v in 0..l.quantos() {
                let mut o = Opcoes::default();
                (l.por)(&mut o, v);
                assert_eq!((l.ler)(&o), v, "{}", l.nome);
            }
        }
    }

    #[test]
    fn linhas_sem_se_encostar_e_cada_uma_no_seu_ponto() {
        let o = Opcoes::default();
        for i in 0..LINHAS.len() {
            let (a, c) = (area(i), controle(i));
            assert!(a.bottom() <= ALTURA && c.y >= a.y && c.bottom() <= a.bottom() && c.right() <= a.right(), "{i}");
            assert!(i == 0 || a.y >= area(i - 1).bottom(), "{i}");
            assert!(matches!(em(&o, c.x + 3.0, c.cy()), Some(Alvo::Valor(j, _)) if j == i), "{i}");
        }
        assert_eq!((no_trilho(4, -50.0), no_trilho(4, 999.0)), (0, 9));
        let meio = controle(5).cx();
        assert_eq!(em(&o, meio, controle(5).cy()), Some(Alvo::Valor(5, 8)), "100% fica no meio");
        assert_eq!(em(&o, X.cx(), X.cy()), Some(Alvo::Fechar));
        assert_eq!(em(&o, area(0).x, area(0).cy()), None);
    }
}
