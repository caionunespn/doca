//! What the person writes in the notes. Stays in this computer's folder, out of the items and of the exported file.
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// In characters.
pub const LONGEST: usize = 4000;

pub struct Notes {
    file: Option<PathBuf>,
    all: BTreeMap<u32, String>,
    /// The last write failed.
    unsaved: bool,
}

impl Notes {
    /// Without a file it only lasts until it closes. One that is there and can't be read isn't written over.
    pub fn open(file: Option<PathBuf>) -> Notes {
        let all = match file.as_ref().map(fs::read) {
            Some(Ok(b)) => serde_json::from_slice(&b).ok(),
            Some(Err(e)) if e.kind() != ErrorKind::NotFound => {
                eprintln!("doca: {e}");
                return Notes { file: None, all: BTreeMap::new(), unsaved: false };
            }
            _ => Some(BTreeMap::new()),
        };
        let mut file = file;
        if all.is_none() {
            file = file.filter(|f| fs::rename(f, f.with_extension("estragado.json")).is_ok());
        }
        Notes { file, all: all.unwrap_or_default(), unsaved: false }
    }
    pub fn get(&self, key: u32) -> &str {
        self.all.get(&key).map_or("", String::as_str)
    }
    pub fn set(&mut self, key: u32, text: &str) -> std::io::Result<()> {
        let text: String = text.replace("\r\n", "\n").chars().take(LONGEST).collect();
        if self.get(key) == text && !self.unsaved {
            return Ok(());
        }
        self.all.insert(key, text);
        self.save()
    }
    fn save(&mut self) -> std::io::Result<()> {
        let r = self.write();
        self.unsaved = r.is_err();
        r
    }
    fn write(&self) -> std::io::Result<()> {
        let Some(f) = &self.file else { return Ok(()) };
        let fresh = f.with_extension("novo");
        fs::create_dir_all(f.parent().unwrap_or(f))?;
        fs::write(&fresh, serde_json::to_vec(&self.all)?)?;
        fs::rename(fresh, f)
    }
    /// Removing the widget doesn't erase what was written: the next notes put on the screen bring it back.
    pub fn adopt(&mut self, key: u32, on_screen: &[u32]) {
        if self.all.contains_key(&key) {
            return;
        }
        let left = self.all.iter().rev().find(|(k, s)| !on_screen.contains(k) && !s.trim().is_empty()).map(|(k, _)| *k);
        if let Some(s) = left.and_then(|k| self.all.remove(&k)) {
            self.all.insert(key, s);
            let _ = self.save().map_err(|e| eprintln!("doca: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_is_saved_after_a_failure() {
        let folder = std::env::temp_dir().join(format!("doca-notas-falha-{}", std::process::id()));
        let file = folder.join("notas.json");
        let mut n = Notes::open(Some(file.clone()));
        // A file where the folder should be.
        fs::write(&folder, "").unwrap();
        assert!(n.set(3, "um").is_err() && n.set(3, "um").is_err());
        fs::remove_file(&folder).unwrap();
        n.set(3, "um").unwrap();
        assert_eq!(Notes::open(Some(file)).get(3), "um");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn notes_survive_a_crash() {
        let folder = std::env::temp_dir().join(format!("doca-notas-{}", std::process::id()));
        let file = folder.join("notas.json");
        let mut n = Notes::open(Some(file.clone()));
        n.set(3, "um\r\ndois").unwrap();
        n.set(4, &"é".repeat(5000)).unwrap();
        let again = Notes::open(Some(file.clone()));
        assert_eq!((again.get(3), again.get(4).chars().count(), again.get(9)), ("um\ndois", LONGEST, ""));
        // A half-written file never takes the place of the good one.
        fs::write(file.with_extension("novo"), "{").unwrap();
        assert_eq!(Notes::open(Some(file.clone())).get(3), "um\ndois");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn notes_that_cannot_be_read_are_not_erased() {
        let folder = std::env::temp_dir().join(format!("doca-notas-ruins-{}", std::process::id()));
        let file = folder.join("notas.json");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&file, "{\"3\": \"importa").unwrap();
        Notes::open(Some(file.clone())).set(4, "nova").unwrap();
        assert_eq!(fs::read_to_string(file.with_extension("estragado.json")).unwrap(), "{\"3\": \"importa");
        assert_eq!(Notes::open(Some(file.clone())).get(4), "nova");
        // There, but not readable right now: a folder answers like a file someone locked.
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        let mut n = Notes::open(Some(file.clone()));
        assert!(n.set(4, "outra").is_ok() && n.get(4) == "outra" && file.is_dir());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn removed_notes_come_back_in_the_next_one() {
        let mut n = Notes::open(None);
        n.set(3, "não perca").unwrap();
        n.adopt(5, &[3, 5]);
        assert_eq!(n.get(5), "");
        n.adopt(7, &[7]);
        assert_eq!((n.get(7), n.get(3)), ("não perca", ""));
    }
}
