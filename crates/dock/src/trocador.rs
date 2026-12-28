//! O Alt+Tab: as janelas ao vivo, da usada por último para trás. Quem vê o teclado é o gancho de `doca_teclas`; daqui
//! sai só qual janela a pessoa escolheu.
use crate::cena::Ambiente;
use crate::{pintura, tamanho, Dpi};
use doca_tipos::{Aberta, AcaoDock, Janela};
use smooth_compose::glass::fade;
use smooth_compose::parts::Frame;
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle, Thumbs};
use smooth_motion::Motion;
use smooth_shapes::color::Palette;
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

/// Em volta do vidro, para a sombra.
const MARGEM: f32 = 36.0;
const DENTRO: f32 = 18.0;
const NOME: f32 = 30.0;
const RESPIRO: f32 = 8.0;
const FILTRO: f32 = 38.0;
/// Num toque rápido a troca acaba antes disto, e nada pisca na tela.
const ESPERA: u32 = 70;
const MOSTRA: usize = 1;

/// Onde fica cada janela, das proporções delas, e o tamanho de tudo. As linhas são centradas, e a altura das
/// miniaturas diminui até caber.
fn grade(proporcoes: &[f32], (largura, altura): (f32, f32)) -> (Vec<Rect>, (f32, f32)) {
    let monta = |h: f32| {
        let mut linhas: Vec<Vec<f32>> = vec![vec![]];
        let mut usada = 0.0;
        for p in proporcoes {
            let w = (h * p).clamp(110.0, h * 1.9) + 2.0 * RESPIRO;
            if usada + w > largura && usada > 0.0 {
                linhas.push(vec![]);
                usada = 0.0;
            }
            usada += w;
            linhas.last_mut().expect("começa com uma linha").push(w);
        }
        linhas
    };
    let alto = |h: f32| h + NOME + 2.0 * RESPIRO;
    let alturas = [190.0, 165.0, 140.0, 118.0, 98.0, 80.0];
    let (h, linhas) = alturas.into_iter().map(|h| (h, monta(h))).find(|(h, l)| l.len() as f32 * alto(*h) <= altura).unwrap_or_else(|| (80.0, monta(80.0)));
    let w = linhas.iter().map(|l| l.iter().sum::<f32>()).fold(0.0, f32::max);
    // As que nem assim cabem são as usadas há mais tempo; a busca chega a elas.
    let cabem = ((altura / alto(h)) as usize).max(1).min(linhas.len());
    let mut v = vec![];
    for (i, l) in linhas[..cabem].iter().enumerate() {
        let mut x = (w - l.iter().sum::<f32>()) / 2.0;
        for c in l {
            v.push(rect(x, i as f32 * alto(h), *c, alto(h)));
            x += c;
        }
    }
    (v, (w, cabem as f32 * alto(h)))
}

/// Sem acento e em minúsculas, para a busca.
pub fn liso(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'î' | 'ì' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'ü' | 'ù' | 'û' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Se todas as palavras de `filtro` estão em `onde`.
pub fn acha(onde: &str, filtro: &str) -> bool {
    let onde = liso(onde);
    liso(filtro).split_whitespace().all(|p| onde.contains(p))
}

fn casa(a: &Aberta, filtro: &str) -> bool {
    acha(&format!("{} {}", a.titulo, a.app.nome), filtro)
}

pub struct Trocador {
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
    /// Nunca emprestado enquanto se chama o Windows de um jeito que devolve mensagens.
    est: RefCell<Estado>,
}

struct Estado {
    amb: Option<Ambiente>,
    p: Option<Palette>,
    todas: Vec<Aberta>,
    filtro: String,
    /// Posições de `todas` que passaram pelo filtro e couberam, e o lugar de cada uma.
    vistas: Vec<usize>,
    lugares: Vec<Rect>,
    escolhida: usize,
    /// Do ponteiro ao abrir: parado ali, ele não escolhe nada.
    ponteiro: Option<(i32, i32)>,
    a_mostra: bool,
    miniaturas: Thumbs,
    camada: Option<Layer>,
    realce: Option<Frame>,
    _vidro: Option<(GlassStyle, Glass)>,
}

impl Trocador {
    pub fn novo(gfx: &Rc<Gfx>, acao: Rc<dyn Fn(AcaoDock)>) -> Result<Trocador> {
        let _dpi = Dpi::novo();
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("DocaTrocador");
            let c = WNDCLASSW { lpfnWndProc: Some(recebe), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            let janela = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, classe, w!("Trocar de janela"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
            let sim = BOOL(1);
            let _ = DwmSetWindowAttribute(janela, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
            let _ = DwmSetWindowAttribute(janela, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const BOOL as _, 4);
            let monta = || -> Result<Trocador> {
                // Embaixo: a camada de cima da janela é das miniaturas.
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(janela, false)?;
                let raiz = gfx.compositor.CreateContainerVisual()?;
                alvo.SetRoot(&raiz)?;
                let est = Estado {
                    amb: None,
                    p: None,
                    todas: vec![],
                    filtro: String::new(),
                    vistas: vec![],
                    lugares: vec![],
                    escolhida: 0,
                    ponteiro: None,
                    a_mostra: false,
                    miniaturas: Thumbs::new(janela.0 as isize),
                    camada: None,
                    realce: None,
                    _vidro: None,
                };
                Ok(Trocador { d: Rc::new(Interno { gfx: gfx.clone(), acao, janela, raiz, _alvo: alvo, aberto: Cell::new(false), antes: Cell::new(HWND::default()), est: RefCell::new(est) }) })
            };
            let t = monta().inspect_err(|_| {
                let _ = DestroyWindow(janela);
            })?;
            SetWindowLongPtrW(janela, GWLP_USERDATA, Rc::as_ptr(&t.d) as isize);
            Ok(t)
        }
    }

    pub fn aberto(&self) -> bool {
        self.d.aberto.get()
    }

    /// `inicio` é a escolhida de saída.
    pub fn abrir(&self, amb: Ambiente, p: Palette, todas: Vec<Aberta>, inicio: usize) {
        let d = &self.d;
        if todas.is_empty() {
            return;
        }
        {
            let mut ponto = POINT::default();
            let _ = unsafe { GetCursorPos(&mut ponto) };
            let e = &mut *d.est.borrow_mut();
            (e.amb, e.p) = (Some(amb), Some(p));
            e.escolhida = inicio.min(todas.len() - 1);
            (e.todas, e.ponteiro, e.a_mostra) = (todas, Some((ponto.x, ponto.y)), false);
            e.filtro.clear();
        }
        d.aberto.set(true);
        let _ = d.raiz.SetOpacity(0.0);
        d.arruma();
        unsafe {
            d.antes.set(GetForegroundWindow());
            let _ = ShowWindow(d.janela, SW_SHOWNA);
            let _ = SetForegroundWindow(d.janela);
            SetTimer(Some(d.janela), MOSTRA, ESPERA, None);
        }
    }

    pub fn tecla(&self, vk: u16, shift: bool) {
        self.d.tecla(VIRTUAL_KEY(vk), shift);
    }
    pub fn escolhida(&self) -> Option<Janela> {
        self.d.est.borrow().janela()
    }
    /// Sem trocar. Para trocar, a escolhida vem para a frente antes: é estar na frente que dá o direito de chamá-la.
    pub fn fechar(&self) {
        self.d.fechar();
    }
}

impl Drop for Trocador {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.janela, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.janela);
        }
    }
}

impl Estado {
    fn janela(&self) -> Option<Janela> {
        self.vistas.get(self.escolhida).map(|&i| self.todas[i].janela)
    }
    /// O cartão no ponto da janela, em pixels.
    fn em(&self, x: i32, y: i32) -> Option<usize> {
        let k = self.amb?.escala;
        self.lugares.iter().position(|r| r.contains(x as f32 / k - MARGEM, y as f32 / k - MARGEM))
    }
    fn realca(&self, anima: bool) {
        let (Some(f), Some(amb)) = (&self.realce, &self.amb) else { return };
        let mov = Motion { reduced: amb.calmo, ..Default::default() };
        let _ = match self.lugares.get(self.escolhida) {
            Some(r) => f.go(r.inset(1.0, 1.0).scale(amb.escala), amb.canto(13.0, r.h), mov.follow().filter(|_| anima), mov.content_in()),
            None => f.hide(Duration::ZERO),
        };
    }
    fn foto(&self, r: &Rect) -> Rect {
        rect(r.x + RESPIRO, r.y + RESPIRO + NOME, r.w - 2.0 * RESPIRO, r.h - 2.0 * RESPIRO - NOME)
    }
    fn mostra_miniaturas(&mut self) {
        let Some(amb) = self.amb.filter(|_| self.a_mostra) else { return };
        let v: Vec<_> = self
            .vistas
            .iter()
            .zip(&self.lugares)
            .map(|(&i, r)| (&self.todas[i], self.foto(r)))
            .filter(|(a, _)| !a.minimizada)
            .map(|(a, r)| (a.janela, r.offset(MARGEM, MARGEM).scale(amb.escala)))
            .collect();
        self.miniaturas.show(&v, 7.0 * amb.escala);
    }
}

impl Interno {
    /// O filtro ou a lista mudou: o vidro, os nomes e as miniaturas de novo, no tamanho que pedem.
    fn arruma(&self) {
        let lugar = {
            let e = &mut *self.est.borrow_mut();
            self.monta(e).ok().flatten()
        };
        if let Some((x, y, w, h)) = lugar {
            let _dpi = Dpi::novo();
            unsafe {
                let _ = SetWindowPos(self.janela, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
        self.est.borrow_mut().mostra_miniaturas();
    }

    fn monta(&self, e: &mut Estado) -> Result<Option<(i32, i32, i32, i32)>> {
        let (Some(amb), Some(p)) = (e.amb, e.p) else { return Ok(None) };
        let k = amb.escala;
        let passaram: Vec<usize> = (0..e.todas.len()).filter(|&i| casa(&e.todas[i], &e.filtro)).collect();
        let proporcoes: Vec<f32> = passaram.iter().map(|&i| tamanho(self.janela, e.todas[i].janela).map_or(1.3, |(w, h)| w / h)).collect();
        let topo = if e.filtro.is_empty() { 0.0 } else { FILTRO };
        let maximo = (amb.largura as f32 / k * 0.86 - 2.0 * DENTRO, amb.altura as f32 / k * 0.8 - 2.0 * DENTRO - topo);
        let (lugares, (w, h)) = if passaram.is_empty() { (vec![], (320.0, 60.0)) } else { grade(&proporcoes, maximo) };
        let (w, h) = (w.max(260.0), h);
        // Uma só, ou poucas estreitas, ficam no meio do mínimo.
        let sobra = (w - lugares.iter().map(Rect::right).fold(0.0, f32::max)) / 2.0;
        e.lugares = lugares.into_iter().map(|r| r.offset(DENTRO + sobra, DENTRO + topo)).collect();
        e.vistas = passaram[..e.lugares.len()].to_vec();
        e.escolhida = e.escolhida.min(e.vistas.len().saturating_sub(1));
        let (lw, lh) = (w + 2.0 * DENTRO, h + 2.0 * DENTRO + topo);
        let area = (((lw + 2.0 * MARGEM) * k).round(), ((lh + 2.0 * MARGEM) * k).round());

        let c = &self.gfx.compositor;
        let estilo = GlassStyle::new(&self.gfx, if amb.transparente { Backdrop::Live } else { Backdrop::Solid }, k, if amb.escuro { 0.85 } else { 0.5 })?;
        let vidro = Glass::new(&self.gfx, area)?;
        vidro.style(&estilo, &p)?;
        vidro.show()?;
        vidro.move_to(Shape { rect: rect(MARGEM, MARGEM, lw, lh).scale(k), radius: amb.canto(24.0, lh) }, None)?;
        let dentro = c.CreateContainerVisual()?;
        dentro.SetOffset(Vector3 { X: (MARGEM * k).round(), Y: (MARGEM * k).round(), Z: 0.0 })?;
        let realce = Frame::new(&self.gfx, (lw * k, lh * k), (2.5 * k).round(), p.accent)?;
        let camada = self.gfx.layer()?;
        let letra = |size, weight, align, color| TextStyle { size, weight, align, color, wrap: false };
        camada.paint(lw, lh, k, |q| {
            if topo > 0.0 {
                q.icon('\u{E721}', rect(DENTRO, DENTRO - 4.0, 30.0, 30.0), 14.0, p.dim);
                q.text(&e.filtro, rect(DENTRO + 34.0, DENTRO - 4.0, lw - 2.0 * DENTRO - 34.0, 30.0), letra(15.0, 500, Align::Left, p.text));
            }
            if e.vistas.is_empty() {
                q.text(doca_idioma::t("Nenhuma janela com isso"), rect(0.0, DENTRO + topo, lw, h), letra(14.0, 400, Align::Center, p.dim));
            }
            for (&i, r) in e.vistas.iter().zip(&e.lugares) {
                let a = &e.todas[i];
                q.fill(r.inset(2.0, 2.0), 12.0, p.card);
                let icone = |q: &mut smooth_compose::Painter, r: Rect| q.inner(r, |q| pintura::icone(q, &a.app, a.icone.as_deref(), p.dark));
                icone(q, rect(r.x + RESPIRO + 1.0, r.y + 9.0, 20.0, 20.0));
                q.text(&a.titulo, rect(r.x + RESPIRO + 28.0, r.y + 8.0, r.w - 2.0 * RESPIRO - 30.0, 22.0), letra(12.0, 500, Align::Left, p.text));
                if a.minimizada {
                    let f = e.foto(r);
                    q.fill(f, 7.0, p.well);
                    let lado = (f.h * 0.42).min(64.0);
                    icone(q, f.center(lado, lado));
                }
            }
        })?;
        dentro.Children()?.InsertAtTop(&camada.visual)?;
        dentro.Children()?.InsertAtTop(&realce.visual)?;
        vidro.content.Children()?.InsertAtTop(&dentro)?;
        self.raiz.SetSize(Vector2 { X: area.0, Y: area.1 })?;
        let filhos = self.raiz.Children()?;
        filhos.RemoveAll()?;
        filhos.InsertAtTop(&vidro.root)?;
        (e.camada, e.realce, e._vidro) = (Some(camada), Some(realce), Some((estilo, vidro)));
        e.realca(false);
        let (w, h) = (area.0 as i32, area.1 as i32);
        Ok(Some((amb.x + (amb.largura - w) / 2, amb.fundo - amb.altura + (amb.altura - h) / 2, w, h)))
    }

    fn fechar(&self) {
        if !self.aberto.replace(false) {
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.janela), MOSTRA);
            let antes = self.antes.take();
            if GetForegroundWindow() == self.janela && !antes.is_invalid() {
                let _ = SetForegroundWindow(antes);
            }
            let _ = ShowWindow(self.janela, SW_HIDE);
        }
        let e = &mut *self.est.borrow_mut();
        e.miniaturas.clear();
        // Os títulos não ficam guardados com ela fechada.
        e.todas.clear();
        (e.camada, e.realce, e._vidro) = (None, None, None);
        let _ = self.raiz.Children().and_then(|f| f.RemoveAll());
    }

    fn escolhe(&self, i: usize) {
        let e = &mut *self.est.borrow_mut();
        if i < e.vistas.len() && std::mem::replace(&mut e.escolhida, i) != i {
            e.realca(true);
        }
    }
    fn anda(&self, passo: isize) {
        let (i, n) = {
            let e = self.est.borrow();
            (e.escolhida as isize, e.vistas.len() as isize)
        };
        if n > 0 {
            self.escolhe((i + passo).rem_euclid(n) as usize);
        }
    }
    /// A mais perto na linha de cima ou na de baixo.
    fn sobe(&self, sinal: f32) {
        let vai = {
            let e = self.est.borrow();
            let Some(r) = e.lugares.get(e.escolhida) else { return };
            let longe = |o: &Rect| (o.cy() - r.cy()).abs() * 10.0 + (o.cx() - r.cx()).abs();
            e.lugares.iter().enumerate().filter(|(_, o)| (o.cy() - r.cy()) * sinal > 1.0).min_by(|a, b| longe(a.1).total_cmp(&longe(b.1))).map(|a| a.0)
        };
        if let Some(i) = vai {
            self.escolhe(i);
        }
    }
    fn confirma(&self) {
        let j = self.est.borrow().janela();
        match j {
            Some(j) => (self.acao)(AcaoDock::IrPara(j)),
            None => self.fechar(),
        }
    }
    fn fecha_janela(&self, i: usize) {
        let j = {
            let e = &mut *self.est.borrow_mut();
            let Some(&i) = e.vistas.get(i) else { return };
            e.todas.remove(i).janela
        };
        (self.acao)(AcaoDock::FecharJanela(j));
        if self.est.borrow().todas.is_empty() {
            self.fechar();
        } else {
            self.arruma();
        }
    }

    fn tecla(&self, vk: VIRTUAL_KEY, shift: bool) {
        if !self.aberto.get() {
            return;
        }
        match vk {
            VK_TAB => self.anda(if shift { -1 } else { 1 }),
            VK_RIGHT => self.anda(1),
            VK_LEFT => self.anda(-1),
            VK_UP => self.sobe(-1.0),
            VK_DOWN => self.sobe(1.0),
            VK_ESCAPE => self.fechar(),
            VK_RETURN => self.confirma(),
            VK_DELETE => {
                let i = self.est.borrow().escolhida;
                self.fecha_janela(i);
            }
            _ => {
                let letra = char::from_u32(unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_CHAR) } & 0x7fff).filter(|c| c.is_alphanumeric() || *c == ' ');
                {
                    let e = &mut *self.est.borrow_mut();
                    match letra {
                        _ if vk == VK_BACK => drop(e.filtro.pop()),
                        Some(c) if e.filtro.len() < 40 && !(c == ' ' && e.filtro.is_empty()) => e.filtro.extend(c.to_lowercase()),
                        _ => return,
                    }
                    e.escolhida = 0;
                }
                self.arruma();
            }
        }
    }

    fn mensagem(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let ponto = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        match m {
            WM_CLOSE => self.fechar(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                self.antes.take();
                self.fechar();
            }
            // O Alt solto aqui abriria o menu da janela.
            WM_SYSCOMMAND if wp.0 as u32 & 0xfff0 == SC_KEYMENU => {}
            WM_SYSKEYUP | WM_SYSCHAR => {}
            _ if !self.aberto.get() => return None,
            WM_TIMER => {
                unsafe {
                    let _ = KillTimer(Some(self.janela), MOSTRA);
                }
                let e = &mut *self.est.borrow_mut();
                e.a_mostra = true;
                e.mostra_miniaturas();
                let calmo = e.amb.is_some_and(|a| a.calmo);
                let _ = fade(&self.raiz, Some(0.0), 1.0, Duration::from_millis(if calmo { 0 } else { 90 }), Duration::ZERO);
            }
            // Só chegam aqui se o gancho deixou passar.
            WM_KEYDOWN | WM_SYSKEYDOWN => self.tecla(VIRTUAL_KEY(wp.0 as u16), unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
            WM_MOUSEMOVE => {
                let mut tela = POINT::default();
                let _ = unsafe { GetCursorPos(&mut tela) };
                let sob = {
                    let e = &mut *self.est.borrow_mut();
                    if e.ponteiro == Some((tela.x, tela.y)) {
                        return Some(LRESULT(0));
                    }
                    e.ponteiro = None;
                    e.em(ponto.0, ponto.1)
                };
                if let Some(i) = sob {
                    self.escolhe(i);
                }
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let sob = self.est.borrow().em(ponto.0, ponto.1);
                match sob {
                    Some(i) if m == WM_MBUTTONUP => self.fecha_janela(i),
                    Some(i) => {
                        self.escolhe(i);
                        self.confirma();
                    }
                    None => self.fechar(),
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_grade_cabe_e_nao_se_sobrepoe() {
        for n in [1, 2, 5, 12, 40, 200] {
            let p: Vec<f32> = (0..n).map(|i| [1.78, 0.6, 1.3, 2.6][i % 4]).collect();
            let (v, (w, h)) = grade(&p, (1300.0, 640.0));
            assert!(!v.is_empty() && v.len() <= n && w <= 1300.0 && h <= 640.0, "{n}: {w}x{h}");
            for (i, a) in v.iter().enumerate() {
                assert!(a.x >= -0.01 && a.right() <= w + 0.01 && a.bottom() <= h + 0.01);
                assert!(v[i + 1..].iter().all(|b| b.x >= a.right() - 0.01 || b.y >= a.bottom() - 0.01));
            }
        }
        assert_eq!(grade(&[1.5; 12], (1300.0, 640.0)).0.len(), 12);
    }

    #[test]
    fn busca_por_pedacos_e_sem_acento() {
        let a = Aberta { janela: 1, titulo: "Relatório de março - Editor".into(), minimizada: false, app: doca_tipos::App { id: "e".into(), nome: "Word".into(), exe: None }, icone: None };
        assert!(casa(&a, "") && casa(&a, "marco rel") && casa(&a, "WORD") && !casa(&a, "abril"));
    }
}
