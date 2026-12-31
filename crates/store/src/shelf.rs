//! The installed items, one file each, exactly as they came. Every read goes through the rules again: someone may have
//! touched the folder.
use crate::{item::good_id, package::TOTAL, Package};
use doca_types::ItemInfo;
use std::fs;
use std::io;
use std::path::PathBuf;

pub struct Shelf(PathBuf);

impl Shelf {
    /// The folder is only created with the first item.
    pub fn open(folder: PathBuf) -> Shelf {
        Shelf(folder)
    }
    /// `None` for an id that could leave the folder: it may come from a file edited by hand.
    fn path(&self, id: &str) -> Option<PathBuf> {
        good_id(id).then(|| self.0.join(format!("{id}.doca")))
    }
    /// Trying an item doesn't come here: only what the person keeps.
    pub fn install(&self, p: &Package) -> Result<(), String> {
        let bytes = p.write().map_err(|e| format!("{e:?}"))?;
        let disk = |e: io::Error| e.to_string();
        let path = self.path(&p.info.id).ok_or("id")?;
        fs::create_dir_all(&self.0).map_err(disk)?;
        let fresh = path.with_extension("novo");
        fs::write(&fresh, bytes).and_then(|_| fs::rename(&fresh, path)).map_err(disk)
    }
    pub fn remove(&self, id: &str) -> io::Result<()> {
        match self.path(id).map(fs::remove_file) {
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
    pub fn get(&self, id: &str) -> Option<Package> {
        let path = self.path(id)?;
        fs::metadata(&path).ok().filter(|m| m.len() <= TOTAL as u64)?;
        Package::read(&fs::read(path).ok()?).ok().filter(|p| p.info.id == id)
    }
    /// By name. Whatever isn't a good item is left out, and left alone.
    pub fn list(&self) -> Vec<ItemInfo> {
        let names = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|f| f.file_name());
        let mut v: Vec<_> = names.filter_map(|n| self.get(n.to_str()?.strip_suffix(".doca")?)).map(|p| p.info).collect();
        v.sort_by_cached_key(|i| (i.name.to_lowercase(), i.id.clone()));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doca_types::*;

    fn clock(id: &str, version: u32) -> Package {
        let form = |size| Form { size, root: Piece::Month { monday: false }, upright: None };
        Package {
            info: ItemInfo { id: id.into(), version, name: format!("Item {id}"), author: "Doca".into(), description: "A month".into(), license: License::Cc0, minimum: "0.15.0".into() },
            content: Content::Widget(Box::new(WidgetSpec { options: vec![], compact: form(WidgetSize::Small), full: form(WidgetSize::Large) })),
            images: Default::default(),
        }
    }
    fn shelf(name: &str) -> (PathBuf, Shelf) {
        let folder = std::env::temp_dir().join(format!("doca-store-{name}-{}", std::process::id()));
        (folder.clone(), Shelf::open(folder))
    }

    #[test]
    fn a_failed_install_keeps_the_old_version() {
        let (folder, s) = shelf("version");
        assert!(s.list().is_empty() && !folder.exists());
        s.install(&clock("month", 1)).unwrap();
        let mut bad = clock("month", 2);
        bad.info.name.clear();
        assert!(s.install(&bad).is_err());
        assert_eq!(s.get("month"), Some(clock("month", 1)));
        s.install(&clock("month", 2)).unwrap();
        s.install(&clock("abc", 1)).unwrap();
        assert_eq!(s.list().iter().map(|i| (i.id.as_str(), i.version)).collect::<Vec<_>>(), [("abc", 1), ("month", 2)]);
        s.remove("month").unwrap();
        s.remove("month").unwrap();
        assert_eq!(s.get("month"), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_was_touched_outside_is_ignored() {
        let (folder, s) = shelf("fora");
        s.install(&clock("month", 1)).unwrap();
        fs::copy(folder.join("month.doca"), folder.join("other.doca")).unwrap();
        fs::write(folder.join("broken.doca"), "x").unwrap();
        fs::write(folder.join("notes.txt"), "x").unwrap();
        assert_eq!(s.list().len(), 1);
        // Nothing outside the folder, not even with a good item there.
        let inner = Shelf::open(folder.join("inside"));
        assert_eq!(inner.get("../month"), None);
        inner.remove("../month").unwrap();
        assert!(folder.join("month.doca").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
