//! What is read from Windows: monitor, scale, colors and animation preference.
use smooth_compose::{contrast, energy::is_saving};
use smooth_shapes::color::{rgb, vivid, Color, Contrast};
use windows::core::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambience {
    /// Of the monitor, in screen coordinates.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub is_dark: bool,
    pub transparent: bool,
    pub highlight_text: Color,
    /// The Windows contrast theme, which rules over the rest.
    pub contrast: Option<Contrast>,
    pub is_calm: bool,
    /// Changes when the graphics card is swapped and everything has to be repainted.
    pub generation: u64,
}

/// The math is in real pixels, whatever the program manifest says.
pub struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    pub fn fresh() -> Dpi {
        Dpi(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

fn number(key_id: &HSTRING, name: &HSTRING) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key_id, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

impl Ambience {
    /// Of the monitor where `point` is.
    pub fn read(point: (i32, i32), theme: Option<bool>, generation: u64) -> Result<Ambience> {
        let _dpi = Dpi::fresh();
        let palette_colors = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        unsafe {
            let mon = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(mon, &mut i).ok()?;
            let (mut dpi, mut y) = (96, 96);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
            let mut animate = BOOL(1);
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animate as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            // ABGR.
            let c = number(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
            let contrast = contrast();
            let r = i.rcMonitor;
            Ok(Ambience {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                scale: dpi as f32 / 96.0,
                is_dark: theme.or(contrast.map(|c| c.is_dark())).unwrap_or_else(|| number(palette_colors, h!("SystemUsesLightTheme")) == Some(0)),
                transparent: number(palette_colors, h!("EnableTransparency")) != Some(0) && !is_saving() && contrast.is_none(),
                highlight_text: vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))),
                contrast,
                is_calm: !animate.as_bool() || is_saving(),
                generation,
            })
        }
    }
}
