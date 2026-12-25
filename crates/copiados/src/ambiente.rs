//! O que se lê do Windows: monitor, escala, tema, cor e gosto por animação.
use smooth_motion::Motion;
use smooth_shapes::color::{rgb, vivid, Color};
use windows::core::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambiente {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub escala: f32,
    pub escuro: bool,
    pub destaque: Color,
    pub movimento: Motion,
}

/// Roda `f` vendo pixels de verdade, seja qual for o processo.
pub fn em_pixels<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let antes = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let r = f();
        if !antes.0.is_null() {
            SetThreadDpiAwarenessContext(antes);
        }
        r
    }
}

fn numero(chave: PCWSTR, nome: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, chave, nome, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

impl Ambiente {
    /// O monitor do ponteiro, se a linha `fundo` passa por ele: é onde se clicou para abrir. Senão, o principal.
    pub fn ler(fundo: i32, tema: Option<bool>) -> Ambiente {
        let (r, dpi) = em_pixels(|| unsafe {
            let ler = |p: POINT| {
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
            let (mut m, mut r) = ler(p);
            if !(r.top + 1..=r.bottom).contains(&fundo) {
                (m, r) = ler(POINT::default());
            }
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (r, x)
        });
        let mut anima = BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        // Vem como ABGR.
        let cor = numero(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map_or(0x4c9ffe, |c| (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff);
        Ambiente {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
            escala: dpi as f32 / 96.0,
            escuro: tema.unwrap_or_else(|| numero(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")) == Some(0)),
            destaque: vivid(rgb(cor)),
            movimento: Motion { reduced: !anima.as_bool(), ..Default::default() },
        }
    }
}
