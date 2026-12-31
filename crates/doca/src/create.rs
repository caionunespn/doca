//! What the person makes: a theme out of the look of now, and a widget written by hand.
use doca_store::{Package, Refused};
use doca_types::*;
use smooth_shapes::color::Color;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// The first draft, to change.
pub const DRAFT: &str = include_str!("draft.json");
/// Between one look at the draft and the next.
const LOOKS: Duration = Duration::from_millis(400);

/// The look of now as an item. `worn` is the theme behind it, if any: its colors and font go along, its pictures don't,
/// because they are somebody else's. Neither does the person's wallpaper.
pub fn theme_from(a: &Appearance, worn: Option<&ThemeSpec>, accent: Color, id: String, name: &str, author: &str) -> Package {
    let hex = |c: Color| {
        let [r, g, b] = [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let spec = ThemeSpec {
        theme: a.theme,
        pane: a.pane,
        corners: a.corners,
        zoom: a.zoom,
        magnifier: a.magnifier,
        accent: worn.filter(|_| a.color == ColorChoice::Absent).map_or_else(|| hex(accent), |w| w.accent.clone()),
        tint: worn.map(|w| w.tint.clone()).unwrap_or_default(),
        tint_strength: worn.map_or(0, |w| w.tint_strength),
        font: worn.map(|w| w.font).unwrap_or_default(),
        texture: worn.map(|w| w.texture).unwrap_or_default(),
        wallpaper: None,
        icons: Default::default(),
    };
    let info = ItemInfo { id, version: 1, name: name.into(), author: author.into(), description: name.into(), license: License::Cc0, minimum: "0.15.0".into() };
    Package { info, content: Content::Theme(Box::new(spec)), images: Default::default() }
}

/// "Meu tema 2!" becomes "meu-tema-2", with a number after it when there is another one.
pub fn id_from(name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let plain = doca_search::simplify(name);
    let mut id: String = plain.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    while id.contains("--") {
        id = id.replace("--", "-");
    }
    let mut id: String = id.trim_matches('-').chars().take(32).collect();
    if !doca_store::good_id(&id) {
        id = format!("theme-{id}").trim_end_matches('-').into();
    }
    std::iter::once(id.clone()).chain((2..).map(|n| format!("{id}-{n}"))).find(|i| !taken(i)).unwrap_or(id)
}

/// A draft is only the header, so it can be written by hand.
pub fn read_draft(text: &[u8]) -> Result<Package, Refused> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let whole = [format!("DOCA1 {}\n", text.len()).as_bytes(), text].concat();
    Package::read(&whole).and_then(|p| if matches!(p.content, Content::Widget(_)) { Ok(p) } else { Err(Refused::NotOne) })
}

/// Says what is in the file now and each time it is saved, until what is returned goes away.
pub fn watch(file: PathBuf, put: impl Fn(Result<Package, Refused>) + Send + 'static) -> Arc<()> {
    let lives = Arc::new(());
    let still: Weak<()> = Arc::downgrade(&lives);
    std::thread::spawn(move || {
        let mut last = None;
        while still.strong_count() > 0 {
            let now = std::fs::read(&file).ok().filter(|b| b.len() <= 1 << 20);
            // An editor may leave it empty for a moment.
            if let Some(b) = now.filter(|b| !b.is_empty() && last.as_ref() != Some(b)) {
                put(read_draft(&b));
                last = Some(b);
            }
            std::thread::sleep(LOOKS);
        }
    });
    lives
}

/// `Documents\Doca`, where what the person makes goes.
pub fn folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    if let Some(f) = crate::config::apart() {
        return Some(f.join("Documents"));
    }
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(|s| Path::new(&s).join("Doca"));
        CoTaskMemFree(Some(p.0 as _));
        path
    }
}

/// A new file there, never over another.
pub fn new_draft(folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let names = std::iter::once("my-widget".to_string()).chain((2..).map(|n| format!("my-widget-{n}")));
    for name in names {
        let file = folder.join(format!("{name}.json"));
        match std::fs::File::create_new(&file) {
            Ok(mut f) => return std::io::Write::write_all(&mut f, DRAFT.replacen("my-widget", &name, 1).as_bytes()).map(|_| file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::color::rgb;
    use std::sync::mpsc::channel;

    const LOOK: Appearance = Appearance { theme: Theme::Light, pane: Pane::Frosted, color: ColorChoice::Absent, corners: Corners::Rounded, zoom: Zoom::Icon, magnifier: 40 };

    #[test]
    fn saved_look_comes_back_the_same() {
        let p = theme_from(&LOOK, None, rgb(0x2f7bff), "meu".into(), "Meu", "Ana");
        let back = Package::read(&p.write().unwrap()).unwrap();
        assert_eq!(back, p);
        let Content::Theme(s) = &back.content else { panic!() };
        assert_eq!((crate::theme::appearance(s), s.accent.as_str()), (LOOK, "#2f7bff"));
        // Over a theme, its colors go along, and a color chosen by the person wins.
        let mut worn = (**s).clone();
        (worn.accent, worn.tint, worn.tint_strength) = ("#dc1f3a".into(), vec!["#0c0c0c".into()], 60);
        let of = |a: &Appearance| match theme_from(a, Some(&worn), rgb(0x00ff00), "x-1".into(), "X", "Ana").content {
            Content::Theme(t) => (t.accent, t.tint_strength),
            _ => panic!(),
        };
        assert_eq!(of(&LOOK), ("#dc1f3a".into(), 60));
        assert_eq!(of(&Appearance { color: ColorChoice::Green, ..LOOK }), ("#00ff00".into(), 60));
    }

    #[test]
    fn saved_theme_has_nothing_personal() {
        let base = theme_from(&LOOK, None, rgb(0x2f7bff), "meu".into(), "Meu", "Ana");
        let Content::Theme(s) = &base.content else { panic!() };
        let mut worn = (**s).clone();
        worn.wallpaper = Some("wallpaper.png".into());
        worn.icons.insert("explorer.exe".into(), "folder.png".into());
        let bytes = theme_from(&LOOK, Some(&worn), rgb(0x2f7bff), "meu".into(), "Meu", "Ana").write().unwrap();
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        for personal in [std::env::var("USERNAME").unwrap_or("?".into()).to_lowercase(), "\\\\".into(), ":/".into(), "wallpaper.png".into(), "explorer".into()] {
            assert!(!text.contains(&personal), "{personal}");
        }
    }

    #[test]
    fn names_become_good_ids() {
        let free = |_: &str| false;
        for (name, id) in [("Meu tema 2!", "meu-tema-2"), ("Maré", "mare"), ("X", "theme-x"), ("夜", "theme"), ("con", "theme-con")] {
            assert_eq!(id_from(name, &free), id);
            assert!(doca_store::good_id(id));
        }
        assert_eq!(id_from("Maré", &|i| ["mare", "mare-2"].contains(&i)), "mare-3");
        assert!(doca_store::good_id(&id_from(&"a b".repeat(30), &|i| !i.ends_with("-12"))));
    }

    #[test]
    fn broken_draft_keeps_the_last_good() {
        assert!(read_draft(DRAFT.as_bytes()).is_ok());
        let folder = std::env::temp_dir().join(format!("doca-draft-{}", std::process::id()));
        let file = new_draft(&folder).unwrap();
        let another = new_draft(&folder).unwrap();
        assert!(another != file && read_draft(&std::fs::read(&another).unwrap()).unwrap().info.id == "my-widget-2");
        let (sender, receives) = channel();
        let lives = watch(file.clone(), move |r| _ = sender.send(r));
        let next = || receives.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(next().is_ok());
        std::fs::write(&file, DRAFT.replace("\"bar\"", "\"baar\"")).unwrap();
        // It says what and where; who shows it only changes with a good one.
        let Err(Refused::Header(why)) = next() else { panic!() };
        assert!(why.contains("baar") && why.contains("line"), "{why}");
        std::fs::write(&file, DRAFT.replace("My widget", "Outro")).unwrap();
        assert_eq!(next().unwrap().info.name, "Outro");
        drop(lives);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
