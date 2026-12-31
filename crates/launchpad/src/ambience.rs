//! What is read from Windows: monitor, scale, color and animation preference.
use crate::grid;
use smooth_compose::{contrast, energy::is_saving};
use smooth_motion::Motion;
use smooth_shapes::color::{rgb, vivid, Color, Contrast, Look};
use windows::core::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambience {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// How much of the bottom and top belongs to the dock, which sits above.
    pub dock: (i32, i32),
    /// Pixels per logical pixel, already including the grid's enlargement.
    pub scale: f32,
    pub highlight_text: Color,
    /// The Windows contrast theme, which rules over the rest.
    pub contrast: Option<Contrast>,
    pub movement: Motion,
    /// Changes when the graphics card is swapped and everything has to be repainted.
    pub generation: u64,
}

/// Runs `f` seeing real pixels, whatever the process.
pub fn in_pixels<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let r = f();
        if !before.0.is_null() {
            SetThreadDpiAwarenessContext(before);
        }
        r
    }
}

fn number(key_id: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key_id, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

impl Ambience {
    pub fn read(generation: u64, dock: (i32, i32)) -> Ambience {
        let (r, dpi) = in_pixels(|| unsafe {
            let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(m, &mut i).as_bool() {
                i.rcMonitor.right = GetSystemMetrics(SM_CXSCREEN);
                i.rcMonitor.bottom = GetSystemMetrics(SM_CYSCREEN);
            }
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (i.rcMonitor, x)
        });
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let dpi = dpi as f32 / 96.0;
        let mut animate = BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animate as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        // Comes as ABGR.
        let color = number(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map_or(0x4c9ffe, |c| (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff);
        let contrast = contrast();
        Ambience {
            x: r.left,
            y: r.top,
            w,
            h,
            dock,
            scale: dpi * grid::zoom(w as f32 / dpi, h as f32 / dpi),
            highlight_text: contrast.map_or_else(|| vivid(Look::worn().map_or(rgb(color), |l| l.accent)), |c| c.accent().0),
            contrast,
            movement: Motion { reduced: !animate.as_bool() || is_saving(), ..Default::default() },
            generation,
        }
    }
    /// What is written: white over the night, or the contrast theme's text.
    pub fn ink(&self) -> Color {
        self.contrast.map_or(Color::WHITE, |c| c.text)
    }
    /// Texts and outlines, softer when no contrast theme is on.
    pub fn soft(&self, a: f32) -> Color {
        self.contrast.map_or(Color::WHITE.alpha(a), |c| c.text)
    }
    /// What covers the wallpaper.
    pub fn night(&self, a: f32) -> Color {
        self.contrast.map_or(rgb(0x0b0d14).alpha(a), |c| c.window)
    }
}
