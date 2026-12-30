//! Install for the person only, and start with Windows through their list in the registry.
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

/// This process is the installed one, not a test one.
pub fn installed_copy() -> bool {
    std::env::current_exe().is_ok_and(|e| placement().is_some_and(|l| e.as_os_str().eq_ignore_ascii_case(l.as_os_str())))
}

/// Closes the one that's open and only returns when it and the guard have exited and the Windows taskbar is back.
pub fn quit() -> std::result::Result<(), String> {
    let myself = std::process::id();
    // Another person's on this computer doesn't get in the way: each has their own copy. Another's is the one in
    // another session that won't open for us; the one in this session counts even without opening, because it may be
    // ours running as administrator.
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
        // Hung, it doesn't answer the request; killed, its guard gives the taskbar back.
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

/// Copies this executable to its place and opens it.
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

/// Undoes what it changed in Windows; the files are left for the uninstaller.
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
