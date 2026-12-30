//! The virtual desktops. Windows has no public call for this, but Explorer keeps their order, names and which one is in
//! view in the registry.
use doca_types::Desktops;
use std::thread::JoinHandle;
use windows::core::{Owned, GUID};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    RRF_ZEROONFAILURE,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows_core::{HSTRING, PCWSTR};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

/// `None` with just one, or when Windows doesn't say.
pub fn read() -> Option<Desktops> {
    read_in(KEY)
}

fn read_in(key: &str) -> Option<Desktops> {
    let (ids, current) = (binary(key, "VirtualDesktopIDs")?, binary(key, "CurrentVirtualDesktop")?);
    let (current, ids) = place(&ids, &current)?;
    Some(Desktops { current, names: ids.iter().map(|id| name(key, id)).collect() })
}

/// The index of the one in view, and all of them.
fn place<'a>(ids: &'a [u8], current: &[u8]) -> Option<(usize, &'a [[u8; 16]])> {
    let ids = ids.as_chunks::<16>().0;
    let i = ids.iter().position(|id| id == current)?;
    (ids.len() > 1).then_some((i, ids))
}

fn binary(key: &str, value: &str) -> Option<Vec<u8>> {
    let mut b = vec![0u8; 16 * 64];
    let mut n = b.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    b.truncate(n as usize);
    (r == ERROR_SUCCESS).then_some(b)
}

fn guid(b: &[u8; 16]) -> GUID {
    let [a0, a1, a2, a3, b0, b1, c0, c1, rest @ ..] = *b;
    GUID::from_values(u32::from_le_bytes([a0, a1, a2, a3]), u16::from_le_bytes([b0, b1]), u16::from_le_bytes([c0, c1]), rest)
}

/// The one the person gave it; empty without one.
fn name(key: &str, id: &[u8; 16]) -> String {
    let key = format!(r"{key}\Desktops\{{{:?}}}", guid(id));
    let mut b = [0u16; 128];
    let mut n = size_of_val(&b) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from("Name"), RRF_RT_REG_SZ | RRF_ZEROONFAILURE, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    if r == ERROR_SUCCESS {
        String::from_utf16_lossy(&b[..end])
    } else {
        String::new()
    }
}

/// While it exists, `notice` is called, from another thread, when something in there changes.
pub struct Watch {
    end: Owned<HANDLE>,
    thread: Option<JoinHandle<()>>,
}

struct OpenKey(HKEY);

impl Drop for OpenKey {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

pub fn watch(notice: impl Fn() + Send + 'static) -> Option<Watch> {
    watch_in(KEY, notice)
}

fn watch_in(path: &'static str, notice: impl Fn() + Send + 'static) -> Option<Watch> {
    unsafe {
        let end = Owned::new(CreateEventW(None, true, false, PCWSTR::null()).ok()?);
        let ends = end.0 as isize;
        let thread = std::thread::Builder::new().name("doca-desktops".into()).spawn(move || {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_NOTIFY, &mut key) != ERROR_SUCCESS {
                return;
            }
            let key = OpenKey(key);
            let Ok(changed) = CreateEventW(None, false, false, PCWSTR::null()) else { return };
            let changed = Owned::new(changed);
            // Each request is worth one notice. The next is made before reading, so nothing falls in between.
            while RegNotifyChangeKeyValue(key.0, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(*changed), true) == ERROR_SUCCESS {
                notice();
                if WaitForMultipleObjects(&[HANDLE(ends as _), *changed], false, INFINITE).0 != WAIT_OBJECT_0.0 + 1 {
                    return;
                }
            }
        });
        Some(Watch { end, thread: thread.ok() })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The thread uses the event until it ends, so it goes first.
        let _ = unsafe { SetEvent(*self.end) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_in_view_among_the_others() {
        let ids: Vec<u8> = [[1u8; 16], [2; 16], [3; 16]].concat();
        assert_eq!(place(&ids, &[2; 16]).map(|(i, v)| (i, v.len())), Some((1, 3)));
        assert!(place(&ids, &[9; 16]).is_none() && place(&ids[..16], &[1; 16]).is_none() && place(&[], &[]).is_none(), "one alone is not shown");
    }

    #[test]
    fn the_key_uses_the_registry_order() {
        let id: [u8; 16] = [0x31, 0xe4, 0xe4, 0x12, 0x79, 0x33, 0x57, 0x4e, 0x97, 0xa5, 0x58, 0x3f, 0xc2, 0xe4, 0x7f, 0x0f];
        assert_eq!(format!("{:?}", guid(&id)), "12E4E431-3379-4E57-97A5-583FC2E47F0F");
    }

    /// With the real registry, in a key of our own: the desktops of the person don't move.
    #[test]
    fn reads_and_watches_what_explorer_would_write() {
        use windows::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, REG_BINARY, REG_SZ, REG_VALUE_TYPE};
        let key: &'static str = format!(r"Software\DocaTeste-{}", std::process::id()).leak();
        let write = |sub: &str, value: &str, kind: REG_VALUE_TYPE, b: &[u8]| {
            let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{key}{sub}")), &HSTRING::from(value), kind.0, Some(b.as_ptr() as _), b.len() as u32) };
            assert_eq!(r, ERROR_SUCCESS);
        };
        struct Clean(&'static str);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.0)) };
            }
        }
        let _clean = Clean(key);
        assert!(read_in(key).is_none(), "before the first change Windows has nothing there");
        write("", "VirtualDesktopIDs", REG_BINARY, &[[1u8; 16], [2; 16]].concat());
        write("", "CurrentVirtualDesktop", REG_BINARY, &[1; 16]);
        let title: Vec<u8> = "Área ção\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        write(&format!(r"\Desktops\{{{:?}}}", guid(&[2; 16])), "Name", REG_SZ, &title);
        let d = read_in(key).unwrap();
        assert_eq!((d.current, d.names), (0, vec![String::new(), "Área ção".into()]));

        let (says, listens) = std::sync::mpsc::channel();
        let w = watch_in(key, move || _ = says.send(())).unwrap();
        let wait = std::time::Duration::from_secs(5);
        listens.recv_timeout(wait).expect("the first one, on starting");
        write("", "CurrentVirtualDesktop", REG_BINARY, &[2; 16]);
        listens.recv_timeout(wait).expect("the change");
        assert_eq!(read_in(key).unwrap().current, 1);
        drop(w);
        while listens.try_recv().is_ok() {}
        assert!(listens.recv().is_err(), "it ended, and let go of the notice");
    }
}
