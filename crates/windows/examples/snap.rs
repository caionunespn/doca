//! Abre uma janela de teste, a encaixa de todos os jeitos e diz onde ela ficou à vista.
#![allow(clippy::zombie_processes)]
use doca_types::Snap::*;
use std::time::Duration;
use windows::Win32::{Foundation::*, Graphics::Dwm::*, UI::HiDpi::*};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let sleeps = |ms| std::thread::sleep(Duration::from_millis(ms));
    let form = "Add-Type -A System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = 'Teste de encaixe'; [void]$f.ShowDialog()";
    let mut p = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", form]).spawn().unwrap();
    let found_one = (0..40).find_map(|_| {
        sleeps(200);
        doca_windows::enumerate_all().into_iter().find(|j| j.title == "Teste de encaixe")
    });
    if let Some(j) = &found_one {
        for where_to in [Left, Right, Maximized, Left, OtherMonitor] {
            doca_windows::snap_window(j.id, where_to);
            sleeps(500);
            let mut r = RECT::default();
            let _ = unsafe { DwmGetWindowAttribute(HWND(j.id as _), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
            println!("{where_to:?}: {r:?}");
        }
    }
    // Solta em volta de um ponto, na borda e no alto.
    for (x, y) in [(700, 400), (0, 400), (700, 0), (900, 500)] {
        let Some(j) = &found_one else { break };
        doca_windows::carry_to(j.id, x, y);
        sleeps(500);
        let mut r = RECT::default();
        let _ = unsafe { DwmGetWindowAttribute(HWND(j.id as _), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
        println!("em {x},{y}: {r:?}");
    }
    let _ = p.kill();
}
