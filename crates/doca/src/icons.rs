//! The icons saved to disk, because Windows takes seconds to draw them all.
use doca_types::{App, Image};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A Store program changes its icon with no way to notice; these are redone from time to time.
const VALIDITY: Duration = Duration::from_secs(7 * 24 * 3600);

/// The saved icon or, if there is none or the program was updated, the one from `draw`, which becomes the saved one.
pub fn obtain(folder: &Path, app: &App, side: u32, draw: impl Fn(&App, u32) -> Option<Image>) -> Option<Image> {
    // The Recycle Bin's changes when it fills or empties.
    if app.trash() {
        return draw(app, side);
    }
    let file = file(folder, app);
    let version = version(app);
    if let Some(bgra) = read(&file, version, side) {
        return Some(Image { width: side, height: side, bgra });
    }
    let image = draw(app, side)?;
    // If it can't be saved, the icon is just slow again next time.
    let _ = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&file, [&version.to_le_bytes(), image.bgra.as_slice()].concat()));
    Some(image)
}

fn file(folder: &Path, app: &App) -> PathBuf {
    let mut h = DefaultHasher::new();
    app.id.hash(&mut h);
    folder.join(format!("{:016x}.icone", h.finish()))
}

/// When the executable last changed.
fn version(app: &App) -> u64 {
    let changed = app.exe.as_ref().and_then(|e| std::fs::metadata(e).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok());
    changed.map_or(0, |d| d.as_secs())
}

fn read(file: &Path, version: u64, side: u32) -> Option<Vec<u8>> {
    let age = SystemTime::now().duration_since(std::fs::metadata(file).ok()?.modified().ok()?).unwrap_or_default();
    let mut bytes = std::fs::read(file).ok()?;
    let suits = age < VALIDITY && bytes.len() == 8 + (side * side * 4) as usize && bytes[..8] == version.to_le_bytes();
    suits.then(|| bytes.split_off(8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn draws_once_and_again_when_the_program_changes() {
        let folder = std::env::temp_dir().join(format!("doca-icones-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("a.exe");
        std::fs::write(&exe, "").unwrap();
        let app = App { id: "a".into(), name: "a".into(), exe: Some(exe.clone()) };
        let times_n = Cell::new(0);
        let asks = |side| {
            obtain(&folder, &app, side, |_, l| {
                times_n.set(times_n.get() + 1);
                Some(Image { width: l, height: l, bgra: vec![7; (l * l * 4) as usize] })
            })
        };
        assert_eq!(asks(2), asks(2));
        assert_eq!(times_n.get(), 1);
        let after = SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(&exe).unwrap().set_modified(after).unwrap();
        asks(2);
        assert_eq!(times_n.get(), 2);
        asks(4);
        assert_eq!(times_n.get(), 3);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
