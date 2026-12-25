//! O que se lê do Windows: monitor, escala, cores e gosto por animação.
use smooth_shapes::color::{rgb, vivid, Color};
use windows::core::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambiente {
    /// Do monitor, em coordenadas da tela.
    pub x: i32,
    pub y: i32,
    pub largura: i32,
    pub altura: i32,
    pub escala: f32,
    pub escuro: bool,
    pub transparente: bool,
    pub destaque: Color,
    pub calmo: bool,
    /// Muda quando a placa é trocada e tudo precisa ser pintado de novo.
    pub geracao: u64,
}

/// As contas são em pixels de verdade, seja qual for o manifesto do programa.
pub struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    pub fn novo() -> Dpi {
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

fn numero(chave: &HSTRING, nome: &HSTRING) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, chave, nome, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok().then_some(v)
}

impl Ambiente {
    /// Do monitor onde está `ponto`.
    pub fn ler(ponto: (i32, i32), tema: Option<bool>, geracao: u64) -> Result<Ambiente> {
        let _dpi = Dpi::novo();
        let cores = h!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        unsafe {
            let mon = MonitorFromPoint(POINT { x: ponto.0, y: ponto.1 }, MONITOR_DEFAULTTONEAREST);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(mon, &mut i).ok()?;
            let (mut dpi, mut y) = (96, 96);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
            let mut anima = BOOL(1);
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            // ABGR.
            let c = numero(h!(r"Software\Microsoft\Windows\DWM"), h!("AccentColor")).unwrap_or(0xffd47800);
            let r = i.rcMonitor;
            Ok(Ambiente {
                x: r.left,
                y: r.top,
                largura: r.right - r.left,
                altura: r.bottom - r.top,
                escala: dpi as f32 / 96.0,
                escuro: tema.unwrap_or_else(|| numero(cores, h!("SystemUsesLightTheme")) == Some(0)),
                transparente: numero(cores, h!("EnableTransparency")) != Some(0),
                destaque: vivid(rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))),
                calmo: !anima.as_bool(),
                geracao,
            })
        }
    }
}
