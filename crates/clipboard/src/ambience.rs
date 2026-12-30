//! What is read from Windows: monitor, scale, theme, color and animation preference.
use smooth_compose::{contrast, energy::is_saving};
use smooth_motion::Motion;
use smooth_shapes::color::{rgb, vivid, Color, Contrast};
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
    pub scale: f32,
    pub is_dark: bool,
    pub highlight_text: Color,
    /// The Windows contrast theme, which rules over the rest.
    pub contrast: Option<Contrast>,
    pub movement: Motion,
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
    /// The pointer's monitor, if the `background` line passes through it: that is where the click to open happened.
    /// Otherwise, the primary one.
    pub fn read(background: i32, theme: Option<bool>) -> Ambience {
        let (r, dpi) = in_pixels(|| unsafe {
            let read = |p: POINT| {
                let m = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
                let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                if !GetMonitorInfoW(m, &mut i).as_bool() {
                    i.rcMonitor.right = GetSystemMetrics(SM_CXSCREEN);
                    i.rcMonitor.bottom = GetSystemMetrics(SM_CYSCREEN);
                }
                (m, i.rcMonitor)
            };
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let (mut m, mut r) = read(p);
            if !(r.top + 1..=r.bottom).contains(&background) {
                (m, r) = read(POINT::default());
            }
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (r, x)
        });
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
            w: r.right - r.left,
            h: r.bottom - r.top,
            scale: dpi as f32 / 96.0,
            is_dark: theme.or(contrast.map(|c| c.is_dark())).unwrap_or_else(|| number(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")) == Some(0)),
            highlight_text: vivid(rgb(color)),
            contrast,
            movement: Motion { reduced: !animate.as_bool() || is_saving(), ..Default::default() },
        }
    }
}
