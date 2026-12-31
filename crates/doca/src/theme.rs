//! A store theme on and off. What there was before goes to the disk first: a Doca that closes in the middle of a trial
//! gives it back the next time it opens.
use crate::wallpaper::{self, Walls};
use doca_store::{image, Package};
use doca_types::*;
use serde::{Deserialize, Serialize};
use smooth_compose::Face;
use smooth_shapes::color::{rgb, Look};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Before {
    #[serde(rename = "aparencia")]
    pub appearance: Appearance,
    #[serde(rename = "tema")]
    pub theme: Option<String>,
    /// `None`: it can't be given back, so the themes don't touch it.
    #[serde(rename = "papeis")]
    pub walls: Option<Walls>,
}

/// The two notes and the pictures, in the store's folder.
pub struct Notes(pub PathBuf);

impl Notes {
    fn trial(&self) -> PathBuf {
        self.0.join("trial.json")
    }
    fn first(&self) -> PathBuf {
        self.0.join("before.json")
    }
    fn read(file: &Path) -> Option<Before> {
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    }
    /// Before anything changes. Trying another theme without going back keeps what was there before the first.
    pub fn begin(&self, now: impl FnOnce() -> Before) -> std::io::Result<Before> {
        if let Some(b) = self.trying() {
            return Ok(b);
        }
        let now = now();
        fs::create_dir_all(&self.0)?;
        let fresh = self.trial().with_extension("novo");
        fs::write(&fresh, serde_json::to_vec(&now)?)?;
        fs::rename(fresh, self.trial())?;
        Ok(now)
    }
    /// What to give back if the trial ends here.
    pub fn trying(&self) -> Option<Before> {
        Notes::read(&self.trial())
    }
    /// The trial became the person's choice. What there was before the first theme is what removing gives back.
    pub fn keep(&self) {
        // A picture of ours was never the person's, even when nobody remembers which theme it came from.
        let theirs = |b: &Before| b.theme.is_none() && !b.walls.as_ref().is_some_and(|w| self.has_ours(w));
        let r = match self.trying() {
            Some(b) if theirs(&b) || !self.first().exists() => fs::rename(self.trial(), self.first()),
            Some(_) => fs::remove_file(self.trial()),
            None => Ok(()),
        };
        if let Err(e) = r {
            eprintln!("doca: {e}");
        }
    }
    /// The wallpaper, only where the one there now came from a theme.
    pub fn give_back(&self, b: &Before) {
        let Some(now) = wallpaper::read().filter(|w| self.has_ours(w)) else { return };
        if let Some(w) = b.walls.as_ref().map(|w| now.swap(|p| self.is_ours(p), w)) {
            wallpaper::say(wallpaper::set(&w));
            // What is there now, and not what was asked for: it may have failed.
            self.sweep(wallpaper::read().as_ref());
        }
    }
    /// Only after everything was given back.
    pub fn undone(&self) {
        let _ = fs::remove_file(self.trial());
    }
    pub fn before_themes(&self) -> Option<Before> {
        Notes::read(&self.first())
    }
    pub fn forget(&self) {
        let _ = fs::remove_file(self.first());
    }

    /// Windows reads the wallpaper from a file.
    pub fn picture(&self, p: &Package) -> Option<PathBuf> {
        let Content::Theme(t) = &p.content else { return None };
        let name = t.wallpaper.as_ref()?;
        let kind = if name.ends_with(".png") { "png" } else { "jpg" };
        let bytes = p.images.get(name)?;
        // By what is in it: a changed picture, even with the same version, never lands on the one in use.
        let digest = doca_update::in_hex(&doca_update::signature::digest(&bytes[..]).ok()?);
        let file = self.0.join(format!("wallpaper-{}-{}.{kind}", p.info.id, &digest[..16]));
        fs::create_dir_all(&self.0).and_then(|_| fs::write(&file, bytes)).ok()?;
        Some(file)
    }
    pub fn is_ours(&self, picture: &Path) -> bool {
        picture.starts_with(&self.0)
    }
    pub fn has_ours(&self, w: &Walls) -> bool {
        w.each.iter().any(|(_, p)| self.is_ours(p))
    }
    /// Deletes the pictures of themes no longer on the screen. Without knowing what is there, none.
    pub fn sweep(&self, used: Option<&Walls>) {
        let Some(used) = used else { return };
        for f in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let file = f.path();
            let ours = f.file_name().to_string_lossy().starts_with("wallpaper-");
            if ours && !used.each.iter().any(|(_, p)| *p == file) {
                let _ = fs::remove_file(file);
            }
        }
    }
}

/// The options with the theme on. Only the look changes.
pub fn appearance(t: &ThemeSpec) -> Appearance {
    Appearance { theme: t.theme, pane: t.pane, color: ColorChoice::Absent, corners: t.corners, zoom: t.zoom, magnifier: t.magnifier }
}

pub fn look(t: &ThemeSpec) -> Option<Look> {
    let color = |s: &String| hex_color(s).map(rgb);
    let tint = t.tint.first().and_then(color).map(|a| (a, t.tint.get(1).and_then(color).unwrap_or(a)));
    // 60 is the most an item can ask for, and already covers almost everything.
    Some(Look { accent: color(&t.accent)?, tint, strength: f32::from(t.tint_strength) / 60.0 * 0.9 })
}

pub fn face(f: ThemeFont) -> Face {
    match f {
        ThemeFont::Standard => Face::SYSTEM,
        ThemeFont::Mono => Face::MONO,
        ThemeFont::Serif => Face::SERIF,
        ThemeFont::Technical => Face::TECHNICAL,
        ThemeFont::Terminal => Face::TERMINAL,
    }
}

/// The icons the theme in use changes, by program name or Store id, always in lower case.
#[derive(Clone, Default)]
pub struct Icons(Arc<Mutex<BTreeMap<String, Arc<[u8]>>>>);

impl Icons {
    pub fn wear(&self, p: Option<&Package>) {
        let icons = match p.map(|p| (&p.content, &p.images)) {
            Some((Content::Theme(t), images)) => {
                // Many programs may share a picture.
                let images: BTreeMap<_, Arc<[u8]>> = images.iter().map(|(n, b)| (n, b.as_slice().into())).collect();
                t.icons.iter().filter_map(|(k, n)| Some((k.clone(), images.get(n)?.clone()))).collect()
            }
            _ => BTreeMap::new(),
        };
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = icons;
    }
    /// As it is now, apart from what changes later.
    pub fn clone_now(&self) -> Icons {
        Icons(Arc::new(Mutex::new(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())))
    }
    pub fn has(&self, app: &App) -> bool {
        self.bytes(app).is_some()
    }
    fn bytes(&self, app: &App) -> Option<Arc<[u8]>> {
        let exe = app.exe.as_ref().and_then(|e| e.file_name()).map(|n| n.to_string_lossy().to_lowercase());
        let icons = self.0.lock().unwrap_or_else(|e| e.into_inner());
        icons.get(&app.id.to_lowercase()).or_else(|| icons.get(&exe?)).cloned()
    }
    /// Never goes to the cache: it is as quick as reading from it, and there would be nothing to undo.
    pub fn of(&self, app: &App, side: u32) -> Option<Image> {
        image::decode(&self.bytes(app)?, image::ICON, Some((side, side))).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDAT\x08\xd7c\xf8\xcf\xc0\0\0\x03\x01\x01\0\x18\xdd\x8d\xb0\0\0\0\0IEND\xaeB`\x82";

    fn theme(id: &str) -> Package {
        let spec = ThemeSpec {
            theme: Theme::IsDark,
            pane: Pane::Frosted,
            corners: Corners::Square,
            zoom: Zoom::Wave,
            magnifier: 60,
            accent: "#dc1f3a".into(),
            tint: vec!["#0c0c0c".into()],
            tint_strength: 60,
            font: ThemeFont::Mono,
            texture: Texture::Dots,
            wallpaper: Some("wallpaper.png".into()),
            icons: [("explorer.exe".into(), "folder.png".into())].into(),
        };
        Package {
            info: ItemInfo { id: id.into(), version: 1, name: id.into(), author: "Doca".into(), description: "Teste".into(), license: License::Cc0, minimum: "0.15.0".into() },
            content: Content::Theme(Box::new(spec)),
            images: ["wallpaper.png", "folder.png"].map(|n| (n.to_string(), PNG.to_vec())).into(),
        }
    }
    fn notes(name: &str) -> Notes {
        let n = Notes(std::env::temp_dir().join(format!("doca-tema-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&n.0);
        n
    }
    fn at(theme: Option<&str>, picture: &str) -> Before {
        Before { appearance: Appearance::default(), theme: theme.map(Into::into), walls: Some(Walls { each: vec![("m".into(), picture.into())], fit: 4 }) }
    }

    #[test]
    fn interrupted_trial_is_undone_on_start() {
        let n = notes("meio");
        assert_eq!(n.trying(), None);
        n.begin(|| at(None, "a.jpg")).unwrap();
        // Another theme tried right after: what comes back is still from before the first.
        assert_eq!(n.begin(|| at(None, "wallpaper-x-1.png")).unwrap(), at(None, "a.jpg"));
        assert_eq!(Notes(n.0.clone()).trying(), Some(at(None, "a.jpg")));
        n.undone();
        assert_eq!((n.trying(), n.before_themes()), (None, None));
        fs::remove_dir_all(&n.0).unwrap();
    }

    #[test]
    fn keep_then_remove_returns_the_first_wallpaper() {
        let n = notes("troca");
        n.begin(|| at(None, "a.jpg")).unwrap();
        n.keep();
        n.begin(|| at(Some("um"), "wallpaper-um-1.png")).unwrap();
        n.keep();
        assert_eq!((n.trying(), n.before_themes()), (None, Some(at(None, "a.jpg"))));
        n.forget();
        assert_eq!(n.before_themes(), None);
        fs::remove_dir_all(&n.0).unwrap();
    }

    /// An older Doca, or options brought from a file, forget which theme is on.
    #[test]
    fn a_picture_of_ours_never_becomes_the_one_from_before() {
        let n = notes("nossa");
        n.begin(|| at(None, "a.jpg")).unwrap();
        n.keep();
        let ours = n.0.join("wallpaper-um-1.png").to_string_lossy().into_owned();
        n.begin(|| at(None, &ours)).unwrap();
        n.keep();
        assert_eq!(n.before_themes(), Some(at(None, "a.jpg")));
        fs::remove_dir_all(&n.0).unwrap();
    }

    #[test]
    fn undone_trial_leaves_no_file() {
        let n = notes("limpa");
        n.begin(|| at(None, "a.jpg")).unwrap();
        let file = n.picture(&theme("um")).unwrap();
        assert!(file.exists() && n.is_ours(&file) && !n.is_ours(Path::new("a.jpg")));
        n.sweep(Some(&Walls { each: vec![("m".into(), file.clone())], fit: 0 }));
        assert!(file.exists());
        n.sweep(None);
        assert!(file.exists());
        // The same version with another picture doesn't touch the one on the screen.
        let mut edited = theme("um");
        edited.images.insert("wallpaper.png".into(), b"another".to_vec());
        assert!(n.picture(&edited).unwrap() != file && fs::read(&file).unwrap() == PNG);
        n.sweep(Some(&Walls { each: vec![("m".into(), "a.jpg".into())], fit: 0 }));
        n.undone();
        assert_eq!(fs::read_dir(&n.0).unwrap().count(), 0);
        fs::remove_dir_all(&n.0).unwrap();
    }

    #[test]
    fn theme_icon_wins_only_for_its_app() {
        unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let app = |id: &str, exe: &str| App { id: id.into(), name: "a".into(), exe: Some(exe.into()) };
        let icons = Icons::default();
        assert_eq!(icons.of(&app("x", r"C:\Windows\Explorer.EXE"), 4), None);
        icons.wear(Some(&theme("um")));
        let i = icons.of(&app("x", r"C:\Windows\Explorer.EXE"), 4).unwrap();
        assert_eq!((i.width, i.height, &i.bgra[..4]), (4, 4, &[0, 0, 255, 255][..]));
        assert_eq!(icons.of(&app("x", r"C:\outro.exe"), 4), None);
        // One picture for many programs is in the memory once.
        let mut many = theme("um");
        let Content::Theme(t) = &mut many.content else { panic!() };
        t.icons = ["a.exe", "b.exe"].map(|k| (k.into(), "folder.png".into())).into();
        icons.wear(Some(&many));
        assert!(Arc::ptr_eq(&icons.bytes(&app("x", "a.exe")).unwrap(), &icons.bytes(&app("x", "b.exe")).unwrap()));
        icons.wear(None);
        assert_eq!(icons.of(&app("x", r"C:\Windows\explorer.exe"), 4), None);
    }

    #[test]
    fn the_theme_becomes_options_and_look() {
        let Content::Theme(t) = theme("um").content else { panic!() };
        assert_eq!((appearance(&t).corners, appearance(&t).pane), (Corners::Square, Pane::Frosted));
        let l = look(&t).unwrap();
        assert_eq!((l.accent.hex(), l.tint.map(|t| t.1.hex())), ("#dc1f3a".into(), Some("#0c0c0c".into())));
        assert!((l.strength - 0.9).abs() < 1e-5);
    }
}
