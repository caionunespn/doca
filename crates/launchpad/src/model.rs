//! What's on screen: items, search, page and selection. Draws nothing.
use crate::folders::{interleave, Folders, InputWindow};
use crate::grid::Grid;
use doca_types::{Hit, ItemLaunchpad, TextEdit};
use smooth_shapes::Rect;
use std::collections::HashSet;
use windows::Win32::Globalization::{NormalizationD, NormalizeString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Top,
    Low,
}

/// The open folder.
pub struct Opened {
    pub id: String,
    pub page: usize,
    /// Position among its installed apps.
    pub chosen: Option<usize>,
    /// The folder name while it's being typed.
    pub text_edit: Option<TextEdit>,
}

/// What occupies a slot in the grid.
pub struct Thing<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub folder: bool,
    /// The app itself, or the folder's first ones.
    pub apps: Vec<&'a ItemLaunchpad>,
}

impl<'a> Thing<'a> {
    pub fn app(i: &'a ItemLaunchpad) -> Thing<'a> {
        Thing { id: &i.app.id, name: &i.app.name, folder: false, apps: vec![i] }
    }
}

#[derive(Default)]
pub struct Model {
    pub items: Vec<ItemLaunchpad>,
    /// Names without accents and in lowercase, in the order of `items`.
    names: Vec<String>,
    /// What the search left; without a search, the folders and loose apps.
    pub list: Vec<InputWindow>,
    pub folders: Folders,
    /// Never during a search.
    pub opened: Option<Opened>,
    pub query: TextEdit,
    pub page: usize,
    /// Position in `list`. Only one of the two, `chosen` or `hit`, exists at a time.
    pub chosen: Option<usize>,
    /// Position in `hits`.
    pub hit: Option<usize>,
    /// Those of the previous text stay until this one's arrive, so the screen doesn't flicker.
    pub hits: Vec<Hit>,
    /// `hits` is already the answer for the text in the search.
    pub up_to_date: bool,
    /// Neither app nor result. Also waits for the next answer before changing.
    pub nothing: bool,
}

pub fn simplify(s: &str) -> String {
    let de: Vec<u16> = s.encode_utf16().collect();
    let mut dest = vec![0u16; de.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationD, &de, Some(&mut dest)) };
    let is_open = if n > 0 { String::from_utf16_lossy(&dest[..n as usize]) } else { s.to_string() };
    is_open.chars().filter(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}')).flat_map(char::to_lowercase).collect()
}

/// 0 at the start of the name, 1 at the start of a word, 2 in the middle. Both already went through `simplify`.
fn rating(name: &str, query: &str) -> Option<u8> {
    name.match_indices(query)
        .map(|(i, _)| match name[..i].chars().next_back() {
            None => 0,
            Some(c) if !c.is_alphanumeric() => 1,
            _ => 2,
        })
        .min()
}

/// Whether `query` is the start of `word` with one letter wrong, extra, missing or out of place. The first one has to
/// be right.
fn almost(word: &str, query: &str) -> bool {
    let (p, b): (Vec<char>, Vec<char>) = (word.chars().collect(), query.chars().collect());
    let i = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest = |p_at: usize, b_at: usize| p.get(p_at..).zip(b.get(b_at..)).is_some_and(|(p, b)| p.starts_with(b));
    let swapped_ones = p.get(i).is_some() && p.get(i) == b.get(i + 1) && p.get(i + 1) == b.get(i);
    b.len() >= 4 && i > 0 && (rest(i + 1, i + 1) || rest(i, i + 1) || rest(i + 1, i) || (swapped_ones && rest(i + 2, i + 2)))
}

/// Between two at the same position, the one that also matches the accents comes first: "ガメラ" is not "カメラ".
fn filter_by(names: &[String], items: &[ItemLaunchpad], query: &str) -> Vec<usize> {
    let exact = query.trim().to_lowercase();
    let query = simplify(&exact);
    if query.is_empty() {
        return (0..names.len()).collect();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    // Out of order, the worst of the words is the one that counts, and it ranks after those with the whole text.
    let loose_ones = |n: &str| words.iter().map(|p| rating(n, p)).collect::<Option<Vec<_>>>()?.into_iter().max().map(|x| x + 3);
    let mut v: Vec<_> = names.iter().enumerate().filter_map(|(i, n)| Some((rating(n, &query).or_else(|| loose_ones(n))?, !items[i].app.name.to_lowercase().contains(&exact), i))).collect();
    if v.is_empty() {
        let typo = |n: &str, p: &str| rating(n, p).is_some() || n.split(|c: char| !c.is_alphanumeric()).any(|x| almost(x, p));
        v = names.iter().enumerate().filter(|(_, n)| words.iter().all(|p| typo(n, p))).map(|(i, _)| (0, false, i)).collect();
    }
    v.sort();
    v.into_iter().map(|(_, _, i)| i).collect()
}

impl Model {
    /// `None` if there's a folder there.
    #[cfg(test)]
    pub fn item(&self, position: usize) -> Option<&ItemLaunchpad> {
        match *self.list.get(position)? {
            InputWindow::App(i) => self.items.get(i),
            InputWindow::Folder(_) => None,
        }
    }
    pub fn id(&self, position: usize) -> Option<&str> {
        Some(match *self.list.get(position)? {
            InputWindow::App(i) => &self.items.get(i)?.app.id,
            InputWindow::Folder(p) => &self.folders.list.get(p)?.id,
        })
    }
    pub fn position(&self, id: &str) -> Option<usize> {
        (0..self.list.len()).find(|&p| self.id(p) == Some(id))
    }
    pub fn thing(&self, position: usize) -> Option<Thing<'_>> {
        Some(match *self.list.get(position)? {
            InputWindow::App(i) => Thing::app(self.items.get(i)?),
            InputWindow::Folder(p) => {
                let p = self.folders.list.get(p)?;
                Thing { id: &p.id, name: &p.info_data.name, folder: true, apps: self.installed(&p.id).take(9).collect() }
            }
        })
    }
    /// The apps of a folder that exist now, in its order.
    pub fn installed<'a>(&'a self, folder: &str) -> impl Iterator<Item = &'a ItemLaunchpad> + 'a {
        let apps = self.folders.a_single(folder).map_or(&[][..], |p| &p.info_data.apps);
        apps.iter().filter_map(|id| self.items.iter().find(|i| i.app.id == *id))
    }
    fn enumerate_all(&self) -> Vec<InputWindow> {
        if self.searching() {
            return filter_by(&self.names, &self.items, &self.query.text).into_iter().map(InputWindow::App).collect();
        }
        let loose_items: Vec<_> = self.items.iter().enumerate().filter(|(_, i)| !self.folders.has(&i.app.id)).map(|(i, _)| (i, self.names[i].as_str())).collect();
        let folders = self.folders.list.iter().enumerate().filter(|(_, p)| self.installed(&p.id).next().is_some());
        interleave(&loose_items, folders.map(|(i, p)| (i, simplify(&p.info_data.name))).collect())
    }
    fn chosen_id(&self) -> Option<String> {
        self.chosen.and_then(|e| self.id(e)).map(Into::into)
    }
    /// Rebuilds the list after items or folders change. The selection follows `id`.
    fn relist(&mut self, id: Option<String>, g: &Grid) {
        self.list = self.enumerate_all();
        self.chosen = id.and_then(|id| self.position(&id));
        self.page = self.page.min(g.pages(self.list.len()) - 1);
        let Some(mut a) = self.opened.take() else { return };
        let n = self.installed(&a.id).count();
        if n > 0 {
            a.page = a.page.min(g.folder(n).1.pages(n) - 1);
            a.chosen = a.chosen.map(|e| e.min(n - 1));
            self.opened = Some(a);
        }
    }
    /// Edits the folders through `f` and, if they changed, tidies up the rest.
    pub fn change_folders(&mut self, g: &Grid, f: impl FnOnce(&mut Folders) -> bool) -> bool {
        let id = self.chosen_id();
        let changed = f(&mut self.folders);
        if changed {
            self.relist(id, g);
        }
        changed
    }
    pub fn open_folder(&mut self, id: &str, choose: bool) -> bool {
        let has = !self.searching() && self.installed(id).next().is_some();
        if has {
            self.opened = Some(Opened { id: id.into(), page: 0, chosen: choose.then_some(0), text_edit: None });
        }
        has
    }
    /// Moves the selection and the page to `id`.
    pub fn show(&mut self, id: &str, g: &Grid) {
        if let Some(p) = self.position(id) {
            (self.chosen, self.page) = (Some(p), p / g.per_page());
        }
    }
    pub fn replace_items(&mut self, items: &[ItemLaunchpad], g: &Grid) {
        let id = self.chosen_id();
        let mut seen = HashSet::new();
        self.items = items.iter().filter(|i| seen.insert(i.app.id.as_str())).cloned().collect();
        self.names = self.items.iter().map(|i| simplify(&i.app.name)).collect();
        self.relist(id, g);
        if self.chosen.is_none() && self.hit.is_none() {
            self.choose_first();
        }
        self.nothing &= self.list.is_empty();
    }
    pub fn searching(&self) -> bool {
        !self.text().is_empty()
    }
    /// What is searched for: spaces at the ends change nothing.
    pub fn text(&self) -> &str {
        self.query.text.trim()
    }
    fn choose_first(&mut self) {
        self.chosen = (self.searching() && !self.list.is_empty()).then_some(0);
        self.hit = (self.chosen.is_none() && !self.hits.is_empty()).then_some(0);
    }
    fn change(&mut self, query: TextEdit) {
        self.up_to_date &= query.text.trim() == self.text();
        self.query = query;
        self.opened = None;
        self.list = self.enumerate_all();
        self.page = 0;
        if !self.searching() {
            self.hits.clear();
        }
        self.nothing &= self.searching() && self.list.is_empty();
        self.choose_first();
    }
    pub fn clear(&mut self) {
        self.change(TextEdit::default());
    }
    /// False, changing nothing, if the search is already different.
    pub fn receive(&mut self, text: &str, hits: &[Hit], g: &Grid) -> bool {
        if text.trim() != self.text() || !self.searching() {
            return false;
        }
        let before = self.hit.and_then(|a| self.hits.get(a)).map(|a| a.id.clone());
        let mut seen = HashSet::new();
        self.hits = hits.iter().filter(|a| seen.insert(a.id.as_str())).cloned().collect();
        // Only those that fit even with the apps taking all they can: the arrows don't go to one you can't see.
        let fit_in = g.with_hits(true).cards(self.kinds(), usize::MAX).len();
        self.hits.truncate(fit_in);
        self.up_to_date = true;
        self.nothing = self.list.is_empty() && self.hits.is_empty();
        self.hit = before.and_then(|id| self.hits.iter().position(|a| a.id == id));
        if self.chosen.is_none() && self.hit.is_none() {
            self.choose_first();
        }
        let g = g.with_hits(!self.hits.is_empty());
        self.page = self.chosen.map_or(self.page, |e| e / g.per_page()).min(g.pages(self.list.len()) - 1);
        true
    }
    fn kinds(&self) -> impl Iterator<Item = doca_types::HitKind> + '_ {
        self.hits.iter().map(|a| a.kind)
    }
    /// Where each of `hits` goes.
    pub fn cards(&self, g: &Grid) -> Vec<Rect> {
        g.cards(self.kinds(), self.list.len())
    }
    /// Changes the search through `f` and, if the text changed, searches again. False if not even the cursor moved.
    pub fn edit(&mut self, f: impl FnOnce(&mut TextEdit) -> bool) -> bool {
        let mut b = self.query.clone();
        let changed = b.in_a_search(f);
        if b.text != self.query.text {
            self.change(b);
        } else if changed {
            self.query = b;
        }
        changed
    }
    /// With a folder open, the page is the folder's.
    pub fn switch_to(&mut self, page: usize, g: &Grid) -> bool {
        match self.opened.take() {
            Some(mut a) => {
                let total = self.installed(&a.id).count();
                let went = turn_over(&mut a.page, &mut a.chosen, page, total, &g.folder(total).1);
                self.opened = Some(a);
                went
            }
            None => turn_over(&mut self.page, &mut self.chosen, page, self.list.len(), g),
        }
    }
    pub fn current_page(&self) -> usize {
        self.opened.as_ref().map_or(self.page, |a| a.page)
    }
    pub fn move_by(&mut self, s: Arrow, g: &Grid) {
        if let Some(mut a) = self.opened.take() {
            let total = self.installed(&a.id).count();
            let g = g.folder(total).1;
            let fresh = floor_level(a.chosen, a.page, s, total, &g);
            (a.chosen, a.page) = (Some(fresh), fresh / g.per_page());
            self.opened = Some(a);
            return;
        }
        if let Some(a) = self.hit {
            return self.move_hit(a, s, g);
        }
        if self.list.is_empty() {
            return;
        }
        let n = g.per_page();
        let before = self.chosen;
        let fresh = floor_level(before, self.page, s, self.list.len(), g);
        if s == Arrow::Low && before == Some(fresh) && !self.hits.is_empty() {
            let v = self.cards(g);
            let x = g.box_rect(fresh % n).x;
            self.hit = nearest((0..v.len()).filter(|&i| v[i].y == v[0].y), x, |i| v[i]);
            self.chosen = None;
            return;
        }
        self.chosen = Some(fresh);
        self.page = fresh / n;
    }
    fn move_hit(&mut self, a: usize, s: Arrow, g: &Grid) {
        let v = self.cards(g);
        let Some(here) = v.get(a).copied() else { return };
        let in_row = |y: Option<f32>| nearest((0..v.len()).filter(|&i| Some(v[i].y) == y), here.x, |i| v[i]);
        let heights = v.iter().map(|r| r.y);
        let fresh = match s {
            Arrow::Left => a.checked_sub(1),
            Arrow::Right => Some(a + 1).filter(|&i| i < v.len()),
            Arrow::Low => in_row(heights.filter(|&y| y > here.y).min_by(f32::total_cmp)),
            Arrow::Top => in_row(heights.filter(|&y| y < here.y).max_by(f32::total_cmp)),
        };
        if fresh.is_some() {
            self.hit = fresh;
        } else if s == Arrow::Top && !self.list.is_empty() {
            // Goes back to the last row of apps on the page.
            let n = g.per_page();
            let end = ((self.page + 1) * n).min(self.list.len());
            let beginning = end - 1 - (end - 1) % n % g.column_count;
            self.chosen = nearest(beginning..end, here.x, |i| g.box_rect(i % n));
            self.hit = None;
        }
    }
}

/// Enter never opens something you can't see: the selection follows the page.
fn turn_over(page: &mut usize, chosen: &mut Option<usize>, new_one: usize, total: usize, g: &Grid) -> bool {
    let p = new_one.min(g.pages(total) - 1);
    if p == *page {
        return false;
    }
    let n = g.per_page();
    *chosen = chosen.map(|e| (p * n + e % n).min(total - 1));
    *page = p;
    true
}

/// Where an arrow leads, among `total` positions; there has to be at least one.
fn floor_level(de: Option<usize>, page: usize, s: Arrow, total: usize, g: &Grid) -> usize {
    let (n, c, last_item) = (g.per_page(), g.column_count, total - 1);
    let Some(e) = de else { return (page * n).min(last_item) };
    let (page, row, column) = (e / n, e % n / c, e % n % c);
    let fresh = match s {
        Arrow::Left if column == 0 && page > 0 => (page - 1) * n + row * c + c - 1,
        Arrow::Left => e.saturating_sub(1),
        Arrow::Right if column + 1 == c && page < last_item / n => (page + 1) * n + row * c,
        Arrow::Right => e + 1,
        Arrow::Top if row > 0 => e - c,
        // The bottom row may be shorter.
        Arrow::Low if row + 1 < g.rows && (e + c <= last_item || last_item % n / c > row) => e + c,
        _ => e,
    };
    fresh.min(last_item)
}

fn nearest(which_ones: impl Iterator<Item = usize>, x: f32, where_to: impl Fn(usize) -> Rect) -> Option<usize> {
    which_ones.min_by(|&a, &b| (where_to(a).x - x).abs().total_cmp(&(where_to(b).x - x).abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use doca_types::{App, HitKind, LaunchpadFolder};

    impl Model {
        fn type_text(&mut self, c: char) -> bool {
            self.edit(|e| e.insert(c.encode_utf8(&mut [0; 4]), 64))
        }
        fn erase(&mut self, word: bool) -> bool {
            self.edit(|e| e.erase(false, word))
        }
    }

    #[test]
    fn moving_the_cursor_does_not_search_again() {
        let mut m = com(40);
        "app 1".chars().for_each(|c| assert!(m.type_text(c)));
        m.chosen = Some(3);
        assert!(m.edit(TextEdit::select_all) && m.chosen == Some(3) && m.query.selected() == "app 1");
        assert!(m.type_text(' ') && m.query.text.is_empty() && !m.searching());
        assert!(m.edit(TextEdit::undo) && m.query.text == "app 1" && m.chosen == Some(0));
    }

    fn hit(id: &str, kind: HitKind) -> Hit {
        Hit { id: id.into(), title: id.into(), detail: String::new(), kind, icon: None }
    }
    /// One calculation, `c` settings and `a` files.
    fn several(c: usize, a: usize) -> Vec<Hit> {
        let many = |n: usize, p: &'static str, t| (0..n).map(move |i| hit(&format!("{p}{i}"), t));
        std::iter::once(hit("conta", HitKind::Calc)).chain(many(c, "c", HitKind::SettingPage)).chain(many(a, "a", HitKind::File)).collect()
    }

    #[test]
    fn hits_for_old_text_are_left_out() {
        let (g, mut m) = (grid(), com(40));
        "som".chars().for_each(|c| assert!(m.type_text(c)));
        assert!(m.list.is_empty() && !m.nothing && !m.up_to_date);
        assert!(!m.receive("so", &several(1, 0), &g) && m.hits.is_empty() && !m.nothing);
        assert!(m.receive("som", &[], &g) && m.nothing && m.up_to_date);
        // Keeps saying there's nothing until the next answer, and a space doesn't ask for another.
        m.type_text(' ');
        assert!(m.nothing && m.up_to_date);
        m.type_text('x');
        assert!(m.nothing && !m.up_to_date);
        assert!(m.receive("som x", &several(1, 1), &g) && !m.nothing);
        assert_eq!((m.chosen, m.hit), (None, Some(0)));
        // The old ones stay on screen while the new ones haven't arrived.
        m.erase(false);
        assert!(!m.up_to_date && m.hits.len() == 3);
        m.clear();
        assert!(m.hits.is_empty() && m.hit.is_none() && !m.nothing && !m.receive("", &several(1, 0), &g));
    }

    #[test]
    fn arrows_go_from_the_apps_to_the_hits() {
        let (g, mut m) = (grid(), com(40));
        m.type_text('a');
        m.chosen = Some(20);
        // With results, two rows fit: the twenty-first goes to the second page.
        assert!(m.receive("a", &several(4, 6), &g));
        let g = g.with_hits(true);
        assert_eq!((m.page, m.chosen, m.hit), (1, Some(20), None));
        let mut goes = |s| {
            m.move_by(s, &g);
            (m.chosen, m.hit)
        };
        assert_eq!(goes(Arrow::Low), (Some(27), None));
        assert_eq!(goes(Arrow::Low), (None, Some(0)));
        assert_eq!(goes(Arrow::Low), (None, Some(1)));
        assert_eq!(goes(Arrow::Right), (None, Some(2)));
        assert_eq!(goes(Arrow::Low), (None, Some(5)));
        assert_eq!(goes(Arrow::Left), (None, Some(4)));
        assert_eq!(goes(Arrow::Low), (None, Some(7)));
        assert_eq!(goes(Arrow::Low), (None, Some(10)));
        assert_eq!(goes(Arrow::Low), (None, Some(10)));
        assert_eq!(goes(Arrow::Right), (None, Some(10)));
        for _ in 0..4 {
            goes(Arrow::Top);
        }
        assert_eq!(goes(Arrow::Top), (Some(21), None));
        assert_eq!(m.page, 1);
    }

    #[test]
    fn the_choice_follows_the_hit() {
        let (g, mut m) = (grid(), com(3));
        "zz".chars().for_each(|c| assert!(m.type_text(c)));
        m.receive("zz", &several(2, 2), &g);
        m.hit = Some(3);
        m.replace_items(&items(&["zzz"]), &g);
        assert_eq!((m.chosen, m.hit), (None, Some(3)));
        let mut v = several(2, 2);
        v.remove(0);
        v.push(v[0].clone());
        m.receive("zz", &v, &g);
        assert_eq!((m.hit, m.hits.len()), (Some(2), 4));
        m.receive("zz", &[], &g);
        assert_eq!((m.chosen, m.hit), (Some(0), None));
    }

    fn items(names: &[&str]) -> Vec<ItemLaunchpad> {
        names.iter().map(|n| ItemLaunchpad { app: App { id: n.to_string(), name: n.to_string(), exe: None }, pinned: false, icon: None }).collect()
    }
    fn grid() -> Grid {
        Grid::new_one(1536.0, 864.0)
    }
    fn model(names: &[&str]) -> Model {
        let mut m = Model::default();
        m.replace_items(&items(names), &grid());
        m
    }
    fn com(n: usize) -> Model {
        let v: Vec<String> = (0..n).map(|i| format!("App {i}")).collect();
        model(&v.iter().map(String::as_str).collect::<Vec<_>>())
    }
    fn hits(m: &mut Model, query: &str) -> Vec<String> {
        m.clear();
        query.chars().for_each(|c| {
            m.type_text(c);
        });
        (0..m.list.len()).map(|p| m.item(p).unwrap().app.name.clone()).collect()
    }

    #[test]
    fn folders_in_the_grid_and_loose_in_the_search() {
        let (g, mut m) = (grid(), model(&["App", "Foto", "Mapa", "Nota"]));
        let ids = |m: &Model| (0..m.list.len()).map(|p| m.thing(p).unwrap().name.to_string()).collect::<Vec<_>>();
        m.chosen = Some(3);
        let set_of =
            [LaunchpadFolder { name: "Fé".into(), apps: ["Nota", "sumido", "App"].map(Into::into).into() }, LaunchpadFolder { name: "Só sumidos".into(), apps: ["x", "y"].map(Into::into).into() }];
        assert!(m.change_folders(&g, |p| p.switch(&set_of)));
        assert_eq!(ids(&m), ["Fé", "Foto", "Mapa"]);
        assert_eq!((m.chosen, m.folders.set_of()), (None, set_of.to_vec()));
        assert_eq!(m.thing(0).unwrap().apps.iter().map(|i| i.app.name.as_str()).collect::<Vec<_>>(), ["Nota", "App"]);
        let id = m.id(0).unwrap().to_string();
        assert!(m.open_folder(&id, true) && m.opened.is_some());
        m.move_by(Arrow::Right, &g);
        m.move_by(Arrow::Right, &g);
        assert_eq!((m.opened.as_ref().unwrap().chosen, m.chosen), (Some(1), None));
        // Typing closes the folder and finds the app that's in it.
        m.type_text('n');
        assert!(m.opened.is_none() && !m.open_folder(&id, false));
        assert_eq!(ids(&m), ["Nota"]);
        m.clear();
        // A missing app comes back and is still in the folder; with none installed, the folder doesn't show.
        m.replace_items(&items(&["App", "Foto", "sumido"]), &g);
        assert_eq!((ids(&m), m.thing(0).unwrap().apps.len()), (vec!["Fé".into(), "Foto".to_string()], 2));
        m.open_folder(&id, false);
        m.replace_items(&items(&["Foto"]), &g);
        assert!(m.opened.is_none() && ids(&m) == ["Foto"] && m.folders.set_of() == set_of);
    }

    #[test]
    fn pages_and_arrows_inside_the_folder() {
        let (g, mut m) = (grid(), com(40));
        let apps = (0..32).map(|i| format!("App {i}")).collect();
        m.change_folders(&g, |p| p.switch(&[LaunchpadFolder { name: "Muitos".into(), apps }]));
        let id = m.id(8).unwrap().to_string();
        assert!(m.open_folder(&id, false));
        assert!(m.switch_to(1, &g) && m.current_page() == 1 && m.page == 0);
        m.move_by(Arrow::Low, &g);
        assert_eq!(m.opened.as_ref().unwrap().chosen, Some(15));
        m.move_by(Arrow::Left, &g);
        assert_eq!(m.current_page(), 0);
        assert!(m.switch_to(9, &g) && m.current_page() == 2);
        m.change_folders(&g, |p| (0..20).all(|i| p.remove(&format!("App {i}"))));
        assert_eq!(m.current_page(), 0);
    }

    #[test]
    fn without_accents_or_capitals() {
        assert_eq!(simplify("Configurações É Ñ Ü ç"), "configuracoes e n u c");
        assert_eq!(simplify(""), "");
        let mut m = model(&["Câmera", "Relógio"]);
        assert_eq!(hits(&mut m, "CAMERA"), ["Câmera"]);
        assert_eq!(hits(&mut m, "relóg"), ["Relógio"]);
        assert_eq!(hits(&mut m, "Rélo"), ["Relógio"]);
        let mut m = model(&["カメラ", "ガメラ"]);
        assert_eq!(hits(&mut m, "ガメラ"), ["ガメラ", "カメラ"]);
    }

    #[test]
    fn start_of_the_name_then_of_a_word_then_the_middle() {
        let mut m = model(&["Barcode", "Visual Code", "Codecs", "Code", "Bloco (code)"]);
        assert_eq!(hits(&mut m, "code"), ["Codecs", "Code", "Visual Code", "Bloco (code)", "Barcode"]);
        assert_eq!(m.chosen, Some(0));
        assert_eq!(hits(&mut m, "visual c"), ["Visual Code"]);
        assert!(hits(&mut m, "xyz").is_empty());
        assert_eq!(m.chosen, None);
        // The middle match shows up earlier, but the word further on is worth more.
        assert_eq!(rating("barco arco", "arco"), Some(1));
    }

    #[test]
    fn words_out_of_order_and_one_wrong_letter() {
        let mut m = model(&["Calculadora", "Studio Code", "Visual Studio Code", "Spotify"]);
        assert_eq!(hits(&mut m, "studio code"), ["Studio Code", "Visual Studio Code"]);
        assert_eq!(hits(&mut m, "code vis"), ["Visual Studio Code"]);
        for correct_from in ["spitify", "sptify", "spootify", "psotify", "sopti", "spotifyy"] {
            assert_eq!(hits(&mut m, correct_from).len(), usize::from(correct_from != "psotify"), "{correct_from}");
        }
        assert_eq!(hits(&mut m, "vusual code"), ["Visual Studio Code"]);
        assert!(hits(&mut m, "spx").is_empty(), "too short to guess");
        assert!(hits(&mut m, "spatula").is_empty());
    }

    #[test]
    fn erasing_a_letter_and_a_word() {
        let mut m = com(40);
        "app 1é".chars().for_each(|c| assert!(m.type_text(c)));
        assert!(m.list.is_empty());
        assert!(m.erase(false) && m.query.text == "app 1");
        assert!(m.erase(true) && m.query.text == "app ");
        assert!(m.erase(true) && m.query.text.is_empty() && m.list.len() == 40 && m.chosen.is_none());
        assert!(!m.erase(false) && !m.type_text(' ') && !m.type_text('\r'));
    }

    #[test]
    fn arrows_walk_and_turn_the_page() {
        let (g, mut m) = (grid(), com(80));
        let mut goes = |de: usize, s| {
            m.chosen = Some(de);
            m.move_by(s, &g);
            (m.chosen.unwrap(), m.page)
        };
        assert_eq!(goes(0, Arrow::Right), (1, 0));
        assert_eq!(goes(0, Arrow::Left), (0, 0));
        assert_eq!(goes(13, Arrow::Right), (42, 1));
        assert_eq!(goes(42, Arrow::Left), (13, 0));
        assert_eq!(goes(34, Arrow::Right), (63, 1));
        assert_eq!(goes(69, Arrow::Right), (79, 2));
        assert_eq!(goes(8, Arrow::Top), (1, 0));
        assert_eq!(goes(1, Arrow::Top), (1, 0));
        assert_eq!(goes(30, Arrow::Low), (30, 0));
        // Last page: 70 to 79, with three in the second row.
        assert_eq!(goes(75, Arrow::Low), (79, 2));
        assert_eq!(goes(78, Arrow::Low), (78, 2));
        assert_eq!(goes(76, Arrow::Right), (77, 2));
        assert_eq!(goes(79, Arrow::Right), (79, 2));
        m.chosen = None;
        m.switch_to(1, &g);
        m.move_by(Arrow::Low, &g);
        assert_eq!(m.chosen, Some(35));
        com(0).move_by(Arrow::Low, &g);
    }

    #[test]
    fn pages_stop_at_the_ends_and_carry_the_choice() {
        let (g, mut m) = (grid(), com(80));
        m.chosen = Some(34);
        assert!(m.switch_to(99, &g));
        assert_eq!((m.page, m.chosen), (2, Some(79)));
        assert!(!m.switch_to(3, &g));
        assert!(!com(0).switch_to(1, &g));
    }

    #[test]
    fn new_items_do_not_lose_query_page_or_choice() {
        let (g, mut m) = (grid(), com(80));
        m.switch_to(2, &g);
        m.chosen = Some(72);
        let mut v = m.items.clone();
        v.insert(0, items(&["Aaa"]).remove(0));
        v.push(v[3].clone());
        m.replace_items(&v, &g);
        assert_eq!((m.page, m.items.len(), m.item(m.chosen.unwrap()).unwrap().app.name.as_str()), (2, 81, "App 72"));
        m.replace_items(&v[..10], &g);
        assert_eq!((m.page, m.chosen), (0, None));
        m.type_text('a');
        m.replace_items(&v, &g);
        assert_eq!((m.query.text.as_str(), m.chosen), ("a", Some(0)));
    }
}
