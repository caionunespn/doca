//! Instalar para a própria pessoa, e iniciar com o Windows pela lista dela no registro.
use doca_i18n::{t, tf};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

const KEY_ID: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn placement() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\Doca\doca.exe"))
}

/// Este processo é o instalado, e não um de teste.
pub fn installed_copy() -> bool {
    std::env::current_exe().is_ok_and(|e| placement().is_some_and(|l| e.as_os_str().eq_ignore_ascii_case(l.as_os_str())))
}

/// Fecha a que estiver aberta e só volta quando ela e o guarda saíram e a barra do Windows voltou.
pub fn quit() -> std::result::Result<(), String> {
    let myself = std::process::id();
    // A de outra pessoa neste computador não atrapalha: cada uma tem a sua cópia. É de outra a que está noutra
    // sessão e não abre para nós; a desta sessão conta mesmo sem abrir, porque pode ser a nossa como administrador.
    let session = |id| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(id, &mut s) }.ok().map(|_| s)
    };
    let opens = |id| unsafe { OpenProcess(PROCESS_TERMINATE, false, id).map(|p| _ = CloseHandle(p)).is_ok() };
    let my_own = |id| session(id) == session(myself) || opens(id);
    let open_ones = || crate::relief::processes().iter().any(|p| p.id != myself && p.name.eq_ignore_ascii_case("doca.exe") && my_own(p.id));
    let mut owner = 0;
    unsafe {
        if let Ok(opened) = FindWindowW(crate::CENTRAL_PROC, None) {
            GetWindowThreadProcessId(opened, Some(&mut owner));
            _ = PostMessageW(Some(opened), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    for comes_back in 0..60 {
        if !open_ones() {
            doca_taskbar::restore();
            return if doca_taskbar::pending() { Err(t("a barra do Windows não voltou").into()) } else { Ok(()) };
        }
        // Travada, não atende ao pedido; encerrada, o guarda dela devolve a barra.
        if comes_back == 32 && owner != 0 {
            unsafe {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, owner) {
                    _ = TerminateProcess(p, 1);
                    _ = CloseHandle(p);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(t("a Doca aberta não fechou").into())
}

/// Copia este executável para o lugar dele e o abre.
pub fn install() -> std::result::Result<(), String> {
    let destination = placement().ok_or("sem LOCALAPPDATA para instalar")?;
    quit()?;
    let copy_out = || {
        std::fs::create_dir_all(destination.parent().unwrap_or(&destination))?;
        std::fs::copy(std::env::current_exe()?, &destination)?;
        std::process::Command::new(&destination).spawn()
    };
    copy_out().map(drop).map_err(|e| tf("não deu para instalar: {}", &[&e]))
}

/// Desfaz o que ela mudou no Windows; os arquivos ficam para o desinstalador.
pub fn uninstall() -> std::result::Result<(), String> {
    quit().and(turn_on(false))
}

pub fn turn_on(sim: bool) -> std::result::Result<(), String> {
    let r = if sim {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = HSTRING::from(format!("\"{}\"", exe.display()));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY_ID, w!("Doca"), REG_SZ.0, Some(command.as_ptr() as _), (command.len() as u32 + 1) * 2) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY_ID, w!("Doca")) } {
            ERROR_FILE_NOT_FOUND => return Ok(()),
            r => r,
        }
    };
    r.ok().map_err(|e| tf("não deu para mudar o início com o Windows: {}", &[&e]))
}
