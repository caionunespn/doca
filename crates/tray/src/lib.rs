//! Os ícones de programas em segundo plano.
//!
//! Uma janela `Shell_TrayWnd` nossa, invisível, fica à frente da do Explorer na busca do shell32, lê os
//! pedidos de Shell_NotifyIcon e repassa tudo à verdadeira. Quando ela morre, o Explorer volta a ser achado
//! sozinho. A técnica é a do ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell).
//!
//! O mesmo vale para ITaskbarList3: o explorerframe, dentro de cada programa, manda as mensagens à janela
//! guardada na propriedade `TaskbandHWND` da primeira `Shell_TrayWnd`. A nossa aponta para uma filha dela, que
//! lê e repassa à do Explorer. O programa guarda a janela que achou e só procura outra quando ela morre.
mod icon;
mod marks;
mod model;

use doca_types::{Button, Mark, TrayIcon, Window};
use marks::Marks;
use model::Model;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{GetHandleInformation, GetLastError, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::{SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;

const TITLE: PCWSTR = w!("DocaBandeja");
const TASKS_CLASS: PCWSTR = w!("DocaTarefas");
const TASKBAND: PCWSTR = w!("TaskbandHWND");
/// Menos que os 4 s que Shell_NotifyIcon espera por nós.
const LIMIT_MS: u32 = 3500;
const WATCHER_MS: u32 = 200;
/// Quanto o Explorer fica em paz depois de voltar, em voltas do vigia.
const DELAY: u32 = 15;
/// Mensagens de thread, que não passam pela janela e por isso não são repassadas.
const WARN: u32 = WM_APP;
const QUIT: u32 = WM_APP + 1;
/// Só acorda o laço, que depois de cada mensagem vê se há marcas a avisar.
const WAKE: u32 = WM_APP + 2;
const BETWEEN_MARKS: Duration = Duration::from_millis(100);
/// O ManagedShell só posta esta; mandada, ela prende quem espera.
const POST_ONLY: u32 = WM_USER + 372;

thread_local! {
    static MODEL: OnceCell<Arc<Mutex<Model>>> = const { OnceCell::new() };
    /// A barra do Explorer.
    static REAL_ONE: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static NOTICE_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static MARKS: RefCell<Marks> = RefCell::default();
    static MARKS_CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// Enquanto existir, `notice` é chamado (de outra thread) com a lista nova, só quando ela muda, e `marks` com
/// o mapa inteiro das janelas que têm progresso ou selo, também só quando muda.
pub struct Tray {
    model: Arc<Mutex<Model>>,
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Tray {
    pub fn new_one(notice: impl Fn(Vec<TrayIcon>) + Send + 'static, marks: impl Fn(HashMap<Window, Mark>) + Send + 'static) -> Result<Tray, String> {
        Self::in_class(w!("Shell_TrayWnd"), true, notice, marks)
    }

    /// Os testes usam outra classe, para não tocar no Explorer nem nos programas abertos.
    fn in_class(class_name: PCWSTR, ask_for: bool, notice: impl Fn(Vec<TrayIcon>) + Send + 'static, marks: impl Fn(HashMap<Window, Mark>) + Send + 'static) -> Result<Tray, String> {
        let model = Arc::new(Mutex::new(Model::default()));
        let (sender, receives) = sync_channel(1);
        let (m, class_name) = (model.clone(), class_name.0 as usize);
        let thread = std::thread::Builder::new()
            .name("doca-bandeja".into())
            .spawn(move || run(PCWSTR(class_name as _), ask_for, m, notice, marks, |r| _ = sender.send(r)))
            .map_err(|e| format!("bandeja: {e}"))?;
        let id = receives.recv().map_err(|_| "bandeja: a thread caiu".to_string())??;
        Ok(Tray { model, thread: Some(thread), id })
    }

    /// Repassa o clique ao programa; `x` e `y` em pixels físicos da tela.
    pub fn click(&self, id: &str, b: Button, x: i32, y: i32) {
        let Some((window, messages)) = lock_it(&self.model).on_click(id, b, x, y) else { return };
        let window = HWND(window as _);
        unsafe {
            // Sem isto o menu do programa abre atrás e não fecha com um clique fora.
            _ = AllowSetForegroundWindow(process_of(window));
            for (msg, w, l) in messages {
                _ = SendNotifyMessageW(window, msg, WPARAM(w), LPARAM(l));
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        _ = unsafe { PostThreadMessageW(self.id, QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.thread.take() {
            // Solta de dentro do próprio `notice`, esperar por si mesma travaria.
            if t.thread().id() != std::thread::current().id() {
                _ = t.join();
            }
        }
    }
}

fn lock_it(m: &Mutex<Model>) -> MutexGuard<'_, Model> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn process_of(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

fn is_alive(window: Window) -> bool {
    unsafe { IsWindow(Some(HWND(window as _))).as_bool() }
}

fn run(class_name: PCWSTR, ask_for: bool, model: Arc<Mutex<Model>>, notice: impl Fn(Vec<TrayIcon>), marks: impl Fn(HashMap<Window, Mark>), ready: impl FnOnce(Result<u32, String>)) {
    MODEL.with(|m| _ = m.set(model.clone()));
    let mut ours_one = None;
    let mut delay = 0;
    let mut message = MSG::default();
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        // Garante a fila antes de alguém mandar SAIR.
        _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let start = register(class_name, handle_msg).and_then(|()| register(TASKS_CLASS, handle_tasks)).and_then(|()| {
            if SetTimer(None, 0, WATCHER_MS, None) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            watch(class_name, ask_for, &mut ours_one, &mut delay)
        });
        let worked = start.is_ok();
        ready(start.map(|()| GetCurrentThreadId()).map_err(|e| format!("bandeja: {}", e.message())));
        if !worked {
            return;
        }
        let mut previous = vec![];
        let (mut marks_before, mut marks_when) = (HashMap::new(), None::<Instant>);
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match (message.hwnd.is_invalid(), message.message) {
                (true, QUIT) => break,
                (true, WARN) => {
                    NOTICE_REQUESTED.set(false);
                    let list = lock_it(&model).list();
                    if list != previous {
                        previous = list.clone();
                        notice(list);
                    }
                }
                (true, WM_TIMER) => {
                    // Falhou em criar: a volta seguinte tenta de novo.
                    _ = watch(class_name, ask_for, &mut ours_one, &mut delay);
                    if lock_it(&model).remove_dead_ones(is_alive) {
                        request_notice();
                    }
                    change_marks(|m| m.remove_dead(is_alive));
                }
                _ => _ = DispatchMessageW(&message),
            }
            // Cedo demais: fica para uma mensagem seguinte, no pior caso a do vigia.
            if MARKS_CHANGED.get() && marks_when.is_none_or(|q| q.elapsed() >= BETWEEN_MARKS) {
                MARKS_CHANGED.set(false);
                let map = MARKS.with_borrow(Marks::map);
                if map != marks_before {
                    marks_before = map.clone();
                    marks_when = Some(Instant::now());
                    marks(map);
                }
            }
        }
        if let Some(j) = ours_one {
            _ = DestroyWindow(j);
        }
    }
}

fn request_notice() {
    if !NOTICE_REQUESTED.replace(true) {
        _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WARN, WPARAM(0), LPARAM(0)) };
    }
}

/// `f` diz se mudou algo.
fn change_marks(f: impl FnOnce(&mut Marks) -> bool) {
    if MARKS.with_borrow_mut(f) && !MARKS_CHANGED.replace(true) {
        _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WAKE, WPARAM(0), LPARAM(0)) };
    }
}

type Procedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn register(class_name: PCWSTR, proc: Procedure) -> windows::core::Result<()> {
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: class_name, ..Default::default() };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

/// Mantém a nossa janela à frente da verdadeira, e só enquanto a verdadeira existe: um Explorer que está
/// começando e acha uma `Shell_TrayWnd` pronta poderia concluir que já há outra barra.
fn watch(class_name: PCWSTR, ask_for: bool, ours_one: &mut Option<HWND>, delay: &mut u32) -> windows::core::Result<()> {
    unsafe {
        let real_one = Some(REAL_ONE.get()).filter(|v| IsWindow(Some(*v)).as_bool()).or_else(|| {
            // Trocou de janela, mesmo que tão depressa que não vimos a falta.
            if let Some(j) = ours_one.take() {
                _ = DestroyWindow(j);
                *delay = DELAY;
                // Até voltarmos, os programas falam direto com o Explorer: o que temos ficaria velho.
                change_marks(|m| m.remove_dead(|_| false));
            }
            find_all(class_name)
        });
        let Some(real_one) = real_one else {
            REAL_ONE.set(HWND::default());
            *delay = DELAY;
            return Ok(());
        };
        REAL_ONE.set(real_one);
        if *delay > 0 {
            *delay -= 1;
            return Ok(());
        }
        let (window, new_one) = match *ours_one {
            Some(j) => (j, false),
            None => {
                // Em camadas e sem atributos definidos, nunca aparece, nem se alguém mandar mostrar a barra.
                let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
                let j = CreateWindowExW(ex, class_name, TITLE, WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
                *ours_one = Some(j);
                // Morre com a mãe, e com ela a propriedade. Se falhar, só ficam faltando as marcas.
                if let Ok(t) = CreateWindowExW(WINDOW_EX_STYLE(0), TASKS_CLASS, None, WS_CHILD, 0, 0, 0, 0, Some(j), None, Some(GetModuleHandleW(None)?.into()), None) {
                    _ = SetPropW(j, TASKBAND, Some(HANDLE(t.0)));
                }
                (j, true)
            }
        };
        // Há programas que acham a barra pela classe e medem a janela.
        let (mut hers, mut my_own) = (RECT::default(), RECT::default());
        if GetWindowRect(real_one, &mut hers).is_ok() && GetWindowRect(window, &mut my_own).is_ok() && hers != my_own {
            _ = SetWindowPos(window, None, hers.left, hers.top, hers.right - hers.left, hers.bottom - hers.top, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        if FindWindowExW(None, None, class_name, PCWSTR::null()).is_ok_and(|p| p != window) {
            _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
        if new_one && ask_for {
            request_registrations(real_one);
        }
        Ok(())
    }
}

fn find_all(class_name: PCWSTR) -> Option<HWND> {
    let mut previous = None;
    loop {
        let found_one = unsafe { FindWindowExW(None, previous, class_name, PCWSTR::null()) }.ok()?;
        let mut title = [0u16; 32];
        let n = unsafe { InternalGetWindowText(found_one, &mut title) };
        if title[..n.max(0) as usize] != *unsafe { TITLE.as_wide() } {
            return Some(found_one);
        }
        previous = Some(found_one);
    }
}

/// Pede que os programas registrem os ícones de novo. Em vez de difundir, pula a Doca e o Explorer.
fn request_registrations(real_one: HWND) {
    unsafe extern "system" fn each(window: HWND, l: LPARAM) -> BOOL {
        let (explorer, msg) = unsafe { *(l.0 as *const (u32, u32)) };
        let pid = process_of(window);
        if pid != explorer && pid != unsafe { GetCurrentProcessId() } {
            _ = unsafe { SendNotifyMessageW(window, msg, WPARAM(0), LPARAM(0)) };
        }
        true.into()
    }
    let info_data = (process_of(real_one), TASKBAR_CREATED.get());
    if info_data.1 != 0 {
        _ = unsafe { EnumWindows(Some(each), LPARAM(&info_data as *const _ as isize)) };
    }
}

/// Entrega à `bar` do Explorer do mesmo jeito que chegou e devolve a resposta dela, ou 0 se ela não atender.
/// Enquanto espera, outros pedidos entram por `handle_msg`: nada pode ficar trancado aqui.
fn relay(bar: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if bar.is_invalid() {
        return LRESULT(0);
    }
    unsafe {
        let how_to = InSendMessageEx(None);
        if msg == POST_ONLY || how_to & (ISMEX_SEND | ISMEX_NOTIFY | ISMEX_CALLBACK) == 0 {
            _ = PostMessageW(Some(bar), msg, w, l);
            return LRESULT(0);
        }
        if how_to & ISMEX_NOTIFY != 0 {
            _ = SendNotifyMessageW(bar, msg, w, l);
            return LRESULT(0);
        }
        let mut answer = 0;
        let r = SendMessageTimeoutW(bar, msg, w, l, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, LIMIT_MS, Some(&mut answer));
        LRESULT(if r.0 == 0 { 0 } else { answer as isize })
    }
}

/// Chama `f` com uma cópia dos `size` bytes de `ours_one` em memória dividida com o Explorer e traz de volta o
/// que ele escreveu. `None` se não houver memória.
unsafe fn with_copy(ours_one: *mut c_void, size: usize, explorer: u32, f: impl FnOnce(HANDLE) -> LRESULT) -> Option<LRESULT> {
    unsafe {
        let its_own = SHAllocShared(Some(ours_one), u32::try_from(size).ok()?, explorer);
        if its_own.is_invalid() {
            return None;
        }
        let answer = f(its_own);
        let comes_back = SHLockShared(its_own, explorer);
        if !comes_back.is_null() {
            std::ptr::copy_nonoverlapping(comes_back as *const u8, ours_one as *mut u8, size);
            _ = SHUnlockShared(comes_back);
        }
        _ = SHFreeShared(its_own, explorer);
        Some(answer)
    }
}

/// O programa criou a memória dividida para o dono da janela que achou, que somos nós: o Explorer precisa de
/// uma dele. O tamanho não vem junto, então vai tudo até o fim do trecho mapeado.
fn relay_memory(bar: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let memory = HANDLE(l.0 as _);
    unsafe {
        // Entre processos o shcore de hoje manda um átomo; qualquer outro número ele seguiria como ponteiro.
        // shortcut: num Windows que mande um identificador, dica e botões da miniatura não chegam ao Explorer.
        if bar.is_invalid() || !(0xc000..=0xffff).contains(&l.0) {
            return LRESULT(0);
        }
        let ours_one = SHLockShared(memory, GetCurrentProcessId());
        if ours_one.is_null() {
            return LRESULT(0);
        }
        let mut stretch_span = MEMORY_BASIC_INFORMATION::default();
        let answer = (VirtualQuery(Some(ours_one), &mut stretch_span, size_of::<MEMORY_BASIC_INFORMATION>()) != 0).then(|| {
            let size = stretch_span.BaseAddress as usize + stretch_span.RegionSize - ours_one as usize;
            with_copy(ours_one, size, process_of(bar), |its_own| relay(bar, msg, w, LPARAM(its_own.0 as isize)))
        });
        _ = SHUnlockShared(ours_one);
        answer.flatten().unwrap_or_default()
    }
}

/// As mensagens de ITaskbarList3 e das irmãs dela.
unsafe extern "system" fn handle_tasks(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg < WM_USER {
        // Qualquer um pode mandar fechar; aí o progresso pararia até a Doca reabrir.
        return if msg == WM_CLOSE { LRESULT(0) } else { unsafe { DefWindowProcW(window, msg, w, l) } };
    }
    let owner_window = w.0 as Window;
    if is_alive(owner_window) {
        match msg {
            marks::PROGRESS => change_marks(|m| (m.progress(owner_window, l.0), true).1),
            marks::STATE => change_marks(|m| (m.state(owner_window, l.0), true).1),
            marks::BADGE => {
                // Antes de repassar: quem mandou destrói o ícone quando deixa de esperar.
                let badge = (l.0 != 0).then(|| icon::copy_out(l.0)).flatten().map(Arc::new);
                change_marks(|m| (m.badge(owner_window, badge), true).1);
            }
            _ => {}
        }
    }
    let bar = HWND(unsafe { GetPropW(REAL_ONE.get(), TASKBAND) }.0);
    if l.0 != 0 && marks::WITH_MEMORY.contains(&msg) {
        relay_memory(bar, msg, w, l)
    } else {
        relay(bar, msg, w, l)
    }
}

/// SHAppBarMessage chamada pela própria Doca: como a barra achada é do mesmo processo, o shlwapi manda um
/// ponteiro no lugar da memória dividida, e o Explorer não o abre. Troca por memória dele e traz a resposta.
/// `None` para todo o resto, que segue sem alteração.
fn relay_from_doca(w: WPARAM, copy_of: &COPYDATASTRUCT) -> Option<LRESULT> {
    /// APPBARDATA de 32 bits, mensagem, memória e o processo dela, com os enchimentos.
    const REQUEST: usize = 64;
    const INFO_DATA: usize = 40;
    const HEADER: usize = 16;
    if copy_of.dwData != 0 || copy_of.cbData as usize != REQUEST || copy_of.lpData.is_null() {
        return None;
    }
    unsafe {
        let mut request = [0u8; REQUEST];
        request.copy_from_slice(std::slice::from_raw_parts(copy_of.lpData as *const u8, REQUEST));
        let memory = HANDLE(u64::from_le_bytes(request[48..56].try_into().ok()?) as _);
        let owner = u32::from_le_bytes(request[56..60].try_into().ok()?);
        if memory.is_invalid() || owner != GetCurrentProcessId() || GetHandleInformation(memory, &mut 0).is_ok() {
            return None;
        }
        // O número veio de fora: confere que é memória nossa antes de alguém seguir o ponteiro.
        let mut sample = [0u8; HEADER + INFO_DATA];
        ReadProcessMemory(GetCurrentProcess(), memory.0, sample.as_mut_ptr() as _, sample.len(), None).ok()?;
        let ours_one = SHLockShared(memory, owner);
        if ours_one.is_null() {
            return None;
        }
        let explorer = process_of(REAL_ONE.get());
        let answer = with_copy(ours_one, INFO_DATA, explorer, |its_own| {
            request[48..56].copy_from_slice(&(its_own.0 as u64).to_le_bytes());
            request[56..60].copy_from_slice(&explorer.to_le_bytes());
            let new_one = COPYDATASTRUCT { lpData: request.as_mut_ptr() as _, ..*copy_of };
            relay(REAL_ONE.get(), WM_COPYDATA, w, LPARAM(&new_one as *const _ as isize))
        });
        _ = SHUnlockShared(ours_one);
        answer
    }
}

unsafe extern "system" fn handle_msg(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let copy_of = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() };
            // 1 é Shell_NotifyIcon; os outros (barras de aplicativo, posição de ícone) só passam.
            let request = copy_of.filter(|c| c.dwData == 1 && !c.lpData.is_null()).and_then(|c| model::decode(unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) }));
            // Antes de repassar, porque o ícone só vale com certeza enquanto o dono espera.
            let image = request.as_ref().and_then(|p| p.hicon).and_then(icon::copy_out).map(Arc::new);
            let answer = copy_of.and_then(|c| relay_from_doca(w, c)).unwrap_or_else(|| relay(REAL_ONE.get(), msg, w, l));
            if let Some(p) = request {
                MODEL.with(|m| m.get().map(|m| lock_it(m).apply(p, image, answer.0 != 0, is_alive)));
                request_notice();
            }
            answer
        }
        // Repassado, fechar a Doca pelo Windows abriria o "Desligar o Windows" do Explorer.
        WM_CLOSE => LRESULT(0),
        WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_CLOSE => LRESULT(0),
        // Difundida pelo Explorer, já chega à barra dele.
        _ if msg == TASKBAR_CREATED.get() => LRESULT(0),
        WM_COMMAND | WM_SYSCOMMAND | WM_HOTKEY | WM_APPCOMMAND | WM_USER.. => relay(REAL_ONE.get(), msg, w, l),
        _ => unsafe { DefWindowProcW(window, msg, w, l) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    /// Uma barra de mentira em outra thread: responde 7 a tudo que não é básico, até receber WM_CLOSE.
    fn bar(class_name: PCWSTR) -> (HWND, JoinHandle<()>, Receiver<u32>) {
        unsafe extern "system" fn proc(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            match msg {
                WM_COPYDATA | WM_COMMAND | WM_USER.. => {
                    SEEN_ONES.with(|v| v.get().map(|v: &std::sync::mpsc::Sender<u32>| v.send(msg)));
                    LRESULT(7)
                }
                WM_DESTROY => {
                    unsafe { PostQuitMessage(0) };
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(j, msg, w, l) },
            }
        }
        thread_local!(static SEEN_ONES: OnceCell<std::sync::mpsc::Sender<u32>> = const { OnceCell::new() });
        let (sender, receives) = channel();
        let (seen_ones, views_r) = channel();
        let class_name = class_name.0 as usize;
        let t = std::thread::spawn(move || unsafe {
            SEEN_ONES.with(|v| _ = v.set(seen_ones));
            // A classe precisa ter o mesmo nome, mas outro procedimento: troca depois de criada.
            register(PCWSTR(class_name as _), handle_msg).unwrap();
            let j = CreateWindowExW(WS_EX_TOOLWINDOW, PCWSTR(class_name as _), w!(""), WS_POPUP, 3, 4, 50, 60, None, None, None, None).unwrap();
            SetWindowLongPtrW(j, GWLP_WNDPROC, proc as *const () as isize);
            sender.send(j.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        });
        (HWND(receives.recv().unwrap() as _), t, views_r)
    }

    fn first_one(class_name: PCWSTR) -> Option<HWND> {
        unsafe { FindWindowExW(None, None, class_name, PCWSTR::null()) }.ok()
    }
    fn until(deadline_ms: u64, f: impl Fn() -> bool) -> bool {
        (0..deadline_ms / 20).any(|_| f() || (std::thread::sleep(Duration::from_millis(20)), false).1)
    }

    #[test]
    fn relays_and_survives_a_taskbar_that_restarts() {
        let class_name = w!("DocaTesteBandeja");
        let (one, t1, seen_ones) = bar(class_name);
        let b = Tray::in_class(class_name, false, |_| {}, |_| {}).unwrap();
        let ours_one = first_one(class_name).unwrap();
        assert!(ours_one != one, "ficou à frente");
        assert_eq!(find_all(class_name), Some(one));
        let (mut r, mut s) = (RECT::default(), RECT::default());
        unsafe {
            GetWindowRect(one, &mut r).unwrap();
            GetWindowRect(ours_one, &mut s).unwrap();
            assert_eq!(r, s, "mesmas medidas");
            let registered = RegisterWindowMessageW(w!("DocaTesteMensagem"));
            let copy_of = COPYDATASTRUCT { dwData: 1, cbData: 0, lpData: std::ptr::null_mut() };
            for m in [WM_COPYDATA, WM_COMMAND, WM_USER + 5, registered] {
                let l = LPARAM(if m == WM_COPYDATA { &copy_of as *const _ as isize } else { 0 });
                assert_eq!(SendMessageW(ours_one, m, None, Some(l)).0, 7, "{m:x}");
                assert_eq!(seen_ones.recv_timeout(Duration::from_secs(1)), Ok(m));
            }
            PostMessageW(Some(ours_one), WM_USER + 6, WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(seen_ones.recv_timeout(Duration::from_secs(1)), Ok(WM_USER + 6));
            for m in [WM_CLOSE, RegisterWindowMessageW(w!("TaskbarCreated"))] {
                assert_eq!(SendMessageW(ours_one, m, None, None).0, 0);
            }
            assert!(seen_ones.try_recv().is_err() && is_alive(ours_one.0 as Window) && is_alive(one.0 as Window));
            _ = PostMessageW(Some(one), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        t1.join().unwrap();
        assert!(until(2000, || first_one(class_name).is_none()), "saiu da frente junto com a barra");
        let (two, t2, _v) = bar(class_name);
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(first_one(class_name), Some(two), "espera a barra se arrumar");
        assert!(until(5000, || first_one(class_name) != Some(two)), "voltou à frente");
        drop(b);
        assert_eq!(first_one(class_name), Some(two), "sem nós, a verdadeira é a achada");
        _ = unsafe { PostMessageW(Some(two), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        t2.join().unwrap();
    }

    #[test]
    fn marks_read_relayed_and_throttled() {
        let class_name = w!("DocaTesteTarefas");
        // A mesma janela de mentira serve de barra e de lista de tarefas.
        let (explorer, t, seen_ones) = bar(class_name);
        unsafe { SetPropW(explorer, TASKBAND, Some(HANDLE(explorer.0))).unwrap() };
        let (sender, maps) = channel();
        let b = Tray::in_class(class_name, false, |_| {}, move |m| _ = sender.send((Instant::now(), m))).unwrap();
        let deadline = Duration::from_secs(2);
        unsafe {
            let tasks = HWND(GetPropW(first_one(class_name).unwrap(), TASKBAND).0);
            assert!(tasks != explorer && is_alive(tasks.0 as Window));
            let owner_window = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            let (w, id) = (WPARAM(owner_window.0 as usize), owner_window.0 as Window);
            for i in 1..=200 {
                PostMessageW(Some(tasks), marks::PROGRESS, w, LPARAM(0xfffe * i / 200)).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!((0..200).all(|_| seen_ones.recv_timeout(deadline) == Ok(marks::PROGRESS)), "tudo segue ao Explorer");
            let mut everything = vec![maps.recv_timeout(deadline).unwrap()];
            while everything.last().unwrap().1[&id].progress != Some(doca_types::Progress::Normal(1.0)) {
                everything.push(maps.recv_timeout(deadline).expect("o último sempre chega"));
            }
            assert!(everything.len() > 2 && everything.windows(2).all(|p| p[1].0 - p[0].0 >= BETWEEN_MARKS - Duration::from_millis(5)), "{} avisos", everything.len());

            let icon = LoadIconW(None, IDI_WARNING).unwrap();
            assert_eq!(SendMessageW(tasks, marks::BADGE, Some(w), Some(LPARAM(icon.0 as isize))).0, 7);
            assert_eq!(seen_ones.recv_timeout(deadline), Ok(marks::BADGE));
            assert!(maps.recv_timeout(deadline).unwrap().1[&id].badge.is_some());
            // Número inventado, átomo ou não: nem seguimos, nem entregamos ao Explorer.
            for fake in [0x1234_5670, 0x2c4, -1, 0xffff] {
                assert_eq!(SendMessageW(tasks, WM_USER + 85, Some(w), Some(LPARAM(fake))).0, 0);
            }
            assert_eq!(SendMessageW(tasks, WM_CLOSE, None, None).0, 0);
            assert!(seen_ones.try_recv().is_err() && is_alive(tasks.0 as Window));
            DestroyWindow(owner_window).unwrap();
            assert!(maps.recv_timeout(deadline).unwrap().1.is_empty(), "janela morta sai");
            drop(b);
            assert!(!is_alive(tasks.0 as Window), "sem nós, os programas procuram de novo");
            assert_eq!(GetPropW(explorer, TASKBAND).0, explorer.0, "a do Explorer não foi tocada");
            _ = PostMessageW(Some(explorer), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        t.join().unwrap();
    }
}
