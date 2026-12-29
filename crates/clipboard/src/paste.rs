//! Give focus back to whoever had it and only then press Ctrl+V.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Past this, it just stays copied.
const PATIENCE: Duration = Duration::from_millis(1200);

/// Another program's window, to recognize whether its handle was reused.
#[derive(Clone, Copy, PartialEq)]
pub struct Target {
    window: HWND,
    thread: u32,
}

impl Target {
    pub fn in_front(less: HWND) -> Option<Target> {
        let window = unsafe { GetForegroundWindow() };
        (!window.is_invalid() && window != less).then(|| Target { window, thread: unsafe { GetWindowThreadProcessId(window, None) } })
    }
    pub fn give_back(&self) {
        unsafe {
            if GetWindowThreadProcessId(self.window, None) == self.thread {
                let _ = SetForegroundWindow(self.window);
            }
        }
    }
    /// In front and with the keyboard in it, not merely on the way.
    fn received(&self) -> bool {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        unsafe { GetForegroundWindow() == self.window && GetWindowThreadProcessId(self.window, None) == self.thread && GetGUIThreadInfo(self.thread, &mut g).is_ok() && !g.hwndFocus.is_invalid() }
    }
}

pub struct PasteState {
    target: Target,
    since: Instant,
    pub returned: bool,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    WaitUntil,
    GiveBack,
    Paste,
    GiveUp,
}

/// `loose_ones`: neither Enter, which would repeat in the other window, nor a key that would change Ctrl+V.
fn decide(returned: bool, loose_ones: bool, we_are_front: bool, received: bool, late: bool) -> Step {
    match (returned, loose_ones) {
        _ if late => Step::GiveUp,
        // The user has already gone elsewhere.
        (false, _) if !we_are_front && !received => Step::GiveUp,
        (_, false) => Step::WaitUntil,
        (_, true) if received => Step::Paste,
        (false, true) => Step::GiveBack,
        (true, true) => Step::WaitUntil,
    }
}

impl PasteState {
    pub fn new_one(target: Target) -> PasteState {
        PasteState { target, since: Instant::now(), returned: false }
    }
    /// `false` when done, whether it pasted or not.
    pub fn floor_level(&mut self, ours_one: HWND) -> bool {
        let loose_ones = [VK_RETURN, VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0);
        let nodes = unsafe { GetForegroundWindow() } == ours_one;
        match decide(self.returned, loose_ones, nodes, self.target.received(), self.since.elapsed() > PATIENCE) {
            Step::WaitUntil => return true,
            Step::GiveBack => {
                self.returned = true;
                self.target.give_back();
                return true;
            }
            Step::Paste => ctrl_v(),
            Step::GiveUp if nodes => self.target.give_back(),
            Step::GiveUp => {}
        }
        false
    }
}

fn ctrl_v() {
    let key = |k: VIRTUAL_KEY, lets_go: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                dwFlags: if lets_go { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    };
    let v = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    unsafe {
        let n = SendInput(&v, size_of::<INPUT>() as i32) as usize;
        // If only part of it got in, Ctrl must not stay pressed.
        if (1..v.len()).contains(&n) {
            SendInput(&v[2..], size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{decide, Step::*};
    #[test]
    fn pastes_only_with_the_focus_there() {
        // given back, released, we are in front, received, late
        assert_eq!(decide(false, false, true, false, false), WaitUntil);
        assert_eq!(decide(false, true, true, false, false), GiveBack);
        assert_eq!(decide(true, true, false, false, false), WaitUntil);
        assert_eq!(decide(true, false, false, true, false), WaitUntil);
        assert_eq!(decide(true, true, false, true, false), Paste);
        assert_eq!(decide(false, true, false, true, false), Paste);
        assert_eq!(decide(false, true, false, false, false), GiveUp);
        assert_eq!(decide(true, true, false, true, true), GiveUp);
    }
}
