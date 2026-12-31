//! The desktop picture of each monitor, to change it and to give it back.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Walls {
    /// By monitor, with an empty path for none: only the background color.
    #[serde(rename = "monitores")]
    pub each: Vec<(String, PathBuf)>,
    /// Fill, fit, tile: Windows' number.
    #[serde(rename = "ajuste")]
    pub fit: i32,
}

/// A test Doca never touches the real desktop: it has a file that says what would be there, with `null` for what
/// can't be given back.
fn pretend() -> Option<PathBuf> {
    crate::config::apart().map(|f| f.join("parede.json"))
}
fn pretend_set(file: &Path, w: &Walls) -> Result<()> {
    std::fs::write(file, serde_json::to_vec(&Some(w)).unwrap_or_default()).map_err(Error::from)
}

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe {
        // Already on in the interface's thread.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
    }
}

fn taken(s: PWSTR) -> String {
    unsafe {
        let text = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as _));
        text
    }
}

/// `None` when it couldn't be given back later: a slide show, or Windows' own picture of the day.
pub fn read() -> Option<Walls> {
    if let Some(f) = pretend() {
        let known = std::fs::read(f).ok().and_then(|b| serde_json::from_slice::<Option<Walls>>(&b).ok());
        return known.unwrap_or_else(|| Some(Walls { each: vec![("teste".into(), "antes.jpg".into())], fit: DWPOS_FILL.0 }));
    }
    let (mut kind, mut n) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers");
    let known = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("BackgroundType"), RRF_RT_REG_DWORD, None, Some(&mut kind as *mut u32 as _), Some(&mut n)) }.is_ok();
    // 0 is a picture and 1 a color.
    if known && kind > 1 {
        return None;
    }
    let read = || -> Result<Walls> {
        unsafe {
            let d = desktop()?;
            let mut each = vec![];
            for i in 0..d.GetMonitorDevicePathCount()? {
                let monitor = d.GetMonitorDevicePathAt(i)?;
                // One remembered but not plugged in has no place on the screen.
                let there = d.GetMonitorRECT(PCWSTR(monitor.0)).is_ok();
                let picture = d.GetWallpaper(PCWSTR(monitor.0)).map(taken);
                let monitor = taken(monitor);
                if there {
                    each.push((monitor, PathBuf::from(picture?)));
                }
            }
            Ok(Walls { each, fit: d.GetPosition()?.0 })
        }
    };
    read().inspect_err(|e| eprintln!("doca: {}", e.message())).ok().filter(|w| !w.each.is_empty())
}

/// A monitor that is gone, or a picture that no longer exists, doesn't stop the others.
pub fn set(w: &Walls) -> Result<()> {
    if let Some(f) = pretend() {
        return pretend_set(&f, w);
    }
    unsafe {
        let d = desktop()?;
        let mut worst = Ok(());
        for (monitor, picture) in &w.each {
            if picture.as_os_str().is_empty() {
                worst = worst.and(d.Enable(false));
            } else if picture.exists() {
                worst = worst.and(d.SetWallpaper(&HSTRING::from(monitor.as_str()), &HSTRING::from(picture.as_path())));
            }
        }
        d.SetPosition(DESKTOP_WALLPAPER_POSITION(w.fit))?;
        worst
    }
}

/// On every monitor, when what is there now can't be read.
pub fn everywhere(picture: &Path) -> Result<()> {
    if let Some(f) = pretend() {
        return pretend_set(&f, &Walls { each: vec![("teste".into(), picture.into())], fit: DWPOS_FILL.0 });
    }
    unsafe {
        let d = desktop()?;
        d.SetWallpaper(PCWSTR::null(), &HSTRING::from(picture))?;
        d.SetPosition(DWPOS_FILL)
    }
}

impl Walls {
    /// The same picture on every one of these monitors.
    pub fn all(&self, picture: &Path) -> Walls {
        Walls { each: self.each.iter().map(|(m, _)| (m.clone(), picture.to_path_buf())).collect(), fit: DWPOS_FILL.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test -p doca -- --ignored wallpaper`: changes the real one for a moment, and gives it back.
    #[test]
    #[ignore]
    fn the_real_one_goes_and_comes_back() {
        let before = read().expect("a picture or a color");
        let file = std::env::temp_dir().join(format!("doca-papel-{}.png", std::process::id()));
        // 1x1, opaque red.
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDAT\x08\xd7c\xf8\xcf\xc0\0\0\x03\x01\x01\0\x18\xdd\x8d\xb0\0\0\0\0IEND\xaeB`\x82")
            .unwrap();
        let ours = before.all(&file);
        let changed = set(&ours).map(|_| read());
        let back = set(&before);
        let after = read();
        let _ = std::fs::remove_file(&file);
        assert_eq!(changed.unwrap(), Some(ours));
        back.unwrap();
        assert_eq!(after, Some(before));
    }
}
