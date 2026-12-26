//! O que se lê do Windows: monitor, escala, cor e gosto por animação.
use crate::grade;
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
    /// Quanto de baixo e do alto é da dock, que fica por cima.
    pub dock: (i32, i32),
    /// Pixels por pixel lógico, já com o aumento da grade.
    pub escala: f32,
    pub destaque: Color,
    pub movimento: Motion,
    /// Muda quando a placa é trocada e tudo precisa ser pintado de novo.
    pub geracao: u64,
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
    pub fn ler(geracao: u64, dock: (i32, i32)) -> Ambiente {
        let (r, dpi) = em_pixels(|| unsafe {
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
        let mut anima = BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        // Vem como ABGR.
        let cor = numero(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map_or(0x4c9ffe, |c| (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff);
        Ambiente {
            x: r.left,
            y: r.top,
            w,
            h,
            dock,
            escala: dpi * grade::zoom(w as f32 / dpi, h as f32 / dpi),
            destaque: vivid(rgb(cor)),
            movimento: Motion { reduced: !anima.as_bool(), ..Default::default() },
            geracao,
        }
    }
}
