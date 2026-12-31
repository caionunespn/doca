//! Install for the person only, and start with Windows through their list in the registry.
use doca_i18n::{t, tf};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_CLOSE, WM_COPYDATA};

const KEY_ID: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Marks a file of ours among the messages any program can send.
const ITEM: usize = 0xD0CA;

fn is_item(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("doca"))
}

/// The file someone opened with two clicks. Absolute, because the one running is in another folder.
pub fn item_in(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    args.find(|a| is_item(Path::new(a))).and_then(|a| std::path::absolute(a).ok())
}

/// Hands the file to the Doca already open, which may still be starting.
pub fn ask_running(name: PCWSTR, file: &Path) {
    let text: Vec<u16> = file.as_os_str().encode_wide().collect();
    let data = COPYDATASTRUCT { dwData: ITEM, cbData: size_of_val(&text[..]) as u32, lpData: text.as_ptr() as _ };
    for _ in 0..50 {
        unsafe {
            if let Ok(w) = FindWindowW(crate::CENTRAL_PROC, name) {
                let mut owner = 0;
                GetWindowThreadProcessId(w, Some(&mut owner));
                // The click was given to this process, and the window that shows is the other's.
                _ = AllowSetForegroundWindow(owner);
                SendMessageTimeoutW(w, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 5000, None);
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// What came from `ask_running`. Any program can send this, so it only ever leads to showing the item.
pub fn item_asked(l: LPARAM) -> Option<PathBuf> {
    let data = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }?;
    let size = data.cbData as usize / 2;
    if data.dwData != ITEM || data.lpData.is_null() || size == 0 || size > 32_767 {
        return None;
    }
    // Windows copied the bytes, and nothing says they are aligned.
    let text: Vec<u16> = (0..size).map(|i| unsafe { (data.lpData as *const u16).add(i).read_unaligned() }).collect();
    Some(PathBuf::from(OsString::from_wide(&text))).filter(|p| p.is_absolute() && is_item(p))
}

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
    quit()?;
    // The store's folder goes along, with the theme's picture in it.
    if let Some(notes) = crate::config::path().map(|a| crate::theme::Notes(a.with_file_name("loja"))) {
        if let Some(b) = notes.before_themes().or_else(|| notes.trying()) {
            notes.give_back(&b);
        }
    }
    turn_on(false)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_opened_with_two_clicks_reaches_the_store() {
        let args = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>().into_iter();
        assert_eq!(item_in(args(&["--ao-lado", r"C:\x\Sangue.DOCA"])), Some(PathBuf::from(r"C:\x\Sangue.DOCA")));
        assert!(item_in(args(&["a.doca"])).unwrap().is_absolute());
        assert_eq!(item_in(args(&["--segundos", "3", "a.txt"])), None);
        let asked = |kind, text: &str| {
            let v: Vec<u16> = text.encode_utf16().collect();
            let d = COPYDATASTRUCT { dwData: kind, cbData: v.len() as u32 * 2, lpData: v.as_ptr() as _ };
            item_asked(LPARAM(&d as *const _ as isize))
        };
        assert_eq!(asked(ITEM, r"C:\é\a.doca"), Some(PathBuf::from(r"C:\é\a.doca")));
        assert!(asked(1, r"C:\a.doca").is_none() && asked(ITEM, "").is_none() && asked(ITEM, r"C:\a.exe").is_none() && asked(ITEM, "a.doca").is_none());
        assert_eq!(item_asked(LPARAM(0)), None);
    }
}
