//! `desk <seconds>`: a glass card on the desktop that says, at each change, whether it can be seen. Closes by itself.
use doca_widgets::layer::{class_name, keep_below, Layer};
use smooth_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Shape, TextStyle};
use smooth_shapes::color::{rgb, Palette};
use smooth_shapes::rect;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::ContainerVisual;

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_WINDOWPOSCHANGING {
        keep_below(&mut *(lp.0 as *mut WINDOWPOS));
        return LRESULT(0);
    }
    DefWindowProcW(w, m, wp, lp)
}

fn main() -> Result<()> {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DocaWidget"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut i).ok()?;
        let (mut dpi, mut y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y)?;
        let k = dpi as f32 / 96.0;
        let (w, h, m) = (316.0 * k, 150.0 * k, 36.0 * k);
        let (x, y) = (i.rcMonitor.right - (w + 24.0 * k + m) as i32, i.rcMonitor.top + (24.0 * k - m) as i32);
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, w!("DocaWidget"), w!("Doca"), WS_POPUP, x, y, (w + 2.0 * m) as i32, (h + 2.0 * m) as i32, None, None, None, None)?;
        DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, &BOOL(1) as *const _ as _, 4)?;
        let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)?;
        let root: ContainerVisual = gfx.compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let p = Palette::new(true, rgb(0xdc1f3a), 0.82);
        let glass = Glass::new(&gfx, (0.5, 0.5))?;
        let look = GlassStyle::new(&gfx, Backdrop::Live, k, 0.85)?;
        glass.style(&look, &p)?;
        let text = gfx.layer()?;
        text.paint(316.0, 150.0, k, |q| {
            let line = |size, weight, color| TextStyle { size, weight, align: Align::Left, color, wrap: false };
            q.text("Teste da Doca", rect(18.0, 18.0, 280.0, 40.0), line(26.0, 600, p.text));
            q.text("Aperte Win+D, espere e aperte de novo.", rect(18.0, 70.0, 290.0, 22.0), line(13.0, 400, p.text));
            q.text("Este cartão deve continuar à vista.", rect(18.0, 94.0, 290.0, 22.0), line(13.0, 400, p.dim));
        })?;
        glass.content.Children()?.InsertAtTop(&text.visual)?;
        root.Children()?.InsertAtTop(&glass.root)?;
        glass.resize_overlay(w + 2.0 * m, h + 2.0 * m)?;
        glass.move_to(Shape { rect: rect(m, m, w, h), radius: 22.0 * k }, None)?;
        glass.show()?;
        let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let layer = Layer::new(vec![window])?;

        let middle = POINT { x: x + (m + w / 2.0) as i32, y: y + (m + h / 2.0) as i32 };
        let (start, mut last) = (Instant::now(), String::new());
        // Ends a little after the person showed the desktop and came back.
        let (mut shown, mut back) = (false, None::<Instant>);
        SetTimer(None, 0, 200, None);
        let mut msg = MSG::default();
        while start.elapsed() < Duration::from_secs(seconds) && back.is_none_or(|b| b.elapsed() < Duration::from_secs(4)) && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                layer.check();
                let over = GetAncestor(WindowFromPoint(middle), GA_ROOT);
                let topmost = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                // Only class names: nothing about what the person has open.
                let now = format!("à vista: {} | no lugar dele: {} | em primeiro plano: {} | por cima de tudo: {topmost}", over == window, class_name(over), class_name(GetForegroundWindow()));
                shown |= topmost;
                if shown && !topmost && back.is_none() {
                    back = Some(Instant::now());
                }
                if now != last {
                    println!("{:5.1} s  {now}", start.elapsed().as_secs_f32());
                    last = now;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
