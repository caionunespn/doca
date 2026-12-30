//! The Windows contrast theme, for people who need strong colors.
use smooth_shapes::color::{rgb, Contrast};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The colors of the theme, when one is on.
pub fn contrast() -> Option<Contrast> {
    // The examples show the theme without changing the person's Windows.
    #[cfg(debug_assertions)]
    match std::env::var("DOCA_CONTRAST").as_deref() {
        Ok("dark") => return Some(Contrast { window: rgb(0x000000), text: rgb(0xffffff), highlight: rgb(0xd6b4fd), highlight_text: rgb(0x2b2b2b), link: rgb(0x8080ff) }),
        Ok("light") => return Some(Contrast { window: rgb(0xfffaef), text: rgb(0x3d3d3d), highlight: rgb(0x903909), highlight_text: rgb(0xfff5e3), link: rgb(0x1c5e75) }),
        _ => {}
    }
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    // Comes as BGR.
    let color = |i| rgb(unsafe { GetSysColor(i) }.swap_bytes() >> 8);
    h.dwFlags.contains(HCF_HIGHCONTRASTON).then(|| Contrast {
        window: color(COLOR_WINDOW),
        text: color(COLOR_WINDOWTEXT),
        highlight: color(COLOR_HIGHLIGHT),
        highlight_text: color(COLOR_HIGHLIGHTTEXT),
        link: color(COLOR_HOTLIGHT),
    })
}
