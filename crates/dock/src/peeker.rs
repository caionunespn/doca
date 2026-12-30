//! A window shown in its own place and size, under the dock, without bringing it to the front.
use crate::{default_one, window, Dpi};
use doca_types::Window;
use smooth_compose::glass::{fade, ui_color};
use smooth_compose::{Gfx, Thumbs};
use smooth_shapes::color::Color;
use smooth_shapes::rect;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::{Desktop::DesktopWindowTarget, SpriteVisual};
use windows_numerics::Vector2;

pub struct Peeker {
    h: HWND,
    image: Thumbs,
    /// Dims the rest of the screen.
    veil: SpriteVisual,
    _target: DesktopWindowTarget,
}

impl Peeker {
    pub fn new_one(gfx: &Rc<Gfx>) -> Result<Peeker> {
        let _dpi = Dpi::fresh();
        unsafe {
            let h = window(w!("DocaVista"), Some(default_one), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let assembles = || -> Result<Peeker> {
                let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
                let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let veil = gfx.compositor.CreateSpriteVisual()?;
                veil.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(Color::BLACK.alpha(0.45)))?)?;
                veil.SetOpacity(0.0)?;
                target.SetRoot(&veil)?;
                Ok(Peeker { h, image: Thumbs::new(h.0 as isize), veil, _target: target })
            };
            assembles().inspect_err(|_| {
                let _ = DestroyWindow(h);
            })
        }
    }

    /// `None` hides. Returns whether there is something to show: a window on another monitor doesn't appear.
    pub fn shows(&mut self, who: Option<Window>, m: RECT, under: HWND) -> bool {
        let _dpi = Dpi::fresh();
        let placement = who.and_then(|j| unsafe {
            let mut r = RECT::default();
            DwmGetWindowAttribute(HWND(j as _), DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            (x >= m.left && x < m.right && y >= m.top && y < m.bottom).then_some((j, rect((r.left - m.left) as f32, (r.top - m.top) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)))
        });
        unsafe {
            let Some(placement) = placement else {
                self.image.clear();
                let _ = ShowWindow(self.h, SW_HIDE);
                let _ = fade(&self.veil, None, 0.0, Duration::ZERO, Duration::ZERO);
                return false;
            };
            let (w, h) = (m.right - m.left, m.bottom - m.top);
            let _ = self.veil.SetSize(Vector2 { X: w as f32, Y: h as f32 });
            self.image.show(&[placement], 8.0);
            let _ = SetWindowPos(self.h, Some(under), m.left, m.top, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
            let _ = fade(&self.veil, None, 1.0, Duration::from_millis(140), Duration::ZERO);
        }
        true
    }
}

impl Drop for Peeker {
    fn drop(&mut self) {
        self.image.clear();
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}
