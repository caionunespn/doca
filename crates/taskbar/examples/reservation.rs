//! Reserves a thin strip at the bottom for less than a second and gives it back, showing the work area.
use windows::core::w;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};

fn area(caption: &str) {
    std::thread::sleep(std::time::Duration::from_millis(250));
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m) }.as_bool();
    println!("{caption}: ok={ok} work area bottom={}", m.rcWork.bottom);
}

fn main() -> windows::core::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // Invisible: only lends the HWND for the reservation.
        let j = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), w!("doca reserva"), WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
        let id = j.0 as isize;
        area("antes");
        doca_taskbar::reserve(id, doca_types::Side::Bottom, 8);
        area("reservou 8");
        doca_taskbar::reserve(id, doca_types::Side::Bottom, 12);
        area("mudou para 12");
        doca_taskbar::release(id);
        area("liberou");
        DestroyWindow(j)
    }
}
