//! O Explorer mostra a barra por conta própria: ao abrir o Iniciar, ou quando um programa pede atenção.
use crate::sistema::Windows;
use crate::{pendente, Sistema};
use doca_tipos::Janela;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Enquanto existir, a barra que aparece é escondida de novo. Soltar espera o último pedido sair.
pub struct Vigia {
    thread: u32,
    fim: Option<JoinHandle<()>>,
}

pub fn vigiar() -> Vigia {
    let (diz, ouve) = channel();
    let fim = std::thread::spawn(move || unsafe {
        let gancho = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(apareceu), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut m = MSG::default();
        // Cria a fila desta thread antes de alguém poder mandar o WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = diz.send(GetCurrentThreadId());
        // O que apareceu antes de o gancho entrar.
        esconder_as_visiveis();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        _ = UnhookWinEvent(gancho);
    });
    Vigia { thread: ouve.recv().unwrap_or(0), fim: Some(fim) }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.fim.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn apareceu(_: HWINEVENTHOOK, _: u32, janela: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto == OBJID_WINDOW.0 && !janela.is_invalid() {
        let mut nome = [0u16; 32];
        let n = unsafe { GetClassNameW(janela, &mut nome) }.max(0) as usize;
        if matches!(String::from_utf16_lossy(&nome[..n]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && Windows.barras().contains(&(janela.0 as Janela)) {
            esconder_as_visiveis();
        }
    }
}

fn esconder_as_visiveis() {
    // Sem anotação ninguém a devolveria.
    if pendente() {
        for b in Windows.barras() {
            if Windows.visivel(b) {
                Windows.mostrar(b, false);
            }
        }
    }
}
