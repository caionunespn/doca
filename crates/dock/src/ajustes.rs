//! A janela de configurações: cada mudança vale na hora, para ver a dock mudar ao lado.
use crate::cena::{tom, Ambiente};
use crate::conta;
use crate::trocador::acha;
use crate::Dpi;
use doca_tipos::{Cantos, Cor, Edicao, Juncao, Lado, Opcoes, Recolher, Tema, Vidro, TAMANHOS};
use smooth_compose::glass::{fade, go, scale};
use smooth_compose::parts::Caret;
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

const LARGURA: f32 = 640.0;
const ALTURA: f32 = 408.0;
const MARGEM: f32 = 36.0;
const M: f32 = 18.0;
/// A coluna dos grupos.
const LATERAL: f32 = 176.0;
const X: Rect = rect(LARGURA - 46.0, 14.0, 32.0, 32.0);
const BUSCA: Rect = rect(LATERAL + M, 14.0, LARGURA - LATERAL - 2.0 * M - 40.0, 34.0);
/// Onde fica o texto da busca.
const CAMPO: Rect = rect(BUSCA.x + 32.0, BUSCA.y, BUSCA.w - 42.0, BUSCA.h);
const TOPO: f32 = 62.0;
const LINHA: f32 = 46.0;
/// Quantas linhas aparecem de uma vez.
const CABEM: usize = ((ALTURA - TOPO - 14.0) / LINHA) as usize;
/// Letras na busca.
const MAXIMO: usize = 40;
const JA: Duration = Duration::ZERO;

enum Tipo {
    /// Um nome vazio é um ponto no meio do caminho.
    Escolha(&'static [&'static str]),
    Cores,
    /// O menor, o maior, o passo e o valor de agora, em por cento.
    Desliza(u8, u8, u8, fn(&Opcoes) -> u8),
    Liga,
}

/// Cada opção vira um número: a posição da escolha, o passo do deslizante, ou zero e um.
struct Linha {
    nome: &'static str,
    /// Outras palavras pelas quais a busca a acha.
    palavras: &'static str,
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
const LUPA: u8 = 10;
const TAMANHO: u8 = 5;

fn lugar<T: PartialEq>(v: &[T], x: &T) -> usize {
    v.iter().position(|y| y == x).unwrap_or(0)
}

/// Onde a barra está na horizontal da tela, de 0 na esquerda a 4 na direita.
fn na_horizontal(o: &Opcoes, relogio: bool) -> usize {
    let linha = if relogio { o.relogio_linha } else { o.linha }.min(4);
    match o.lado {
        Lado::Embaixo => (coluna(o, relogio) + 2) as usize,
        Lado::Esquerda => linha.into(),
        Lado::Direita => (4 - linha).into(),
    }
}
fn por_na_horizontal(o: &mut Opcoes, relogio: bool, v: usize) {
    let v = v.min(4) as u8;
    if o.lado == Lado::Embaixo {
        return por_coluna(o, relogio, v as i8 - 2);
    }
    if relogio {
        (o.relogio_linha, o.juncao) = (if o.lado == Lado::Esquerda { v } else { 4 - v }, Juncao::Nenhuma);
        return;
    }
    // Passando do meio, a dock vira para o outro lado; a do relógio fica onde está.
    let lado = match v {
        0 | 1 => Lado::Esquerda,
        2 => o.lado,
        _ => Lado::Direita,
    };
    if lado != o.lado {
        (o.lado, o.relogio_linha) = (lado, 4 - o.relogio_linha.min(4));
    }
    o.linha = if lado == Lado::Esquerda { v } else { 4 - v };
}
/// O mesmo na vertical, de 0 no alto a 4 embaixo.
fn na_vertical(o: &Opcoes, relogio: bool) -> usize {
    let linha = if relogio { o.relogio_linha } else { o.linha }.min(4);
    if o.lado == Lado::Embaixo { (4 - linha).into() } else { (coluna(o, relogio) + 2) as usize }
}
fn por_na_vertical(o: &mut Opcoes, relogio: bool, v: usize) {
    let v = v.min(4) as u8;
    match (o.lado, relogio) {
        (Lado::Embaixo, false) => o.linha = 4 - v,
        (Lado::Embaixo, true) => (o.relogio_linha, o.juncao) = (4 - v, Juncao::Nenhuma),
        _ => por_coluna(o, relogio, v as i8 - 2),
    }
}
/// O ponto ao longo da borda, como a dock o usa de verdade.
fn coluna(o: &Opcoes, relogio: bool) -> i8 {
    let c = if relogio { conta::coluna_do_relogio(o.relogio_coluna, o.juncao == Juncao::Nenhuma && o.linha == o.relogio_linha) } else { o.coluna };
    c.clamp(-2, 2)
}
fn por_coluna(o: &mut Opcoes, relogio: bool, c: i8) {
    if relogio {
        (o.relogio_coluna, o.juncao) = (c, Juncao::Nenhuma);
    } else {
        o.coluna = c;
    }
}

/// De que lado dos ícones se vê o relógio, na ordem Não, Acima, Abaixo, Esquerda e Direita.
const JUNCOES: [Juncao; 5] = [Juncao::Nenhuma, Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita];
fn juncao_na_tela(lado: Lado, j: Juncao) -> usize {
    let vista = match (lado, j) {
        (Lado::Embaixo, j) | (_, j @ Juncao::Nenhuma) => j,
        (_, Juncao::Esquerda) => Juncao::Acima,
        (_, Juncao::Direita) => Juncao::Abaixo,
        (Lado::Esquerda, Juncao::Acima) | (Lado::Direita, Juncao::Abaixo) => Juncao::Direita,
        _ => Juncao::Esquerda,
    };
    lugar(&JUNCOES, &vista)
}

const NA_HORIZONTAL: Tipo = Tipo::Escolha(&["Esq.", "", "Meio", "", "Dir."]);
const NA_VERTICAL: Tipo = Tipo::Escolha(&["Alto", "", "Meio", "", "Baixo"]);

/// O nome, o ícone e as linhas de cada grupo.
const GRUPOS: [(&str, char, &[Linha]); 4] = [
    ("Aparência", '\u{E790}', &[
        Linha { nome: "Tema", palavras: "modo noturno", tipo: Tipo::Escolha(&["Automático", "Claro", "Escuro"]), ler: |o| lugar(&TEMAS, &o.aparencia.tema), por: |o, i| o.aparencia.tema = TEMAS[i] },
        Linha { nome: "Vidro", palavras: "transparência opacidade", tipo: Tipo::Escolha(&["Transparente", "Normal", "Fosco"]), ler: |o| lugar(&VIDROS, &o.aparencia.vidro), por: |o, i| o.aparencia.vidro = VIDROS[i] },
        Linha { nome: "Cor", palavras: "tinta capa da música azul roxo rosa vermelho laranja verde", tipo: Tipo::Cores, ler: |o| lugar(&CORES.map(|c| c.0), &o.aparencia.cor), por: |o, i| o.aparencia.cor = CORES[i].0 },
        Linha { nome: "Cantos", palavras: "bordas arredondadas", tipo: Tipo::Escolha(&["Retos", "Normais", "Redondos"]), ler: |o| lugar(&CANTOS, &o.aparencia.cantos), por: |o, i| o.aparencia.cantos = CANTOS[i] },
        Linha {
            nome: "Tamanho",
            palavras: "escala maior menor",
            tipo: Tipo::Desliza(*TAMANHOS.start(), *TAMANHOS.end(), TAMANHO, |o| o.tamanho),
            ler: |o| usize::from(o.tamanho.saturating_sub(*TAMANHOS.start()) / TAMANHO),
            por: |o, i| o.tamanho = TAMANHOS.start() + i as u8 * TAMANHO,
        },
        Linha {
            nome: "Lupa",
            palavras: "zoom aumentar ícone ampliar",
            tipo: Tipo::Desliza(0, 90, LUPA, |o| o.aparencia.lupa),
            ler: |o| usize::from(o.aparencia.lupa / LUPA),
            por: |o, i| o.aparencia.lupa = i as u8 * LUPA,
        },
    ]),
    ("Posição", '\u{E7C2}', &[
        Linha {
            nome: "Orientação",
            palavras: "deitada em pé lado posição",
            tipo: Tipo::Escolha(&["Horizontal", "Vertical"]),
            ler: |o| usize::from(o.lado != Lado::Embaixo),
            por: |o, i| o.orientar(if i == 0 { Lado::Embaixo } else { Lado::Esquerda }),
        },
        Linha { nome: "Ícones na horizontal", palavras: "lugar esquerda direita centro", tipo: NA_HORIZONTAL, ler: |o| na_horizontal(o, false), por: |o, i| por_na_horizontal(o, false, i) },
        Linha { nome: "Ícones na vertical", palavras: "lugar altura topo embaixo centro", tipo: NA_VERTICAL, ler: |o| na_vertical(o, false), por: |o, i| por_na_vertical(o, false, i) },
        Linha { nome: "Relógio na horizontal", palavras: "lugar esquerda direita centro", tipo: NA_HORIZONTAL, ler: |o| na_horizontal(o, true), por: |o, i| por_na_horizontal(o, true, i) },
        Linha { nome: "Relógio na vertical", palavras: "lugar altura topo embaixo centro", tipo: NA_VERTICAL, ler: |o| na_vertical(o, true), por: |o, i| por_na_vertical(o, true, i) },
        Linha {
            nome: "Juntar o relógio",
            palavras: "acoplar grudar unir separar barras",
            tipo: Tipo::Escolha(&["Não", "Acima", "Abaixo", "Esq.", "Dir."]),
            ler: |o| juncao_na_tela(o.lado, o.juncao),
            por: |o, i| o.juncao = JUNCOES.into_iter().find(|j| juncao_na_tela(o.lado, *j) == i).unwrap_or(Juncao::Nenhuma),
        },
    ]),
    ("Comportamento", '\u{E7C4}', &[
        Linha { nome: "Barra dos ícones", palavras: "recolher esconder sozinha ocultar", tipo: Tipo::Escolha(&["À vista", "Um ícone", "Esconder"]), ler: |o| lugar(&RECOLHER, &o.icones), por: |o, i| o.icones = RECOLHER[i] },
        Linha { nome: "Barra do relógio", palavras: "recolher esconder sozinha ocultar", tipo: Tipo::Escolha(&["À vista", "Só a hora", "Esconder"]), ler: |o| lugar(&RECOLHER, &o.relogio), por: |o, i| o.relogio = RECOLHER[i] },
        Linha { nome: "No lugar da barra do Windows", palavras: "tarefas substituir", tipo: Tipo::Liga, ler: |o| o.no_lugar_da_barra.into(), por: |o, i| o.no_lugar_da_barra = i > 0 },
        Linha { nome: "Janelas por baixo da dock", palavras: "maximizar reservar espaço", tipo: Tipo::Liga, ler: |o| o.janelas_por_baixo.into(), por: |o, i| o.janelas_por_baixo = i > 0 },
    ]),
    ("Atalhos e sistema", '\u{E765}', &[
        Linha { nome: "Tecla Windows abre os aplicativos", palavras: "atalho launchpad iniciar teclado", tipo: Tipo::Liga, ler: |o| o.tecla_windows.into(), por: |o, i| o.tecla_windows = i > 0 },
        Linha { nome: "Alt+Tab da Doca", palavras: "atalho trocar janelas teclado", tipo: Tipo::Liga, ler: |o| o.alt_tab.into(), por: |o, i| o.alt_tab = i > 0 },
        Linha { nome: "Iniciar com o Windows", palavras: "ligar abrir junto", tipo: Tipo::Liga, ler: |o| o.iniciar_com_windows.into(), por: |o, i| o.iniciar_com_windows = i > 0 },
        Linha { nome: "Guardar o que copio", palavras: "copiados área de transferência histórico", tipo: Tipo::Liga, ler: |o| o.guardar_copiados.into(), por: |o, i| o.guardar_copiados = i > 0 },
    ]),
];

/// Uma linha: o grupo e o lugar nele.
type Qual = (usize, usize);

fn linha(q: Qual) -> &'static Linha {
    &GRUPOS[q.0].2[q.1]
}
/// As de um grupo ou, com algo na busca, as de todos que o têm no nome, nas opções ou nas outras palavras.
fn vistas(grupo: usize, busca: &str) -> Vec<Qual> {
    let todas = GRUPOS.iter().enumerate().flat_map(|(g, (_, _, l))| (0..l.len()).map(move |i| (g, i)));
    if busca.trim().is_empty() {
        return todas.filter(|q| q.0 == grupo).collect();
    }
    let texto = |q: Qual| {
        let l = linha(q);
        let opcoes = if let Tipo::Escolha(v) = l.tipo { v.join(" ") } else { String::new() };
        format!("{} {} {} {opcoes}", GRUPOS[q.0].0, l.nome, l.palavras)
    };
    todas.filter(|q| acha(&texto(*q), busca)).collect()
}

impl Linha {
    fn quantos(&self) -> usize {
        match self.tipo {
            Tipo::Escolha(v) => v.len(),
            Tipo::Cores => CORES.len(),
            Tipo::Desliza(de, ate, passo, _) => usize::from((ate - de) / passo) + 1,
            Tipo::Liga => 2,
        }
    }
    /// Onde se mexe nela, na linha em `a`.
    fn controle(&self, a: Rect) -> Rect {
        match self.tipo {
            Tipo::Liga => rect(a.right() - 40.0, a.cy() - 11.0, 40.0, 22.0),
            // À direita fica o valor.
            Tipo::Desliza(..) => rect(a.right() - 272.0, a.cy() - 15.0, 226.0, 30.0),
            _ => rect(a.right() - 272.0, a.cy() - 15.0, 272.0, 30.0),
        }
    }
    /// O valor do deslizante com o ponteiro em `x`, mesmo fora dele.
    fn no_trilho(&self, x: f32) -> usize {
        let (c, n) = (self.controle(area(0)), self.quantos() - 1);
        // O botão não passa das pontas.
        ((x - c.x - 9.0) / (c.w - 18.0) * n as f32).round().clamp(0.0, n as f32) as usize
    }
}

/// A linha que aparece na posição `i`.
fn area(i: usize) -> Rect {
    rect(LATERAL + M, TOPO + i as f32 * LINHA, LARGURA - LATERAL - 2.0 * M, LINHA)
}
fn area_do_grupo(i: usize) -> Rect {
    rect(10.0, TOPO + i as f32 * 40.0, LATERAL - 20.0, 36.0)
}

/// O que há sob o ponteiro.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Alvo {
    /// A linha e o valor que ela passaria a ter.
    Valor(Qual, usize),
    Grupo(usize),
    Busca,
    Fechar,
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
    grupo: usize,
    busca: Edicao,
    /// Quanto do começo da busca ficou para fora do campo.
    sobra: Cell<f32>,
    cursor: Option<Caret>,
    /// Quantas linhas já passaram para cima.
    rol: usize,
    /// A linha em que o teclado mexe; sem nenhuma, ele escreve na busca.
    foco: Option<Qual>,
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
                let est = Estado { escala: 1.0, o: Opcoes::default(), amb: None, p: Palette::new(true, Color::WHITE, 0.7), camada: None, _estilo: None, _vidro: None, sob: None, apertado: None, grupo: 0, busca: Edicao::default(), sobra: Cell::new(0.0), cursor: None, rol: 0, foco: None };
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
            (e.escala, e.o, e.sob, e.apertado, e.foco, e.rol) = (k, o, None, None, None, 0);
            e.busca = Edicao::default();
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
        let cursor = Caret::new(&d.gfx, p.text)?;
        camada.visual.Children()?.InsertAtTop(&cursor.visual)?;
        vidro.content.Children()?.InsertAtTop(&camada.visual)?;
        d.raiz.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        let filhos = d.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&vidro.root)?;
        (self.amb, self.p) = (Some(amb), p);
        self.cursor = Some(cursor);
        (self.camada, self._estilo, self._vidro) = (Some(camada), Some(estilo), Some(vidro));
        self.pintar()
    }

    fn vistas(&self) -> Vec<Qual> {
        vistas(self.grupo, &self.busca.texto)
    }
    fn em(&self, x: f32, y: f32) -> Option<Alvo> {
        if X.contains(x, y) {
            return Some(Alvo::Fechar);
        }
        if BUSCA.contains(x, y) {
            return Some(Alvo::Busca);
        }
        if let Some(i) = (0..GRUPOS.len()).find(|&i| area_do_grupo(i).contains(x, y)) {
            return Some(Alvo::Grupo(i));
        }
        let i = (0..CABEM).find(|&i| area(i).contains(x, y))?;
        let q = *self.vistas().get(i + self.rol)?;
        let l = linha(q);
        let c = l.controle(area(i));
        let v = match l.tipo {
            Tipo::Liga => 1 - (l.ler)(&self.o),
            _ if !c.contains(x, y) => return None,
            Tipo::Desliza(..) => l.no_trilho(x),
            _ => c.columns(l.quantos(), 0.0).iter().position(|r| r.contains(x, y))?,
        };
        Some(Alvo::Valor(q, v))
    }
    /// Mexe na busca; se o texto mudou, a lista recomeça.
    fn editar(&mut self, f: impl FnOnce(&mut Edicao) -> bool) {
        let antes = self.busca.clone();
        self.busca.numa_busca(f);
        if self.busca.texto != antes.texto {
            self.rol = 0;
        }
        self.foco = None;
        let _ = self.pintar();
    }
    fn rolar(&mut self, por: isize) {
        let fim = self.vistas().len().saturating_sub(CABEM);
        self.rol = self.rol.saturating_add_signed(por).min(fim);
        self.sob = None;
        let _ = self.pintar();
    }
    fn focar(&mut self, i: usize) {
        self.foco = self.vistas().get(i).copied();
        self.rol = self.rol.clamp((i + 1).saturating_sub(CABEM), i);
        let _ = self.pintar();
    }

    fn pintar(&self) -> Result<()> {
        let Some(camada) = &self.camada else { return Ok(()) };
        let (p, vistas, buscando) = (&self.p, self.vistas(), !self.busca.texto.is_empty());
        let mut onde = None;
        camada.paint(LARGURA, ALTURA, self.escala, |q| {
            q.fill(rect(LATERAL, 0.0, 1.0, ALTURA), 0.0, p.line);
            q.text("Configurações", rect(M, 16.0, LATERAL - M, 30.0), letra(16.0, 600, Align::Left, p.text));
            for (i, (nome, icone, _)) in GRUPOS.iter().enumerate() {
                let (a, este) = (area_do_grupo(i), i == self.grupo && !buscando);
                if este || self.sob == Some(Alvo::Grupo(i)) {
                    q.fill(a, 10.0, if este { p.raised } else { p.glow });
                }
                q.icon(*icone, rect(a.x + 6.0, a.y, 26.0, a.h), 15.0, if este { p.accent } else { p.text });
                q.text(nome, rect(a.x + 38.0, a.y, a.w - 42.0, a.h - 1.0), letra(12.5, if este { 600 } else { 400 }, Align::Left, p.text));
            }
            if self.sob == Some(Alvo::Fechar) {
                q.fill(X, 9.0, p.track);
            }
            q.icon('\u{E711}', X, 11.0, p.dim);

            q.fill(BUSCA, 10.0, p.well);
            if self.foco.is_none() {
                q.stroke(BUSCA, 10.0, 1.2, p.accent.alpha(0.6));
            }
            q.icon('\u{E721}', rect(BUSCA.x + 4.0, BUSCA.y, 26.0, BUSCA.h), 12.5, p.dim);
            let ate = |q: &Painter, i: usize| q.measure(&self.busca.texto[..i], 13.0, 400);
            let (larga, cursor, marcado) = (ate(q, self.busca.texto.len()), ate(q, self.busca.cursor), self.busca.selecao());
            let sobra = self.sobra.get().min(cursor).max(cursor - CAMPO.w).clamp(0.0, (larga - CAMPO.w).max(0.0));
            self.sobra.set(sobra);
            q.clip(CAMPO);
            if buscando {
                if !marcado.is_empty() {
                    let x = ate(q, marcado.start);
                    q.fill(rect(CAMPO.x - sobra + x, CAMPO.y + 7.0, ate(q, marcado.end) - x, CAMPO.h - 14.0), 4.0, p.accent.alpha(0.35));
                }
                q.text(&self.busca.texto, rect(CAMPO.x - sobra, CAMPO.y, larga + 8.0, CAMPO.h - 1.0), letra(13.0, 400, Align::Left, p.text));
            } else {
                q.text("Buscar uma configuração", rect(CAMPO.x + 2.0, CAMPO.y, CAMPO.w, CAMPO.h - 1.0), letra(13.0, 400, Align::Left, p.faint));
            }
            q.unclip();
            onde = Some(rect(CAMPO.x + cursor - sobra, CAMPO.cy() - 8.5, 1.5, 17.0));

            if vistas.is_empty() {
                q.text("Nada com esse nome", rect(LATERAL, TOPO + 60.0, LARGURA - LATERAL, 24.0), letra(14.0, 400, Align::Center, p.dim));
            }
            vistas.iter().skip(self.rol).take(CABEM).enumerate().for_each(|(i, &v)| self.linha(q, v, area(i), buscando));
            if vistas.len() > CABEM {
                let (alta, n) = (CABEM as f32 * LINHA, vistas.len() as f32);
                q.fill(rect(LARGURA - 8.0, TOPO + alta * self.rol as f32 / n, 3.0, alta * CABEM as f32 / n), 1.5, p.faint);
            }
        })?;
        if let (Some(c), Some(r)) = (&self.cursor, onde) {
            c.visual.SetIsVisible(self.foco.is_none())?;
            c.place(r.scale(self.escala))?;
        }
        Ok(())
    }

    fn linha(&self, q: &Painter, qual: Qual, a: Rect, com_grupo: bool) {
        let (p, l) = (&self.p, linha(qual));
        let c = l.controle(a);
        let agora = (l.ler)(&self.o);
        let sob = match self.sob {
            Some(Alvo::Valor(j, v)) if j == qual => Some(v),
            _ => None,
        };
        if self.foco == Some(qual) {
            q.stroke(a.inset(-8.0, 3.0), 9.0, 1.5, p.accent);
        }
        let sobe = if com_grupo { 8.0 } else { 0.0 };
        q.text(l.nome, rect(a.x, a.y - sobe, c.x - a.x - 8.0, a.h), letra(13.0, 400, Align::Left, p.text));
        if com_grupo {
            q.text(GRUPOS[qual.0].0, rect(a.x, a.y + 9.0, c.x - a.x - 8.0, a.h), letra(10.5, 400, Align::Left, p.faint));
        }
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
                    if nome.is_empty() {
                        q.circle(r.cx(), r.cy(), 2.5, cor.alpha(if v == agora { 1.0 } else { 0.4 }));
                    }
                    q.text(nome, r, letra(12.0, peso, Align::Center, cor));
                }
            }
            Tipo::Cores => {
                let x = a.x + q.measure(l.nome, 13.0, 400) + 8.0;
                q.text(CORES[sob.unwrap_or(agora)].1, rect(x, a.y - sobe, c.x - x - 4.0, a.h), letra(11.0, 400, Align::Left, p.dim));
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

    /// As opções com a linha `qual` neste valor, se isso muda algo.
    fn por(&mut self, qual: Qual, v: usize) -> Option<Opcoes> {
        let l = linha(qual);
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

    fn mudar(&self, qual: Qual, v: usize) {
        let nova = self.est.borrow_mut().por(qual, v);
        if let Some(o) = nova {
            (self.ao_mudar)(o);
        }
    }
    /// O lugar no texto da busca mais perto de `x`.
    fn cursor_em(&self, x: f32, marcar: bool) {
        let e = &mut *self.est.borrow_mut();
        let n = self.gfx.shared.char_at(&e.busca.texto, 13.0, 400, x - CAMPO.x + e.sobra.get());
        let i = e.busca.texto.char_indices().nth(n).map_or(e.busca.texto.len(), |(i, _)| i);
        e.editar(|b| b.ir(i, marcar));
    }

    fn mover(&self, x: f32, y: f32) {
        let apertado = self.est.borrow().apertado;
        match apertado {
            Some(Alvo::Valor(q, _)) if matches!(linha(q).tipo, Tipo::Desliza(..)) => return self.mudar(q, linha(q).no_trilho(x)),
            Some(Alvo::Busca) => return self.cursor_em(x, true),
            _ => {
                let e = &mut *self.est.borrow_mut();
                let sob = e.em(x, y);
                if std::mem::replace(&mut e.sob, sob) != sob {
                    let _ = e.pintar();
                }
            }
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
            e.apertado = e.em(x, y);
            e.foco = None;
            let _ = e.pintar();
            e.apertado
        };
        unsafe { SetCapture(self.janela) };
        match alvo {
            Some(Alvo::Valor(q, v)) if matches!(linha(q).tipo, Tipo::Desliza(..)) => self.mudar(q, v),
            Some(Alvo::Busca) => self.cursor_em(x, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            _ => {}
        }
    }
    fn subir(&self, x: f32, y: f32) {
        let (era, alvo) = {
            let e = &mut *self.est.borrow_mut();
            (e.apertado.take(), e.em(x, y))
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        match era {
            Some(Alvo::Valor(q, v)) if era == alvo => self.mudar(q, v),
            Some(Alvo::Grupo(g)) if era == alvo => self.abre_grupo(g),
            Some(Alvo::Fechar) if era == alvo => return self.fechar(),
            _ => {}
        }
        // Depois de mudar, sob o ponteiro há outro valor.
        self.mover(x, y);
    }
    fn abre_grupo(&self, g: usize) {
        let e = &mut *self.est.borrow_mut();
        (e.grupo, e.rol, e.foco) = (g, 0, None);
        e.busca = Edicao::default();
        let _ = e.pintar();
    }

    fn tecla(&self, vk: VIRTUAL_KEY) -> bool {
        let apertada = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (shift, ctrl) = (apertada(VK_SHIFT), apertada(VK_CONTROL));
        let (foco, o) = {
            let e = self.est.borrow();
            (e.foco, e.o)
        };
        match (vk, foco) {
            (VK_ESCAPE, _) => {
                let vazia = self.est.borrow().busca.texto.is_empty();
                if vazia {
                    self.fechar();
                } else {
                    self.est.borrow_mut().editar(|b| b.selecionar_tudo() | b.apagar(false, false));
                }
            }
            // Ctrl+Tab passa de grupo; Tab e as setas, de linha, e da primeira voltam para a busca.
            (VK_TAB, _) if ctrl => {
                let g = self.est.borrow().grupo;
                self.abre_grupo((g + if shift { GRUPOS.len() - 1 } else { 1 }) % GRUPOS.len());
            }
            (VK_TAB | VK_UP | VK_DOWN, _) => {
                let sobe = vk == VK_UP || vk == VK_TAB && shift;
                let e = &mut *self.est.borrow_mut();
                let v = e.vistas();
                // A busca conta como a posição antes da primeira.
                let n = v.len() + 1;
                let i = foco.and_then(|f| v.iter().position(|q| *q == f)).map_or(0, |i| i + 1);
                match (i + if sobe { n - 1 } else { 1 }) % n {
                    0 => {
                        e.foco = None;
                        let _ = e.pintar();
                    }
                    i => e.focar(i - 1),
                }
            }
            (VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN, Some(q)) => {
                let l = linha(q);
                let (v, n) = ((l.ler)(&o), l.quantos());
                self.mudar(q, match vk {
                    VK_LEFT => v.saturating_sub(1),
                    VK_RIGHT => (v + 1).min(n - 1),
                    _ if matches!(l.tipo, Tipo::Desliza(..)) => v,
                    _ => (v + 1) % n,
                });
            }
            (VK_LEFT | VK_RIGHT, None) => self.est.borrow_mut().editar(|b| b.andar(vk == VK_RIGHT, ctrl, shift)),
            (VK_HOME, None) => self.est.borrow_mut().editar(|b| b.ir(0, shift)),
            (VK_END, None) => self.est.borrow_mut().editar(|b| b.ir(b.texto.len(), shift)),
            (VK_DELETE, None) => self.est.borrow_mut().editar(|b| b.apagar(true, ctrl)),
            _ => return false,
        }
        true
    }
    fn escrever(&self, unidade: u16) {
        // O Windows já traduz Ctrl+letra.
        const CTRL_A: u16 = 1;
        const CTRL_C: u16 = 3;
        const APAGAR: u16 = 8;
        const CTRL_V: u16 = 22;
        const CTRL_X: u16 = 24;
        const CTRL_Z: u16 = 26;
        const APAGAR_PALAVRA: u16 = 127;
        let foco = self.est.borrow().foco.is_some();
        match unidade {
            // O espaço já mexeu na linha escolhida.
            32 if foco => {}
            CTRL_A => self.est.borrow_mut().editar(Edicao::selecionar_tudo),
            CTRL_Z => self.est.borrow_mut().editar(Edicao::desfazer),
            CTRL_C | CTRL_X => {
                let s = self.est.borrow().busca.selecionado().to_string();
                if !s.is_empty() && doca_busca::copiar(&s).is_ok() && unidade == CTRL_X {
                    self.est.borrow_mut().editar(|b| b.apagar(false, false));
                }
            }
            CTRL_V => {
                if let Some(s) = doca_busca::copiado() {
                    self.est.borrow_mut().editar(|b| b.colar(s, MAXIMO));
                }
            }
            APAGAR | APAGAR_PALAVRA => self.est.borrow_mut().editar(|b| b.apagar(false, unidade == APAGAR_PALAVRA)),
            _ => {
                // shortcut: letras fora do plano básico (emoji) não entram; nenhuma configuração tem uma no nome.
                if let Some(c) = char::from_u32(unidade.into()).filter(|c| !c.is_control()) {
                    self.est.borrow_mut().editar(|b| b.inserir(c.encode_utf8(&mut [0; 4]), MAXIMO));
                }
            }
        }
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
            WM_CHAR => self.escrever(wp.0 as u16),
            WM_MOUSEWHEEL => self.est.borrow_mut().rolar(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }),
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

    fn todas() -> Vec<Qual> {
        (0..GRUPOS.len()).flat_map(|g| vistas(g, "")).collect()
    }

    #[test]
    fn cada_valor_vai_e_volta() {
        for lado in [Lado::Embaixo, Lado::Esquerda, Lado::Direita] {
            for q in todas() {
                let l = linha(q);
                for v in 0..l.quantos() {
                    // Em linhas diferentes: na mesma, o relógio só fica nas pontas.
                    let mut o = Opcoes { lado, relogio_linha: 1, ..Default::default() };
                    (l.por)(&mut o, v);
                    assert_eq!((l.ler)(&o), v, "{} {lado:?}", l.nome);
                }
            }
        }
    }

    #[test]
    fn cada_orientacao_lembra_o_seu_lugar() {
        let mut o = Opcoes { coluna: -1, linha: 3, juncao: Juncao::Acima, ..Default::default() };
        let antes = o;
        o.orientar(Lado::Esquerda);
        assert_eq!((o.coluna, o.linha, o.juncao), (0, 0, Juncao::Nenhuma));
        por_na_horizontal(&mut o, false, 4);
        assert_eq!((o.lado, o.linha, o.relogio_linha), (Lado::Direita, 0, 4), "a do relógio não sai da esquerda");
        o.orientar(Lado::Embaixo);
        assert_eq!(o.lugar(), antes.lugar());
    }

    #[test]
    fn busca_acha_por_nome_opcao_e_sinonimo() {
        let nomes = |b: &str| vistas(0, b).into_iter().map(|q| linha(q).nome).collect::<Vec<_>>();
        assert_eq!(nomes("opacidade"), ["Vidro"]);
        assert_eq!(nomes("orientacao"), ["Orientação"]);
        assert_eq!(nomes("escuro"), ["Tema"]);
        assert_eq!(nomes("relogio hori"), ["Relógio na horizontal"]);
        assert!(nomes("xyz").is_empty() && nomes("esconder").len() == 2 && nomes(" ").len() == GRUPOS[0].2.len());
    }

    #[test]
    fn linhas_cabem_e_cada_uma_responde_no_seu_ponto() {
        assert!(area(CABEM - 1).bottom() <= ALTURA && GRUPOS.iter().all(|g| g.2.len() <= CABEM), "um grupo não precisa rolar");
        let mut e = Estado { escala: 1.0, o: Opcoes::default(), amb: None, p: Palette::new(true, Color::WHITE, 0.7), camada: None, _estilo: None, _vidro: None, sob: None, apertado: None, grupo: 0, busca: Edicao::default(), sobra: Cell::new(0.0), cursor: None, rol: 0, foco: None };
        for g in 0..GRUPOS.len() {
            e.grupo = g;
            for (i, q) in e.vistas().into_iter().enumerate() {
                let (a, c) = (area(i), linha(q).controle(area(i)));
                assert!(c.y >= a.y && c.bottom() <= a.bottom() && c.x > a.x && c.right() <= a.right());
                assert!(matches!(e.em(c.x + 3.0, c.cy()), Some(Alvo::Valor(v, _)) if v == q), "{g} {i}");
            }
            let a = area_do_grupo(g);
            assert_eq!(e.em(a.cx(), a.cy()), Some(Alvo::Grupo(g)));
        }
        let lupa = &GRUPOS[0].2[5];
        assert_eq!((lupa.no_trilho(-50.0), lupa.no_trilho(999.0)), (0, 9));
        assert_eq!((e.em(X.cx(), X.cy()), e.em(BUSCA.cx(), BUSCA.cy())), (Some(Alvo::Fechar), Some(Alvo::Busca)));
    }
}
