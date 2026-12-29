//! Who has the microphone or camera open, from the record Windows shows under Privacy.
use doca_types::{Mic, Who};
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCapture, DEVICE_STATE_ACTIVE};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_core::{w, Result, HSTRING, PCWSTR, PWSTR};

const ROOT: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore");
/// Where programs that didn't come from the Store are, with `#` in place of each `\` in the path.
const OUTSIDER: &str = "NonPackaged";

/// Only rereads the registry after it changes.
pub struct Usage {
    root: HKEY,
    changed: HANDLE,
    mic: Vec<Who>,
    camera: Vec<Who>,
}

impl Usage {
    pub fn fresh() -> Option<Usage> {
        unsafe {
            let mut root = HKEY::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, ROOT, None, KEY_READ, &mut root).ok().ok()?;
            let Ok(changed) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(root);
                return None;
            };
            let mut u = Usage { root, changed, mic: vec![], camera: vec![] };
            u.read_again();
            Some(u)
        }
    }

    pub fn read(&mut self) -> (Option<Mic>, Vec<Who>) {
        if unsafe { WaitForSingleObject(self.changed, 0) } == WAIT_OBJECT_0 {
            self.read_again();
        }
        // Whatever crashes without closing the microphone stays marked as still using it.
        let running = if self.mic.is_empty() && self.camera.is_empty() { vec![] } else { running() };
        let alive = |v: &[Who]| v.iter().filter(|q| lives(&q.id, &running)).cloned().collect::<Vec<_>>();
        let who = alive(&self.mic);
        let mic = (!who.is_empty()).then(|| Mic { who, muted: all_muted().unwrap_or(false) });
        (mic, alive(&self.camera))
    }

    fn read_again(&mut self) {
        unsafe {
            // Before reading, so we don't miss what changes in the middle.
            let _ = RegNotifyChangeKeyValue(self.root, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_THREAD_AGNOSTIC, Some(self.changed), true);
            self.mic = open_items(self.root, "microphone");
            self.camera = open_items(self.root, "webcam");
        }
    }
}

impl Drop for Usage {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.root);
            let _ = CloseHandle(self.changed);
        }
    }
}

unsafe fn open_items(root: HKEY, resource: &str) -> Vec<Who> {
    let mut v = vec![];
    for inside in [resource.to_string(), format!(r"{resource}\{OUTSIDER}")] {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(&inside), None, KEY_READ, &mut h).is_err() {
            continue;
        }
        for i in 0.. {
            let mut b = [0u16; 512];
            let mut n = b.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let name = HSTRING::from_wide(&b[..n as usize]);
            let time = |which| {
                let (mut t, mut n) = (0u64, 8u32);
                RegGetValueW(h, &name, which, RRF_RT_REG_QWORD, None, Some(&raw mut t as _), Some(&mut n)).is_ok().then_some(t)
            };
            if time(w!("LastUsedTimeStart")).is_some_and(|t| t > 0) && time(w!("LastUsedTimeStop")) == Some(0) {
                v.push(who(&name.to_string_lossy()));
            }
        }
        let _ = RegCloseKey(h);
    }
    v
}

/// The executable path or, for Store apps, the package family.
fn who(key_id: &str) -> Who {
    if !key_id.contains('#') {
        return Who { id: key_id.into(), name: key_id.split(['_', '.']).filter(|p| !p.is_empty()).nth(1).unwrap_or(key_id).into() };
    }
    let id = key_id.replace('#', r"\");
    let name = Path::new(&id).file_stem().map_or_else(|| id.clone(), |n| n.to_string_lossy().into_owned());
    Who { id, name }
}

/// shortcut: for a Store package we only have the family, and it counts as alive.
fn lives(id: &str, running: &[String]) -> bool {
    let Some((_, exe)) = id.rsplit_once('\\') else { return true };
    running.iter().any(|r| r.eq_ignore_ascii_case(exe))
}

fn running() -> Vec<String> {
    let mut v = vec![];
    unsafe {
        let Ok(photo) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut has = Process32FirstW(photo, &mut p).is_ok();
        while has {
            v.push(String::from_utf16_lossy(p.szExeFile.split(|c| *c == 0).next().unwrap_or_default()));
            has = Process32NextW(photo, &mut p).is_ok();
        }
        let _ = CloseHandle(photo);
    }
    v
}

fn all_muted() -> Result<bool> {
    unsafe {
        let everything = super::enumerator()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let n = everything.GetCount()?;
        for i in 0..n {
            if !everything.Item(i)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?.GetMute()?.as_bool() {
                return Ok(false);
            }
        }
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_key_it_is() {
        let q = who("C:#Programas#Zoom#Zoom.exe");
        assert_eq!((q.id.as_str(), q.name.as_str()), (r"C:\Programas\Zoom\Zoom.exe", "Zoom"));
        assert_eq!(who("Microsoft.GamingApp_8wekyb3d8bbwe").name, "GamingApp");
    }

    #[test]
    fn who_crashed_does_not_count() {
        let running = ["zoom.exe".to_string()];
        assert!(lives(r"C:\Zoom.exe", &running) && lives("Loja.App_123", &running));
        assert!(!lives(r"C:\Outro.exe", &running));
    }
}
