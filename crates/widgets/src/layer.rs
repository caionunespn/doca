//! Keeps a window behind all the others, and in front of the desktop when the person asks to see it (Win+D).
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{Error, Result};

const KEEP: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);

/// Whether it is one of the windows kept behind.
pub fn holds(h: HWND) -> bool {
    LAYER.with_borrow(|v| v.contains(&h))
}

/// For `WM_WINDOWPOSCHANGING`: whatever tries to bring the window forward, it goes to the back.
pub fn keep_below(pos: &mut WINDOWPOS) {
    if !pos.flags.contains(SWP_NOZORDER) && !RAISING.get() {
        pos.hwndInsertAfter = HWND_BOTTOM;
    }
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// The window with the desktop icons, which Explorer brings forward on Win+D.
pub fn is_desktop(class_name: &str) -> bool {
    matches!(class_name, "Progman" | "WorkerW")
}

/// The desktop is in front of `h`.
fn covered(h: HWND) -> bool {
    let mut w = h;
    // Upwards from `h`, whatever is there is in front of it.
    while let Ok(up) = unsafe { GetWindow(w, GW_HWNDPREV) } {
        if is_desktop(&class_name(up)) && unsafe { IsWindowVisible(up) }.as_bool() {
            return true;
        }
        w = up;
    }
    false
}

thread_local! {
    static RAISING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LAYER: RefCell<Vec<HWND>> = const { RefCell::new(vec![]) };
    /// The clock that looks again, and how many times it already did.
    static AGAIN: std::cell::Cell<(usize, u32)> = const { std::cell::Cell::new((0, 0)) };
}

fn settle() {
    let v = LAYER.with_borrow(Vec::clone);
    let front = unsafe { GetForegroundWindow() };
    let desktop = is_desktop(&class_name(front));
    for h in v {
        let place = if desktop && covered(h) {
            HWND_TOPMOST
        } else if desktop {
            continue;
        } else {
            HWND_BOTTOM
        };
        RAISING.set(place == HWND_TOPMOST);
        unsafe {
            if place == HWND_BOTTOM && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
                RAISING.set(true);
                let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, KEEP);
                RAISING.set(false);
            }
            let _ = SetWindowPos(h, Some(place), 0, 0, 0, 0, KEEP);
        }
        RAISING.set(false);
    }
}

unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    settle();
    // Explorer raises the desktop a little after giving it the focus.
    if is_desktop(&class_name(GetForegroundWindow())) && !LAYER.with_borrow(Vec::is_empty) {
        AGAIN.with(|a| {
            let _ = KillTimer(None, a.replace((0, 0)).0);
            a.set((SetTimer(None, 0, 80, Some(again)), 0));
        });
    }
}

unsafe extern "system" fn again(_: HWND, _: u32, id: usize, _: u32) {
    settle();
    AGAIN.with(|a| {
        let n = a.get().1 + 1;
        a.set((id, n));
        if n >= 8 {
            let _ = KillTimer(None, id);
            a.set((0, 0));
        }
    });
}

/// While it exists, `windows` stay behind the others. For the thread that owns them, which needs a message loop.
pub struct Layer(HWINEVENTHOOK, Vec<HWND>);
impl Layer {
    pub fn new(windows: Vec<HWND>) -> Result<Layer> {
        let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT) };
        if hook.is_invalid() {
            return Err(Error::from_thread());
        }
        LAYER.with_borrow_mut(|v| v.extend(&windows));
        settle();
        Ok(Layer(hook, windows))
    }
    pub fn check(&self) {
        settle();
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        LAYER.with_borrow_mut(|v| v.retain(|h| !self.1.contains(h)));
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_brings_it_forward() {
        let mut p = WINDOWPOS { hwndInsertAfter: HWND_TOP, ..Default::default() };
        keep_below(&mut p);
        assert_eq!(p.hwndInsertAfter, HWND_BOTTOM);
        // Moving it doesn't touch the order.
        let mut p = WINDOWPOS { hwndInsertAfter: HWND_TOP, flags: SWP_NOZORDER, ..Default::default() };
        keep_below(&mut p);
        assert_eq!(p.hwndInsertAfter, HWND_TOP);
    }

    #[test]
    fn only_explorer_is_the_desktop() {
        assert!(is_desktop("Progman") && is_desktop("WorkerW"));
        assert!(!is_desktop("CabinetWClass") && !is_desktop(""));
    }
}
