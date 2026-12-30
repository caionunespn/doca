//! The eyedropper: the screen stops for a moment, and a magnifier follows the pointer until the click. The picture of
//! the screen lives in memory only while this is open.
use crate::{window, Dock, Dpi};
use doca_types::DockAction;
use smooth_compose::{Align, Bitmap, Gfx, Layer, TextStyle};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::Vector3;

/// Pixels on each side of the magnifier, with one in the middle, and how large each one shows.
const PIXELS: i32 = 11;
const CELL: f32 = 11.0;
const EDGE: f32 = 8.0;
const BOX: (f32, f32) = (PIXELS as f32 * CELL + 2.0 * EDGE, PIXELS as f32 * CELL + 2.0 * EDGE + 30.0);
/// From the pointer.
const FAR: f32 = 18.0;

pub struct Picker {
    d: Rc<Inside>,
}

struct Inside {
    window: HWND,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    action: Rc<dyn Fn(DockAction)>,
    /// Never borrowed while calling Windows in a way that may come back here.
    st: RefCell<Option<State>>,
}

struct State {
    screen: Rc<Bitmap>,
    _photo: Layer,
    magnifier: Layer,
    k: f32,
    p: Palette,
    at: (i32, i32),
}

/// All monitors, in physical pixels: where it starts and its size.
fn everything() -> (i32, i32, i32, i32) {
    let m = |i| unsafe { GetSystemMetrics(i) };
    (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN))
}

fn photograph((x, y, w, h): (i32, i32, i32, i32)) -> Option<Rc<Bitmap>> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0);
        let v = made.ok().and_then(|b| {
            let before = SelectObject(dc, b.into());
            let did = BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok() && GdiFlush().as_bool();
            let v = did.then(|| std::slice::from_raw_parts(bits as *const u8, w as usize * h as usize * 4).to_vec());
            SelectObject(dc, before);
            let _ = DeleteObject(b.into());
            v
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let mut v = v?;
        // GDI leaves the transparency at zero.
        v.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        Some(Bitmap::new(w as u32, h as u32, v))
    }
}

/// `None` outside the screen.
fn color_at(b: &Bitmap, x: i32, y: i32) -> Option<u32> {
    let inside = (0..b.w as i32).contains(&x) && (0..b.h as i32).contains(&y);
    let i = inside.then(|| (y as usize * b.w as usize + x as usize) * 4)?;
    Some(u32::from(b.bgra[i + 2]) << 16 | u32::from(b.bgra[i + 1]) << 8 | u32::from(b.bgra[i]))
}

/// The magnifier's corner: below and to the right of the pointer or, without room, on the other side.
fn corner(at: (i32, i32), (w, h): (f32, f32), screen: (f32, f32), far: f32) -> (f32, f32) {
    let side = |p: f32, size: f32, until: f32| if p + far + size <= until { p + far } else { (p - far - size).max(0.0) };
    (side(at.0 as f32, w, screen.0), side(at.1 as f32, h, screen.1))
}

impl Picker {
    fn fresh(gfx: &Rc<Gfx>, action: &Rc<dyn Fn(DockAction)>) -> Result<Picker> {
        let _dpi = Dpi::fresh();
        let window = window(w!("DocaContaGotas"), Some(receives), WINDOW_EX_STYLE(0))?;
        let assembles = || -> Result<Picker> {
            let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)? };
            let root = gfx.compositor.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            Ok(Picker { d: Rc::new(Inside { window, root, _target: target, action: action.clone(), st: RefCell::new(None) }) })
        };
        let p = assembles().inspect_err(|_| {
            let _ = unsafe { DestroyWindow(window) };
        })?;
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&p.d) as isize) };
        Ok(p)
    }

    fn open(&self, gfx: &Rc<Gfx>, k: f32, p: Palette) -> Result<()> {
        let d = &self.d;
        let _dpi = Dpi::fresh();
        let (x, y, w, h) = everything();
        let screen = photograph((x, y, w, h)).ok_or_else(Error::empty)?;
        let (photo, magnifier) = (gfx.layer()?, gfx.layer()?);
        photo.paint(w as f32, h as f32, 1.0, |q| q.image(&screen, q.area(), 0.0, 1.0))?;
        let children = d.root.Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&photo.visual)?;
        children.InsertAtTop(&magnifier.visual)?;
        let mut c = POINT::default();
        unsafe { GetCursorPos(&mut c)? };
        d.st.replace(Some(State { screen, _photo: photo, magnifier, k, p, at: (c.x - x, c.y - y) }));
        d.follow((c.x - x, c.y - y));
        unsafe {
            SetWindowPos(d.window, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW)?;
            let _ = SetForegroundWindow(d.window);
        }
        Ok(())
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.d.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.d.window);
        }
    }
}

impl State {
    fn paint(&self) -> Result<()> {
        let (k, p) = (self.k, &self.p);
        let size = ((BOX.0 * k).ceil(), (BOX.1 * k).ceil());
        let (x, y) = corner(self.at, size, (self.screen.w as f32, self.screen.h as f32), FAR * k);
        self.magnifier.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        self.magnifier.paint(BOX.0, BOX.1, k, |q| {
            let all = q.area();
            q.fill(all, 16.0, if p.dark { rgb(0x202024) } else { rgb(0xf7f7f9) });
            q.stroke(all, 16.0, 1.0, p.text.alpha(0.2));
            let grid = rect(EDGE, EDGE, PIXELS as f32 * CELL, PIXELS as f32 * CELL);
            let cell = |i: i32, j: i32| Rect { w: CELL, h: CELL, ..rect(grid.x + i as f32 * CELL, grid.y + j as f32 * CELL, 0.0, 0.0) };
            let half = PIXELS / 2;
            for (i, j) in (0..PIXELS * PIXELS).map(|n| (n % PIXELS, n / PIXELS)) {
                if let Some(c) = color_at(&self.screen, self.at.0 + i - half, self.at.1 + j - half) {
                    // A little over, or a line shows between them.
                    let a = cell(i, j);
                    q.fill(rect(a.x, a.y, a.w + 0.4, a.h + 0.4), 0.0, rgb(c));
                }
            }
            let middle = cell(half, half);
            q.stroke(middle.inset(-1.5, -1.5), 3.0, 3.0, Color::BLACK.alpha(0.55));
            q.stroke(middle.inset(-1.0, -1.0), 2.5, 1.5, Color::WHITE);
            if let Some(c) = color_at(&self.screen, self.at.0, self.at.1).map(rgb) {
                let y = grid.bottom() + 8.0;
                q.fill(rect(EDGE + 14.0, y, 20.0, 20.0), 6.0, c);
                q.stroke(rect(EDGE + 14.0, y, 20.0, 20.0), 6.0, 1.0, p.text.alpha(0.25));
                q.text(&c.hex().to_uppercase(), rect(EDGE + 43.0, y, 80.0, 20.0), TextStyle { size: 13.0, weight: 600, align: Align::Left, color: p.text, wrap: false });
            }
        })
    }
}

impl Inside {
    fn follow(&self, at: (i32, i32)) {
        if let Some(e) = self.st.borrow_mut().as_mut() {
            e.at = at;
            let _ = e.paint();
        }
    }
    /// The picture of the screen goes away here.
    fn close(&self, pick: bool) {
        let Some(e) = self.st.take() else { return };
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        let _ = self.root.Children().and_then(|c| c.RemoveAll());
        if let Some(c) = color_at(&e.screen, e.at.0, e.at.1).filter(|_| pick) {
            (self.action)(DockAction::Picked(c));
        }
    }
    fn message(&self, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_SETCURSOR => unsafe {
                SetCursor(LoadCursorW(None, IDC_CROSS).ok());
                return Some(LRESULT(1));
            },
            WM_MOUSEMOVE => self.follow((lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)),
            // Not on the press: the release would land on whatever is underneath.
            WM_LBUTTONUP => self.close(true),
            WM_RBUTTONUP => self.close(false),
            WM_KEYDOWN => {
                let key = VIRTUAL_KEY(wp.0 as u16);
                let (dx, dy) = match key {
                    VK_RETURN | VK_ESCAPE => {
                        self.close(key == VK_RETURN);
                        return Some(LRESULT(0));
                    }
                    VK_LEFT => (-1, 0),
                    VK_RIGHT => (1, 0),
                    VK_UP => (0, -1),
                    VK_DOWN => (0, 1),
                    _ => return None,
                };
                // One pixel at a time, which the hand can't do. The move comes back as a message.
                let _dpi = Dpi::fresh();
                let mut c = POINT::default();
                let _ = unsafe { GetCursorPos(&mut c).and_then(|()| SetCursorPos(c.x + dx, c.y + dy)) };
            }
            WM_ACTIVATE if wp.0 as u32 & 0xffff == WA_INACTIVE => self.close(false),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn receives(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Inside;
    if !p.is_null() {
        // This copy holds it until the end, even if the dock goes away in the middle.
        Rc::increment_strong_count(p);
        if let Some(r) = Rc::from_raw(p).message(m, wp, lp) {
            return r;
        }
    }
    DefWindowProcW(w, m, wp, lp)
}

impl Dock {
    /// The color comes back through `action`.
    pub fn pick_color(&self) {
        let d = &self.d;
        if d.picker.borrow().is_none() {
            let fresh = Picker::fresh(&d.gfx, &d.action).ok();
            d.picker.replace(fresh);
        }
        let (amb, p) = d.for_small_window();
        if let Some(c) = d.picker.borrow().as_ref() {
            let _ = c.open(&d.gfx, amb.scale, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pixel_and_keeps_the_magnifier_on_screen() {
        let b = Bitmap::new(2, 1, vec![1, 2, 3, 255, 0x40, 0x50, 0x60, 255]);
        assert_eq!((color_at(&b, 0, 0), color_at(&b, 1, 0)), (Some(0x030201), Some(0x605040)));
        assert_eq!((color_at(&b, 2, 0), color_at(&b, -1, 0), color_at(&b, 0, 1)), (None, None, None));
        let at = |x, y| corner((x, y), (100.0, 150.0), (1000.0, 800.0), 20.0);
        assert_eq!((at(10, 10), at(950, 10), at(10, 790)), ((30.0, 30.0), (830.0, 30.0), (30.0, 620.0)));
    }
}
