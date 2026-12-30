//! With Doca in place of the taskbar, Windows' Start and search stay open unused. Ending them doesn't help, because
//! they come back in seconds; Windows does let you take out of physical memory what they don't use.
use std::collections::HashSet;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA};

const PARTS_LIST: [&str; 5] = ["SearchHost.exe", "StartMenuExperienceHost.exe", "WidgetService.exe", "WidgetBoard.exe", "Widgets.exe"];
/// The browser that search opens for web results.
const BROWSER: &str = "msedgewebview2.exe";

/// While it exists, repeats from time to time.
pub struct Relief(#[allow(dead_code)] Sender<()>);

pub fn begin() -> Relief {
    let (lives, end) = channel::<()>();
    std::thread::spawn(move || {
        // The first wait lets Windows finish reacting to the taskbar that vanished.
        let mut delay = Duration::from_secs(20);
        while end.recv_timeout(delay) == Err(RecvTimeoutError::Timeout) {
            unused(&processes()).into_iter().for_each(relieve);
            delay = Duration::from_secs(10 * 60);
        }
    });
    Relief(lives)
}

pub struct ProcessOf {
    pub id: u32,
    pub parent: u32,
    pub name: String,
}

/// The pieces and the browser that descends from them; other programs' browsers are left alone.
fn unused(everything: &[ProcessOf]) -> Vec<u32> {
    let mut ids: HashSet<u32> = everything.iter().filter(|p| PARTS_LIST.iter().any(|n| n.eq_ignore_ascii_case(&p.name))).map(|p| p.id).collect();
    loop {
        let children: Vec<u32> = everything.iter().filter(|p| ids.contains(&p.parent) && !ids.contains(&p.id) && p.name.eq_ignore_ascii_case(BROWSER)).map(|p| p.id).collect();
        if children.is_empty() {
            return ids.into_iter().collect();
        }
        ids.extend(children);
    }
}

pub fn processes() -> Vec<ProcessOf> {
    let mut v = vec![];
    unsafe {
        let Ok(photo) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut has = Process32FirstW(photo, &mut p).is_ok();
        while has {
            let end = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            v.push(ProcessOf { id: p.th32ProcessID, parent: p.th32ParentProcessID, name: String::from_utf16_lossy(&p.szExeFile[..end]) });
            has = Process32NextW(photo, &mut p).is_ok();
        }
        _ = CloseHandle(photo);
    }
    v
}

fn relieve(id: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, id) {
            _ = EmptyWorkingSet(h);
            _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_parts_and_their_browser() {
        let p = |id, parent, name: &str| ProcessOf { id, parent, name: name.into() };
        let everything = [p(1, 0, "explorer.exe"), p(5, 4, BROWSER), p(2, 1, "searchhost.exe"), p(4, 2, BROWSER), p(6, 1, "outro.exe"), p(7, 6, BROWSER), p(8, 2, "outro.exe")];
        let mut ids = unused(&everything);
        ids.sort();
        assert_eq!(ids, [2, 4, 5]);
    }
}
