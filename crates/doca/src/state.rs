//! What is pinned, open and in use, and what each click means. Nothing Windows-specific here.
use crate::spaces;
use doca_i18n::t;
use doca_types::{group_up, App, Image, ItemDock, ItemLaunchpad, LaunchpadFolder, Mark, Opened, Recent, Space, Window, WindowInfo, TRASH};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    pub pinned_apps: Vec<App>,
    pub installed: Vec<App>,
    pub windows: Vec<WindowInfo>,
    /// `None` when it was already requested and hasn't arrived yet, or doesn't exist.
    pub icons: HashMap<String, Option<Arc<Image>>>,
    /// What programs put on their windows' buttons.
    pub marks: HashMap<Window, Mark>,
    /// The launchpad's, which may be on the dock as groups.
    pub folders: Vec<LaunchpadFolder>,
    pub spaces: Vec<Space>,
    /// The drawing of each space, the icons it was made from and the layout.
    pub thumbnails: HashMap<String, (Vec<Option<Arc<Image>>>, Space, Arc<Image>)>,
    /// The drawing of each group and the icons it was made from.
    mosaics: HashMap<String, (Vec<Arc<Image>>, Arc<Image>)>,
    pub items: Vec<ItemDock>,
    /// Windows in order of use, the most recent first.
    recents: Vec<Window>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Open(App),
    Activate(Window),
    Minimize(Window),
    Nothing,
}

impl State {
    pub fn windows(&mut self, windows: Vec<WindowInfo>) {
        self.recents.retain(|r| windows.iter().any(|j| j.id == *r));
        if let Some(j) = windows.iter().find(|j| j.active) {
            self.recents.retain(|r| *r != j.id);
            self.recents.insert(0, j.id);
        }
        self.windows = windows;
    }

    pub fn dock(&mut self) -> &[ItemDock] {
        self.items = group_up(&self.pinned_apps, &self.installed, &self.windows);
        for i in &mut self.items {
            i.icon = self.icons.get(&i.app.id).cloned().flatten();
            if let Some(p) = i.app.group().and_then(|n| self.folders.iter().find(|p| p.name == n)) {
                let pieces: Vec<Arc<Image>> = p.apps.iter().filter_map(|a| self.icons.get(a).cloned().flatten()).take(4).collect();
                let made = self.mosaics.get(&p.name).filter(|(de, _)| de.len() == pieces.len() && de.iter().zip(&pieces).all(|(a, b)| Arc::ptr_eq(a, b))).map(|m| m.1.clone());
                i.icon = Some(made.unwrap_or_else(|| {
                    let m = Arc::new(mosaic(&pieces));
                    self.mosaics.insert(p.name.clone(), (pieces, m.clone()));
                    m
                }));
            }
            if let Some(e) = self.spaces.iter().find(|e| i.app.space() && e.app().id == i.app.id) {
                i.icon = Some(spaces::drawing(e, &self.icons, &mut self.thumbnails));
            }
            let marks = || i.windows.iter().filter_map(|j| self.marks.get(j));
            let titles = self.windows.iter().filter(|j| i.windows.contains(&j.id)).map(|j| j.title.as_str());
            i.mark = Mark { countdown: titles.filter_map(countdown).max(), badge: marks().find_map(|m| m.badge.clone()), progress: marks().find_map(|m| m.progress), buttons: vec![] };
            i.buttons = i.windows.iter().filter_map(|j| Some((*j, self.marks.get(j).filter(|m| !m.buttons.is_empty())?.buttons.clone()))).collect();
        }
        &self.items
    }

    pub fn launchpad(&self) -> Vec<ItemLaunchpad> {
        self.installed.iter().map(|a| ItemLaunchpad { app: a.clone(), pinned: self.pinned(&a.id), icon: self.icons.get(&a.id).cloned().flatten() }).collect()
    }

    /// The apps whose icon hasn't been requested yet, the dock's first. They then count as requested.
    pub fn missing_icons(&mut self) -> Vec<App> {
        let mut v = vec![];
        let of_spaces = self.spaces.iter().flat_map(|e| &e.windows).map(|j| &j.app);
        for a in self.items.iter().map(|i| &i.app).chain(of_spaces).chain(&self.installed) {
            if a.group().is_none() && !a.space() && !self.icons.contains_key(&a.id) {
                self.icons.insert(a.id.clone(), None);
                v.push(a.clone());
            }
        }
        v
    }

    /// The programs whose icon was already asked for.
    pub fn known(&self) -> impl Iterator<Item = &App> {
        let mut seen = std::collections::HashSet::new();
        self.items.iter().map(|i| &i.app).chain(&self.installed).filter(move |a| self.icons.contains_key(&a.id) && seen.insert(&a.id))
    }

    pub fn app(&self, id: &str) -> Option<App> {
        self.items.iter().map(|i| &i.app).chain(&self.installed).find(|a| a.id == id).cloned().or_else(|| self.spaces.iter().map(Space::app).find(|a| a.id == id))
    }

    pub fn windows_of(&self, id: &str) -> Vec<Window> {
        self.items.iter().find(|i| i.app.id == id).map(|i| i.windows.clone()).unwrap_or_default()
    }

    pub fn windows_of_exe(&self, exe: &str) -> Vec<Window> {
        self.windows.iter().filter(|j| j.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(exe))).map(|j| j.id).collect()
    }

    /// Everything the app may be known by in audio: the id, its executable and those of its windows.
    pub fn names(&self, id: &str) -> Vec<String> {
        let js = self.windows_of(id);
        let exe = |e: &Option<std::path::PathBuf>| e.as_ref().map(|e| e.to_string_lossy().into_owned());
        let of_windows = self.windows.iter().filter(|j| js.contains(&j.id)).flat_map(|j| [j.aumid.clone(), exe(&j.exe)]);
        [Some(id.to_string()), self.app(id).and_then(|a| exe(&a.exe))].into_iter().chain(of_windows).flatten().collect()
    }

    /// Closed opens; behind comes to the front; in front minimizes, or moves to the app's next window.
    pub fn on_click(&self, id: &str) -> Action {
        let js = self.windows_of(id);
        let active = self.windows.iter().find(|j| j.active && js.contains(&j.id)).map(|j| j.id);
        match (active, js.as_slice()) {
            (_, []) => self.app(id).map_or(Action::Nothing, Action::Open),
            (Some(a), [_]) => Action::Minimize(a),
            (Some(a), _) => {
                let i = js.iter().position(|j| *j == a).unwrap_or(0);
                Action::Activate(js[(i + 1) % js.len()])
            }
            (None, _) => Action::Activate(self.recents.iter().copied().find(|r| js.contains(r)).unwrap_or(js[0])),
        }
    }

    /// The windows for Alt+Tab, the most recently used first, and which one to start on. `in_z_order` is all of them
    /// front to back: breaks ties for the ones not used since Doca opened.
    pub fn for_switching(&self, in_z_order: &[Window]) -> (Vec<Opened>, usize) {
        let placement = |v: &[Window], j: Window| v.iter().position(|o| *o == j).unwrap_or(usize::MAX);
        let mut js: Vec<&WindowInfo> = self.windows.iter().collect();
        js.sort_by_key(|j| (!j.active, placement(&self.recents, j.id), placement(in_z_order, j.id)));
        let start = usize::from(js.len() > 1 && js[0].active);
        let opened = |j: &WindowInfo| {
            let i = self.items.iter().find(|i| i.windows.contains(&j.id));
            let app = i.map_or_else(|| App { id: String::new(), name: j.title.clone(), exe: None }, |i| i.app.clone());
            Opened { window: j.id, title: j.title.clone(), minimized: j.minimized, app, icon: i.and_then(|i| i.icon.clone()) }
        };
        (js.into_iter().map(opened).collect(), start)
    }

    pub fn pinned(&self, id: &str) -> bool {
        self.pinned_apps.iter().any(|a| a.id == id)
    }
    pub fn pin_app(&mut self, id: &str) {
        if !self.pinned(id) {
            self.pinned_apps.extend(self.app(id));
        }
    }
    pub fn unpin(&mut self, id: &str) {
        self.pinned_apps.retain(|a| a.id != id);
    }
    /// The apps of a dock group that are still installed.
    pub fn of_group(&self, name: &str) -> Vec<App> {
        let ids = self.folders.iter().find(|p| p.name == name).map(|p| p.apps.as_slice()).unwrap_or_default();
        ids.iter().filter_map(|id| self.app(id)).collect()
    }
    /// What each group's menu shows.
    pub fn groups(&self) -> HashMap<String, Vec<Recent>> {
        let names = self.pinned_apps.iter().filter_map(App::group);
        names.map(|n| (n.to_string(), self.of_group(n).into_iter().map(|a| Recent { name: a.name, target: a.id }).collect())).collect()
    }
    /// The launchpad folders changed: the renamed group stays on the dock, the dissolved one leaves.
    pub fn replace_folders(&mut self, new_ones: Vec<LaunchpadFolder>) {
        let before = std::mem::replace(&mut self.folders, new_ones);
        let new_ones = &self.folders;
        let pinned_apps = std::mem::take(&mut self.pinned_apps).into_iter().filter_map(|a| {
            let Some(name) = a.group() else { return Some(a) };
            if new_ones.iter().any(|p| p.name == name) {
                return Some(a);
            }
            let was = before.iter().find(|p| p.name == name)?;
            new_ones.iter().find(|p| p.apps == was.apps).map(|p| App::for_group(&p.name))
        });
        self.pinned_apps = pinned_apps.collect();
    }
    /// The app at position `n` on the dock, counting from 1.
    pub fn number(&self, n: u8) -> Option<String> {
        self.items.get(usize::from(n).checked_sub(1)?).map(|i| i.app.id.clone())
    }
    /// Adds to the dock, or removes if already there.
    pub fn toggle(&mut self, app: App) {
        if self.pinned(&app.id) {
            self.unpin(&app.id);
        } else {
            self.pinned_apps.push(app);
        }
    }
    /// One that wasn't pinned and landed among them becomes pinned.
    pub fn reorder(&mut self, ids: &[String]) {
        ids.iter().for_each(|i| self.pin_app(i));
        self.pinned_apps.sort_by_key(|a| ids.iter().position(|i| *i == a.id).unwrap_or(usize::MAX));
    }
}

pub fn trash() -> App {
    App { id: TRASH.into(), name: t("Lixeira").into(), exe: None }
}

pub const SIDE: usize = 128;

/// A light tile with rounded corners.
pub fn plate() -> Vec<u8> {
    let mut bgra = vec![0u8; SIDE * SIDE * 4];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let outside = |v: usize| ((v as f32 + 0.5 - 64.0).abs() - 58.0 + 27.0).max(0.0);
            let a = (27.5 - outside(x).hypot(outside(y))).clamp(0.0, 1.0) * 0.30;
            bgra[(y * SIDE + x) * 4..][..4].fill((a * 255.0) as u8);
        }
    }
    bgra
}

/// Up to four icons of `SIDE` pixels on the tile.
fn mosaic(pieces: &[Arc<Image>]) -> Image {
    // Each pixel of three of each icon becomes the average of the surrounding square.
    const SMALL: usize = 42;
    let mut bgra = plate();
    for (i, p) in pieces.iter().enumerate().filter(|(_, p)| p.bgra.len() == SIDE * SIDE * 4) {
        let (x0, y0) = (18 + i % 2 * 50, 18 + i / 2 * 50);
        for y in 0..SMALL {
            for x in 0..SMALL {
                let at_place = |c: usize| (0..9).map(|k| u32::from(p.bgra[((y * 3 + k / 3) * SIDE + x * 3 + k % 3) * 4 + c])).sum::<u32>() / 9;
                let (d, a) = (((y0 + y) * SIDE + x0 + x) * 4, at_place(3));
                for c in 0..4 {
                    bgra[d + c] = (at_place(c) + u32::from(bgra[d + c]) * (255 - a) / 255).min(255) as u8;
                }
            }
        }
    }
    Image { width: SIDE as u32, height: SIDE as u32, bgra }
}

/// The "(3)" that chat programs and pages put at the start of the title.
fn countdown(title: &str) -> Option<u32> {
    let (n, _) = title.strip_prefix('(')?.split_once(')')?;
    n.trim_end_matches('+').parse().ok().filter(|n| *n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str) -> App {
        App { id: id.into(), name: id.into(), exe: None }
    }
    fn win_of(id: Window, owner: &str, active: bool) -> WindowInfo {
        WindowInfo { id, title: String::new(), exe: None, aumid: Some(owner.into()), minimized: false, active }
    }

    #[test]
    fn the_names_of_the_app_in_the_sound() {
        let mut e = State { pinned_apps: vec![App { exe: Some(r"C:\Discord\Update.exe".into()), ..app("Discord") }, app("Loja!App")], ..Default::default() };
        let j = |id, exe: &str, aumid: &str| WindowInfo { exe: Some(exe.into()), aumid: Some(aumid.into()), ..win_of(id, "", false) };
        e.windows(vec![j(1, r"C:\Discord\app-1\Discord.exe", "discord"), j(2, r"C:\outro.exe", "outro")]);
        e.dock();
        assert_eq!(e.names("Discord"), ["Discord", r"C:\Discord\Update.exe", "discord", r"C:\Discord\app-1\Discord.exe"]);
        assert_eq!(e.names("Loja!App"), ["Loja!App"]);
    }

    #[test]
    fn what_each_click_does() {
        let mut e = State { pinned_apps: vec![app("a"), app("b"), app("c")], ..Default::default() };
        e.windows(vec![win_of(1, "a", false), win_of(2, "a", true), win_of(3, "b", false)]);
        e.windows(vec![win_of(1, "a", false), win_of(2, "a", false), win_of(3, "b", true)]);
        e.dock();
        assert_eq!(e.on_click("a"), Action::Activate(2));
        assert_eq!(e.on_click("b"), Action::Minimize(3));
        assert_eq!(e.on_click("c"), Action::Open(app("c")));
        assert_eq!(e.on_click("?"), Action::Nothing);
        e.windows(vec![win_of(1, "a", false), win_of(2, "a", true)]);
        e.dock();
        assert_eq!(e.on_click("a"), Action::Activate(1));
    }

    #[test]
    fn marks_from_the_windows_and_the_title() {
        assert_eq!(["(3) Conversas", "(99+) Correio", "(0) Nada", "(rascunho) Texto", "Foto (2).png", "("].map(countdown), [Some(3), Some(99), None, None, None, None]);
        let mut e = State { pinned_apps: vec![app("a"), app("b")], ..Default::default() };
        e.windows(vec![win_of(1, "a", false), WindowInfo { title: "(2) x".into(), ..win_of(2, "a", false) }]);
        e.marks.insert(1, Mark { progress: Some(doca_types::Progress::Normal(0.5)), ..Default::default() });
        let marks: Vec<Mark> = e.dock().iter().map(|i| i.mark.clone()).collect();
        assert_eq!(marks, [Mark { countdown: Some(2), progress: Some(doca_types::Progress::Normal(0.5)), ..Default::default() }, Mark::default()]);
        assert_eq!((e.number(2).as_deref(), e.number(3), e.number(0)), (Some("b"), None, None));
    }

    #[test]
    fn a_group_follows_the_launchpad_folder() {
        let folder = |name: &str, apps: &[&str]| LaunchpadFolder { name: name.into(), apps: apps.iter().map(|a| a.to_string()).collect() };
        let mut e = State { pinned_apps: vec![App::for_group("Jogos"), app("z")], installed: vec![app("a"), app("b")], folders: vec![folder("Jogos", &["a", "sumido", "b"])], ..Default::default() };
        assert_eq!(e.of_group("Jogos"), [app("a"), app("b")]);
        assert!(e.dock()[0].icon.is_some() && !e.missing_icons().iter().any(|a| a.group().is_some()));
        e.replace_folders(vec![folder("Diversão", &["a", "sumido", "b"])]);
        assert_eq!(e.pinned_apps, [App::for_group("Diversão"), app("z")]);
        e.replace_folders(vec![folder("Diversão", &["a", "b"])]);
        assert_eq!(e.groups()["Diversão"].len(), 2);
        e.replace_folders(vec![]);
        assert_eq!(e.pinned_apps, [app("z")]);
    }

    #[test]
    fn the_mosaic_puts_each_icon_in_its_corner() {
        let fullscreen = |color: [u8; 4]| Arc::new(Image { width: 128, height: 128, bgra: color.repeat(128 * 128) });
        let m = mosaic(&[fullscreen([255, 0, 0, 255]), fullscreen([0, 255, 0, 255])]);
        let at_place = |x: usize, y: usize| &m.bgra[(y * SIDE + x) * 4..][..4];
        assert_eq!((at_place(30, 30), at_place(90, 30), at_place(0, 0)), (&[255, 0, 0, 255][..], &[0, 255, 0, 255][..], &[0; 4][..]));
        assert!(at_place(90, 90)[3] > 50 && at_place(90, 90)[3] < 100);
    }

    #[test]
    fn dragging_to_the_pinned_ones_pins() {
        let mut e = State { pinned_apps: vec![app("a"), app("b")], installed: vec![app("x")], ..Default::default() };
        e.reorder(&["a".into(), "x".into(), "b".into()]);
        assert_eq!(e.pinned_apps, [app("a"), app("x"), app("b")]);
        e.toggle(trash());
        assert!(e.pinned(TRASH));
        e.toggle(trash());
        assert!(!e.pinned(TRASH));
    }

    #[test]
    fn pin_reorder_and_ask_for_an_icon_once() {
        let mut e = State { pinned_apps: vec![app("a"), app("b")], installed: vec![app("b"), app("c")], ..Default::default() };
        e.pin_app("c");
        e.pin_app("c");
        e.pin_app("sumido");
        e.reorder(&["c".into(), "a".into(), "b".into()]);
        e.unpin("a");
        assert_eq!(e.pinned_apps, [app("c"), app("b")]);
        e.dock();
        assert_eq!(e.missing_icons(), [app("c"), app("b")]);
        assert!(e.missing_icons().is_empty());
    }
}
