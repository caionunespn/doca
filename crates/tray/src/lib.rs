//! The icons of background programs.
//!
//! An invisible `Shell_TrayWnd` window of ours sits ahead of Explorer's in shell32's search, reads the
//! Shell_NotifyIcon requests and forwards everything to the real one. When it dies, Explorer is found again
//! by itself. The technique is ManagedShell's (Apache-2.0, github.com/cairoshell/ManagedShell).
//!
//! The same goes for ITaskbarList3: explorerframe, inside each program, sends the messages to the window
//! stored in the `TaskbandHWND` property of the first `Shell_TrayWnd`. Ours points to a child of it, which
//! reads and forwards to Explorer's. The program keeps the window it found and only looks for another when it dies.
mod buttons;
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
/// Less than the 4 s that Shell_NotifyIcon waits for us.
const LIMIT_MS: u32 = 3500;
const WATCHER_MS: u32 = 200;
/// How long Explorer is left alone after coming back, in watcher rounds.
const DELAY: u32 = 15;
/// Thread messages, which don't go through the window and so are not forwarded.
const WARN: u32 = WM_APP;
const QUIT: u32 = WM_APP + 1;
/// Only wakes the loop, which after each message checks for marks to report.
const WAKE: u32 = WM_APP + 2;
const BETWEEN_MARKS: Duration = Duration::from_millis(100);
/// ManagedShell only posts this one; if sent, it hangs whoever is waiting.
const POST_ONLY: u32 = WM_USER + 372;

thread_local! {
    static MODEL: OnceCell<Arc<Mutex<Model>>> = const { OnceCell::new() };
    /// Explorer's taskbar.
    static REAL_ONE: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static NOTICE_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static MARKS: RefCell<Marks> = RefCell::default();
    static MARKS_CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// While it exists, `notice` is called (from another thread) with the new list, only when it changes, and `marks` with
/// the whole map of windows that have progress or a badge, also only when it changes.
pub struct Tray {
    model: Arc<Mutex<Model>>,
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Tray {
    pub fn new_one(notice: impl Fn(Vec<TrayIcon>) + Send + 'static, marks: impl Fn(HashMap<Window, Mark>) + Send + 'static) -> Result<Tray, String> {
        Self::in_class(w!("Shell_TrayWnd"), true, notice, marks)
    }

    /// Tests use another class, so they don't touch Explorer or the open programs.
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

    /// Forwards the click to the program; `x` and `y` in physical screen pixels.
    pub fn click(&self, id: &str, b: Button, x: i32, y: i32) {
        let Some((window, messages)) = lock_it(&self.model).on_click(id, b, x, y) else { return };
        let window = HWND(window as _);
        unsafe {
            // Without this the program's menu opens behind and doesn't close on an outside click.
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
            // Dropped from inside `notice` itself, waiting for itself would deadlock.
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
        // Makes sure the queue exists before anyone sends SAIR.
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
                    // Creation failed: the next round tries again.
                    _ = watch(class_name, ask_for, &mut ours_one, &mut delay);
                    if lock_it(&model).remove_dead_ones(is_alive) {
                        request_notice();
                    }
                    change_marks(|m| m.remove_dead(is_alive));
                }
                _ => _ = DispatchMessageW(&message),
            }
            // Too early: left for a later message, at worst the watcher's.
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

/// `f` says whether anything changed.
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

/// Keeps our window ahead of the real one, and only while the real one exists: a starting Explorer that finds a ready
/// `Shell_TrayWnd` could conclude there is already another taskbar.
fn watch(class_name: PCWSTR, ask_for: bool, ours_one: &mut Option<HWND>, delay: &mut u32) -> windows::core::Result<()> {
    unsafe {
        let real_one = Some(REAL_ONE.get()).filter(|v| IsWindow(Some(*v)).as_bool()).or_else(|| {
            // The window changed, even if so fast that we didn't see it missing.
            if let Some(j) = ours_one.take() {
                _ = DestroyWindow(j);
                *delay = DELAY;
                // Until we come back, programs talk directly to Explorer: what we have would go stale.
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
                // Layered and with no attributes set, it never shows, not even if someone tells the bar to show.
                let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
                let j = CreateWindowExW(ex, class_name, TITLE, WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
                *ours_one = Some(j);
                // Dies with its parent, and the property with it. If it fails, only the marks are missing.
                if let Ok(t) = CreateWindowExW(WINDOW_EX_STYLE(0), TASKS_CLASS, None, WS_CHILD, 0, 0, 0, 0, Some(j), None, Some(GetModuleHandleW(None)?.into()), None) {
                    _ = SetPropW(j, TASKBAND, Some(HANDLE(t.0)));
                }
                (j, true)
            }
        };
        // Some programs find the bar by class and measure the window.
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

/// Asks programs to register their icons again. Instead of broadcasting, skips Doca and Explorer.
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

/// Delivers to Explorer's `bar` the same way it arrived and returns its reply, or 0 if it doesn't answer. While
/// waiting, other requests come in through `handle_msg`: nothing can stay locked here.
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

/// Calls `f` with a copy of the `size` bytes of `ours_one` in memory shared with Explorer and brings back what it
/// wrote. `None` if there is no memory.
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

/// The program created the shared memory for the owner of the window it found, which is us: Explorer needs one of its
/// own. The size doesn't come along, so everything up to the end of the mapped region goes.
fn relay_memory(bar: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if bar.is_invalid() {
        return LRESULT(0);
    }
    // SAFETY: the memory is mapped while `with_shared` calls.
    let copy = |b: *mut [u8]| unsafe { with_copy(b as *mut c_void, b.len(), process_of(bar), |its_own| relay(bar, msg, w, LPARAM(its_own.0 as isize))) };
    with_shared(l, copy).flatten().unwrap_or_default()
}

/// What a program put in the shared memory of `l`, up to the end of the mapped region. Valid only during the call.
fn with_shared<T>(l: LPARAM, f: impl FnOnce(*mut [u8]) -> T) -> Option<T> {
    // Between processes today's shcore sends an atom; any other number it would follow as a pointer.
    // shortcut: on a Windows that sends a handle, the thumbnail tooltip and buttons are lost.
    if !(0xc000..=0xffff).contains(&l.0) {
        return None;
    }
    unsafe {
        let ours_one = SHLockShared(HANDLE(l.0 as _), GetCurrentProcessId());
        if ours_one.is_null() {
            return None;
        }
        let mut region = MEMORY_BASIC_INFORMATION::default();
        let known = VirtualQuery(Some(ours_one), &mut region, size_of::<MEMORY_BASIC_INFORMATION>()) != 0;
        let size = (region.BaseAddress as usize + region.RegionSize).saturating_sub(ours_one as usize);
        let r = known.then(|| f(std::ptr::slice_from_raw_parts_mut(ours_one as *mut u8, size)));
        _ = SHUnlockShared(ours_one);
        r
    }
}

/// The ITaskbarList3 messages and those of its siblings.
unsafe extern "system" fn handle_tasks(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg < WM_USER {
        // Anyone can send a close; then progress would stop until Doca reopens.
        return if msg == WM_CLOSE { LRESULT(0) } else { unsafe { DefWindowProcW(window, msg, w, l) } };
    }
    let owner_window = w.0 as Window;
    if is_alive(owner_window) {
        match msg {
            marks::PROGRESS => change_marks(|m| (m.progress(owner_window, l.0), true).1),
            marks::STATE => change_marks(|m| (m.state(owner_window, l.0), true).1),
            marks::BADGE => {
                // Before forwarding: the sender destroys the icon when it stops waiting.
                let badge = (l.0 != 0).then(|| icon::copy_out(l.0)).flatten().map(Arc::new);
                change_marks(|m| (m.badge(owner_window, badge), true).1);
            }
            marks::ADD_BUTTONS | marks::UPDATE_BUTTONS => {
                let said = with_shared(l, |b| buttons::parse(unsafe { &*b }, icon::copy_out)).unwrap_or_default();
                change_marks(|m| (m.buttons(owner_window, said, msg == marks::ADD_BUTTONS), true).1);
            }
            marks::BUTTON_IMAGES => {
                if let Some(images) = with_shared(l, |b| buttons::images(unsafe { &*b })).flatten() {
                    change_marks(|m| (m.images(owner_window, images), true).1);
                }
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

/// SHAppBarMessage called by Doca itself: since the bar found belongs to the same process, shlwapi sends a
/// pointer instead of shared memory, and Explorer can't open it. Swaps it for memory of its own and brings back the reply.
/// `None` for everything else, which goes on unchanged.
fn relay_from_doca(w: WPARAM, copy_of: &COPYDATASTRUCT) -> Option<LRESULT> {
    /// 32-bit APPBARDATA, message, memory and its process, with the padding.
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
        // The number came from outside: checks that it is our memory before anyone follows the pointer.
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
            // 1 is Shell_NotifyIcon; the others (app bars, icon position) just pass through.
            let request = copy_of.filter(|c| c.dwData == 1 && !c.lpData.is_null()).and_then(|c| model::decode(unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) }));
            // Before forwarding, because the icon is only surely valid while the owner waits.
            let image = request.as_ref().and_then(|p| p.hicon).and_then(icon::copy_out).map(Arc::new);
            let answer = copy_of.and_then(|c| relay_from_doca(w, c)).unwrap_or_else(|| relay(REAL_ONE.get(), msg, w, l));
            if let Some(p) = request {
                MODEL.with(|m| m.get().map(|m| lock_it(m).apply(p, image, answer.0 != 0, is_alive)));
                request_notice();
            }
            answer
        }
        // If forwarded, closing Doca through Windows would open Explorer's "Shut Down Windows".
        WM_CLOSE => LRESULT(0),
        WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_CLOSE => LRESULT(0),
        // Broadcast by Explorer, it already reaches its bar.
        _ if msg == TASKBAR_CREATED.get() => LRESULT(0),
        WM_COMMAND | WM_SYSCOMMAND | WM_HOTKEY | WM_APPCOMMAND | WM_USER.. => relay(REAL_ONE.get(), msg, w, l),
        _ => unsafe { DefWindowProcW(window, msg, w, l) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    /// A fake bar on another thread: answers 7 to everything that isn't basic, until it gets WM_CLOSE.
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
            // The class needs the same name but another procedure: swapped after creation.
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
        assert!(ours_one != one, "ended up in front");
        assert_eq!(find_all(class_name), Some(one));
        let (mut r, mut s) = (RECT::default(), RECT::default());
        unsafe {
            GetWindowRect(one, &mut r).unwrap();
            GetWindowRect(ours_one, &mut s).unwrap();
            assert_eq!(r, s, "same measurements");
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
        assert!(until(2000, || first_one(class_name).is_none()), "left the front along with the bar");
        let (two, t2, _v) = bar(class_name);
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(first_one(class_name), Some(two), "wait for the bar to settle");
        assert!(until(5000, || first_one(class_name) != Some(two)), "back in front");
        drop(b);
        assert_eq!(first_one(class_name), Some(two), "without us, the real one is found");
        _ = unsafe { PostMessageW(Some(two), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        t2.join().unwrap();
    }

    #[test]
    fn marks_read_relayed_and_throttled() {
        let class_name = w!("DocaTesteTarefas");
        // The same fake window serves as bar and as task list.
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
            assert!((0..200).all(|_| seen_ones.recv_timeout(deadline) == Ok(marks::PROGRESS)), "everything goes on to Explorer");
            let mut everything = vec![maps.recv_timeout(deadline).unwrap()];
            while everything.last().unwrap().1[&id].progress != Some(doca_types::Progress::Normal(1.0)) {
                everything.push(maps.recv_timeout(deadline).expect("the last one always arrives"));
            }
            assert!(everything.len() > 2 && everything.windows(2).all(|p| p[1].0 - p[0].0 >= BETWEEN_MARKS - Duration::from_millis(5)), "{} notices", everything.len());

            let icon = LoadIconW(None, IDI_WARNING).unwrap();
            assert_eq!(SendMessageW(tasks, marks::BADGE, Some(w), Some(LPARAM(icon.0 as isize))).0, 7);
            assert_eq!(seen_ones.recv_timeout(deadline), Ok(marks::BADGE));
            assert!(maps.recv_timeout(deadline).unwrap().1[&id].badge.is_some());
            // Made-up number, atom or not: we neither follow it nor hand it to Explorer.
            for fake in [0x1234_5670, 0x2c4, -1, 0xffff] {
                assert_eq!(SendMessageW(tasks, WM_USER + 85, Some(w), Some(LPARAM(fake))).0, 0);
            }
            assert_eq!(SendMessageW(tasks, WM_CLOSE, None, None).0, 0);
            assert!(seen_ones.try_recv().is_err() && is_alive(tasks.0 as Window));
            DestroyWindow(owner_window).unwrap();
            assert!(maps.recv_timeout(deadline).unwrap().1.is_empty(), "dead window goes away");
            drop(b);
            assert!(!is_alive(tasks.0 as Window), "without us, programs search again");
            assert_eq!(GetPropW(explorer, TASKBAND).0, explorer.0, "Explorer's one was not touched");
            _ = PostMessageW(Some(explorer), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        t.join().unwrap();
    }
}
