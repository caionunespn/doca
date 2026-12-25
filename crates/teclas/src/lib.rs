//! A tecla Windows sozinha vira Win+`TECLA`, que a Doca registra como atalho. O gancho vê as teclas passarem,
//! mas só compara se é a tecla Windows: nada é guardado, enviado ou mudado além dela.
use std::cell::Cell;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Um código que nenhum teclado manda. As F mais altas não servem: o Windows já usa várias com a tecla dele.
pub const TECLA: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// O que vem de nós, para o gancho não tratar de novo.
const NOSSO: usize = 0x0D0C_A001;

thread_local! {
    static SOZINHA: Cell<bool> = const { Cell::new(false) };
}

/// Enquanto existir, um toque na tecla Windows vira Win+`TECLA` no lugar do menu Iniciar.
pub struct Vigia {
    thread: u32,
    fim: Option<JoinHandle<()>>,
}

pub fn vigiar() -> Result<Vigia, String> {
    let (diz, ouve) = channel();
    let fim = std::thread::spawn(move || unsafe {
        let gancho = GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), Some(m.into()), 0));
        let gancho = match gancho {
            Ok(g) => g,
            Err(e) => {
                _ = diz.send(Err(format!("não deu para ver a tecla Windows: {e}")));
                return;
            }
        };
        let mut m = MSG::default();
        // Cria a fila desta thread antes de alguém poder mandar o WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = diz.send(Ok(GetCurrentThreadId()));
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
        _ = UnhookWindowsHookEx(gancho);
    });
    let thread = ouve.recv().map_err(|e| e.to_string())??;
    Ok(Vigia { thread, fim: Some(fim) })
}

impl Drop for Vigia {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.fim.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn gancho(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != NOSSO {
            let tecla = VIRTUAL_KEY(k.vkCode as u16);
            let desceu = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let (sozinha, toque) = passo(SOZINHA.get(), tecla == VK_LWIN || tecla == VK_RWIN, desceu, outra_segura);
            SOZINHA.set(sozinha);
            if toque && trocar(tecla) {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, codigo, w, l) }
}

/// Se a tecla Windows continua sozinha, e se isto foi o fim de um toque nela.
fn passo(sozinha: bool, windows: bool, desceu: bool, outra_segura: impl Fn() -> bool) -> (bool, bool) {
    match (windows, desceu) {
        // A repetição de uma tecla segura não recomeça o toque.
        (true, true) => (sozinha || !outra_segura(), false),
        (true, false) => (false, sozinha),
        (false, true) => (false, false),
        (false, false) => (sozinha, false),
    }
}

fn segura(t: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(t.0 as i32) < 0 }
}
fn outra_segura() -> bool {
    // Com a própria tecla já no estado, esta descida é repetição de um toque que outra tecla estragou.
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(segura)
}

/// Engole o soltar da tecla e o repõe depois da nossa: com outra tecla no meio, o Iniciar não abre.
fn trocar(windows: VIRTUAL_KEY) -> bool {
    let tecla = |vk, flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: NOSSO, ..Default::default() } } };
    let todas = [tecla(TECLA, KEYBD_EVENT_FLAGS(0)), tecla(TECLA, KEYEVENTF_KEYUP), tecla(windows, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
    unsafe { SendInput(&todas, size_of::<INPUT>() as i32) == todas.len() as u32 }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_toque_sozinho_conta() {
        let toque = |teclas: &[(bool, bool)]| {
            let mut sozinha = false;
            teclas.iter().any(|&(windows, desceu)| {
                let (s, t) = passo(sozinha, windows, desceu, || false);
                sozinha = s;
                t
            })
        };
        let (win, outra) = (true, false);
        assert!(toque(&[(win, true), (win, false)]));
        assert!(toque(&[(win, true), (win, true), (win, false)]));
        assert!(!toque(&[(win, true), (outra, true), (outra, false), (win, false)]));
        assert!(!toque(&[(win, false)]));
        assert_eq!(passo(false, true, true, || true), (false, false));
    }
}
