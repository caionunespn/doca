//! O painel de vidro acima da ilha da direita: controles, segundo plano e avisos.
mod ambience;
mod calendar;
mod hand;
mod painting;
mod plan;
mod scene;
mod wallpaper;

use ambience::{Ambience, Dpi};
use doca_types::{Button, ControlCommand, ControlState, Notice, PanelAction, TrayIcon, WifiNetwork, Window};
use hand::Hands;
use plan::{Ctl, Id, InfoData, Mode, Plan, Wireless, Zone};
use scene::Scene;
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

const HIDE: usize = 1;
const CLEANUP: usize = 2;
const TIME: usize = 3;
const HAND: usize = 4;
const WARN: u32 = WM_APP + 1;
/// Por passo da roda ou da seta.
const STEP: f32 = 0.02;
const SCROLLS: f32 = 60.0;
const PRIVACY: &str = "ms-settings:privacy-notifications";
const LOCAL: &str = "ms-settings:privacy-location";
/// A lista do próprio Windows, que é quem pede a senha.
const NETWORKS: &str = "ms-availablenetworks:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// Música, volumes, brilho e os ícones de segundo plano.
    ControlState,
    /// Calendário do mês e notificações.
    Notices,
}

pub struct Panel {
    d: Rc<Internal>,
}

struct Internal {
    gfx: Rc<Gfx>,
    action: Rc<dyn Fn(PanelAction)>,
    /// A que mostra, atravessada pelo ponteiro, e a que recebe ponteiro e teclado, do tamanho do vidro.
    view: HWND,
    input_window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    theme: Cell<Option<bool>>,
    /// Só para o exemplo: aparece sem tomar o teclado de quem está usando o computador.
    discreet: Cell<bool>,
    /// Quem estava na frente, para devolver o lugar.
    before: Cell<HWND>,
    /// Falta mandar o `DidClose`.
    warn: Cell<bool>,
    is_open: Cell<Option<Tab>>,
    /// Nunca emprestado enquanto se chama `action` ou o que o Windows responde com mensagens.
    st: RefCell<State>,
}

struct State {
    scene: Scene,
    corner: (i32, i32, bool),
    tab: Tab,
    info_data: InfoData,
    /// Posição da música e quando ela valia.
    music: (f32, Instant),
    /// Um pulo pedido há pouco: até lá, a posição velha não vale.
    jumped: Option<Instant>,
    outputs: bool,
    inputs: bool,
    wireless: Option<Wireless>,
    /// Meses a partir do atual.
    month: i32,
    start: u32,
    plan: Plan,
    scrolled: plan::Scroll,
    /// Último aviso de touchpad ou roda fina, que já vem suavizado pelo Windows.
    fine: Option<Instant>,
    hands: Hands,
    pointer: Option<(f32, f32)>,
    pressed: Option<(Id, u32)>,
    focused: Option<Id>,
    /// O segundo clique já saiu como `Double`.
    swallows: bool,
}

impl State {
    fn position(&self, now: Instant) -> f32 {
        let Some(m) = &self.info_data.controls.music else { return 0.0 };
        let (p, since) = self.music;
        let p = if m.playing { p + now.saturating_duration_since(since).as_secs_f32() } else { p };
        if m.duration > 0.0 {
            p.min(m.duration)
        } else {
            p
        }
    }
    fn plan_out(&self) -> Plan {
        let today = calendar::today();
        let mode =
            Mode { outputs: self.outputs, inputs: self.inputs, wireless: self.wireless, month: today.0.floor_level(self.month), today, start: self.start, position: self.position(Instant::now()) };
        match self.tab {
            Tab::ControlState => plan::controls(&self.info_data, &mode, &|c| self.hands.value(c), self.scene.maximum()),
            Tab::Notices => plan::notices(&self.info_data, &mode, &self.scene.gfx.shared, self.scene.maximum()),
        }
    }
    fn redo(&mut self, animate: bool) -> Result<()> {
        self.plan = self.plan_out();
        self.scrolled = (self.scrolled.0.min(self.plan.body.spare()), self.scrolled.1.min(self.plan.list.spare()));
        let n = self.info_data.notices.as_ref().map_or(0, Vec::len);
        self.scene.apply(self.tab, n, &self.plan, self.scrolled, animate)?;
        self.point_at()
    }
    /// Realce, etiqueta e anel de acordo com o ponteiro e o teclado.
    fn point_at(&mut self) -> Result<()> {
        let under_pointer = match &self.pressed {
            Some((id, _)) => self.plan.chunk(id),
            None => self.pointer.and_then(|(x, y)| self.plan.at_place(x, y, self.scrolled)),
        };
        self.scene.highlight(under_pointer)?;
        let focused = self.focused.as_ref().and_then(|f| self.plan.chunk(f)).filter(|p| p.target.is_some());
        self.scene.ring_it(focused)?;
        let hint = under_pointer.or(focused).and_then(|p| {
            let Id::Icon(id) = &p.id else { return None };
            let t = &self.info_data.tray.iter().find(|b| b.id == *id)?.hint;
            let t = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
            let top_y = self.scene.ret(self.plan.height);
            (!t.is_empty()).then(|| (t, p.area.offset(0.0, self.plan.shifts(p.zone, self.scrolled)).scale(self.scene.amb.scale).offset(top_y.x, top_y.y)))
        });
        self.scene.hint(hint)
    }
    fn scrolls(&mut self, z: Zone, put: f32, animate: bool) -> Result<()> {
        let (c, l) = (self.plan.body, self.plan.list);
        // No fim da lista, a roda passa a mexer no miolo.
        let before = self.scrolled;
        if z == Zone::List {
            self.scrolled.1 = (self.scrolled.1 + put).clamp(0.0, l.spare());
        }
        if self.scrolled == before {
            self.scrolled.0 = (self.scrolled.0 + put).clamp(0.0, c.spare());
        }
        if self.scrolled == before {
            return Ok(());
        }
        // Enquanto a lista anda sob o ponteiro parado, o realce não deve correr de cartão em cartão.
        self.pointer = None;
        self.show_scroll(animate)
    }
    fn show_scroll(&mut self, animate: bool) -> Result<()> {
        self.scene.scroll_by(&self.plan, self.scrolled, if animate { scene::scroll_spring(&self.scene.motion) } else { None })?;
        self.scene.parts_list(&self.plan, self.scrolled, None, false)?;
        self.point_at()
    }
    /// Dá o teclado a uma peça e a traz para a vista.
    fn focus(&mut self, id: Id) -> Result<()> {
        if let Some(p) = self.plan.chunk(&id) {
            let (z, a) = (p.zone, p.area);
            let (c, l) = (self.plan.body, self.plan.list);
            if z == Zone::List {
                self.scrolled.1 = l.show(self.scrolled.1, a.y, a.h);
                self.scrolled.0 = c.show(self.scrolled.0, l.y + a.y - self.scrolled.1, a.h);
            } else if z == Zone::Body {
                self.scrolled.0 = c.show(self.scrolled.0, a.y, a.h);
            }
        }
        self.pointer = None;
        self.focused = Some(id);
        self.show_scroll(true)
    }
    /// O valor que está à mostra.
    fn value(&self, c: &Ctl) -> Option<f32> {
        match &self.plan.chunk(&Id::Ctl(c.clone()))?.drawing {
            plan::Drawing::Slider { value, .. } => Some(*value),
            _ => None,
        }
    }
    /// O pedido a mandar. O pulo da música já vale aqui, para a barra seguir dali.
    fn request(&mut self, c: Ctl, v: f32) -> PanelAction {
        PanelAction::ControlCommand(match c {
            Ctl::Volume => ControlCommand::Volume(v),
            Ctl::Mic => ControlCommand::Mic(v),
            Ctl::Brightness => ControlCommand::Brightness(v),
            Ctl::Program(id) => ControlCommand::ProgramVolume(id, v),
            Ctl::Time => {
                let s = v * self.info_data.controls.music.as_ref().map_or(0.0, |m| m.duration);
                self.music = (s, Instant::now());
                self.jumped = Some(Instant::now());
                self.hands.forget(&Ctl::Time);
                ControlCommand::SwitchTo(s)
            }
        })
    }
}

fn window(class_name: PCWSTR, proc: WNDPROC, style_of: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: proc, hInstance: inst, lpszClassName: class_name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&c) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        let h = CreateWindowExW(style_of | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class_name, w!("Painel da Doca"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &sim as *const BOOL as _, 4);
        Ok(h)
    }
}

impl Panel {
    /// Na thread da interface. As ações saem por `action`, que não pode chamar o painel de volta na hora.
    pub fn fresh(gfx: &Rc<Gfx>, action: Rc<dyn Fn(PanelAction)>) -> Result<Panel> {
        let amb = Ambience::read((0, 0), None, gfx.generation())?;
        let _dpi = Dpi::fresh();
        unsafe {
            // WS_EX_LAYERED é o que faz o clique passar também para janelas de outros programas.
            let view = window(w!("DocaPainelVista"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)?;
            let input_window = window(w!("DocaPainel"), Some(receives), WINDOW_EX_STYLE(0)).inspect_err(|_| {
                let _ = DestroyWindow(view);
            })?;
            let assembles = || -> Result<Panel> {
                let sim = BOOL(1);
                DwmSetWindowAttribute(view, DWMWA_USE_HOSTBACKDROPBRUSH, &sim as *const _ as _, 4)?;
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(view, true)?;
                let root = gfx.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let scene = Scene::new_one(gfx, amb)?;
                root.Children()?.InsertAtTop(&scene.stage)?;
                let st = State {
                    scene,
                    corner: (0, 0, false),
                    tab: Tab::ControlState,
                    info_data: InfoData { notices: Some(vec![]), ..Default::default() },
                    music: (0.0, Instant::now()),
                    jumped: None,
                    outputs: false,
                    inputs: false,
                    wireless: None,
                    month: 0,
                    start: 0,
                    plan: Plan::default(),
                    scrolled: (0.0, 0.0),
                    fine: None,
                    hands: Hands::default(),
                    pointer: None,
                    pressed: None,
                    focused: None,
                    swallows: false,
                };
                Ok(Panel {
                    d: Rc::new(Internal {
                        gfx: gfx.clone(),
                        action: action.clone(),
                        view,
                        input_window,
                        root,
                        _target: target,
                        theme: Cell::new(None),
                        discreet: Cell::new(false),
                        before: Cell::new(HWND::default()),
                        warn: Cell::new(false),
                        is_open: Cell::new(None),
                        st: RefCell::new(st),
                    }),
                })
            };
            let panel = assembles().inspect_err(|_| {
                let _ = DestroyWindow(view);
                let _ = DestroyWindow(input_window);
            })?;
            SetWindowLongPtrW(input_window, GWLP_USERDATA, Rc::as_ptr(&panel.d) as isize);
            Ok(panel)
        }
    }

    /// Os dados podem chegar com ele aberto ou fechado.
    pub fn controls(&self, c: &ControlState) {
        {
            let e = &mut *self.d.st.borrow_mut();
            if e.info_data.controls == *c {
                return;
            }
            let now = Instant::now();
            // Só a música que mudou traz uma posição nova; igual, ela continua andando sozinha.
            if e.info_data.controls.music != c.music {
                if let Some(m) = &c.music {
                    let same = e.info_data.controls.music.as_ref().is_some_and(|v| v.title == m.title && v.artist == m.artist);
                    let jumping = e.jumped.is_some_and(|t| now < t + Duration::from_millis(1500));
                    let current = e.position(now);
                    e.music = (if same && jumping && (m.position - current).abs() > 2.0 { current } else { m.position }, now);
                }
            }
            if let Some(v) = c.volume {
                e.hands.arrived(&Ctl::Volume, v.level);
            }
            if let Some(m) = c.mic {
                e.hands.arrived(&Ctl::Mic, m.level);
            }
            if let Some(b) = c.brightness {
                e.hands.arrived(&Ctl::Brightness, b);
            }
            for p in &c.programs {
                e.hands.arrived(&Ctl::Program(p.id.clone()), p.level);
            }
            e.info_data.controls = c.clone();
        }
        self.d.did_arrive(Tab::ControlState);
    }
    pub fn tray(&self, icons: &[TrayIcon]) {
        {
            let d = &mut self.d.st.borrow_mut().info_data;
            if d.tray == icons {
                return;
            }
            d.tray = icons.to_vec();
        }
        self.d.did_arrive(Tab::ControlState);
    }
    /// `None`: o Windows não deixou ler as notificações.
    pub fn notices(&self, notices: Option<&[Notice]>) {
        {
            let d = &mut self.d.st.borrow_mut().info_data;
            if d.notices.as_deref() == notices {
                return;
            }
            d.notices = notices.map(<[_]>::to_vec);
        }
        self.d.did_arrive(Tab::Notices);
    }

    /// Mostra a lista do Wi-Fi, no painel já aberto nos controles. Devolve se ela já não estava à vista.
    pub fn show_wifi(&self) -> bool {
        let was = self.d.st.borrow_mut().wireless.replace(Wireless::Wifi);
        self.d.arrange(true);
        was != Some(Wireless::Wifi)
    }
    /// Encosta neste canto da tela, em pixels físicos: a direita, e o fundo do painel, ou o topo se ele `goes_down`.
    pub fn open(&self, tab: Tab, corner: (i32, i32, bool)) {
        let d = &self.d;
        let ja = d.is_open.get().is_some();
        if ja && self.d.st.borrow().corner == corner {
            return d.swaps(tab);
        }
        {
            let e = &mut *d.st.borrow_mut();
            e.corner = corner;
            if !ja {
                (e.outputs, e.inputs, e.wireless, e.month, e.scrolled, e.focused, e.pointer) = (false, false, None, 0, (0.0, 0.0), None, None);
                e.start = calendar::start();
            }
            if e.tab != tab {
                (e.tab, e.scrolled, e.focused) = (tab, (0.0, 0.0), None);
            }
        }
        d.warn.set(false);
        d.is_open.set(Some(tab));
        d.check_ambience(false);
        d.arrange(ja);
        if ja {
            return;
        }
        let from_scratch = unsafe { !IsWindowVisible(d.view).as_bool() };
        unsafe {
            let _ = KillTimer(Some(d.input_window), HIDE);
            let _ = ShowWindow(d.view, SW_SHOWNOACTIVATE);
            if d.discreet.get() {
                let _ = ShowWindow(d.input_window, SW_SHOWNOACTIVATE);
            } else {
                d.before.set(GetForegroundWindow());
                let _ = ShowWindow(d.input_window, SW_SHOW);
                let _ = SetForegroundWindow(d.input_window);
                let _ = SetFocus(Some(d.input_window));
            }
        }
        // Se o foco escapou enquanto a janela aparecia, ele já está fechando.
        if d.is_open.get().is_some() {
            let _ = d.st.borrow().scene.go_in(from_scratch);
        }
    }
    pub fn close(&self) {
        self.d.close();
    }
    pub fn is_open(&self) -> Option<Tab> {
        self.d.is_open.get()
    }
    /// O monitor, a escala ou o tema mudaram: refaz medidas, vidro e pintura.
    pub fn rebuild(&self) {
        let d = &self.d;
        d.width_px();
        d.gfx.recover();
        d.check_ambience(true);
        if d.is_open.get().is_some() {
            d.arrange(false);
            let _ = d.st.borrow().scene.go_in(false);
        }
    }

    /// Só para o exemplo: escolhe o tema sem mexer no do sistema e, se `discreet`, não toma o teclado.
    #[doc(hidden)]
    pub fn force(&self, is_dark: Option<bool>, discreet: bool) {
        self.d.theme.set(is_dark);
        self.d.discreet.set(discreet);
        self.rebuild();
    }
    /// Só para o exemplo: a janela que recebe o ponteiro e o retângulo do painel na tela.
    #[doc(hidden)]
    pub fn window(&self) -> (Window, RECT) {
        let mut r = RECT::default();
        let _dpi = Dpi::fresh();
        let _ = unsafe { GetWindowRect(self.d.input_window, &mut r) };
        (self.d.input_window.0 as Window, r)
    }
    /// Só para o exemplo: o meio de uma peça, pelo nome de depuração, na janela que recebe o ponteiro.
    #[doc(hidden)]
    pub fn middle(&self, name: &str) -> Option<(i32, i32)> {
        let e = self.d.st.borrow();
        let p = e.plan.parts_list.iter().find(|p| format!("{:?}", p.id) == name)?;
        let a: Rect = p.area.offset(0.0, e.plan.shifts(p.zone, e.scrolled)).scale(e.scene.amb.scale);
        Some((a.cx() as i32, a.cy() as i32))
    }
    /// Só para o exemplo: quantas peças já foram pintadas.
    #[doc(hidden)]
    pub fn paintings(&self) -> u32 {
        self.d.st.borrow().scene.paintings
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.input_window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.input_window);
            let _ = DestroyWindow(self.d.view);
        }
    }
}

impl Internal {
    fn act(&self, a: PanelAction) {
        (self.action)(a)
    }
    fn clock(&self, id: usize, ms: Option<u32>) {
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(self.input_window), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.input_window), id);
                }
            }
        }
    }

    /// Troca a cena se o monitor, a escala, o tema ou a placa mudaram, ou se `always`.
    fn check_ambience(&self, always: bool) {
        let e = &mut *self.st.borrow_mut();
        let Ok(amb) = Ambience::read((e.corner.0 - 1, e.corner.1 - 1), self.theme.get(), self.gfx.generation()) else { return };
        if !always && amb == e.scene.amb {
            return;
        }
        // Se algo falhar, a cena antiga continua.
        let new_one = Scene::new_one(&self.gfx, amb).and_then(|c| {
            let children = self.root.Children()?;
            children.RemoveAll()?;
            children.InsertAtTop(&c.stage)?;
            Ok(c)
        });
        if let Ok(c) = new_one {
            e.scene = c;
        }
    }

    /// Refaz o plano e põe as janelas no lugar dele.
    fn arrange(&self, animate: bool) {
        let (view, r, radius, missing) = {
            let e = &mut *self.st.borrow_mut();
            let view = e.scene.dock_edges(e.corner).unwrap_or_default();
            let _ = e.redo(animate);
            let plays = e.tab == Tab::ControlState && e.info_data.controls.music.as_ref().is_some_and(|m| m.playing && m.duration > 0.0);
            self.clock(TIME, plays.then_some(500));
            (view, e.scene.ret(e.plan.height), (plan::RADIUS * 2.0 * e.scene.amb.scale) as i32, e.scene.has_remains())
        };
        if missing {
            self.clock(CLEANUP, Some(300));
        }
        let _dpi = Dpi::fresh();
        let (x, y, w, h) = (view.0 + r.x as i32, view.1 + r.y as i32, r.w as i32, r.h as i32);
        unsafe {
            let mode = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let mut was = RECT::default();
            let _ = GetWindowRect(self.view, &mut was);
            if (was.left, was.top, was.right - was.left, was.bottom - was.top) != view || !IsWindowVisible(self.view).as_bool() {
                let _ = SetWindowPos(self.view, Some(HWND_TOPMOST), view.0, view.1, view.2, view.3, mode);
            }
            let _ = GetWindowRect(self.input_window, &mut was);
            if was == (RECT { left: x, top: y, right: x + w, bottom: y + h }) {
                return;
            }
            let _ = SetWindowPos(self.input_window, Some(HWND_TOPMOST), x, y, w, h, mode);
            // Os cantos de fora do vidro não são dele. Aceita, a região passa a ser do sistema.
            let g = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
            if SetWindowRgn(self.input_window, Some(g), false) == 0 {
                let _ = DeleteObject(g.into());
            }
        }
    }

    fn did_arrive(&self, tab: Tab) {
        // O número de avisos aparece nas duas abas.
        if self.is_open.get().is_some_and(|a| a == tab || tab == Tab::Notices) {
            self.arrange(true);
        }
    }

    fn swaps(&self, tab: Tab) {
        if self.is_open.replace(Some(tab)) == Some(tab) {
            return;
        }
        self.width_px();
        {
            let e = &mut *self.st.borrow_mut();
            (e.tab, e.scrolled, e.outputs, e.inputs, e.month) = (tab, (0.0, 0.0), false, false, 0);
            // As abas existem nas duas folhas; o resto, não.
            e.focused = e.focused.take().filter(|f| matches!(f, Id::Tab(_)));
        }
        self.arrange(true);
    }

    fn close(&self) {
        if self.is_open.take().is_none() {
            return;
        }
        self.width_px();
        self.warn.set(true);
        let time = {
            let e = &mut *self.st.borrow_mut();
            (e.pointer, e.focused) = (None, None);
            let _ = e.scene.hint(None);
            e.scene.quit().unwrap_or_default()
        };
        self.clock(TIME, None);
        // Uns quadros a mais, para a janela não sumir antes do fim.
        self.clock(HIDE, Some(time.as_millis() as u32 + 20));
        unsafe {
            let before = self.before.take();
            if GetForegroundWindow() == self.input_window && !before.is_invalid() {
                let _ = SetForegroundWindow(before);
            }
            let _ = ShowWindow(self.input_window, SW_HIDE);
            // Pelo correio: quem chamou `close` pode estar com o próprio estado emprestado.
            let _ = PostMessageW(Some(self.input_window), WARN, WPARAM(0), LPARAM(0));
        }
    }
    fn hide(&self) {
        self.clock(HIDE, None);
        if self.is_open.get().is_some() {
            return;
        }
        self.clock(CLEANUP, None);
        unsafe {
            let _ = ShowWindow(self.view, SW_HIDE);
        }
        self.st.borrow_mut().scene.empty_out();
        self.gfx.trim();
    }

    /// Solta o que estiver apertado. O último valor de um arraste interrompido ainda sai.
    fn width_px(&self) {
        let (lets_go, end) = {
            let e = &mut *self.st.borrow_mut();
            let lets_go = e.pressed.take().is_some();
            let _ = e.scene.press_down(false);
            let end = e.hands.drop_on(Instant::now());
            (lets_go, end.map(|(c, v)| e.request(c, v)))
        };
        if lets_go {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if let Some(a) = end {
            self.act(a);
        }
    }

    fn changes(&self, c: &Ctl, v: f32) {
        let leaves_out = {
            let e = &mut *self.st.borrow_mut();
            let v = v.clamp(0.0, 1.0);
            let leaves_out = e.hands.move_by(c, v, Instant::now());
            let _ = e.redo(true);
            leaves_out.then(|| e.request(c.clone(), v))
        };
        self.clock(HAND, Some(hand::BETWEEN.as_millis() as u32));
        if let Some(a) = leaves_out {
            self.act(a);
        }
    }
    /// Um passo de roda ou de seta.
    fn step(&self, c: &Ctl, n: f32) {
        let v = {
            let e = self.st.borrow();
            let step = match (c, &e.info_data.controls.music) {
                (Ctl::Time, Some(m)) if m.duration > 0.0 => 5.0 / m.duration,
                _ => STEP,
            };
            e.value(c).map(|v| v + n * step)
        };
        if let Some(v) = v {
            self.changes(c, v);
        }
    }
    fn drag_to(&self, c: &Ctl, x: f32) {
        let v = {
            let e = self.st.borrow();
            let fine = !matches!(c, Ctl::Volume | Ctl::Mic | Ctl::Brightness);
            e.plan.chunk(&Id::Ctl(c.clone())).map(|p| plan::value_at(p.area, fine, x))
        };
        if let Some(v) = v {
            self.changes(c, v);
        }
    }

    fn logical(&self, p: (i32, i32)) -> (f32, f32) {
        let k = self.st.borrow().scene.amb.scale;
        (p.0 as f32 / k, p.1 as f32 / k)
    }
    fn pointer_moves(&self, p: (i32, i32)) {
        let (x, y) = self.logical(p);
        let held = {
            let e = &mut *self.st.borrow_mut();
            e.pointer = Some((x, y));
            match &e.pressed {
                Some((Id::Ctl(c), _)) => Some(c.clone()),
                Some(_) => None,
                None => {
                    e.focused = None;
                    let _ = e.point_at();
                    None
                }
            }
        };
        if let Some(c) = held {
            return self.drag_to(&c, x);
        }
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input_window, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
    fn goes_down(&self, p: (i32, i32), button: u32) {
        let (x, y) = self.logical(p);
        let ctl = {
            let e = &mut *self.st.borrow_mut();
            if e.pressed.is_some() {
                return;
            }
            let Some(id) = e.plan.at_place(x, y, e.scrolled).map(|p| p.id.clone()) else { return };
            e.focused = None;
            e.swallows = false;
            let ctl = match &id {
                Id::Ctl(c) if button == WM_LBUTTONDOWN => Some(c.clone()),
                _ => None,
            };
            e.hands.held_one = ctl.clone();
            e.pressed = Some((id, button));
            let _ = e.point_at().and_then(|_| e.scene.press_down(true));
            ctl
        };
        unsafe {
            SetCapture(self.input_window);
        }
        if let Some(c) = ctl {
            self.drag_to(&c, x);
        }
    }
    fn rises(&self, p: (i32, i32), button: u32) {
        let (x, y) = self.logical(p);
        let id = {
            let e = self.st.borrow();
            let Some((id, _)) = e.pressed.as_ref().filter(|a| a.1 == button) else { return };
            let the_same = e.plan.at_place(x, y, e.scrolled).is_some_and(|p| p.id == *id);
            (the_same && !e.swallows).then(|| id.clone())
        };
        self.width_px();
        {
            let e = &mut *self.st.borrow_mut();
            e.swallows = false;
            let _ = e.point_at();
        }
        match id {
            Some(Id::Icon(i)) => self.tray(i, if button == WM_RBUTTONDOWN { Button::RightButton } else { Button::LeftButton }, p),
            Some(id) if button == WM_LBUTTONDOWN => self.active(id),
            _ => {}
        }
    }
    fn double(&self, p: (i32, i32)) {
        self.goes_down(p, WM_LBUTTONDOWN);
        let i = {
            let e = &mut *self.st.borrow_mut();
            let Some((Id::Icon(i), _)) = &e.pressed else { return };
            e.swallows = true;
            i.clone()
        };
        self.tray(i, Button::Double, p);
    }
    /// O programa pode tomar o foco dentro desta chamada, o que fecha o painel no meio dela; nada está emprestado.
    fn tray(&self, id: String, b: Button, p: (i32, i32)) {
        let mut t = POINT { x: p.0, y: p.1 };
        unsafe {
            let _ = ClientToScreen(self.input_window, &mut t);
        }
        self.act(PanelAction::Tray(id, b, t.x, t.y));
    }

    fn active(&self, id: Id) {
        let control = |c| self.act(PanelAction::ControlCommand(c));
        match id {
            Id::Tab(a) => self.swaps(a),
            Id::Previous => control(ControlCommand::Previous),
            Id::PlayIt => control(ControlCommand::PlayPause),
            Id::NextOne => control(ControlCommand::NextOne),
            Id::Muted => control(ControlCommand::ToggleMute),
            Id::MicMuted => control(ControlCommand::ToggleMicMute),
            Id::ProgramMuted(p) => control(ControlCommand::ProgramMuted(p)),
            Id::CurrentOutput => {
                let e = &mut *self.st.borrow_mut();
                e.outputs = !e.outputs;
            }
            Id::Output(s) => {
                {
                    let e = &mut *self.st.borrow_mut();
                    e.outputs = false;
                    e.focused = e.focused.take().map(|_| Id::CurrentOutput);
                }
                control(ControlCommand::UseOutput(s));
            }
            Id::CurrentInput => {
                let e = &mut *self.st.borrow_mut();
                e.inputs = !e.inputs;
            }
            Id::InputWindow(s) => {
                {
                    let e = &mut *self.st.borrow_mut();
                    e.inputs = false;
                    e.focused = e.focused.take().map(|_| Id::CurrentInput);
                }
                control(ControlCommand::UseInput(s));
            }
            Id::Month | Id::MonthFirst | Id::MonthAfter => {
                let e = &mut *self.st.borrow_mut();
                e.month = match id {
                    Id::MonthFirst => e.month - 1,
                    Id::MonthAfter => e.month + 1,
                    _ => 0,
                };
            }
            Id::Clear => self.act(PanelAction::ClearNotices),
            Id::Remove(n) => self.act(PanelAction::RemoveNotice(n)),
            Id::Notice(n) => {
                let a = self.st.borrow().info_data.notices.iter().flatten().find(|a| a.id == n).cloned();
                if let Some(a) = a {
                    self.act(PanelAction::OpenNotice(a));
                    self.close();
                }
            }
            Id::Open(r) => {
                let e = &mut *self.st.borrow_mut();
                e.wireless = (e.wireless != Some(r)).then_some(r);
            }
            Id::TurnOn(r) => {
                // Já vale aqui: a leitura de verdade chega em seguida.
                let sim = {
                    let c = &mut self.st.borrow_mut().info_data.controls;
                    let enabled = match r {
                        Wireless::Wifi => c.wifi.as_mut().map(|w| &mut w.enabled),
                        Wireless::Bluetooth => c.bluetooth.as_mut().map(|b| &mut b.enabled),
                    };
                    let Some(enabled) = enabled else { return };
                    *enabled = !*enabled;
                    *enabled
                };
                control(if r == Wireless::Wifi { ControlCommand::TurnOnWifi(sim) } else { ControlCommand::TurnOnBluetooth(sim) });
            }
            Id::Network(name) => {
                let network = self.st.borrow().info_data.controls.wifi.iter().flat_map(|w| w.networks.iter().flatten()).find(|r| r.name == name).cloned();
                match network {
                    Some(r) if r.is_connected => control(ControlCommand::DisconnectWifi),
                    Some(WifiNetwork { profile: Some(p), .. }) => control(ControlCommand::ConnectWifi(p)),
                    _ => {
                        self.act(PanelAction::OpenSetting(NETWORKS));
                        self.close();
                    }
                }
            }
            Id::Device(id) => {
                let connected = self.st.borrow().info_data.controls.bluetooth.iter().flat_map(|b| &b.devices).find(|a| a.id == id).is_some_and(|a| a.connected);
                control(ControlCommand::ConnectBluetooth(id, !connected));
            }
            Id::More(r) => {
                self.act(PanelAction::OpenSetting(if r == Wireless::Wifi { "ms-settings:network-wifi" } else { "ms-settings:bluetooth" }));
                self.close();
            }
            Id::PermitLocal => {
                self.act(PanelAction::OpenSetting(LOCAL));
                self.close();
            }
            Id::Shortcut(i) => {
                self.act(PanelAction::OpenSetting(plan::SHORTCUTS[i].2));
                self.close();
            }
            Id::Permit => {
                self.act(PanelAction::OpenSetting(PRIVACY));
                self.close();
            }
            _ => return,
        }
        if self.is_open.get().is_some() {
            self.arrange(true);
        }
    }

    fn key(&self, vk: VIRTUAL_KEY) -> bool {
        let focused = self.st.borrow().focused.clone();
        let held = self.st.borrow().pressed.is_some();
        match vk {
            VK_ESCAPE => self.close(),
            _ if held => {}
            VK_TAB => {
                let comes_back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let e = &mut *self.st.borrow_mut();
                if let Some(i) = e.plan.following(focused.as_ref(), comes_back) {
                    let _ = e.focus(i);
                }
            }
            VK_LEFT | VK_RIGHT if matches!(focused, Some(Id::Ctl(_))) => {
                if let Some(Id::Ctl(c)) = &focused {
                    self.step(c, if vk == VK_LEFT { -1.0 } else { 1.0 });
                }
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let (dx, dy) = match vk {
                    VK_LEFT => (-1.0, 0.0),
                    VK_RIGHT => (1.0, 0.0),
                    VK_UP => (0.0, -1.0),
                    _ => (0.0, 1.0),
                };
                let e = &mut *self.st.borrow_mut();
                let goes = match &focused {
                    Some(f) if e.plan.chunk(f).is_some() => e.plan.neighbor(f, dx, dy),
                    _ => e.plan.following(None, false),
                };
                if let Some(i) = goes {
                    let _ = e.focus(i);
                }
            }
            VK_PRIOR | VK_NEXT => {
                let missing = {
                    let e = &mut *self.st.borrow_mut();
                    let z = if e.plan.list.spare() > 0.0 { Zone::List } else { Zone::Body };
                    let put = if z == Zone::List { e.plan.list.h } else { e.plan.body.h } * 0.85;
                    let _ = e.scrolls(z, if vk == VK_PRIOR { -put } else { put }, true);
                    e.scene.has_remains()
                };
                if missing {
                    self.clock(CLEANUP, Some(300));
                }
            }
            VK_RETURN | VK_SPACE | VK_APPS => {
                let Some(f) = focused else { return true };
                let Id::Icon(i) = f else {
                    if vk != VK_APPS {
                        self.active(f);
                    }
                    return true;
                };
                let p = {
                    let e = self.st.borrow();
                    let Some(p) = e.plan.chunk(&Id::Icon(i.clone())) else { return true };
                    let a = p.area.offset(0.0, e.plan.shifts(p.zone, e.scrolled)).scale(e.scene.amb.scale);
                    (a.cx() as i32, a.cy() as i32)
                };
                self.tray(i, if vk == VK_APPS { Button::RightButton } else { Button::LeftButton }, p);
            }
            VK_DELETE => {
                if let Some(Id::Notice(n) | Id::Remove(n)) = focused {
                    self.act(PanelAction::RemoveNotice(n));
                }
            }
            _ => return false,
        }
        true
    }

    fn wheel(&self, screen: (i32, i32), delta: i32) {
        let n = delta as f32 / WHEEL_DELTA as f32;
        let mut p = POINT { x: screen.0, y: screen.1 };
        unsafe {
            let _ = ScreenToClient(self.input_window, &mut p);
        }
        let (x, y) = self.logical((p.x, p.y));
        let (ctl, missing) = {
            let e = &mut *self.st.borrow_mut();
            if e.pressed.is_some() {
                return;
            }
            match e.plan.at_place(x, y, e.scrolled).map(|p| &p.id) {
                Some(Id::Ctl(c)) => (Some(c.clone()), false),
                _ => {
                    let now = Instant::now();
                    if delta % WHEEL_DELTA as i32 != 0 {
                        e.fine = Some(now);
                    }
                    let fine = e.fine.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(150));
                    let z = e.plan.zone_at(y, e.scrolled);
                    let _ = e.scrolls(z, -n * SCROLLS, !fine);
                    (None, e.scene.has_remains())
                }
            }
        };
        if missing {
            self.clock(CLEANUP, Some(300));
        }
        if let Some(ctl) = ctl {
            self.step(&ctl, n);
        }
    }

    fn time(&self, id: usize) {
        match id {
            HIDE => self.hide(),
            CLEANUP => {
                self.clock(CLEANUP, None);
                self.st.borrow_mut().scene.cleanup();
            }
            TIME => {
                let _ = self.st.borrow_mut().redo(true);
            }
            HAND => {
                let now = Instant::now();
                let (actions, blank) = {
                    let e = &mut *self.st.borrow_mut();
                    let v = e.hands.overdue(now);
                    let actions: Vec<_> = v.into_iter().map(|(c, v)| e.request(c, v)).collect();
                    // Sem confirmação, volta a valer o que o sistema diz.
                    if e.hands.run_out(now) && self.is_open.get().is_some() {
                        let _ = e.redo(true);
                    }
                    (actions, e.hands.blank())
                };
                if blank {
                    self.clock(HAND, None);
                }
                actions.into_iter().for_each(|a| self.act(a));
            }
            _ => {}
        }
    }

    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let point = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
        match m {
            WM_TIMER => self.time(wp.0),
            WARN => {
                if self.warn.replace(false) {
                    self.act(PanelAction::DidClose);
                }
            }
            WM_CLOSE => self.close(),
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => {
                if !self.discreet.get() {
                    // Quem tomou a frente, talvez o menu de um ícone, fica com ela.
                    self.before.take();
                    self.close();
                }
            }
            // Enquanto some, não reage a mais nada.
            _ if self.is_open.get().is_none() => return None,
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(wp.0 as u16)).then_some(LRESULT(0)),
            WM_MOUSEMOVE => self.pointer_moves(point),
            WM_MOUSELEAVE => {
                let e = &mut *self.st.borrow_mut();
                if e.pressed.is_none() {
                    e.pointer = None;
                    let _ = e.point_at();
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => self.goes_down(point, m),
            WM_LBUTTONDBLCLK => self.double(point),
            WM_RBUTTONDBLCLK => self.goes_down(point, WM_RBUTTONDOWN),
            WM_LBUTTONUP => self.rises(point, WM_LBUTTONDOWN),
            WM_RBUTTONUP => self.rises(point, WM_RBUTTONDOWN),
            // Só chega com algo ainda apertado se outro tomou o ponteiro no meio.
            WM_CAPTURECHANGED => {
                if self.st.try_borrow().is_ok_and(|e| e.pressed.is_some()) {
                    self.width_px();
                }
            }
            WM_MOUSEWHEEL => self.wheel(point, (wp.0 >> 16) as i16 as i32),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn default_one(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(w, m, wp, lp)
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Internal;
    if !p.is_null() {
        // Uma ação pode soltar o painel; esta cópia o segura até o fim da mensagem.
        Rc::increment_strong_count(p);
        let d = Rc::from_raw(p);
        if let Some(r) = d.message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}
