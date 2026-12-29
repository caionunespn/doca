//! As janelas abertas: lista, ações e aviso de mudanças.
use doca_i18n::t;
use doca_types::{Snap, Window, WindowInfo};
use std::{cell::Cell, ffi::c_void, path::PathBuf, sync::Mutex, thread::JoinHandle};
use windows::core::{w, Owned, BOOL, BSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::{EnhancedStorage::PKEY_AppUserModel_ID, Packaging::Appx::GetApplicationUserModelId};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

mod space;
pub use space::{placement, put_back, stack_up};

/// As janelas na ordem em que apareceram. Uma que se escondeu guarda o lugar enquanto existir.
static ORDER: Mutex<Vec<Window>> = Mutex::new(Vec::new());

fn hwnd(j: Window) -> HWND {
    HWND(j as *mut c_void)
}

pub fn enumerate_all() -> Vec<WindowInfo> {
    let mut top_y: Vec<Window> = vec![];
    // SAFETY: `note_down` só usa o ponteiro durante a chamada, e `top_y` vive mais que ela.
    let whole = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) }.is_ok();
    // SAFETY: consultas sem ponteiros.
    let front = unsafe { GetForegroundWindow() };
    // Com um diálogo na frente, a janela dona dele é que conta como ativa.
    let owner_window = unsafe { GetAncestor(front, GA_ROOTOWNER) };
    let found_ones: Vec<WindowInfo> = top_y.iter().filter_map(|&j| read(j, front, owner_window)).collect();

    let mut order = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    let seen_ones: Vec<Window> = found_ones.iter().map(|a| a.id).collect();
    // Uma enumeração que falhou no meio não prova que as outras sumiram, mas IsWindow prova.
    update_order(&mut order, &seen_ones, |j| (whole && top_y.contains(&j)) || unsafe { IsWindow(Some(hwnd(j))) }.as_bool());
    let mut found_ones = found_ones;
    found_ones.sort_by_key(|a| order.iter().position(|&j| j == a.id));
    found_ones
}

/// Todas as do topo, da frente para trás.
pub fn in_z_order() -> Vec<Window> {
    let mut top_y: Vec<Window> = vec![];
    // SAFETY: `note_down` só usa o ponteiro durante a chamada, e `top_y` vive mais que ela.
    let _ = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) };
    top_y
}

unsafe extern "system" fn note_down(h: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `enumerate_all` passa o endereço de um Vec vivo.
    unsafe { &mut *(list.0 as *mut Vec<Window>) }.push(h.0 as Window);
    TRUE
}

fn update_order(order: &mut Vec<Window>, seen_ones: &[Window], does_exist: impl Fn(Window) -> bool) {
    order.retain(|&j| does_exist(j));
    for j in seen_ones {
        if !order.contains(j) {
            order.push(*j);
        }
    }
}

/// O que decide se uma janela ganha botão.
#[derive(Clone, Copy)]
struct InfoData<'a> {
    visible: bool,
    owned: bool,
    ex_style: WINDOW_EX_STYLE,
    /// Escondida pelo DWM: outra área de trabalho virtual, ou app da Loja suspenso.
    cloaked: bool,
    title: &'a str,
    class_name: &'a str,
    own_one: bool,
}

fn deserves_button(d: &InfoData) -> bool {
    let app = d.ex_style.contains(WS_EX_APPWINDOW);
    d.visible
        && !d.own_one
        && !d.cloaked
        && (!d.owned || app)
        && !d.ex_style.contains(WS_EX_TOOLWINDOW)
        && (!d.ex_style.contains(WS_EX_NOACTIVATE) || app)
        && !d.title.is_empty()
        && !matches!(d.class_name, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | CORE)
}

/// Janela interna dos apps da Loja. Solta no topo, é peça do sistema (menu Iniciar, teclado de toque).
const CORE: &str = "Windows.UI.Core.CoreWindow";

fn read(j: Window, front: HWND, owner_window: HWND) -> Option<WindowInfo> {
    let h = hwnd(j);
    // SAFETY: consultas por HWND, que falham sem dano se a janela já morreu; os buffers são locais.
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        // GetWindowText esperaria um processo travado; esta lê o texto guardado no kernel.
        let mut text = [0u16; 512];
        let n = InternalGetWindowText(h, &mut text).max(0) as usize;
        let title = String::from_utf16_lossy(&text[..n]);
        let class_name = class_name(h);
        let pid = process_of(h);
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let info_data = InfoData {
            visible: true,
            owned: GetWindow(h, GW_OWNER).is_ok_and(|d| !d.is_invalid()),
            ex_style: WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32),
            cloaked: cloaked != 0,
            title: &title,
            class_name: &class_name,
            own_one: pid == GetCurrentProcessId(),
        };
        if !deserves_button(&info_data) {
            return None;
        }
        let of_window = window_aumid(h);
        let real = if class_name == "ApplicationFrameWindow" { uwp_process(h, of_window.as_deref()) } else { Some(pid) };
        let (exe, of_package) = real.map(of_process).unwrap_or_default();
        Some(WindowInfo { id: j, title, exe, aumid: of_window.or(of_package), minimized: IsIconic(h).as_bool(), active: h == front || h == owner_window })
    }
}

fn class_name(h: HWND) -> String {
    let mut name = [0u16; 256];
    // SAFETY: o buffer é local.
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

fn process_of(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` é local.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn window_aumid(h: HWND) -> Option<String> {
    // SAFETY: a interface devolvida é nossa e solta no fim.
    let value = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h).ok()?.GetValue(&PKEY_AppUserModel_ID).ok()? };
    BSTR::try_from(&value).ok().map(|s| s.to_string()).filter(|s| !s.is_empty())
}

/// O executável e o AUMID do pacote de um processo.
fn of_process(pid: u32) -> (Option<PathBuf>, Option<String>) {
    // SAFETY: o handle é fechado aqui, e os tamanhos passados são os dos buffers.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let exe = exe.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])));
        let mut n = buf.len() as u32;
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(buf.as_mut_ptr())));
        // O tamanho devolvido conta o zero final.
        let aumid = (r == ERROR_SUCCESS && n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]));
        let _ = CloseHandle(p);
        (exe, aumid)
    }
}

/// O processo do app dentro de uma moldura do ApplicationFrameHost.
fn uwp_process(frame: HWND, aumid: Option<&str>) -> Option<u32> {
    if let Some(&inside) = core_windows(Some(frame)).first() {
        return Some(process_of(inside));
    }
    // Minimizado, o CoreWindow sai da moldura e fica solto no topo; o AUMID diz de quem ele é.
    let aumid = aumid?;
    core_windows(None).into_iter().map(process_of).find(|&p| of_process(p).1.is_some_and(|a| a.eq_ignore_ascii_case(aumid)))
}

fn core_windows(parent: Option<HWND>) -> Vec<HWND> {
    let mut found_ones: Vec<HWND> = vec![];
    // SAFETY: busca por HWND; se `last_one` morrer no meio, a busca falha e termina.
    while let Ok(h) = unsafe { FindWindowExW(parent, found_ones.last().copied(), w!("Windows.UI.Core.CoreWindow"), None) } {
        // Se a ordem z mudar no meio, a busca pode voltar a uma já vista.
        if h.is_invalid() || found_ones.contains(&h) {
            break;
        }
        found_ones.push(h);
    }
    found_ones
}

/// Traz para a frente, restaurando se estiver minimizada.
pub fn activate(j: Window) {
    let h = hwnd(j);
    // SAFETY: nenhuma destas espera o processo dono da janela.
    unsafe {
        if IsIconic(h).as_bool() && !ShowWindowAsync(h, SW_RESTORE).as_bool() {
            // Janela de administrador recusa o ShowWindowAsync; esta é a do Alt+Tab, que passa.
            SwitchToThisWindow(h, true);
            return;
        }
        // Com um diálogo modal aberto, quem recebe o teclado é ele.
        let target = GetLastActivePopup(h);
        let target = if target.is_invalid() || !IsWindowVisible(target).as_bool() { h } else { target };
        // O clique na dock foi a última entrada, o que nos dá o direito; se já passou, tenta como o Alt+Tab.
        if !SetForegroundWindow(target).as_bool() {
            SwitchToThisWindow(target, true);
        }
    }
}

pub fn minimize(j: Window) {
    // SAFETY: só enfileira o pedido.
    let _ = unsafe { ShowWindowAsync(hwnd(j), SW_MINIMIZE) };
}

/// Pede para fechar, como o X.
pub fn close(j: Window) {
    // SC_CLOSE, e não WM_CLOSE: respeita a janela desativada por um diálogo modal.
    // SAFETY: só enfileira o pedido.
    let _ = unsafe { PostMessageW(Some(hwnd(j)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) };
}

/// Põe a janela numa metade da área livre do monitor dela, a maximiza ou a leva ao próximo monitor. Espera por
/// ela: chamar fora da thread da interface.
pub fn snap_window(j: Window, where_to: Snap) {
    let h = hwnd(j);
    // SAFETY: consultas e pedidos por HWND, com saídas locais.
    unsafe {
        let de = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let Some(here) = free_area(de) else { return };
        let maximized = IsZoomed(h).as_bool();
        if where_to == Snap::Maximized {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
            return activate(j);
        }
        let Some((outside, view)) = lets_go(h) else { return };
        let target = match where_to {
            Snap::OtherMonitor => match next_item(de).and_then(free_area) {
                Some(there) => carry(view, here, there),
                None => return,
            },
            _ => half(here, where_to == Snap::Right),
        };
        set_down(h, with_borders(target, outside, view));
        if maximized && where_to == Snap::OtherMonitor {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
    activate(j);
}

/// Põe a janela no monitor deste ponto da tela, com o meio dela nele. Nas bordas, como ao arrastar pelo título: dos
/// lados ela fica com a metade, no alto se maximiza. Espera por ela: chamar fora da thread da interface.
pub fn carry_to(j: Window, x: i32, y: i32) {
    let h = hwnd(j);
    // SAFETY: consultas e pedidos por HWND, com saídas locais.
    unsafe {
        let dest = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(dest, &mut i).as_bool() {
            return;
        }
        let border = at_border(x, y, i.rcMonitor);
        let maximize = border == Some(Snap::Maximized) || border.is_none() && IsZoomed(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != dest;
        let Some((outside, view)) = lets_go(h) else { return };
        let target = match border {
            Some(Snap::Left) => half(i.rcWork, false),
            Some(Snap::Right) => half(i.rcWork, true),
            _ => around(x, y, view, i.rcWork),
        };
        set_down(h, with_borders(target, outside, view));
        if maximize {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
    activate(j);
}

/// A borda do monitor em que o ponto encosta.
fn at_border(x: i32, y: i32, m: RECT) -> Option<Snap> {
    const NEAR: i32 = 3;
    if x < m.left + NEAR {
        Some(Snap::Left)
    } else if x >= m.right - NEAR {
        Some(Snap::Right)
    } else {
        (y < m.top + NEAR).then_some(Snap::Maximized)
    }
}

/// `r` com o meio no ponto, encolhido e puxado para dentro da área.
fn around(x: i32, y: i32, r: RECT, a: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(a.right - a.left), (r.bottom - r.top).min(a.bottom - a.top));
    let (x, y) = ((x - w / 2).clamp(a.left, a.right - w), (y - h / 2).clamp(a.top, a.bottom - h));
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Tira a janela de maximizada ou minimizada, e diz os lugares dela, com e sem as bordas invisíveis.
unsafe fn lets_go(h: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
            // As bordas de uma maximizada são outras; só valem as de depois.
            for _ in 0..25 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                if !IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
                    break;
                }
            }
        }
        let mut outside = RECT::default();
        GetWindowRect(h, &mut outside).ok()?;
        let mut view = outside;
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut view).cast(), size_of::<RECT>() as u32);
        Some((outside, view))
    }
}

fn set_down(h: HWND, r: RECT) {
    // SAFETY: pedido por HWND.
    let _ = unsafe { SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

fn free_area(m: HMONITOR) -> Option<RECT> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `i` é local, com o tamanho certo.
    unsafe { GetMonitorInfoW(m, &mut i) }.as_bool().then_some(i.rcWork)
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn joins(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        // SAFETY: quem enumera passa o endereço de um Vec vivo.
        unsafe { &mut *(v.0 as *mut Vec<HMONITOR>) }.push(m);
        TRUE
    }
    let mut v: Vec<HMONITOR> = vec![];
    // SAFETY: `joins` só usa o ponteiro durante a chamada.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(joins), LPARAM(&raw mut v as isize)) };
    v
}

/// O monitor depois deste, dando a volta; `None` se só há um.
fn next_item(m: HMONITOR) -> Option<HMONITOR> {
    let v = monitors();
    let i = v.iter().position(|x| *x == m)?;
    (v.len() > 1).then(|| v[(i + 1) % v.len()])
}

fn half(a: RECT, right_side: bool) -> RECT {
    let middle = (a.left + a.right) / 2;
    if right_side {
        RECT { left: middle, ..a }
    } else {
        RECT { right: middle, ..a }
    }
}

/// Mesmo lugar em relação ao canto, encolhendo e puxando para dentro o que não cabe.
fn carry(r: RECT, de: RECT, dest: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(dest.right - dest.left), (r.bottom - r.top).min(dest.bottom - dest.top));
    let x = (dest.left + r.left - de.left).clamp(dest.left, dest.right - w);
    let y = (dest.top + r.top - de.top).clamp(dest.top, dest.bottom - h);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// O retângulo da janela é maior do que o que se vê: em volta há bordas invisíveis.
fn with_borders(target: RECT, outside: RECT, view: RECT) -> RECT {
    RECT {
        left: target.left - (view.left - outside.left),
        top: target.top - (view.top - outside.top),
        right: target.right + (outside.right - view.right),
        bottom: target.bottom + (outside.bottom - view.bottom),
    }
}

/// Um programa escolhido para encerrar. Segura o processo: depois de perguntar à pessoa, o número da janela já
/// poderia ser de outro.
pub struct Target(Owned<HANDLE>);

/// O programa da janela; `None` se ela já fechou.
pub fn target(j: Window) -> Result<Option<Target>, String> {
    let h = hwnd(j);
    // SAFETY: consultas por HWND; o handle do processo passa a ser do `Target`, que o fecha.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return Ok(None);
        }
        // A moldura de um app da Loja é de um processo que serve a todos eles.
        let pid = if class_name(h) == "ApplicationFrameWindow" { uwp_process(h, window_aumid(h).as_deref()) } else { Some(process_of(h)) };
        let pid = pid.filter(|p| *p != 0).ok_or(t("não achei o processo da janela"))?;
        // Sem o Explorer o Windows fica sem área de trabalho.
        if pid == process_of(GetShellWindow()) || pid == GetCurrentProcessId() {
            return Err(t("esta janela é do próprio Windows").into());
        }
        let p = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).map_err(|e| e.message())?;
        Ok(Some(Target(Owned::new(p))))
    }
}

impl Target {
    /// Na hora, sem que ele possa salvar nada.
    pub fn terminate(&self) -> Result<(), String> {
        // SAFETY: o handle vive enquanto o `Target` viver.
        unsafe {
            // Outra janela do mesmo programa já o encerrou, ou ele saiu sozinho.
            if WaitForSingleObject(*self.0, 0) == WAIT_OBJECT_0 {
                return Ok(());
            }
            let r = TerminateProcess(*self.0, 1).map_err(|e| e.message());
            let _ = WaitForSingleObject(*self.0, 2000);
            r
        }
    }
}

/// O que `desktop` minimizou, a de cima primeiro, e o que não se deixou minimizar.
static KEPT_ONES: Mutex<(Vec<Window>, Vec<Window>)> = Mutex::new((Vec::new(), Vec::new()));

/// Minimiza tudo ou, se nada foi aberto desde então, devolve o que minimizou. O pedido próprio do Windows não
/// faz nada com a barra dele escondida.
pub fn desktop() {
    let open_ones: Vec<Window> = enumerate_all().into_iter().filter(|j| !j.minimized).map(|j| j.id).collect();
    let mut kept_ones = KEPT_ONES.lock().unwrap_or_else(|e| e.into_inner());
    if give_back(&kept_ones, &open_ones) {
        let they_return = std::mem::take(&mut kept_ones.0);
        // De baixo para cima, para ficarem na ordem em que estavam.
        for &j in they_return.iter().rev() {
            // SAFETY: consulta e pedido por HWND; uma restaurada pela pessoa não muda.
            unsafe {
                if IsIconic(hwnd(j)).as_bool() {
                    let _ = ShowWindowAsync(hwnd(j), SW_RESTORE);
                }
            }
        }
        if let Some(&j) = they_return.first() {
            activate(j);
        }
        return;
    }
    let mut top_y: Vec<Window> = vec![];
    // SAFETY: como em `enumerate_all`.
    let _ = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) };
    top_y.retain(|j| open_ones.contains(j));
    // SAFETY: só enfileira o pedido; a de um administrador o recusa.
    *kept_ones = top_y.into_iter().partition(|&j| unsafe { ShowWindowAsync(hwnd(j), SW_SHOWMINNOACTIVE) }.as_bool());
}

fn give_back((kept_ones, stayed): &(Vec<Window>, Vec<Window>), open_ones: &[Window]) -> bool {
    !kept_ones.is_empty() && open_ones.iter().all(|j| stayed.contains(j))
}

/// Há uma janela em tela cheia no monitor principal, em primeiro plano?
pub fn is_fullscreen() -> bool {
    // SAFETY: consultas por HWND com saídas locais.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        let pid = process_of(h);
        let class_name = class_name(h);
        // Do Explorer, só a janela de pastas (F11) conta: Alt+Tab e visão de tarefas também cobrem a tela.
        let from_shell = class_name == CORE || (pid == process_of(GetShellWindow()) && class_name != "CabinetWClass");
        if pid == GetCurrentProcessId() || from_shell {
            return false;
        }
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(monitor, &mut m).as_bool() {
            return false;
        }
        let with_bar = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32).contains(WS_CAPTION);
        covers_all(r, m.rcMonitor, IsZoomed(h).as_bool(), with_bar)
    }
}

/// Com a barra do Windows escondida, uma maximizada comum também cobre o monitor: a barra de título a denuncia.
fn covers_all(j: RECT, m: RECT, maximized: bool, with_bar: bool) -> bool {
    j.left <= m.left && j.top <= m.top && j.right >= m.right && j.bottom >= m.bottom && !(maximized && with_bar)
}

/// Enquanto existir, `notice` é chamado (de outra thread, já com rajadas juntadas) quando algo muda.
/// Soltar espera um aviso em andamento, então `notice` não pode esperar por quem solta.
pub struct Watcher {
    wire: Option<(u32, JoinHandle<()>)>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let Some((id, wire)) = self.wire.take() else { return };
        // SAFETY: a thread criou a fila antes de `watch` voltar. Se já terminou, o envio falha e o join volta logo.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = wire.join();
    }
}

const BURST_MS: u32 = 60;

thread_local! {
    static SCHEDULED: Cell<bool> = const { Cell::new(false) };
    /// Houve algo além de a janela da frente mudar de lugar.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

pub fn watch(notice: impl Fn() + Send + 'static) -> Watcher {
    let (says, listens) = std::sync::mpsc::channel();
    let wire = std::thread::Builder::new().name("doca-janelas".into()).spawn(move || {
        let mut msg = MSG::default();
        // SAFETY: PeekMessageW só cria a fila desta thread, para o WM_QUIT do Drop ter onde chegar.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        let hooks = [
            // O nosso próprio primeiro plano também importa: a janela que estava na frente deixou de estar.
            Hook::fresh(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, 0, 0),
            Hook::fresh(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Hook::fresh(EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Hook::fresh(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Hook::fresh(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0, 0, WINEVENT_SKIPOWNPROCESS),
        ];
        let mut placement = FrontPlacement::default();
        placement.track_it();
        let mut fullscreen = is_fullscreen();
        let _ = says.send(unsafe { GetCurrentThreadId() });
        // SAFETY: `msg` é local. Os eventos chegam por dentro do GetMessageW, que dorme sem eles.
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            if msg.message != WM_TIMER {
                continue;
            }
            // SAFETY: o temporizador é desta thread.
            let _ = unsafe { KillTimer(None, msg.wParam.0) };
            SCHEDULED.set(false);
            placement.track_it();
            let now = is_fullscreen();
            // Arrastar uma janela gera eventos sem parar; deles só interessa entrar ou sair da tela cheia.
            if CHANGED.replace(false) | (now != fullscreen) {
                fullscreen = now;
                notice();
            }
        }
        drop(hooks);
    });
    let wire = wire.ok().and_then(|f| listens.recv().ok().map(|id| (id, f)));
    Watcher { wire }
}

struct Hook(HWINEVENTHOOK);

impl Hook {
    fn fresh(de: u32, until: u32, pid: u32, tid: u32, jump: u32) -> Self {
        // SAFETY: `event` é uma função estática, chamada nesta mesma thread.
        Self(unsafe { SetWinEventHook(de, until, None, Some(event), pid, tid, WINEVENT_OUTOFCONTEXT | jump) })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: solto na thread que o criou, como o Windows exige.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

/// Mudança de lugar só da thread da frente: no sistema todo, cada passo do ponteiro acordaria o vigia.
#[derive(Default)]
struct FrontPlacement {
    tid: u32,
    hook: Option<Hook>,
}

impl FrontPlacement {
    fn track_it(&mut self) {
        let mut pid = 0;
        // SAFETY: `pid` é local.
        let tid = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        if tid != self.tid {
            self.tid = tid;
            // Zero quer dizer "todas as threads", então sem janela na frente não há gancho.
            self.hook = (tid != 0).then(|| Hook::fresh(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, pid, tid, WINEVENT_SKIPOWNPROCESS));
        }
    }
}

unsafe extern "system" fn event(_: HWINEVENTHOOK, which: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    // SAFETY: consultas por HWND.
    unsafe {
        if which == EVENT_OBJECT_LOCATIONCHANGE {
            if h != GetForegroundWindow() {
                return;
            }
        } else {
            // Controles dentro das janelas não interessam. Uma que já morreu não tem raiz: na dúvida, avisa.
            let root = GetAncestor(h, GA_ROOT);
            if !root.is_invalid() && root != h {
                return;
            }
            CHANGED.set(true);
        }
        if !SCHEDULED.get() {
            SCHEDULED.set(SetTimer(None, 0, BURST_MS, None) != 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_at_the_border_snaps_and_in_the_middle_stays_inside() {
        let m = RECT { left: -100, top: 0, right: 100, bottom: 100 };
        assert_eq!([(-100, 50), (99, 50), (0, 1), (0, 50)].map(|(x, y)| at_border(x, y, m)), [Some(Snap::Left), Some(Snap::Right), Some(Snap::Maximized), None]);
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert_eq!(around(0, 50, r(500, 500, 540, 520), m), r(-20, 40, 20, 60));
        // Perto do canto ela encosta, e uma maior que a área encolhe.
        assert_eq!(around(98, 2, r(0, 0, 40, 20), m), r(60, 0, 100, 20));
        assert_eq!(around(0, 0, r(0, 0, 900, 900), m), m);
    }

    #[test]
    fn ends_only_the_chosen_process_and_twice_is_no_error() {
        use std::os::windows::process::CommandExt;
        let mut p = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().unwrap();
        let target = Target(unsafe { Owned::new(OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, p.id()).unwrap()) });
        assert_eq!(target.terminate(), Ok(()));
        assert_eq!(p.wait().unwrap().code(), Some(1));
        assert_eq!(target.terminate(), Ok(()));
        assert!(super::target(0).unwrap().is_none());
    }

    #[test]
    fn order_does_not_follow_the_z_order() {
        let mut o = vec![];
        update_order(&mut o, &[1, 2, 3], |_| true);
        update_order(&mut o, &[3, 1, 2], |_| true);
        assert_eq!(o, [1, 2, 3]);
        // A 2 se escondeu e voltou: mesmo lugar. A 1 morreu. A 4 é nova.
        update_order(&mut o, &[4, 3], |j| j != 1);
        update_order(&mut o, &[2, 4, 3], |_| true);
        assert_eq!(o, [2, 3, 4]);
    }

    #[test]
    fn the_desktop_comes_back_only_if_nothing_changed() {
        let g = (vec![1, 2], vec![9]);
        assert!(give_back(&g, &[]) && give_back(&g, &[9]));
        assert!(!give_back(&g, &[3]) && !give_back(&g, &[9, 1]));
        assert!(!give_back(&(vec![], vec![9]), &[9]));
    }

    #[test]
    fn who_gets_a_button() {
        let ok = InfoData { visible: true, owned: false, ex_style: WINDOW_EX_STYLE(0), cloaked: false, title: "Bloco", class_name: "Notepad", own_one: false };
        assert!(deserves_button(&ok));
        assert!(deserves_button(&InfoData { owned: true, ex_style: WS_EX_APPWINDOW, ..ok }));
        assert!(deserves_button(&InfoData { ex_style: WS_EX_NOACTIVATE | WS_EX_APPWINDOW, ..ok }));
        for (why, d) in [
            ("invisível", InfoData { visible: false, ..ok }),
            ("com dono", InfoData { owned: true, ..ok }),
            ("ferramenta", InfoData { ex_style: WS_EX_TOOLWINDOW, ..ok }),
            ("não ativa", InfoData { ex_style: WS_EX_NOACTIVATE, ..ok }),
            ("encoberta", InfoData { cloaked: true, ..ok }),
            ("sem título", InfoData { title: "", ..ok }),
            ("área de trabalho", InfoData { class_name: "Progman", ..ok }),
            ("peça do sistema", InfoData { class_name: CORE, ..ok }),
            ("nossa", InfoData { own_one: true, ..ok }),
        ] {
            assert!(!deserves_button(&d), "{why}");
        }
    }

    #[test]
    fn snaps_by_rectangles() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (a, b) = (r(0, 0, 1920, 1040), r(1920, 100, 3200, 820));
        assert_eq!((half(a, false), half(a, true)), (r(0, 0, 960, 1040), r(960, 0, 1920, 1040)));
        assert_eq!(with_borders(half(a, true), r(93, 50, 507, 407), r(100, 50, 500, 400)), r(953, 0, 1927, 1047));
        assert_eq!(carry(r(100, 100, 500, 400), a, b), r(2020, 200, 2420, 500));
        assert_eq!(carry(r(1400, 500, 1900, 1000), a, b), r(2700, 320, 3200, 820));
        assert_eq!(carry(a, a, b), b);
    }

    #[test]
    fn fullscreen_by_rectangles() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let m = r(0, 0, 1920, 1080);
        assert!(covers_all(m, m, false, false));
        assert!(covers_all(m, m, true, false), "popup maximizado, como em jogos");
        assert!(covers_all(r(-1920, 0, 1920, 1080), m, false, false), "estica por dois monitores");
        assert!(!covers_all(r(-8, -8, 1928, 1032), m, true, true), "maximizada comum");
        assert!(!covers_all(r(-8, -8, 1928, 1088), m, true, true), "maximizada com a barra escondida");
        assert!(!covers_all(r(0, 0, 1920, 1079), m, false, false));
        assert!(!covers_all(r(1920, 0, 3840, 1080), m, false, false), "outro monitor");
    }
}
