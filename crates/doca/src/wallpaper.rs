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
        let known = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Option<Walls>>(&b).ok());
        let file = f.with_file_name("antes.jpg");
        return known.unwrap_or_else(|| {
            _ = std::fs::write(&file, "");
            Some(Walls { each: vec![("teste".into(), file)], fit: DWPOS_FILL.0 })
        });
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
            } else if picture.exists() && d.GetWallpaper(&HSTRING::from(monitor.as_str())).map(taken).ok().map(PathBuf::from).as_ref() != Some(picture) {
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

/// The folder of the copies Windows makes for itself, and writes over at the next change.
fn windows_own() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes"))
}

/// A wallpaper that can't change doesn't stop the rest of the theme.
pub fn say(r: Result<()>) {
    if let Err(e) = r {
        eprintln!("doca: {}", e.message());
    }
}

impl Walls {
    /// Whether every picture will still be there to give back. A person may have deleted the file and kept only
    /// Windows' copy.
    pub fn can_return(&self) -> bool {
        let own = windows_own().map(|f| f.to_string_lossy().to_lowercase());
        let lasts = |p: &Path| p.exists() && !own.as_ref().is_some_and(|f| Path::new(&p.to_string_lossy().to_lowercase()).starts_with(f));
        self.each.iter().all(|(_, p)| p.as_os_str().is_empty() || lasts(p))
    }
    /// `to` only where the picture is `ours`: the others were chosen by the person later.
    pub fn swap(&self, ours: impl Fn(&Path) -> bool, to: &Walls) -> Walls {
        let of = |m: &String| to.each.iter().find(|t| t.0 == *m).or(to.each.first()).map(|t| t.1.clone());
        let each = self.each.iter().map(|(m, p)| (m.clone(), of(m).filter(|_| ours(p)).unwrap_or_else(|| p.clone()))).collect();
        Walls { each, fit: if self.each.iter().all(|(_, p)| ours(p)) { to.fit } else { self.fit } }
    }
    /// The same picture on every one of these monitors.
    pub fn all(&self, picture: &Path) -> Walls {
        Walls { each: self.each.iter().map(|(m, _)| (m.clone(), picture.to_path_buf())).collect(), fit: DWPOS_FILL.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_lasts_can_be_given_back() {
        let one = |p: PathBuf| Walls { each: vec![("m".into(), p)], fit: 4 };
        let here = std::env::current_exe().unwrap();
        assert!(one(here.clone()).can_return() && one(PathBuf::new()).can_return());
        assert!(!one(here.with_file_name("apagado.jpg")).can_return());
        let copy = windows_own().unwrap().join("TranscodedWallpaper");
        assert!(!one(copy).can_return());
    }

    #[test]
    fn a_picture_the_person_chose_later_stays() {
        let walls = |a: &str, b: &str, fit| Walls { each: vec![("1".into(), a.into()), ("2".into(), b.into())], fit };
        let ours = |p: &Path| p.starts_with("loja");
        let before = walls("a.jpg", "b.jpg", 3);
        assert_eq!(walls("loja/p.png", "loja/p.png", 4).swap(ours, &before), before);
        assert_eq!(walls("loja/p.png", "nova.jpg", 4).swap(ours, &before), walls("a.jpg", "nova.jpg", 4));
    }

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
