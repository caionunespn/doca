//! The finger. Windows already turns a tap into a click and a long press into the right button; missing is dragging:
//! here it becomes the wheel, which every list already understands, unless it started on something to be dragged.
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Touch::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a window does with a finger that slides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finger {
    /// The same as with the mouse button held.
    Drags,
    /// The list follows it: how many logical pixels the window moves for each notch of the wheel. `whole`: it only knows whole
    /// notches.
    Scrolls { notch: f32, whole: bool },
    /// Sideways it turns the page.
    Pages,
}

const NOTCH: f32 = WHEEL_DELTA as f32;
/// How many logical pixels of finger turn the page.
const PAGE: f32 = 90.0;
// The API's masks, which the crate doesn't have.
const PAN: u32 = 1;
const VERTICAL: u32 = 2;
const SIDEWAYS: u32 = 4;
const GUTTER: u32 = 8;
const INERTIA: u32 = 16;

impl Finger {
    fn sideways(self) -> bool {
        self == Finger::Pages
    }
    /// The wheel's advance for `moved` pixels plus what was `left` over, and what is left now.
    fn delta(self, moved: f32, left: f32) -> (i32, f32) {
        let (notch, whole) = match self {
            Finger::Drags => return (0, 0.0),
            Finger::Scrolls { notch, whole } => (notch, whole),
            Finger::Pages => (PAGE, false),
        };
        let all = moved / notch * NOTCH + left;
        let step = if whole { NOTCH } else { 1.0 };
        let goes = (all / step).trunc() * step;
        (goes as i32, all - goes)
    }
}

#[derive(Default)]
pub(crate) struct Touch {
    /// Where the finger went down, where it is, and the fraction of the wheel that is still due.
    start: Cell<POINTS>,
    at: Cell<(i16, i16)>,
    left: Cell<f32>,
    /// Where the last tap was: the pointer stays there, but there is nobody at it.
    tapped: Cell<Option<isize>>,
}

/// Mouse messages Windows makes up from a finger or pen carry this.
fn by_finger() -> bool {
    unsafe { GetMessageExtraInfo() }.0 as u32 & 0xFFFF_FF00 == 0xFF51_5700
}

impl Touch {
    /// The finger went down: decides what sliding will be. `held` says whether there is something there to drag.
    pub fn begins(&self, window: HWND, l: LPARAM, f: Finger, held: impl Fn(f32, f32) -> bool) {
        let Some(n) = (unsafe { (l.0 as *const GESTURENOTIFYSTRUCT).as_ref() }) else { return };
        let mut p = POINT { x: n.ptsLocation.x.into(), y: n.ptsLocation.y.into() };
        let _ = unsafe { ScreenToClient(window, &mut p) };
        let slides = f != Finger::Drags && !held(p.x as f32, p.y as f32);
        let (want, block) = match (slides, f.sideways()) {
            (false, _) => (0, PAN),
            (true, false) => (PAN | VERTICAL | GUTTER | INERTIA, SIDEWAYS),
            (true, true) => (PAN | SIDEWAYS | GUTTER | INERTIA, VERTICAL),
        };
        let c = GESTURECONFIG { dwID: GID_PAN, dwWant: want, dwBlock: block };
        let _ = unsafe { SetGestureConfig(window, 0, &[c], size_of::<GESTURECONFIG>() as u32) };
    }
    /// Returns whether it was ours.
    pub fn slides(&self, window: HWND, l: LPARAM, f: Finger) -> bool {
        let h = HGESTUREINFO(l.0 as _);
        let mut g = GESTUREINFO { cbSize: size_of::<GESTUREINFO>() as u32, ..Default::default() };
        if unsafe { GetGestureInfo(h, &mut g) }.is_err() || g.dwID != GID_PAN.0 || f == Finger::Drags {
            return false;
        }
        let p = g.ptsLocation;
        if g.dwFlags & GF_BEGIN != 0 {
            self.start.set(p);
            self.left.set(0.0);
        } else {
            let was = self.at.get();
            let moved = if f.sideways() { p.x - was.0 } else { p.y - was.1 };
            let k = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0;
            let (delta, left) = f.delta(f32::from(moved) / k, self.left.get());
            self.left.set(left);
            if delta != 0 {
                // Sideways the wheel is positive to the right, and the finger drags the page the other way. Always
                // where the finger went down: what passes under it doesn't take the scrolling over.
                let (m, delta) = if f.sideways() { (WM_MOUSEHWHEEL, -delta) } else { (WM_MOUSEWHEEL, delta) };
                let s = self.start.get();
                let delta = delta.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                unsafe { SendMessageW(window, m, Some(WPARAM((delta as u16 as usize) << 16)), Some(LPARAM((s.y as isize) << 16 | (s.x as u16 as isize)))) };
            }
        }
        self.at.set((p.x, p.y));
        let _ = unsafe { CloseGestureInfoHandle(h) };
        true
    }
    /// After a tap the pointer stays where the finger was, and Windows repeats its position now and then. For the
    /// window it left.
    pub fn is_echo(&self, m: u32, l: LPARAM) -> bool {
        if m != WM_MOUSEMOVE || by_finger() {
            return false;
        }
        let echo = self.tapped.get() == Some(l.0);
        if !echo {
            self.tapped.set(None);
        }
        echo
    }
    /// After the window handled the message.
    pub fn lifts(&self, window: HWND, m: u32, l: LPARAM) {
        if matches!(m, WM_LBUTTONUP | WM_RBUTTONUP) && by_finger() {
            self.tapped.set(Some(l.0));
            let _ = unsafe { PostMessageW(Some(window), WM_MOUSELEAVE, WPARAM(0), LPARAM(0)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_the_finger() {
        // Pixel by pixel or at once, it goes just as far.
        let run = |f: Finger, moves: &[f32]| {
            let mut left = 0.0;
            moves
                .iter()
                .map(|m| {
                    let (d, l) = f.delta(*m, left);
                    left = l;
                    d
                })
                .sum::<i32>()
        };
        let list = Finger::Scrolls { notch: 96.0, whole: false };
        assert_eq!((run(list, &[96.0]), run(list, &[1.0; 96]), run(list, &[-48.0])), (120, 120, -60));
        let rows = Finger::Scrolls { notch: 50.0, whole: true };
        assert_eq!((run(rows, &[49.0]), run(rows, &[25.0, 26.0]), run(rows, &[-101.0])), (0, 120, -240));
        assert_eq!((run(Finger::Pages, &[90.0]), run(Finger::Drags, &[500.0])), (120, 0));
    }
}
