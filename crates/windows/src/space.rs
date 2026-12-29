//! O lugar de uma janela, para guardar e para repor em outro dia, tela ou escala.
use super::*;
use doca_types::{WindowMode, WindowPlacement};
use std::{thread::sleep, time::Duration};
use windows::core::PCWSTR;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};

/// `None` se ela já fechou.
pub fn placement(j: Window) -> Option<WindowPlacement> {
    let h = hwnd(j);
    // SAFETY: consultas por HWND.
    let mode = unsafe {
        match (IsIconic(h).as_bool(), IsZoomed(h).as_bool()) {
            (true, _) => WindowMode::Minimized,
            (_, true) => WindowMode::Maximized,
            _ => WindowMode::Normal,
        }
    };
    let (outside, view) = frame(h)?;
    let m = monitor_of(h, outside);
    let [x, y, width, height] = in_parts(view, free_area(m)?);
    Some(WindowPlacement { monitor: name(m), x, y, width, height, mode })
}

/// Põe a janela onde `l` diz; se o monitor sumiu, no principal. Espera por ela: chamar fora da thread da
/// interface. `false` se o Windows não deixa mexer nela, como na de um administrador.
pub fn put_back(j: Window, l: &WindowPlacement) -> bool {
    let h = hwnd(j);
    // SAFETY: consultas e pedidos por HWND, sem esperar o processo dono dela.
    unsafe {
        let m = monitors().into_iter().find(|m| name(*m) == l.monitor).unwrap_or_else(|| MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY));
        let (Some(area), Some((outside, view))) = (free_area(m), frame(h)) else { return false };
        let target = in_pixels([l.x, l.y, l.width, l.height], area);
        let with_frame = with_borders(target, outside, view);
        if l.mode == WindowMode::Minimized {
            return set_down(h, with_frame, m, SW_SHOWMINNOACTIVE);
        }
        let special = || IsZoomed(h).as_bool() || IsIconic(h).as_bool();
        if l.mode == WindowMode::Maximized && near(view, target) && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == m {
            return true;
        }
        if special() {
            if !set_down(h, with_frame, m, SW_SHOWNOACTIVATE) {
                return false;
            }
            for _ in 0..25 {
                sleep(Duration::from_millis(20));
                if !special() {
                    break;
                }
            }
        }
        // De novo se preciso: ao mudar de escala no caminho, a janela escolhe outro tamanho e outras bordas.
        for _ in 0..4 {
            let Some((outside, view)) = frame(h) else { return false };
            if view == target {
                break;
            }
            let r = with_borders(target, outside, view);
            if SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
            sleep(Duration::from_millis(80));
        }
        l.mode != WindowMode::Maximized || ShowWindowAsync(h, SW_MAXIMIZE).as_bool()
    }
}

/// Traz todas para a frente das outras, a primeira por cima.
pub fn stack_up(js: &[Window]) {
    let Some(&first_one) = js.first() else { return };
    activate(first_one);
    for pair in js.windows(2) {
        // SAFETY: só enfileira o pedido.
        let _ = unsafe { SetWindowPos(hwnd(pair[1]), Some(hwnd(pair[0])), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    }
}

/// O retângulo da janela e o que se vê dele. Maximizada ou minimizada, os de quando for restaurada, e aí as
/// bordas invisíveis são as que o Windows usa por padrão.
fn frame(h: HWND) -> Option<(RECT, RECT)> {
    // SAFETY: consultas por HWND com saídas locais do tamanho certo.
    unsafe {
        if !IsIconic(h).as_bool() && !IsZoomed(h).as_bool() {
            let mut outside = RECT::default();
            GetWindowRect(h, &mut outside).ok()?;
            let mut view = outside;
            let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut view).cast(), size_of::<RECT>() as u32);
            return Some((outside, view));
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p).ok()?;
        let (dx, dy) = deviation(monitor_of(h, p.rcNormalPosition));
        let r = p.rcNormalPosition;
        let outside = RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
        let dpi = GetDpiForWindow(h).max(96);
        let with_border = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32).contains(WS_THICKFRAME);
        let b = if with_border { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1 } else { 0 };
        Some((outside, RECT { left: outside.left + b, right: outside.right - b, bottom: outside.bottom - b, ..outside }))
    }
}

/// Minimizada, a janela está fora de qualquer monitor; vale onde ela vai voltar.
fn monitor_of(h: HWND, outside: RECT) -> HMONITOR {
    // SAFETY: consultas sem saída.
    unsafe {
        if IsIconic(h).as_bool() {
            MonitorFromRect(&outside, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)
        }
    }
}

/// O WINDOWPLACEMENT conta a partir da área de trabalho, e o resto do Windows, do monitor.
fn deviation(m: HMONITOR) -> (i32, i32) {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `i` é local, com o tamanho certo; se falhar, fica zerado.
    let _ = unsafe { GetMonitorInfoW(m, &mut i) };
    (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top)
}

fn set_down(h: HWND, r: RECT, m: HMONITOR, mode: SHOW_WINDOW_CMD) -> bool {
    let (dx, dy) = deviation(m);
    let p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WPF_ASYNCWINDOWPLACEMENT,
        showCmd: mode.0 as u32,
        rcNormalPosition: RECT { left: r.left - dx, top: r.top - dy, right: r.right - dx, bottom: r.bottom - dy },
        ..Default::default()
    };
    // SAFETY: `p` é local; assíncrono, não espera o dono da janela.
    unsafe { SetWindowPlacement(h, &p) }.is_ok()
}

/// O que identifica o monitor mesmo depois de reiniciar; sem isso, a saída em que ele está.
fn name(m: HMONITOR) -> String {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let text = |v: &[u16]| String::from_utf16_lossy(v.split(|c| *c == 0).next().unwrap_or_default());
    // SAFETY: as duas saídas são locais, com o tamanho certo.
    unsafe {
        if !GetMonitorInfoW(m, (&raw mut i).cast()).as_bool() {
            return String::new();
        }
        let did_find = EnumDisplayDevicesW(PCWSTR(i.szDevice.as_ptr()), 0, &mut d, EDD_GET_DEVICE_INTERFACE_NAME).as_bool();
        Some(text(&d.DeviceID)).filter(|n| did_find && !n.is_empty()).unwrap_or_else(|| text(&i.szDevice))
    }
}

fn in_parts(r: RECT, a: RECT) -> [f32; 4] {
    let (l, h) = ((a.right - a.left).max(1) as f32, (a.bottom - a.top).max(1) as f32);
    [(r.left - a.left) as f32 / l, (r.top - a.top) as f32 / h, (r.right - r.left) as f32 / l, (r.bottom - r.top) as f32 / h]
}

/// Iguais, a menos do arredondamento.
fn near(a: RECT, b: RECT) -> bool {
    [a.left - b.left, a.top - b.top, a.right - b.right, a.bottom - b.bottom].iter().all(|d| d.abs() <= 2)
}

/// A volta de `in_parts`, toda dentro da área. Os limites valem para um arquivo mexido à mão.
fn in_pixels([x, y, width, height]: [f32; 4], a: RECT) -> RECT {
    let (l, h) = ((a.right - a.left) as f32, (a.bottom - a.top) as f32);
    let (left, top) = (a.left + (x.clamp(-1.0, 1.0) * l).round() as i32, a.top + (y.clamp(-1.0, 1.0) * h).round() as i32);
    let r = RECT { left, top, right: left + (width.clamp(0.05, 1.0) * l).round() as i32, bottom: top + (height.clamp(0.05, 1.0) * h).round() as i32 };
    carry(r, a, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_holds_in_another_resolution() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (a, b) = (r(0, 0, 1920, 1040), r(-2560, 100, 0, 1500));
        for j in [r(960, 0, 1920, 1040), r(101, 57, 733, 641), a] {
            assert_eq!(in_pixels(in_parts(j, a), a), j, "a mesma tela devolve o mesmo lugar");
        }
        assert_eq!(in_pixels(in_parts(r(960, 0, 1920, 1040), a), b), r(-1280, 100, 0, 1500));
        // Saía pela direita e por cima: é puxada para dentro com o mesmo tamanho.
        assert_eq!(in_pixels(in_parts(r(1700, -50, 2100, 250), a), a), r(1520, 0, 1920, 300));
        // Maior que a tela, encolhe.
        assert_eq!(in_pixels([0.5, 0.5, 3.0, f32::MAX], a), a);
        assert_eq!(in_pixels([0.0, 0.0, -1.0, 0.0], a), r(0, 0, 96, 52));
    }
}
