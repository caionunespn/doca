//! Abre uma janela de teste, a encaixa de todos os jeitos e diz onde ela ficou à vista.
#![allow(clippy::zombie_processes)]
use doca_tipos::Encaixe::*;
use std::time::Duration;
use windows::Win32::{Foundation::*, Graphics::Dwm::*, UI::HiDpi::*};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let dorme = |ms| std::thread::sleep(Duration::from_millis(ms));
    let form = "Add-Type -A System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = 'Teste de encaixe'; [void]$f.ShowDialog()";
    let mut p = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", form]).spawn().unwrap();
    let achada = (0..40).find_map(|_| {
        dorme(200);
        doca_janelas::listar().into_iter().find(|j| j.titulo == "Teste de encaixe")
    });
    if let Some(j) = &achada {
        for onde in [Esquerda, Direita, Maximizada, Esquerda, OutroMonitor] {
            doca_janelas::encaixar(j.id, onde);
            dorme(500);
            let mut r = RECT::default();
            let _ = unsafe { DwmGetWindowAttribute(HWND(j.id as _), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
            println!("{onde:?}: {r:?}");
        }
    }
    // Solta em volta de um ponto, na borda e no alto.
    for (x, y) in [(700, 400), (0, 400), (700, 0), (900, 500)] {
        let Some(j) = &achada else { break };
        doca_janelas::levar_para(j.id, x, y);
        dorme(500);
        let mut r = RECT::default();
        let _ = unsafe { DwmGetWindowAttribute(HWND(j.id as _), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32) };
        println!("em {x},{y}: {r:?}");
    }
    let _ = p.kill();
}
