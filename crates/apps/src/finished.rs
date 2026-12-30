//! Says when a browser finishes a download. While it runs, the file has another ending; the name it gets at the end is
//! the notice.
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_core::{Owned, HSTRING};

/// Chrome, Edge, Brave and Vivaldi; Firefox; Opera; Safari.
const UNFINISHED: [&str; 5] = ["crdownload", "part", "partial", "opdownload", "download"];

/// While it exists, `notice` is called, from another thread, with each file that finished downloading.
pub struct Downloads {
    end: Owned<HANDLE>,
    thread: Option<JoinHandle<()>>,
}

/// `None` when the folder can't be watched.
pub fn watch_downloads(folder: PathBuf, notice: impl Fn(PathBuf) + Send + 'static) -> Option<Downloads> {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let h = CreateFileW(&HSTRING::from(folder.as_path()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None).ok()?;
        let h = Owned::new(h);
        let end = Owned::new(CreateEventW(None, true, false, None).ok()?);
        // An `Owned` doesn't change threads; the number does, and whoever gets it closes it.
        let (number, ends) = (h.0 as isize, end.0 as isize);
        let thread = std::thread::Builder::new().name("doca-downloads".into()).spawn(move || {
            let folder_handle = Owned::new(HANDLE(number as _));
            let mut before = None;
            each_change(*folder_handle, HANDLE(ends as _), |changes| {
                for name in finished(changes, &mut before) {
                    let file = folder.join(name);
                    if file.is_file() {
                        notice(file);
                    }
                }
            });
        });
        let thread = thread.ok()?;
        std::mem::forget(h);
        Some(Downloads { end, thread: Some(thread) })
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(*self.end) };
        if let Some(t) = self.thread.take().filter(|t| t.thread().id() != std::thread::current().id()) {
            let _ = t.join();
        }
    }
}

fn each_change(folder: HANDLE, end: HANDLE, mut f: impl FnMut(&[(u32, String)])) {
    unsafe {
        let Ok(came) = CreateEventW(None, true, false, None) else { return };
        let came = Owned::new(came);
        // DWORDs, for the alignment the call asks for.
        let mut b = vec![0u32; 4096];
        loop {
            let _ = ResetEvent(*came);
            let mut o = OVERLAPPED { hEvent: *came, ..Default::default() };
            if ReadDirectoryChangesW(folder, b.as_mut_ptr() as _, (b.len() * 4) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, None, Some(&mut o), None).is_err() {
                return;
            }
            let ends = WaitForMultipleObjects(&[end, *came], false, INFINITE).0 != WAIT_OBJECT_0.0 + 1;
            if ends {
                let _ = CancelIoEx(folder, Some(&o));
            }
            // Also after canceling: until it answers, Windows may still write in `b` and `o`.
            let mut n = 0;
            let r = GetOverlappedResult(folder, &o, &mut n, true);
            if ends || r.is_err() {
                return;
            }
            // Zero when more changed than what fits; the next ones come.
            f(&changes(std::slice::from_raw_parts(b.as_ptr() as *const u8, n as usize)));
        }
    }
}

/// The list of FILE_NOTIFY_INFORMATION: where the next one is, the action, the size of the name and the name.
fn changes(mut b: &[u8]) -> Vec<(u32, String)> {
    let word = |b: &[u8], i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let mut v = vec![];
    while let (Some(next), Some(action), Some(size)) = (word(b, 0), word(b, 4), word(b, 8)) {
        let Some(name) = b.get(12..12 + size as usize) else { break };
        v.push((action, String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())));
        match b.get(next as usize..) {
            Some(rest) if next > 0 => b = rest,
            _ => break,
        }
    }
    v
}

/// `before` holds the old name of a rename whose new name comes in the next batch.
fn finished(changes: &[(u32, String)], before: &mut Option<String>) -> Vec<String> {
    let unfinished = |n: &str| Path::new(n).extension().is_some_and(|e| UNFINISHED.iter().any(|u| e.eq_ignore_ascii_case(u)));
    let mut v = vec![];
    for (action, name) in changes {
        if *action == FILE_ACTION_RENAMED_OLD_NAME.0 {
            *before = Some(name.clone());
        } else if *action == FILE_ACTION_RENAMED_NEW_NAME.0 && before.take().is_some_and(|b| unfinished(&b)) && !unfinished(name) {
            v.push(name.clone());
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_browser_rename_counts() {
        let (old, new) = (FILE_ACTION_RENAMED_OLD_NAME.0, FILE_ACTION_RENAMED_NEW_NAME.0);
        let s = |a: u32, n: &str| (a, n.to_string());
        let mut b = None;
        assert_eq!(finished(&[s(1, "x.tmp"), s(old, "x.tmp"), s(new, "Não confirmado 1.crdownload")], &mut b), [""; 0]);
        assert_eq!(finished(&[s(old, "Não confirmado 1.crdownload"), s(new, "foto.png")], &mut b), ["foto.png"]);
        assert_eq!(finished(&[s(old, "a.zip.PART")], &mut b), [""; 0]);
        assert_eq!(finished(&[s(new, "a.zip")], &mut b), ["a.zip"], "the pair in two batches");
        assert_eq!(finished(&[s(old, "nota.txt"), s(new, "nota 2.txt"), s(new, "solto.txt")], &mut b), [""; 0]);
    }

    #[test]
    fn a_real_folder() {
        let folder = std::env::temp_dir().join(format!("doca-downloads-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (says, listens) = std::sync::mpsc::channel();
        let w = watch_downloads(folder.clone(), move |f| says.send(f).unwrap()).unwrap();
        // The first request is made in the other thread.
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(folder.join("b.crdownload"), "x").unwrap();
        std::fs::rename(folder.join("b.crdownload"), folder.join("ção.pdf")).unwrap();
        assert_eq!(listens.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), folder.join("ção.pdf"));
        drop(w);
        assert!(listens.recv().is_err(), "it ended, and let go of the notice");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
