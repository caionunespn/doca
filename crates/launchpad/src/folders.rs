//! The folders and their order among the apps. Doesn't draw or know what's installed.
use doca_i18n::t;
use doca_types::LaunchpadFolder;

/// The name of a newly created folder.
pub fn new_name() -> String {
    t("Pasta").into()
}

pub struct Folder {
    /// From here only: follows the folder while the name and the apps change. A leading zero doesn't exist in app ids.
    pub id: String,
    pub info_data: LaunchpadFolder,
}

#[derive(Default)]
pub struct Folders {
    pub list: Vec<Folder>,
    made_ones: usize,
}

/// Each app in only one folder, and no folder with fewer than two.
fn arranged(folders: &[LaunchpadFolder]) -> Vec<LaunchpadFolder> {
    let mut seen = std::collections::HashSet::new();
    let mut v = folders.to_vec();
    for p in &mut v {
        p.apps.retain(|a| seen.insert(a.clone()));
        if p.name.trim().is_empty() {
            p.name = new_name();
        }
    }
    v.retain(|p| p.apps.len() > 1);
    v
}

impl Folders {
    pub fn set_of(&self) -> Vec<LaunchpadFolder> {
        self.list.iter().map(|p| p.info_data.clone()).collect()
    }
    /// False if they were already these.
    pub fn switch(&mut self, new_ones: &[LaunchpadFolder]) -> bool {
        let new_ones = arranged(new_ones);
        if self.set_of() == new_ones {
            return false;
        }
        let mut before = std::mem::take(&mut self.list);
        for info_data in new_ones {
            match before.iter().position(|p| p.info_data == info_data) {
                Some(i) => self.list.push(before.swap_remove(i)),
                None => _ = self.create(info_data),
            }
        }
        true
    }
    fn create(&mut self, info_data: LaunchpadFolder) -> String {
        self.made_ones += 1;
        let id = format!("\0pasta{}", self.made_ones);
        self.list.push(Folder { id: id.clone(), info_data });
        id
    }
    pub fn a_single(&self, id: &str) -> Option<&Folder> {
        self.list.iter().find(|p| p.id == id)
    }
    fn change(&mut self, id: &str) -> Option<&mut LaunchpadFolder> {
        self.list.iter_mut().find(|p| p.id == id).map(|p| &mut p.info_data)
    }
    pub fn has(&self, app: &str) -> bool {
        self.list.iter().any(|p| p.info_data.apps.iter().any(|a| a == app))
    }
    /// Drops `app` onto a folder or onto another app. Returns the folder it ended up in.
    pub fn join_up(&mut self, app: &str, over: &str) -> Option<String> {
        match self.a_single(over) {
            Some(p) if p.info_data.apps.iter().any(|a| a == app) => return Some(over.into()),
            None if app == over || self.has(over) || over.starts_with('\0') => return None,
            _ => {}
        }
        self.remove(app);
        if let Some(p) = self.change(over) {
            p.apps.push(app.into());
            return Some(over.into());
        }
        Some(self.create(LaunchpadFolder { name: new_name(), apps: vec![over.into(), app.into()] }))
    }
    /// A folder left with a single app is dissolved.
    pub fn remove(&mut self, app: &str) -> bool {
        let had = self.has(app);
        self.list.iter_mut().for_each(|p| p.info_data.apps.retain(|a| a != app));
        self.list.retain(|p| p.info_data.apps.len() > 1);
        had
    }
    pub fn undo(&mut self, id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|p| p.id != id);
        self.list.len() < before
    }
    /// Empty or equal changes nothing.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        match self.change(id) {
            Some(p) if !name.is_empty() && p.name != name => {
                p.name = name.into();
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputWindow {
    /// Position in `Model::items`.
    App(usize),
    /// Position in `Folders::list`.
    Folder(usize),
}

/// Puts each folder before the first app with a greater name; apps keep the order they came in.
pub fn interleave(apps: &[(usize, &str)], mut folders: Vec<(usize, String)>) -> Vec<InputWindow> {
    folders.sort_by(|a, b| a.1.cmp(&b.1));
    let mut folders = folders.into_iter().peekable();
    let mut v = vec![];
    for &(i, name) in apps {
        while let Some((p, _)) = folders.next_if(|p| p.1.as_str() < name) {
            v.push(InputWindow::Folder(p));
        }
        v.push(InputWindow::App(i));
    }
    v.extend(folders.map(|(p, _)| InputWindow::Folder(p)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, apps: &[&str]) -> LaunchpadFolder {
        LaunchpadFolder { name: name.into(), apps: apps.iter().map(|a| a.to_string()).collect() }
    }

    #[test]
    fn join_and_remove() {
        let mut p = Folders::default();
        let id = p.join_up("a", "b").unwrap();
        assert_eq!(p.set_of(), [folder("Pasta", &["b", "a"])]);
        assert_eq!(p.join_up("c", &id), Some(id.clone()));
        assert_eq!(p.set_of(), [folder("Pasta", &["b", "a", "c"])]);
        // Already inside, into itself or onto itself doesn't duplicate.
        p.join_up("c", &id);
        assert!(p.join_up("x", "x").is_none() && p.join_up("x", "a").is_none());
        assert_eq!(p.set_of()[0].apps.len(), 3);
        assert!(p.remove("b") && !p.remove("b"));
        assert_eq!(p.set_of(), [folder("Pasta", &["a", "c"])]);
        assert!(p.remove("a") && p.list.is_empty());
    }

    #[test]
    fn changing_folder_undoes_one_left_with_a_single_app() {
        let mut p = Folders::default();
        p.switch(&[folder("X", &["a", "b"]), folder("Y", &["c", "d"])]);
        let y = p.list[1].id.clone();
        p.join_up("a", &y);
        assert_eq!(p.set_of(), [folder("Y", &["c", "d", "a"])]);
        assert!(p.undo(&y) && !p.undo(&y));
    }

    #[test]
    fn replacing_with_the_same_changes_nothing() {
        let mut p = Folders::default();
        let v = [folder("X", &["a", "b"]), folder("", &["b", "c", "d", "c"]), folder("Z", &["e"])];
        assert!(p.switch(&v) && !p.switch(&v) && !p.switch(&p.set_of()));
        assert_eq!(p.set_of(), [folder("X", &["a", "b"]), folder("Pasta", &["c", "d"])]);
        let x = p.list[0].id.clone();
        assert!(p.switch(&[folder("N", &["y", "z"]), folder("X", &["a", "b"])]));
        assert_eq!(p.list[1].id, x);
        assert_ne!(p.list[0].id, x);
    }

    #[test]
    fn renaming_ignores_blank_and_equal() {
        let mut p = Folders::default();
        let id = p.join_up("a", "b").unwrap();
        assert!(!p.rename(&id, "  ") && !p.rename(&id, " Pasta ") && p.rename(&id, " Jogos "));
        assert_eq!(p.set_of()[0].name, "Jogos");
    }

    #[test]
    fn folders_in_order_with_the_apps() {
        use InputWindow::*;
        let v = interleave(&[(0, "agenda"), (2, "fotos"), (5, "zebra")], vec![(0, "zz".into()), (1, "musica".into()), (2, "fala".into())]);
        assert_eq!(v, [App(0), Folder(2), App(2), Folder(1), App(5), Folder(0)]);
    }
}
