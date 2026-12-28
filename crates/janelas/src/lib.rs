//! As janelas abertas: lista, ações e aviso de mudanças.
use doca_idioma::t;
use doca_tipos::{Encaixe, Janela, JanelaInfo};
use std::{cell::Cell, ffi::c_void, path::PathBuf, sync::Mutex, thread::JoinHandle};
use windows::core::{w, Owned, BOOL, BSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::{EnhancedStorage::PKEY_AppUserModel_ID, Packaging::Appx::GetApplicationUserModelId};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

mod espaco;
pub use espaco::{empilhar, lugar, repor};

/// As janelas na ordem em que apareceram. Uma que se escondeu guarda o lugar enquanto existir.
static ORDEM: Mutex<Vec<Janela>> = Mutex::new(Vec::new());

fn hwnd(j: Janela) -> HWND {
    HWND(j as *mut c_void)
}

pub fn listar() -> Vec<JanelaInfo> {
    let mut topo: Vec<Janela> = vec![];
    // SAFETY: `anotar` só usa o ponteiro durante a chamada, e `topo` vive mais que ela.
    let inteira = unsafe { EnumWindows(Some(anotar), LPARAM(&raw mut topo as isize)) }.is_ok();
    // SAFETY: consultas sem ponteiros.
    let frente = unsafe { GetForegroundWindow() };
    // Com um diálogo na frente, a janela dona dele é que conta como ativa.
    let dona = unsafe { GetAncestor(frente, GA_ROOTOWNER) };
    let achadas: Vec<JanelaInfo> = topo.iter().filter_map(|&j| ler(j, frente, dona)).collect();

    let mut ordem = ORDEM.lock().unwrap_or_else(|e| e.into_inner());
    let vistas: Vec<Janela> = achadas.iter().map(|a| a.id).collect();
    // Uma enumeração que falhou no meio não prova que as outras sumiram, mas IsWindow prova.
    atualizar_ordem(&mut ordem, &vistas, |j| (inteira && topo.contains(&j)) || unsafe { IsWindow(Some(hwnd(j))) }.as_bool());
    let mut achadas = achadas;
    achadas.sort_by_key(|a| ordem.iter().position(|&j| j == a.id));
    achadas
}

/// Todas as do topo, da frente para trás.
pub fn em_ordem() -> Vec<Janela> {
    let mut topo: Vec<Janela> = vec![];
    // SAFETY: `anotar` só usa o ponteiro durante a chamada, e `topo` vive mais que ela.
    let _ = unsafe { EnumWindows(Some(anotar), LPARAM(&raw mut topo as isize)) };
    topo
}

unsafe extern "system" fn anotar(h: HWND, lista: LPARAM) -> BOOL {
    // SAFETY: `listar` passa o endereço de um Vec vivo.
    unsafe { &mut *(lista.0 as *mut Vec<Janela>) }.push(h.0 as Janela);
    TRUE
}

fn atualizar_ordem(ordem: &mut Vec<Janela>, vistas: &[Janela], existe: impl Fn(Janela) -> bool) {
    ordem.retain(|&j| existe(j));
    for j in vistas {
        if !ordem.contains(j) {
            ordem.push(*j);
        }
    }
}

/// O que decide se uma janela ganha botão.
#[derive(Clone, Copy)]
struct Dados<'a> {
    visivel: bool,
    com_dono: bool,
    estilo_ex: WINDOW_EX_STYLE,
    /// Escondida pelo DWM: outra área de trabalho virtual, ou app da Loja suspenso.
    encoberta: bool,
    titulo: &'a str,
    classe: &'a str,
    propria: bool,
}

fn merece_botao(d: &Dados) -> bool {
    let app = d.estilo_ex.contains(WS_EX_APPWINDOW);
    d.visivel
        && !d.propria
        && !d.encoberta
        && (!d.com_dono || app)
        && !d.estilo_ex.contains(WS_EX_TOOLWINDOW)
        && (!d.estilo_ex.contains(WS_EX_NOACTIVATE) || app)
        && !d.titulo.is_empty()
        && !matches!(d.classe, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | CORE)
}

/// Janela interna dos apps da Loja. Solta no topo, é peça do sistema (menu Iniciar, teclado de toque).
const CORE: &str = "Windows.UI.Core.CoreWindow";

fn ler(j: Janela, frente: HWND, dona: HWND) -> Option<JanelaInfo> {
    let h = hwnd(j);
    // SAFETY: consultas por HWND, que falham sem dano se a janela já morreu; os buffers são locais.
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        // GetWindowText esperaria um processo travado; esta lê o texto guardado no kernel.
        let mut texto = [0u16; 512];
        let n = InternalGetWindowText(h, &mut texto).max(0) as usize;
        let titulo = String::from_utf16_lossy(&texto[..n]);
        let classe = classe(h);
        let pid = processo(h);
        let mut encoberta = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut encoberta).cast(), 4);
        let dados = Dados {
            visivel: true,
            com_dono: GetWindow(h, GW_OWNER).is_ok_and(|d| !d.is_invalid()),
            estilo_ex: WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32),
            encoberta: encoberta != 0,
            titulo: &titulo,
            classe: &classe,
            propria: pid == GetCurrentProcessId(),
        };
        if !merece_botao(&dados) {
            return None;
        }
        let da_janela = aumid_da_janela(h);
        let real = if classe == "ApplicationFrameWindow" { processo_uwp(h, da_janela.as_deref()) } else { Some(pid) };
        let (exe, do_pacote) = real.map(do_processo).unwrap_or_default();
        Some(JanelaInfo { id: j, titulo, exe, aumid: da_janela.or(do_pacote), minimizada: IsIconic(h).as_bool(), ativa: h == frente || h == dona })
    }
}

fn classe(h: HWND) -> String {
    let mut nome = [0u16; 256];
    // SAFETY: o buffer é local.
    let n = unsafe { GetClassNameW(h, &mut nome) }.max(0) as usize;
    String::from_utf16_lossy(&nome[..n])
}

fn processo(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` é local.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn aumid_da_janela(h: HWND) -> Option<String> {
    // SAFETY: a interface devolvida é nossa e solta no fim.
    let valor = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h).ok()?.GetValue(&PKEY_AppUserModel_ID).ok()? };
    BSTR::try_from(&valor).ok().map(|s| s.to_string()).filter(|s| !s.is_empty())
}

/// O executável e o AUMID do pacote de um processo.
fn do_processo(pid: u32) -> (Option<PathBuf>, Option<String>) {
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
fn processo_uwp(moldura: HWND, aumid: Option<&str>) -> Option<u32> {
    if let Some(&dentro) = core_windows(Some(moldura)).first() {
        return Some(processo(dentro));
    }
    // Minimizado, o CoreWindow sai da moldura e fica solto no topo; o AUMID diz de quem ele é.
    let aumid = aumid?;
    core_windows(None).into_iter().map(processo).find(|&p| do_processo(p).1.is_some_and(|a| a.eq_ignore_ascii_case(aumid)))
}

fn core_windows(pai: Option<HWND>) -> Vec<HWND> {
    let mut achadas: Vec<HWND> = vec![];
    // SAFETY: busca por HWND; se `ultima` morrer no meio, a busca falha e termina.
    while let Ok(h) = unsafe { FindWindowExW(pai, achadas.last().copied(), w!("Windows.UI.Core.CoreWindow"), None) } {
        // Se a ordem z mudar no meio, a busca pode voltar a uma já vista.
        if h.is_invalid() || achadas.contains(&h) {
            break;
        }
        achadas.push(h);
    }
    achadas
}

/// Traz para a frente, restaurando se estiver minimizada.
pub fn ativar(j: Janela) {
    let h = hwnd(j);
    // SAFETY: nenhuma destas espera o processo dono da janela.
    unsafe {
        if IsIconic(h).as_bool() && !ShowWindowAsync(h, SW_RESTORE).as_bool() {
            // Janela de administrador recusa o ShowWindowAsync; esta é a do Alt+Tab, que passa.
            SwitchToThisWindow(h, true);
            return;
        }
        // Com um diálogo modal aberto, quem recebe o teclado é ele.
        let alvo = GetLastActivePopup(h);
        let alvo = if alvo.is_invalid() || !IsWindowVisible(alvo).as_bool() { h } else { alvo };
        // O clique na dock foi a última entrada, o que nos dá o direito; se já passou, tenta como o Alt+Tab.
        if !SetForegroundWindow(alvo).as_bool() {
            SwitchToThisWindow(alvo, true);
        }
    }
}

pub fn minimizar(j: Janela) {
    // SAFETY: só enfileira o pedido.
    let _ = unsafe { ShowWindowAsync(hwnd(j), SW_MINIMIZE) };
}

/// Pede para fechar, como o X.
pub fn fechar(j: Janela) {
    // SC_CLOSE, e não WM_CLOSE: respeita a janela desativada por um diálogo modal.
    // SAFETY: só enfileira o pedido.
    let _ = unsafe { PostMessageW(Some(hwnd(j)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) };
}

/// Põe a janela numa metade da área livre do monitor dela, a maximiza ou a leva ao próximo monitor. Espera por
/// ela: chamar fora da thread da interface.
pub fn encaixar(j: Janela, onde: Encaixe) {
    let h = hwnd(j);
    // SAFETY: consultas e pedidos por HWND, com saídas locais.
    unsafe {
        let de = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let Some(aqui) = area_livre(de) else { return };
        let maximizada = IsZoomed(h).as_bool();
        if onde == Encaixe::Maximizada {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
            return ativar(j);
        }
        let Some((fora, vista)) = solta(h) else { return };
        let alvo = match onde {
            Encaixe::OutroMonitor => match proximo(de).and_then(area_livre) {
                Some(la) => levar(vista, aqui, la),
                None => return,
            },
            _ => metade(aqui, onde == Encaixe::Direita),
        };
        colocar(h, com_bordas(alvo, fora, vista));
        if maximizada && onde == Encaixe::OutroMonitor {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
    ativar(j);
}

/// Põe a janela no monitor deste ponto da tela, com o meio dela nele. Nas bordas, como ao arrastar pelo título: dos
/// lados ela fica com a metade, no alto se maximiza. Espera por ela: chamar fora da thread da interface.
pub fn levar_para(j: Janela, x: i32, y: i32) {
    let h = hwnd(j);
    // SAFETY: consultas e pedidos por HWND, com saídas locais.
    unsafe {
        let para = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(para, &mut i).as_bool() {
            return;
        }
        let borda = na_borda(x, y, i.rcMonitor);
        let maximiza = borda == Some(Encaixe::Maximizada) || borda.is_none() && IsZoomed(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != para;
        let Some((fora, vista)) = solta(h) else { return };
        let alvo = match borda {
            Some(Encaixe::Esquerda) => metade(i.rcWork, false),
            Some(Encaixe::Direita) => metade(i.rcWork, true),
            _ => em_volta(x, y, vista, i.rcWork),
        };
        colocar(h, com_bordas(alvo, fora, vista));
        if maximiza {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
    ativar(j);
}

/// A borda do monitor em que o ponto encosta.
fn na_borda(x: i32, y: i32, m: RECT) -> Option<Encaixe> {
    const PERTO: i32 = 3;
    if x < m.left + PERTO {
        Some(Encaixe::Esquerda)
    } else if x >= m.right - PERTO {
        Some(Encaixe::Direita)
    } else {
        (y < m.top + PERTO).then_some(Encaixe::Maximizada)
    }
}

/// `r` com o meio no ponto, encolhido e puxado para dentro da área.
fn em_volta(x: i32, y: i32, r: RECT, a: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(a.right - a.left), (r.bottom - r.top).min(a.bottom - a.top));
    let (x, y) = ((x - w / 2).clamp(a.left, a.right - w), (y - h / 2).clamp(a.top, a.bottom - h));
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Tira a janela de maximizada ou minimizada, e diz os lugares dela, com e sem as bordas invisíveis.
unsafe fn solta(h: HWND) -> Option<(RECT, RECT)> {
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
        let mut fora = RECT::default();
        GetWindowRect(h, &mut fora).ok()?;
        let mut vista = fora;
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut vista).cast(), size_of::<RECT>() as u32);
        Some((fora, vista))
    }
}

fn colocar(h: HWND, r: RECT) {
    // SAFETY: pedido por HWND.
    let _ = unsafe { SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

fn area_livre(m: HMONITOR) -> Option<RECT> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `i` é local, com o tamanho certo.
    unsafe { GetMonitorInfoW(m, &mut i) }.as_bool().then_some(i.rcWork)
}

fn monitores() -> Vec<HMONITOR> {
    unsafe extern "system" fn junta(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        // SAFETY: quem enumera passa o endereço de um Vec vivo.
        unsafe { &mut *(v.0 as *mut Vec<HMONITOR>) }.push(m);
        TRUE
    }
    let mut v: Vec<HMONITOR> = vec![];
    // SAFETY: `junta` só usa o ponteiro durante a chamada.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(junta), LPARAM(&raw mut v as isize)) };
    v
}

/// O monitor depois deste, dando a volta; `None` se só há um.
fn proximo(m: HMONITOR) -> Option<HMONITOR> {
    let v = monitores();
    let i = v.iter().position(|x| *x == m)?;
    (v.len() > 1).then(|| v[(i + 1) % v.len()])
}

fn metade(a: RECT, direita: bool) -> RECT {
    let meio = (a.left + a.right) / 2;
    if direita {
        RECT { left: meio, ..a }
    } else {
        RECT { right: meio, ..a }
    }
}

/// Mesmo lugar em relação ao canto, encolhendo e puxando para dentro o que não cabe.
fn levar(r: RECT, de: RECT, para: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(para.right - para.left), (r.bottom - r.top).min(para.bottom - para.top));
    let x = (para.left + r.left - de.left).clamp(para.left, para.right - w);
    let y = (para.top + r.top - de.top).clamp(para.top, para.bottom - h);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// O retângulo da janela é maior do que o que se vê: em volta há bordas invisíveis.
fn com_bordas(alvo: RECT, fora: RECT, vista: RECT) -> RECT {
    RECT { left: alvo.left - (vista.left - fora.left), top: alvo.top - (vista.top - fora.top), right: alvo.right + (fora.right - vista.right), bottom: alvo.bottom + (fora.bottom - vista.bottom) }
}

/// Um programa escolhido para encerrar. Segura o processo: depois de perguntar à pessoa, o número da janela já
/// poderia ser de outro.
pub struct Alvo(Owned<HANDLE>);

/// O programa da janela; `None` se ela já fechou.
pub fn alvo(j: Janela) -> Result<Option<Alvo>, String> {
    let h = hwnd(j);
    // SAFETY: consultas por HWND; o handle do processo passa a ser do `Alvo`, que o fecha.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return Ok(None);
        }
        // A moldura de um app da Loja é de um processo que serve a todos eles.
        let pid = if classe(h) == "ApplicationFrameWindow" { processo_uwp(h, aumid_da_janela(h).as_deref()) } else { Some(processo(h)) };
        let pid = pid.filter(|p| *p != 0).ok_or(t("não achei o processo da janela"))?;
        // Sem o Explorer o Windows fica sem área de trabalho.
        if pid == processo(GetShellWindow()) || pid == GetCurrentProcessId() {
            return Err(t("esta janela é do próprio Windows").into());
        }
        let p = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).map_err(|e| e.message())?;
        Ok(Some(Alvo(Owned::new(p))))
    }
}

impl Alvo {
    /// Na hora, sem que ele possa salvar nada.
    pub fn encerrar(&self) -> Result<(), String> {
        // SAFETY: o handle vive enquanto o `Alvo` viver.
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

/// O que `area_de_trabalho` minimizou, a de cima primeiro, e o que não se deixou minimizar.
static GUARDADAS: Mutex<(Vec<Janela>, Vec<Janela>)> = Mutex::new((Vec::new(), Vec::new()));

/// Minimiza tudo ou, se nada foi aberto desde então, devolve o que minimizou. O pedido próprio do Windows não
/// faz nada com a barra dele escondida.
pub fn area_de_trabalho() {
    let abertas: Vec<Janela> = listar().into_iter().filter(|j| !j.minimizada).map(|j| j.id).collect();
    let mut guardadas = GUARDADAS.lock().unwrap_or_else(|e| e.into_inner());
    if devolver(&guardadas, &abertas) {
        let voltam = std::mem::take(&mut guardadas.0);
        // De baixo para cima, para ficarem na ordem em que estavam.
        for &j in voltam.iter().rev() {
            // SAFETY: consulta e pedido por HWND; uma restaurada pela pessoa não muda.
            unsafe {
                if IsIconic(hwnd(j)).as_bool() {
                    let _ = ShowWindowAsync(hwnd(j), SW_RESTORE);
                }
            }
        }
        if let Some(&j) = voltam.first() {
            ativar(j);
        }
        return;
    }
    let mut topo: Vec<Janela> = vec![];
    // SAFETY: como em `listar`.
    let _ = unsafe { EnumWindows(Some(anotar), LPARAM(&raw mut topo as isize)) };
    topo.retain(|j| abertas.contains(j));
    // SAFETY: só enfileira o pedido; a de um administrador o recusa.
    *guardadas = topo.into_iter().partition(|&j| unsafe { ShowWindowAsync(hwnd(j), SW_SHOWMINNOACTIVE) }.as_bool());
}

fn devolver((guardadas, ficaram): &(Vec<Janela>, Vec<Janela>), abertas: &[Janela]) -> bool {
    !guardadas.is_empty() && abertas.iter().all(|j| ficaram.contains(j))
}

/// Há uma janela em tela cheia no monitor principal, em primeiro plano?
pub fn tela_cheia() -> bool {
    // SAFETY: consultas por HWND com saídas locais.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        let pid = processo(h);
        let classe = classe(h);
        // Do Explorer, só a janela de pastas (F11) conta: Alt+Tab e visão de tarefas também cobrem a tela.
        let do_shell = classe == CORE || (pid == processo(GetShellWindow()) && classe != "CabinetWClass");
        if pid == GetCurrentProcessId() || do_shell {
            return false;
        }
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(monitor, &mut m).as_bool() {
            return false;
        }
        let com_barra = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32).contains(WS_CAPTION);
        cobre_tudo(r, m.rcMonitor, IsZoomed(h).as_bool(), com_barra)
    }
}

/// Com a barra do Windows escondida, uma maximizada comum também cobre o monitor: a barra de título a denuncia.
fn cobre_tudo(j: RECT, m: RECT, maximizada: bool, com_barra: bool) -> bool {
    j.left <= m.left && j.top <= m.top && j.right >= m.right && j.bottom >= m.bottom && !(maximizada && com_barra)
}

/// Enquanto existir, `aviso` é chamado (de outra thread, já com rajadas juntadas) quando algo muda.
/// Soltar espera um aviso em andamento, então `aviso` não pode esperar por quem solta.
pub struct Vigia {
    fio: Option<(u32, JoinHandle<()>)>,
}

impl Drop for Vigia {
    fn drop(&mut self) {
        let Some((id, fio)) = self.fio.take() else { return };
        // SAFETY: a thread criou a fila antes de `vigiar` voltar. Se já terminou, o envio falha e o join volta logo.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = fio.join();
    }
}

const RAJADA_MS: u32 = 60;

thread_local! {
    static AGENDADO: Cell<bool> = const { Cell::new(false) };
    /// Houve algo além de a janela da frente mudar de lugar.
    static MUDOU: Cell<bool> = const { Cell::new(false) };
}

pub fn vigiar(aviso: impl Fn() + Send + 'static) -> Vigia {
    let (diz, ouve) = std::sync::mpsc::channel();
    let fio = std::thread::Builder::new().name("doca-janelas".into()).spawn(move || {
        let mut msg = MSG::default();
        // SAFETY: PeekMessageW só cria a fila desta thread, para o WM_QUIT do Drop ter onde chegar.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        let ganchos = [
            // O nosso próprio primeiro plano também importa: a janela que estava na frente deixou de estar.
            Gancho::novo(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, 0, 0),
            Gancho::novo(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Gancho::novo(EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Gancho::novo(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, 0, 0, WINEVENT_SKIPOWNPROCESS),
            Gancho::novo(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0, 0, WINEVENT_SKIPOWNPROCESS),
        ];
        let mut lugar = LugarDaFrente::default();
        lugar.seguir();
        let mut cheia = tela_cheia();
        let _ = diz.send(unsafe { GetCurrentThreadId() });
        // SAFETY: `msg` é local. Os eventos chegam por dentro do GetMessageW, que dorme sem eles.
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            if msg.message != WM_TIMER {
                continue;
            }
            // SAFETY: o temporizador é desta thread.
            let _ = unsafe { KillTimer(None, msg.wParam.0) };
            AGENDADO.set(false);
            lugar.seguir();
            let agora = tela_cheia();
            // Arrastar uma janela gera eventos sem parar; deles só interessa entrar ou sair da tela cheia.
            if MUDOU.replace(false) | (agora != cheia) {
                cheia = agora;
                aviso();
            }
        }
        drop(ganchos);
    });
    let fio = fio.ok().and_then(|f| ouve.recv().ok().map(|id| (id, f)));
    Vigia { fio }
}

struct Gancho(HWINEVENTHOOK);

impl Gancho {
    fn novo(de: u32, ate: u32, pid: u32, tid: u32, pular: u32) -> Self {
        // SAFETY: `evento` é uma função estática, chamada nesta mesma thread.
        Self(unsafe { SetWinEventHook(de, ate, None, Some(evento), pid, tid, WINEVENT_OUTOFCONTEXT | pular) })
    }
}

impl Drop for Gancho {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: solto na thread que o criou, como o Windows exige.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

/// Mudança de lugar só da thread da frente: no sistema todo, cada passo do ponteiro acordaria o vigia.
#[derive(Default)]
struct LugarDaFrente {
    tid: u32,
    gancho: Option<Gancho>,
}

impl LugarDaFrente {
    fn seguir(&mut self) {
        let mut pid = 0;
        // SAFETY: `pid` é local.
        let tid = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        if tid != self.tid {
            self.tid = tid;
            // Zero quer dizer "todas as threads", então sem janela na frente não há gancho.
            self.gancho = (tid != 0).then(|| Gancho::novo(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, pid, tid, WINEVENT_SKIPOWNPROCESS));
        }
    }
}

unsafe extern "system" fn evento(_: HWINEVENTHOOK, qual: u32, h: HWND, objeto: i32, filho: i32, _: u32, _: u32) {
    if objeto != OBJID_WINDOW.0 || filho != 0 || h.is_invalid() {
        return;
    }
    // SAFETY: consultas por HWND.
    unsafe {
        if qual == EVENT_OBJECT_LOCATIONCHANGE {
            if h != GetForegroundWindow() {
                return;
            }
        } else {
            // Controles dentro das janelas não interessam. Uma que já morreu não tem raiz: na dúvida, avisa.
            let raiz = GetAncestor(h, GA_ROOT);
            if !raiz.is_invalid() && raiz != h {
                return;
            }
            MUDOU.set(true);
        }
        if !AGENDADO.get() {
            AGENDADO.set(SetTimer(None, 0, RAJADA_MS, None) != 0);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn solta_na_borda_encaixa_e_no_meio_fica_dentro() {
        let m = RECT { left: -100, top: 0, right: 100, bottom: 100 };
        assert_eq!([(-100, 50), (99, 50), (0, 1), (0, 50)].map(|(x, y)| na_borda(x, y, m)), [Some(Encaixe::Esquerda), Some(Encaixe::Direita), Some(Encaixe::Maximizada), None]);
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert_eq!(em_volta(0, 50, r(500, 500, 540, 520), m), r(-20, 40, 20, 60));
        // Perto do canto ela encosta, e uma maior que a área encolhe.
        assert_eq!(em_volta(98, 2, r(0, 0, 40, 20), m), r(60, 0, 100, 20));
        assert_eq!(em_volta(0, 0, r(0, 0, 900, 900), m), m);
    }

    #[test]
    fn encerra_so_o_processo_escolhido_e_duas_vezes_nao_e_erro() {
        use std::os::windows::process::CommandExt;
        let mut p = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().unwrap();
        let alvo = Alvo(unsafe { Owned::new(OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, p.id()).unwrap()) });
        assert_eq!(alvo.encerrar(), Ok(()));
        assert_eq!(p.wait().unwrap().code(), Some(1));
        assert_eq!(alvo.encerrar(), Ok(()));
        assert!(super::alvo(0).unwrap().is_none());
    }

    #[test]
    fn ordem_nao_segue_a_ordem_z() {
        let mut o = vec![];
        atualizar_ordem(&mut o, &[1, 2, 3], |_| true);
        atualizar_ordem(&mut o, &[3, 1, 2], |_| true);
        assert_eq!(o, [1, 2, 3]);
        // A 2 se escondeu e voltou: mesmo lugar. A 1 morreu. A 4 é nova.
        atualizar_ordem(&mut o, &[4, 3], |j| j != 1);
        atualizar_ordem(&mut o, &[2, 4, 3], |_| true);
        assert_eq!(o, [2, 3, 4]);
    }

    #[test]
    fn a_area_de_trabalho_volta_so_se_nada_mudou() {
        let g = (vec![1, 2], vec![9]);
        assert!(devolver(&g, &[]) && devolver(&g, &[9]));
        assert!(!devolver(&g, &[3]) && !devolver(&g, &[9, 1]));
        assert!(!devolver(&(vec![], vec![9]), &[9]));
    }

    #[test]
    fn quem_ganha_botao() {
        let ok = Dados { visivel: true, com_dono: false, estilo_ex: WINDOW_EX_STYLE(0), encoberta: false, titulo: "Bloco", classe: "Notepad", propria: false };
        assert!(merece_botao(&ok));
        assert!(merece_botao(&Dados { com_dono: true, estilo_ex: WS_EX_APPWINDOW, ..ok }));
        assert!(merece_botao(&Dados { estilo_ex: WS_EX_NOACTIVATE | WS_EX_APPWINDOW, ..ok }));
        for (porque, d) in [
            ("invisível", Dados { visivel: false, ..ok }),
            ("com dono", Dados { com_dono: true, ..ok }),
            ("ferramenta", Dados { estilo_ex: WS_EX_TOOLWINDOW, ..ok }),
            ("não ativa", Dados { estilo_ex: WS_EX_NOACTIVATE, ..ok }),
            ("encoberta", Dados { encoberta: true, ..ok }),
            ("sem título", Dados { titulo: "", ..ok }),
            ("área de trabalho", Dados { classe: "Progman", ..ok }),
            ("peça do sistema", Dados { classe: CORE, ..ok }),
            ("nossa", Dados { propria: true, ..ok }),
        ] {
            assert!(!merece_botao(&d), "{porque}");
        }
    }

    #[test]
    fn encaixes_por_retangulos() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (a, b) = (r(0, 0, 1920, 1040), r(1920, 100, 3200, 820));
        assert_eq!((metade(a, false), metade(a, true)), (r(0, 0, 960, 1040), r(960, 0, 1920, 1040)));
        assert_eq!(com_bordas(metade(a, true), r(93, 50, 507, 407), r(100, 50, 500, 400)), r(953, 0, 1927, 1047));
        assert_eq!(levar(r(100, 100, 500, 400), a, b), r(2020, 200, 2420, 500));
        assert_eq!(levar(r(1400, 500, 1900, 1000), a, b), r(2700, 320, 3200, 820));
        assert_eq!(levar(a, a, b), b);
    }

    #[test]
    fn tela_cheia_por_retangulos() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let m = r(0, 0, 1920, 1080);
        assert!(cobre_tudo(m, m, false, false));
        assert!(cobre_tudo(m, m, true, false), "popup maximizado, como em jogos");
        assert!(cobre_tudo(r(-1920, 0, 1920, 1080), m, false, false), "estica por dois monitores");
        assert!(!cobre_tudo(r(-8, -8, 1928, 1032), m, true, true), "maximizada comum");
        assert!(!cobre_tudo(r(-8, -8, 1928, 1088), m, true, true), "maximizada com a barra escondida");
        assert!(!cobre_tudo(r(0, 0, 1920, 1079), m, false, false));
        assert!(!cobre_tudo(r(1920, 0, 3840, 1080), m, false, false), "outro monitor");
    }
}
