//! The open windows: list, actions and change notifications.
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
use windows::Win32::UI::Shell::THBN_CLICKED;
use windows::Win32::UI::WindowsAndMessaging::*;

mod space;
pub use space::{placement, put_back, stack_up};

/// The windows in the order they appeared. One that hid keeps its place as long as it exists.
static ORDER: Mutex<Vec<Window>> = Mutex::new(Vec::new());

fn hwnd(j: Window) -> HWND {
    HWND(j as *mut c_void)
}

pub fn enumerate_all() -> Vec<WindowInfo> {
    let mut top_y: Vec<Window> = vec![];
    // SAFETY: `note_down` only uses the pointer during the call, and `top_y` outlives it.
    let whole = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) }.is_ok();
    // SAFETY: queries without pointers.
    let front = unsafe { GetForegroundWindow() };
    // With a dialog in front, its owner window is the one that counts as active.
    let owner_window = unsafe { GetAncestor(front, GA_ROOTOWNER) };
    let found_ones: Vec<WindowInfo> = top_y.iter().filter_map(|&j| read(j, front, owner_window)).collect();

    let mut order = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    let seen_ones: Vec<Window> = found_ones.iter().map(|a| a.id).collect();
    // An enumeration that failed midway doesn't prove the others are gone, but IsWindow does.
    update_order(&mut order, &seen_ones, |j| (whole && top_y.contains(&j)) || unsafe { IsWindow(Some(hwnd(j))) }.as_bool());
    let mut found_ones = found_ones;
    found_ones.sort_by_key(|a| order.iter().position(|&j| j == a.id));
    found_ones
}

/// All top-level ones, front to back.
pub fn in_z_order() -> Vec<Window> {
    let mut top_y: Vec<Window> = vec![];
    // SAFETY: `note_down` only uses the pointer during the call, and `top_y` outlives it.
    let _ = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) };
    top_y
}

unsafe extern "system" fn note_down(h: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `enumerate_all` passes the address of a live Vec.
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

/// What decides whether a window gets a button.
#[derive(Clone, Copy)]
struct InfoData<'a> {
    visible: bool,
    owned: bool,
    ex_style: WINDOW_EX_STYLE,
    /// Hidden by DWM: another virtual desktop, or a suspended Store app.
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

/// Internal window of Store apps. Loose at the top level, it is part of the system (Start menu, touch keyboard).
const CORE: &str = "Windows.UI.Core.CoreWindow";

fn read(j: Window, front: HWND, owner_window: HWND) -> Option<WindowInfo> {
    let h = hwnd(j);
    // SAFETY: queries by HWND, which fail harmlessly if the window already died; the buffers are local.
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        // GetWindowText would wait on a hung process; this one reads the text stored in the kernel.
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
    // SAFETY: the buffer is local.
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

fn process_of(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` is local.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn window_aumid(h: HWND) -> Option<String> {
    // SAFETY: the returned interface is ours and released at the end.
    let value = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h).ok()?.GetValue(&PKEY_AppUserModel_ID).ok()? };
    BSTR::try_from(&value).ok().map(|s| s.to_string()).filter(|s| !s.is_empty())
}

/// A process's executable and package AUMID.
fn of_process(pid: u32) -> (Option<PathBuf>, Option<String>) {
    // SAFETY: the handle is closed here, and the sizes passed are those of the buffers.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let exe = exe.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])));
        let mut n = buf.len() as u32;
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(buf.as_mut_ptr())));
        // The returned size counts the trailing zero.
        let aumid = (r == ERROR_SUCCESS && n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]));
        let _ = CloseHandle(p);
        (exe, aumid)
    }
}

/// The app's process inside an ApplicationFrameHost frame.
fn uwp_process(frame: HWND, aumid: Option<&str>) -> Option<u32> {
    if let Some(&inside) = core_windows(Some(frame)).first() {
        return Some(process_of(inside));
    }
    // Minimized, the CoreWindow leaves the frame and sits loose at the top level; the AUMID says whose it is.
    let aumid = aumid?;
    core_windows(None).into_iter().map(process_of).find(|&p| of_process(p).1.is_some_and(|a| a.eq_ignore_ascii_case(aumid)))
}

fn core_windows(parent: Option<HWND>) -> Vec<HWND> {
    let mut found_ones: Vec<HWND> = vec![];
    // SAFETY: search by HWND; if `last_one` dies midway, the search fails and ends.
    while let Ok(h) = unsafe { FindWindowExW(parent, found_ones.last().copied(), w!("Windows.UI.Core.CoreWindow"), None) } {
        // If the z order changes midway, the search may return to one already seen.
        if h.is_invalid() || found_ones.contains(&h) {
            break;
        }
        found_ones.push(h);
    }
    found_ones
}

/// Brings to the front, restoring if minimized.
pub fn activate(j: Window) {
    let h = hwnd(j);
    // SAFETY: none of these waits on the window's owner process.
    unsafe {
        if IsIconic(h).as_bool() && !ShowWindowAsync(h, SW_RESTORE).as_bool() {
            // An administrator window refuses ShowWindowAsync; this is Alt+Tab's, which gets through.
            SwitchToThisWindow(h, true);
            return;
        }
        // With a modal dialog open, it is the one that gets the keyboard.
        let target = GetLastActivePopup(h);
        let target = if target.is_invalid() || !IsWindowVisible(target).as_bool() { h } else { target };
        // The click on the dock was the last input, which gives us the right; if that has passed, tries like Alt+Tab.
        if !SetForegroundWindow(target).as_bool() {
            SwitchToThisWindow(target, true);
        }
    }
}

pub fn minimize(j: Window) {
    // SAFETY: only queues the request.
    let _ = unsafe { ShowWindowAsync(hwnd(j), SW_MINIMIZE) };
}

/// Asks to close, like the X.
pub fn close(j: Window) {
    // SC_CLOSE, not WM_CLOSE: respects a window disabled by a modal dialog. SAFETY: only queues the request.
    let _ = unsafe { PostMessageW(Some(hwnd(j)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)) };
}

/// The click on a button the program put under its thumbnail, told the way the taskbar tells it.
pub fn thumb_button(j: Window, id: u32) {
    let w = (THBN_CLICKED << 16) | (id & 0xffff);
    // SAFETY: only queues the message.
    let _ = unsafe { PostMessageW(Some(hwnd(j)), WM_COMMAND, WPARAM(w as usize), LPARAM(0)) };
}

/// Puts the window on one half of its monitor's free area, maximizes it or moves it to the next monitor. Waits for it:
/// call off the UI thread.
pub fn snap_window(j: Window, where_to: Snap) {
    let h = hwnd(j);
    // SAFETY: queries and requests by HWND, with local outputs.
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

/// Puts the window on the monitor of this screen point, with its middle on it. At the edges, as when dragging by the
/// title: on the sides it takes half, at the top it maximizes. Waits for it: call off the UI thread.
pub fn carry_to(j: Window, x: i32, y: i32) {
    let h = hwnd(j);
    // SAFETY: queries and requests by HWND, with local outputs.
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

/// The monitor edge the point touches.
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

/// `r` centered on the point, shrunk and pulled inside the area.
fn around(x: i32, y: i32, r: RECT, a: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(a.right - a.left), (r.bottom - r.top).min(a.bottom - a.top));
    let (x, y) = ((x - w / 2).clamp(a.left, a.right - w), (y - h / 2).clamp(a.top, a.bottom - h));
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Takes the window out of maximized or minimized, and gives its places, with and without the invisible borders.
unsafe fn lets_go(h: HWND) -> Option<(RECT, RECT)> {
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
            // A maximized window's borders are different; only the ones after count.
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
    // SAFETY: request by HWND.
    let _ = unsafe { SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

fn free_area(m: HMONITOR) -> Option<RECT> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `i` is local, with the right size.
    unsafe { GetMonitorInfoW(m, &mut i) }.as_bool().then_some(i.rcWork)
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn joins(m: HMONITOR, _: HDC, _: *mut RECT, v: LPARAM) -> BOOL {
        // SAFETY: whoever enumerates passes the address of a live Vec.
        unsafe { &mut *(v.0 as *mut Vec<HMONITOR>) }.push(m);
        TRUE
    }
    let mut v: Vec<HMONITOR> = vec![];
    // SAFETY: `joins` only uses the pointer during the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(joins), LPARAM(&raw mut v as isize)) };
    v
}

/// The monitor after this one, wrapping around; `None` if there is only one.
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

/// Same place relative to the corner, shrinking and pulling in what doesn't fit.
fn carry(r: RECT, de: RECT, dest: RECT) -> RECT {
    let (w, h) = ((r.right - r.left).min(dest.right - dest.left), (r.bottom - r.top).min(dest.bottom - dest.top));
    let x = (dest.left + r.left - de.left).clamp(dest.left, dest.right - w);
    let y = (dest.top + r.top - de.top).clamp(dest.top, dest.bottom - h);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// The window rectangle is bigger than what you see: there are invisible borders around it.
fn with_borders(target: RECT, outside: RECT, view: RECT) -> RECT {
    RECT {
        left: target.left - (view.left - outside.left),
        top: target.top - (view.top - outside.top),
        right: target.right + (outside.right - view.right),
        bottom: target.bottom + (outside.bottom - view.bottom),
    }
}

/// A program picked to be terminated. Holds the process: after asking the user, the window number could already belong
/// to another.
pub struct Target(Owned<HANDLE>);

/// The window's program; `None` if it already closed.
pub fn target(j: Window) -> Result<Option<Target>, String> {
    let h = hwnd(j);
    // SAFETY: queries by HWND; the process handle now belongs to `Target`, which closes it.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return Ok(None);
        }
        // A Store app's frame belongs to a process that serves all of them.
        let pid = if class_name(h) == "ApplicationFrameWindow" { uwp_process(h, window_aumid(h).as_deref()) } else { Some(process_of(h)) };
        let pid = pid.filter(|p| *p != 0).ok_or(t("não achei o processo da janela"))?;
        // Without Explorer, Windows has no desktop.
        if pid == process_of(GetShellWindow()) || pid == GetCurrentProcessId() {
            return Err(t("esta janela é do próprio Windows").into());
        }
        let p = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).map_err(|e| e.message())?;
        Ok(Some(Target(Owned::new(p))))
    }
}

impl Target {
    /// Immediately, without letting it save anything.
    pub fn terminate(&self) -> Result<(), String> {
        // SAFETY: the handle lives as long as `Target` lives.
        unsafe {
            // Another window of the same program already terminated it, or it exited by itself.
            if WaitForSingleObject(*self.0, 0) == WAIT_OBJECT_0 {
                return Ok(());
            }
            let r = TerminateProcess(*self.0, 1).map_err(|e| e.message());
            let _ = WaitForSingleObject(*self.0, 2000);
            r
        }
    }
}

/// What `desktop` minimized, topmost first, and what would not let itself be minimized.
static KEPT_ONES: Mutex<(Vec<Window>, Vec<Window>)> = Mutex::new((Vec::new(), Vec::new()));

/// Minimizes everything or, if nothing was opened since, restores what it minimized. Windows' own request does nothing
/// with its taskbar hidden.
pub fn desktop() {
    let open_ones: Vec<Window> = enumerate_all().into_iter().filter(|j| !j.minimized).map(|j| j.id).collect();
    let mut kept_ones = KEPT_ONES.lock().unwrap_or_else(|e| e.into_inner());
    if give_back(&kept_ones, &open_ones) {
        let they_return = std::mem::take(&mut kept_ones.0);
        // From bottom to top, so they end up in the order they were.
        for &j in they_return.iter().rev() {
            // SAFETY: query and request by HWND; one the user restored doesn't change.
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
    // SAFETY: as in `enumerate_all`.
    let _ = unsafe { EnumWindows(Some(note_down), LPARAM(&raw mut top_y as isize)) };
    top_y.retain(|j| open_ones.contains(j));
    // SAFETY: only queues the request; an administrator's window refuses it.
    *kept_ones = top_y.into_iter().partition(|&j| unsafe { ShowWindowAsync(hwnd(j), SW_SHOWMINNOACTIVE) }.as_bool());
}

fn give_back((kept_ones, stayed): &(Vec<Window>, Vec<Window>), open_ones: &[Window]) -> bool {
    !kept_ones.is_empty() && open_ones.iter().all(|j| stayed.contains(j))
}

/// Is there a fullscreen window on the primary monitor, in the foreground?
pub fn is_fullscreen() -> bool {
    // SAFETY: queries by HWND with local outputs.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        let pid = process_of(h);
        let class_name = class_name(h);
        // Of Explorer's, only the folder window (F11) counts: Alt+Tab and Task View also cover the screen.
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

/// With the Windows taskbar hidden, an ordinary maximized window also covers the monitor: the title bar gives it away.
fn covers_all(j: RECT, m: RECT, maximized: bool, with_bar: bool) -> bool {
    j.left <= m.left && j.top <= m.top && j.right >= m.right && j.bottom >= m.bottom && !(maximized && with_bar)
}

/// While it exists, `notice` is called (from another thread, with bursts already merged) when something changes.
/// Dropping waits for a notice in progress, so `notice` must not wait on whoever drops.
pub struct Watcher {
    wire: Option<(u32, JoinHandle<()>)>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let Some((id, wire)) = self.wire.take() else { return };
        // SAFETY: the thread created the queue before `watch` returned. If it already ended, the post fails and the
        // join returns right away.
        let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = wire.join();
    }
}

const BURST_MS: u32 = 60;

thread_local! {
    static SCHEDULED: Cell<bool> = const { Cell::new(false) };
    /// There was something besides the foreground window moving.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

pub fn watch(notice: impl Fn() + Send + 'static) -> Watcher {
    let (says, listens) = std::sync::mpsc::channel();
    let wire = std::thread::Builder::new().name("doca-janelas".into()).spawn(move || {
        let mut msg = MSG::default();
        // SAFETY: PeekMessageW only creates this thread's queue, so Drop's WM_QUIT has somewhere to arrive.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        let hooks = [
            // Our own foreground matters too: the window that was in front no longer is.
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
        // SAFETY: `msg` is local. Events arrive inside GetMessageW, which sleeps without them.
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            if msg.message != WM_TIMER {
                continue;
            }
            // SAFETY: the timer belongs to this thread.
            let _ = unsafe { KillTimer(None, msg.wParam.0) };
            SCHEDULED.set(false);
            placement.track_it();
            let now = is_fullscreen();
            // Dragging a window produces endless events; the only thing of interest is entering or leaving fullscreen.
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
        // SAFETY: `event` is a static function, called on this same thread.
        Self(unsafe { SetWinEventHook(de, until, None, Some(event), pid, tid, WINEVENT_OUTOFCONTEXT | jump) })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: released on the thread that created it, as Windows requires.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

/// Location changes only from the foreground thread: system-wide, every pointer step would wake the watcher.
#[derive(Default)]
struct FrontPlacement {
    tid: u32,
    hook: Option<Hook>,
}

impl FrontPlacement {
    fn track_it(&mut self) {
        let mut pid = 0;
        // SAFETY: `pid` is local.
        let tid = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        if tid != self.tid {
            self.tid = tid;
            // Zero means "all threads", so with no foreground window there is no hook.
            self.hook = (tid != 0).then(|| Hook::fresh(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, pid, tid, WINEVENT_SKIPOWNPROCESS));
        }
    }
}

unsafe extern "system" fn event(_: HWINEVENTHOOK, which: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    // SAFETY: queries by HWND.
    unsafe {
        if which == EVENT_OBJECT_LOCATIONCHANGE {
            if h != GetForegroundWindow() {
                return;
            }
        } else {
            // Controls inside windows don't matter. One that already died has no root: when in doubt, notify.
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
        // Near the corner it sticks to it, and one larger than the area shrinks.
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
        // 2 hid and came back: same place. 1 died. 4 is new.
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
        assert!(covers_all(m, m, true, false), "maximized popup, as in games");
        assert!(covers_all(r(-1920, 0, 1920, 1080), m, false, false), "stretches across two monitors");
        assert!(!covers_all(r(-8, -8, 1928, 1032), m, true, true), "maximizada comum");
        assert!(!covers_all(r(-8, -8, 1928, 1088), m, true, true), "maximized with the taskbar hidden");
        assert!(!covers_all(r(0, 0, 1920, 1079), m, false, false));
        assert!(!covers_all(r(1920, 0, 3840, 1080), m, false, false), "other monitor");
    }

    /// The program hears the click as if the taskbar had told it.
    #[test]
    fn the_click_on_a_thumbnail_button_reaches_the_window() {
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            thumb_button(h.0 as Window, 0x1_0007);
            let mut m = MSG::default();
            let came = PeekMessageW(&mut m, Some(h), WM_COMMAND, WM_COMMAND, PM_REMOVE).as_bool();
            let _ = DestroyWindow(h);
            assert!(came && (m.wParam.0 >> 16) as u32 == THBN_CLICKED && m.wParam.0 & 0xffff == 7);
        }
    }
}
