//! O Explorer mostra a barra por conta própria: ao abrir o Iniciar, ou quando um programa pede atenção.
use crate::system::Windows;
use crate::{pending, TaskbarSystem};
use doca_types::Window;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Enquanto existir, a barra que aparece é escondida de novo. Soltar espera o último pedido sair.
pub struct Watcher {
    thread: u32,
    end: Option<JoinHandle<()>>,
}

pub fn watch() -> Watcher {
    let (says, listens) = channel();
    let end = std::thread::spawn(move || unsafe {
        let hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(appeared), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut m = MSG::default();
        // Cria a fila desta thread antes de alguém poder mandar o WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = says.send(GetCurrentThreadId());
        // O que apareceu antes de o gancho entrar.
        hide_visible_ones();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        _ = UnhookWinEvent(hook);
    });
    Watcher { thread: listens.recv().unwrap_or(0), end: Some(end) }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.end.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn appeared(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && !window.is_invalid() {
        let mut name = [0u16; 32];
        let n = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
        if matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && Windows.bars().contains(&(window.0 as Window)) {
            hide_visible_ones();
        }
    }
}

fn hide_visible_ones() {
    // Sem anotação ninguém a devolveria.
    if pending() {
        for b in Windows.bars() {
            if Windows.visible(b) {
                Windows.show(b, false);
            }
        }
    }
}
