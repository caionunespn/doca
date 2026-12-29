//! As chamadas de verdade ao Windows.
use crate::TaskbarSystem;
use doca_types::{Side, Window};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, InternalGetWindowText, IsWindowVisible, SendMessageTimeoutW, ShowWindowAsync, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOWNA, WM_NULL};

pub struct Windows;

impl TaskbarSystem for Windows {
    fn bars(&self) -> Vec<Window> {
        let Some(main_one) = next_one(w!("Shell_TrayWnd"), None) else { return vec![] };
        let mut bars = vec![main_one.0 as Window];
        let mut previous = None;
        while let Some(b) = next_one(w!("Shell_SecondaryTrayWnd"), previous) {
            // As janelas podem trocar de ordem durante a busca; sem isto ela poderia não acabar.
            if bars.contains(&(b.0 as Window)) {
                break;
            }
            bars.push(b.0 as Window);
            previous = Some(b);
        }
        bars
    }
    fn state(&self) -> Option<u32> {
        let before = answers()?;
        let state = appbar(ABM_GETSTATE, &mut info_data(before)) as u32;
        // Sem Explorer a resposta também é 0; só vale se ele continuou lá.
        (answers()? == before).then_some(state)
    }
    fn set_state(&self, state: u32) {
        if let Some(bar) = answers() {
            appbar(ABM_SETSTATE, &mut APPBARDATA { lParam: LPARAM(state as isize), ..info_data(bar) });
        }
    }
    fn show(&self, bar: Window, sim: bool) -> bool {
        unsafe { ShowWindowAsync(HWND(bar as _), if sim { SW_SHOWNA } else { SW_HIDE }).as_bool() }
    }
    fn visible(&self, bar: Window) -> bool {
        unsafe { IsWindowVisible(HWND(bar as _)).as_bool() }
    }
    fn wait_until(&self) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A próxima com esta classe, pulando a janela que a bandeja da Doca cria com o mesmo nome.
fn next_one(class_name: PCWSTR, mut previous: Option<HWND>) -> Option<HWND> {
    loop {
        let found_one = unsafe { FindWindowExW(None, previous, class_name, PCWSTR::null()) }.ok().filter(|b| !b.is_invalid())?;
        if !ours_one(found_one) {
            return Some(found_one);
        }
        previous = Some(found_one);
    }
}

/// Pelo título, porque o guarda, que é outro processo, também procura a barra.
fn ours_one(window: HWND) -> bool {
    let mut title = [0u16; 32];
    let n = unsafe { InternalGetWindowText(window, &mut title) };
    String::from_utf16_lossy(&title[..n.max(0) as usize]) == "DocaBandeja"
}

/// A barra principal, se o Explorer está atendendo: `SHAppBarMessage` travaria junto com ele.
fn answers() -> Option<HWND> {
    let bar = next_one(w!("Shell_TrayWnd"), None)?;
    let r = unsafe { SendMessageTimeoutW(bar, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
    (r.0 != 0).then_some(bar)
}

fn info_data(window: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: window, ..Default::default() }
}

fn appbar(message: u32, info_data: &mut APPBARDATA) -> usize {
    unsafe { SHAppBarMessage(message, info_data) }
}

pub fn reserve(window: Window, side: Side, thickness: i32) {
    if thickness <= 0 {
        return release(window);
    }
    if answers().is_none() {
        return;
    }
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromWindow(HWND(window as _), MONITOR_DEFAULTTOPRIMARY), &mut monitor) }.as_bool() {
        return;
    }
    let mut d = info_data(HWND(window as _));
    // Já registrada, o Explorer só recusa; depois de ele reiniciar, é preciso registrar de novo.
    appbar(ABM_NEW, &mut d);
    d.rc = monitor.rcMonitor;
    let dock_edges = |d: &mut APPBARDATA| match side {
        Side::Bottom => (d.uEdge, d.rc.top) = (ABE_BOTTOM, d.rc.bottom - thickness),
        Side::Top => (d.uEdge, d.rc.bottom) = (ABE_TOP, d.rc.top + thickness),
        Side::Left => (d.uEdge, d.rc.right) = (ABE_LEFT, d.rc.left + thickness),
        Side::Right => (d.uEdge, d.rc.left) = (ABE_RIGHT, d.rc.right - thickness),
    };
    dock_edges(&mut d);
    appbar(ABM_QUERYPOS, &mut d);
    // O Explorer pode afastar da borda, se já houver outra barra ali.
    dock_edges(&mut d);
    appbar(ABM_SETPOS, &mut d);
}

pub fn release(window: Window) {
    if answers().is_some() {
        appbar(ABM_REMOVE, &mut info_data(HWND(window as _)));
    }
}

/// Um processo por vez mexe na barra: sem isto, o guarda de uma execução que caiu poderia apagar a
/// anotação entre o "já está anotado" e o "esconder" da execução seguinte.
pub struct Latch(Option<HANDLE>);

impl Latch {
    /// `None` se outro processo não a soltou a tempo.
    pub fn take_hold() -> Option<Latch> {
        // Sem o mutex, seguir é melhor que deixar a pessoa sem barra.
        let Ok(h) = (unsafe { CreateMutexW(None, false, w!(r"Local\Doca-barra")) }) else { return Some(Latch(None)) };
        let r = unsafe { WaitForSingleObject(h, 15_000) };
        if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
            return Some(Latch(Some(h)));
        }
        let _ = unsafe { CloseHandle(h) };
        None
    }
}

impl Drop for Latch {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            unsafe {
                let _ = ReleaseMutex(h);
                let _ = CloseHandle(h);
            }
        }
    }
}
