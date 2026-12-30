//! The Windows key alone becomes Win+`KEY`, which Doca registers as a shortcut, and Win+1 to Win+9 (top row, without
//! Ctrl, Alt or Shift) are swallowed and become a notice. The hook sees every key go by, but only compares: all it
//! keeps in memory is whether the Windows key went down alone, which of those swallowed numbers haven't come up yet
//! and the time of the last one. Alt+Tab is also swallowed and becomes a notice, and until Alt comes up every key goes
//! to the window switcher, which uses them to move and filter. Other than that, nothing about the other keys is
//! stored, sent, logged or changed.
use std::cell::Cell;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A code no keyboard sends. The higher F keys won't do: Windows already uses several with its key.
pub const KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Goes in the middle of Win+number. It can't be `KEY`, which with the Windows key opens the launchpad. 0xFF is the
/// code for keys with no function: it types nothing and isn't a Windows shortcut, and PowerToys uses it for this same
/// purpose.
const NEUTRAL: VIRTUAL_KEY = VIRTUAL_KEY(0xFF);

/// The swallowed number, in the hook thread's queue.
const NUMBER: u32 = WM_APP;
/// A window switcher key, with Shift in bit 16, or zero when Alt came up.
const SWAPS: u32 = WM_APP + 1;

/// What comes from us, so the hook doesn't handle it again.
const OURS: usize = 0x0D0C_A001;

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { alone: false, held_ones: 0, hour: 0 }) };
    /// Whether it takes care of the Windows key and Alt+Tab.
    static WHICH_ONES: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    static SWITCHING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrokeKey {
    /// Win+1 to Win+9.
    Number(u8),
    /// A key with Alt+Tab in progress, Tab itself included, and whether Shift was down.
    Swaps(u16, bool),
    /// Alt came up: the selected window stays.
    Released,
}

/// While it exists, a tap on the Windows key becomes Win+`KEY` instead of the Start menu, and Win+number becomes a
/// notice.
pub struct Watcher {
    thread: u32,
    end: Option<JoinHandle<()>>,
}

/// `notice` is called on the hook thread: it must be quick, because the whole keyboard waits for it, and it must not
/// drop the `Watcher` or wait for whoever drops it.
pub fn watch(windows: bool, alt_tab: bool, notice: impl Fn(StrokeKey) + Send + 'static) -> Result<Watcher, String> {
    let (says, listens) = channel();
    let end = std::thread::spawn(move || unsafe {
        WHICH_ONES.set((windows, alt_tab));
        let hook = GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(m.into()), 0));
        let hook = match hook {
            Ok(g) => g,
            Err(e) => {
                _ = says.send(Err(format!("não deu para ver a tecla Windows: {e}")));
                return;
            }
        };
        let mut m = MSG::default();
        // Creates this thread's queue before anyone can post the WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = says.send(Ok(GetCurrentThreadId()));
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            // Other programs can also put messages in this queue.
            match (m.message, m.wParam.0) {
                (NUMBER, n @ 1..=9) => notice(StrokeKey::Number(n as u8)),
                (SWAPS, 0) => notice(StrokeKey::Released),
                (SWAPS, n) => notice(StrokeKey::Swaps(n as u16, n >> 16 & 1 == 1)),
                _ => {}
            }
        }
        _ = UnhookWindowsHookEx(hook);
    });
    let thread = listens.recv().map_err(|e| e.to_string())??;
    Ok(Watcher { thread, end: Some(end) })
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.end.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn hook(code_text: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code_text == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != OURS {
            let key = VIRTUAL_KEY(k.vkCode as u16);
            let went_down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let (windows, alt_tab) = WHICH_ONES.get();
            if alt_tab {
                let (switching, action) = swaps(SWITCHING.get(), key, went_down, holds_on);
                let began = !SWITCHING.replace(switching) && switching;
                match action {
                    // With no other key in between, releasing Alt would open the menu of the program that was in
                    // front.
                    Swaps::Key if (!began || make_dirty()) && post(SWAPS, key.0 as usize | usize::from(holds_on(VK_SHIFT)) << 16) => return LRESULT(1),
                    Swaps::Key => SWITCHING.set(false),
                    Swaps::Released => _ = post(SWAPS, 0),
                    Swaps::PassOver => {}
                }
            }
            if !windows {
                return unsafe { CallNextHookEx(None, code_text, w, l) };
            }
            let (mut e, action) = step(STATE.get(), key, went_down, k.time, holds_on);
            let swallow = match action {
                Action::PassOver => false,
                Action::Swallow => true,
                Action::StrokeKey => switch(key),
                Action::Number(n) => make_dirty() && post(NUMBER, n.into()),
            };
            // A number that couldn't be handled goes on to Windows, and so does its release.
            if let (Action::Number(n), false) = (action, swallow) {
                e.held_ones &= !(1 << n);
            }
            STATE.set(e);
            if swallow {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code_text, w, l) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    PassOver,
    Swallow,
    /// The end of a tap on the Windows key alone.
    StrokeKey,
    Number(u8),
}

#[derive(Clone, Copy)]
struct State {
    /// The Windows key went down and nothing else came after.
    alone: bool,
    /// One bit per swallowed number that hasn't come up yet.
    held_ones: u16,
    /// When a swallowed number last went down, in milliseconds.
    hour: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Swaps {
    PassOver,
    /// Swallowed, and the window switcher gets it.
    Key,
    Released,
}

/// Whether the switch is still in progress, and what to do with the key. `holds_on` is as in `step`.
fn swaps(switching: bool, key: VIRTUAL_KEY, went_down: bool, holds_on: impl Fn(VIRTUAL_KEY) -> bool) -> (bool, Swaps) {
    let alt = [VK_MENU, VK_LMENU, VK_RMENU].contains(&key);
    // Also if the release went by unseen, with an admin window in front.
    if switching && (if alt { !went_down } else { !holds_on(VK_MENU) }) {
        return (false, Swaps::Released);
    }
    let modifier_key = alt || [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_LWIN, VK_RWIN].contains(&key);
    let starts = key == VK_TAB && holds_on(VK_MENU) && ![VK_CONTROL, VK_LWIN, VK_RWIN].into_iter().any(&holds_on);
    if went_down && !modifier_key && (switching || starts) {
        (true, Swaps::Key)
    } else {
        (switching, Swaps::PassOver)
    }
}

/// Longer than the longest keyboard repeat delay (1 s).
const REPETITION: u32 = 1500;

/// `holds_on` says whether a key was already down before this one, as Windows sees it: swallowed ones don't show.
fn step(e: State, key: VIRTUAL_KEY, went_down: bool, hour: u32, holds_on: impl Fn(VIRTUAL_KEY) -> bool) -> (State, Action) {
    let windows = || holds_on(VK_LWIN) || holds_on(VK_RWIN);
    let another = || [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(&holds_on);
    if key == VK_LWIN || key == VK_RWIN {
        return if went_down {
            // With the key itself already in the state, this key down is a repeat: it doesn't restart a tap another
            // key spoiled.
            (State { alone: e.alone || !(another() || windows()), ..e }, Action::PassOver)
        } else {
            (State { alone: false, ..e }, if e.alone { Action::StrokeKey } else { Action::PassOver })
        };
    }
    let e = State { alone: e.alone && !went_down, ..e };
    // Top row only: the numeric keypad has other codes.
    let Some(n) = key.0.checked_sub(VK_0.0).filter(|n| (1..=9).contains(n)) else { return (e, Action::PassOver) };
    let (bit, held) = (1 << n, e.held_ones & 1 << n != 0);
    let loose = State { held_ones: e.held_ones & !bit, ..e };
    match went_down {
        false => (loose, if held { Action::Swallow } else { Action::PassOver }),
        // Without the timeout, a release we didn't see (admin window in front) would eat the next number typed.
        true if held && hour.wrapping_sub(e.hour) < REPETITION => (State { hour, ..e }, Action::Swallow),
        // Already down as far as Windows knows, it's a repeat of one that passed, as in Win+Shift+1 after releasing
        // Shift.
        true if windows() && !another() && !holds_on(key) => (State { held_ones: e.held_ones | bit, hour, ..e }, Action::Number(n as u8)),
        true => (loose, Action::PassOver),
    }
}

fn holds_on(t: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(t.0 as i32) < 0 }
}

/// Swallows the key's release and replays it after ours: with another key in between, Start doesn't open.
fn switch(windows: VIRTUAL_KEY) -> bool {
    send_to(&[(KEY, KEYBD_EVENT_FLAGS(0)), (KEY, KEYEVENTF_KEYUP), (windows, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)])
}

/// Types a Windows shortcut, like Win+Ctrl+Right, for what has no call. The program in front doesn't see it, except for
/// an administrator's, which blocks it.
pub fn type_shortcut(keys: &[VIRTUAL_KEY]) -> bool {
    let of = |k: VIRTUAL_KEY| if [VK_LWIN, VK_LEFT, VK_RIGHT].contains(&k) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let down = keys.iter().map(|&k| (k, of(k)));
    let up = keys.iter().rev().map(|&k| (k, of(k) | KEYEVENTF_KEYUP));
    send_to(&down.chain(up).collect::<Vec<_>>())
}

/// Windows doesn't see the swallowed number: with no other key in between, releasing the Windows key would open Start.
fn make_dirty() -> bool {
    send_to(&[(NEUTRAL, KEYBD_EVENT_FLAGS(0)), (NEUTRAL, KEYEVENTF_KEYUP)])
}

fn send_to(hotkeys: &[(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)]) -> bool {
    let input_window = |&(vk, flags)| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } };
    let all_of: Vec<INPUT> = hotkeys.iter().map(input_window).collect();
    unsafe { SendInput(&all_of, size_of::<INPUT>() as i32) == all_of.len() as u32 }
}

/// Leaves the message in this thread's queue: the hook has to return quickly.
fn post(which: u32, n: usize) -> bool {
    unsafe { PostThreadMessageW(GetCurrentThreadId(), which, WPARAM(n), LPARAM(0)).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    const WIN: VIRTUAL_KEY = VK_LWIN;

    /// Feeds each (key, down, time), with Windows seeing only what wasn't swallowed.
    fn run_along(hotkeys: &[(VIRTUAL_KEY, bool, u32)]) -> Vec<Action> {
        let (mut e, mut bottom_side) = (State { alone: false, held_ones: 0, hour: 0 }, Vec::new());
        let one = |&(key, went_down, hour): &(VIRTUAL_KEY, bool, u32)| {
            let (after, action) = step(e, key, went_down, hour, |t| bottom_side.contains(&t));
            e = after;
            if matches!(action, PassOver | StrokeKey) {
                bottom_side.retain(|t| *t != key);
                bottom_side.extend(went_down.then_some(key));
            }
            action
        };
        hotkeys.iter().map(one).collect()
    }

    #[test]
    fn only_a_lone_press_counts() {
        assert_eq!(run_along(&[(WIN, true, 0), (WIN, false, 0)]), [PassOver, StrokeKey]);
        assert_eq!(run_along(&[(WIN, true, 0), (WIN, true, 0), (WIN, false, 0)]), [PassOver, PassOver, StrokeKey]);
        assert_eq!(run_along(&[(WIN, true, 0), (VK_D, true, 0), (WIN, true, 0), (VK_D, false, 0), (WIN, false, 0)]), [PassOver; 5]);
        assert_eq!(run_along(&[(WIN, false, 0)]), [PassOver]);
        assert_eq!(run_along(&[(VK_CONTROL, true, 0), (WIN, true, 0), (WIN, false, 0)]), [PassOver; 3]);
    }

    #[test]
    fn a_number_with_the_windows_key_is_swallowed_once() {
        for (i, key) in [VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9].into_iter().enumerate() {
            let view = run_along(&[(VK_RWIN, true, 0), (key, true, 10), (key, true, 1010), (key, true, 1040), (key, false, 1050), (key, true, 1100), (key, false, 1110), (VK_RWIN, false, 1200)]);
            let n = Number(i as u8 + 1);
            assert_eq!(view, [PassOver, n, Swallow, Swallow, Swallow, n, Swallow, PassOver]);
        }
        // Releasing the Windows key first doesn't let the number leak to the program in front.
        assert_eq!(
            run_along(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 500), (VK_1, false, 510), (VK_1, true, 600)]),
            [PassOver, Number(1), PassOver, Swallow, Swallow, PassOver]
        );
        assert_eq!(run_along(&[(WIN, true, 0), (VK_1, true, 10), (VK_2, true, 20), (VK_1, false, 30), (VK_2, false, 40)]), [PassOver, Number(1), Number(2), Swallow, Swallow]);
    }

    #[test]
    fn the_rest_passes_untouched() {
        for key in [VK_0, VK_NUMPAD1, VK_NUMPAD9, VK_A, VK_D, VK_E, VK_F1, VK_END, KEY] {
            assert_eq!(run_along(&[(WIN, true, 0), (key, true, 0), (key, false, 0), (WIN, false, 0)]), [PassOver; 4]);
        }
        for another in [VK_CONTROL, VK_MENU, VK_SHIFT] {
            // Releasing the other one with the number still down doesn't turn it into Win+number.
            assert_eq!(run_along(&[(WIN, true, 0), (another, true, 0), (VK_1, true, 0), (another, false, 0), (VK_1, true, 0), (VK_1, false, 0)]), [PassOver; 6]);
        }
        assert_eq!(run_along(&[(VK_1, true, 0), (VK_1, true, 0), (VK_1, false, 0)]), [PassOver; 3]);
    }

    #[test]
    fn alt_tab_from_start_to_end() {
        let com = |v: &'static [VIRTUAL_KEY]| move |t: VIRTUAL_KEY| v.contains(&t);
        assert_eq!(swaps(false, VK_TAB, true, com(&[])), (false, Swaps::PassOver));
        assert_eq!(swaps(false, VK_TAB, true, com(&[VK_MENU, VK_CONTROL])), (false, Swaps::PassOver), "Ctrl+Alt+Tab belongs to Windows");
        assert_eq!(swaps(false, VK_A, true, com(&[VK_MENU])), (false, Swaps::PassOver));
        assert_eq!(swaps(false, VK_TAB, true, com(&[VK_MENU])), (true, Swaps::Key));
        assert_eq!(swaps(true, VK_TAB, false, com(&[VK_MENU])), (true, Swaps::PassOver));
        assert_eq!(swaps(true, VK_LSHIFT, true, com(&[VK_MENU])), (true, Swaps::PassOver));
        assert_eq!(swaps(true, VK_A, true, com(&[VK_MENU])), (true, Swaps::Key));
        assert_eq!(swaps(true, VK_LMENU, false, com(&[VK_MENU])), (false, Swaps::Released));
        assert_eq!(swaps(true, VK_A, true, com(&[])), (false, Swaps::Released), "the Alt release was not seen");
    }

    #[test]
    fn an_unseen_release_does_not_eat_the_next_number() {
        assert_eq!(run_along(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 5000), (VK_1, false, 5010)]), [PassOver, Number(1), PassOver, PassOver, PassOver]);
    }
}
