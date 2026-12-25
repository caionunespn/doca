//! Uma janela mostrada no lugar e no tamanho dela, por baixo da dock, sem trazê-la para a frente.
use crate::{janela, padrao, Dpi};
use doca_tipos::Janela;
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

pub struct Espia {
    h: HWND,
    imagem: Thumbs,
    /// Escurece o resto da tela.
    veu: SpriteVisual,
    _alvo: DesktopWindowTarget,
}

impl Espia {
    pub fn nova(gfx: &Rc<Gfx>) -> Result<Espia> {
        let _dpi = Dpi::novo();
        unsafe {
            let h = janela(w!("DocaVista"), Some(padrao), WS_EX_LAYERED | WS_EX_TRANSPARENT)?;
            let monta = || -> Result<Espia> {
                let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
                let alvo = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let veu = gfx.compositor.CreateSpriteVisual()?;
                veu.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(Color::BLACK.alpha(0.45)))?)?;
                veu.SetOpacity(0.0)?;
                alvo.SetRoot(&veu)?;
                Ok(Espia { h, imagem: Thumbs::new(h.0 as isize), veu, _alvo: alvo })
            };
            monta().inspect_err(|_| {
                let _ = DestroyWindow(h);
            })
        }
    }

    /// `None` esconde. Devolve se há algo à mostra: uma janela de outro monitor não aparece.
    pub fn mostra(&mut self, quem: Option<Janela>, m: RECT, embaixo_de: HWND) -> bool {
        let _dpi = Dpi::novo();
        let lugar = quem.and_then(|j| unsafe {
            let mut r = RECT::default();
            DwmGetWindowAttribute(HWND(j as _), DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            (x >= m.left && x < m.right && y >= m.top && y < m.bottom).then_some((j, rect((r.left - m.left) as f32, (r.top - m.top) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)))
        });
        unsafe {
            let Some(lugar) = lugar else {
                self.imagem.clear();
                let _ = ShowWindow(self.h, SW_HIDE);
                let _ = fade(&self.veu, None, 0.0, Duration::ZERO, Duration::ZERO);
                return false;
            };
            let (w, h) = (m.right - m.left, m.bottom - m.top);
            let _ = self.veu.SetSize(Vector2 { X: w as f32, Y: h as f32 });
            self.imagem.show(&[lugar], 8.0);
            let _ = SetWindowPos(self.h, Some(embaixo_de), m.left, m.top, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
            let _ = fade(&self.veu, None, 1.0, Duration::from_millis(140), Duration::ZERO);
        }
        true
    }
}

impl Drop for Espia {
    fn drop(&mut self) {
        self.imagem.clear();
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}
