//! Spaces: save what's open and rebuild it later.
use crate::state::{plate, State, SIDE};
use doca_i18n::{t, tf};
use doca_types::{group_up, App, Image, ItemDock, SavedWindow, Space, Window, WindowMode, WindowPlacement};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::channel, Arc};
use std::time::{Duration, Instant};

const MAX_SPACES: usize = 20;
const MAX_WINDOWS: usize = 40;
/// How long to wait for the window of a program that was opened.
const DELAY: Duration = Duration::from_secs(15);
/// Many programs put their window back where it was right after showing it: the position is checked once more.
const SETTLES: Duration = Duration::from_millis(1500);
/// One that opens several windows at once, like a browser, gets this time before being called again.
const BREATH: Duration = Duration::from_secs(2);

/// What's open now, the front one first.
pub fn open_ones(items: &[ItemDock]) -> Vec<SavedWindow> {
    let saved = |j: Window| Some(SavedWindow { app: items.iter().find(|i| i.windows.contains(&j))?.app.clone(), placement: doca_windows::placement(j)? });
    doca_windows::in_z_order().into_iter().filter_map(saved).take(MAX_WINDOWS).collect()
}

impl State {
    /// The ones from the file. A pinned icon whose space no longer exists leaves the dock.
    pub fn bring_spaces(&mut self, mut spaces: Vec<Space>) {
        spaces.truncate(MAX_SPACES);
        spaces.iter_mut().for_each(|e| e.windows.truncate(MAX_WINDOWS));
        self.pinned_apps.retain(|a| !a.space() || spaces.iter().any(|e| e.app().id == a.id));
        self.spaces = spaces;
    }
    pub fn space(&self, id: &str) -> Option<&Space> {
        self.spaces.iter().find(|e| e.app().id == id)
    }
    pub fn save_space(&mut self, windows: Vec<SavedWindow>) -> Result<(), String> {
        if self.spaces.len() >= MAX_SPACES {
            return Err(tf("Já há {} espaços. Apague um para salvar outro.", &[&MAX_SPACES]));
        }
        any_one(&windows)?;
        let free = |used: &dyn Fn(u32) -> bool| (1..).find(|n| !used(*n)).unwrap_or(0);
        let id = free(&|n| self.spaces.iter().any(|e| e.id == n));
        let n = free(&|n| self.spaces.iter().any(|e| e.name == tf("Espaço {}", &[&n])));
        let e = Space { id, name: tf("Espaço {}", &[&n]), windows };
        self.pinned_apps.push(e.app());
        self.spaces.push(e);
        Ok(())
    }
    pub fn update_space(&mut self, id: &str, windows: Vec<SavedWindow>) -> Result<(), String> {
        any_one(&windows)?;
        if let Some(e) = self.spaces.iter_mut().find(|e| e.app().id == id) {
            e.windows = windows;
        }
        Ok(())
    }
    pub fn rename_space(&mut self, id: &str, name: &str) {
        if let Some(e) = self.spaces.iter_mut().find(|e| e.app().id == id) {
            e.name = name.into();
        }
        if let Some(a) = self.pinned_apps.iter_mut().find(|a| a.id == id) {
            a.name = name.into();
        }
    }
    pub fn delete_space(&mut self, id: &str) {
        self.spaces.retain(|e| e.app().id != id);
        self.thumbnails.remove(id);
        self.unpin(id);
    }
}

fn any_one(windows: &[SavedWindow]) -> Result<(), String> {
    if windows.is_empty() {
        return Err(t("Não há nenhuma janela aberta para guardar.").into());
    }
    Ok(())
}

/// While it exists, a rebuild is in progress.
pub struct Busy(pub Arc<AtomicBool>);
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Program<'a> {
    app: &'a App,
    /// When to open it, if by then a window is still missing; `None` once opened.
    opens: Option<Instant>,
    gives_up: Instant,
    /// How many more times it can be opened: one that closes right after opening doesn't hang the rebuild.
    times_n: usize,
    gave_up: bool,
}

/// Puts each window of the space in place, opening what isn't open, and returns the programs that were missing. Slow:
/// call off the UI thread.
pub fn reassemble(e: &Space, pinned_apps: &[App], installed: &[App], open: fn(&App) -> Result<(), String>) -> Vec<String> {
    let start = Instant::now();
    let mut programs: Vec<Program> = vec![];
    for j in &e.windows {
        if !programs.iter().any(|p| p.app.id == j.app.id) {
            programs.push(Program { app: &j.app, opens: Some(start), gives_up: start, times_n: times_n(&e.windows, &j.app.id), gave_up: false });
        }
    }
    let mut posted: Vec<Option<Window>> = vec![None; e.windows.len()];
    let mut were_missing: Vec<String> = vec![];
    // The ones opened here and when to check their position.
    let mut new_ones: Vec<(usize, Option<Instant>)> = vec![];
    let (sender, errors) = channel::<String>();
    let mut first_one = true;
    loop {
        let alive_ones = doca_windows::enumerate_all();
        let groups = group_up(pinned_apps, installed, &alive_ones);
        // It was the program's splash screen: the real one is still coming.
        new_ones.retain(|(i, _)| {
            let is_alive = posted[*i].is_some_and(|j| alive_ones.iter().any(|v| v.id == j));
            if !is_alive {
                posted[*i] = None;
            }
            is_alive
        });
        let did_fail: Vec<String> = errors.try_iter().collect();
        for p in programs.iter_mut().filter(|p| !p.gave_up) {
            let remaining = |posted: &[Option<Window>]| (0..posted.len()).filter(|i| posted[*i].is_none() && e.windows[*i].app.id == p.app.id).collect::<Vec<_>>();
            let wants: Vec<_> = remaining(&posted).into_iter().map(|i| (i, &e.windows[i].placement)).collect();
            if wants.is_empty() {
                continue;
            }
            let free_ones: Vec<_> = of_program(&groups, p.app).into_iter().filter(|j| !posted.contains(&Some(*j))).filter_map(|j| Some((j, doca_windows::placement(j)?))).collect();
            let pairs = pair_up(&wants, &free_ones);
            for &(i, j) in &pairs {
                posted[i] = Some(j);
                if !doca_windows::put_back(j, &e.windows[i].placement) {
                    were_missing.push(p.app.name.clone());
                } else if !first_one {
                    new_ones.push((i, Some(Instant::now() + SETTLES)));
                }
            }
            let now = Instant::now();
            if !pairs.is_empty() && p.opens.is_none() {
                p.opens = Some(now + BREATH);
            }
            if remaining(&posted).is_empty() {
                continue;
            }
            if p.times_n > 0 && p.opens.is_some_and(|t| now >= t) {
                (p.opens, p.gives_up, p.times_n) = (None, now + DELAY, p.times_n - 1);
                // On its own thread: an administrator prompt waits for the person to answer.
                let (app, sender) = (p.app.clone(), sender.clone());
                std::thread::spawn(move || open(&app).map_err(|_| sender.send(app.id)));
            } else if (p.opens.is_none() || p.times_n == 0) && (now >= p.gives_up || did_fail.contains(&p.app.id)) {
                p.gave_up = true;
                were_missing.push(p.app.name.clone());
            }
        }
        if std::mem::take(&mut first_one) {
            doca_windows::stack_up(&in_sight(e, &posted));
        }
        for (i, when) in &mut new_ones {
            if when.is_some_and(|t| Instant::now() >= t) {
                *when = None;
                let saved = &e.windows[*i];
                if posted[*i].is_some_and(|j| !doca_windows::put_back(j, &saved.placement)) {
                    were_missing.push(saved.app.name.clone());
                }
            }
        }
        let ended = |p: &Program| p.gave_up || (0..posted.len()).all(|i| posted[i].is_some() || e.windows[i].app.id != p.app.id);
        if programs.iter().all(ended) && new_ones.iter().all(|n| n.1.is_none()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // If the person already moved to another window, theirs stays in front.
    if !new_ones.is_empty() && doca_windows::enumerate_all().iter().any(|j| j.active && posted.contains(&Some(j.id))) {
        doca_windows::stack_up(&in_sight(e, &posted));
    }
    were_missing.sort();
    were_missing.dedup();
    were_missing
}

/// Each launch may bring only one window; two more for the one that gets lost on the way.
fn times_n(windows: &[SavedWindow], id: &str) -> usize {
    windows.iter().filter(|j| j.app.id == id).count() + 2
}

fn in_sight(e: &Space, posted: &[Option<Window>]) -> Vec<Window> {
    e.windows.iter().zip(posted).filter(|(s, _)| s.placement.mode != WindowMode::Minimized).filter_map(|(_, j)| *j).collect()
}

/// The program's open windows. The id changes if it was pinned or installed another way; the executable doesn't.
fn of_program(groups: &[ItemDock], app: &App) -> Vec<Window> {
    let same_exe = |g: &&ItemDock| matches!((&g.app.exe, &app.exe), (Some(a), Some(b)) if a.as_os_str().eq_ignore_ascii_case(b));
    groups.iter().find(|g| g.app.id == app.id).or_else(|| groups.iter().find(same_exe)).map(|g| g.windows.clone()).unwrap_or_default()
}

/// Pairs each spot with a window, closest pairs first: one already in place stays there.
fn pair_up(wants: &[(usize, &WindowPlacement)], free_ones: &[(Window, WindowPlacement)]) -> Vec<(usize, Window)> {
    let distance = |a: &WindowPlacement, b: &WindowPlacement| {
        let far = (a.x - b.x).abs() + (a.y - b.y).abs() + (a.width - b.width).abs() + (a.height - b.height).abs();
        far + if a.monitor == b.monitor { 0.0 } else { 4.0 } + if a.mode == b.mode { 0.0 } else { 0.5 }
    };
    let mut pairs: Vec<_> = wants.iter().flat_map(|(i, l)| free_ones.iter().map(move |(j, where_to)| (distance(l, where_to), *i, *j))).collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut v: Vec<(usize, Window)> = vec![];
    for (_, i, j) in pairs {
        if !v.iter().any(|p| p.0 == i || p.1 == j) {
            v.push((i, j));
        }
    }
    v
}

type MadeOnes = HashMap<String, (Vec<Option<Arc<Image>>>, Space, Arc<Image>)>;

/// The space's icon; the same as before if nothing changed in it, so the dock doesn't repaint.
pub fn drawing(e: &Space, icons: &HashMap<String, Option<Arc<Image>>>, made_ones: &mut MadeOnes) -> Arc<Image> {
    let id = e.app().id;
    let pieces: Vec<_> = e.windows.iter().map(|j| icons.get(&j.app.id).cloned().flatten()).collect();
    let equal = |a: &[Option<Arc<Image>>]| a.iter().map(|i| i.as_ref().map(Arc::as_ptr)).eq(pieces.iter().map(|i| i.as_ref().map(Arc::as_ptr)));
    if let Some((_, _, made_one)) = made_ones.get(&id).filter(|(de, was, _)| was.windows == e.windows && equal(de)) {
        return made_one.clone();
    }
    let m = Arc::new(thumbnail(&e.windows, &pieces));
    made_ones.insert(id, (pieces, e.clone(), m.clone()));
    m
}

/// The layout seen from afar on the group tile: each window with its icon, monitors side by side.
fn thumbnail(windows: &[SavedWindow], icons: &[Option<Arc<Image>>]) -> Image {
    let mut bgra = plate();
    let mut put = |x: usize, y: usize, color: [f32; 3], a: f32| {
        for (d, c) in bgra[(y * SIDE + x) * 4..][..4].iter_mut().zip([color[0], color[1], color[2], 255.0]) {
            *d = (c * a + f32::from(*d) * (1.0 - a)).min(255.0) as u8;
        }
    };
    let mut monitors: Vec<&str> = windows.iter().map(|j| j.placement.monitor.as_str()).collect();
    monitors.sort_unstable();
    monitors.dedup();
    let column = 100.0 / monitors.len().max(1) as f32;
    let all_of = windows.iter().all(|j| j.placement.mode == WindowMode::Minimized);
    for (j, icon) in windows.iter().zip(icons).rev().filter(|(j, _)| all_of || j.placement.mode != WindowMode::Minimized) {
        let l = &j.placement;
        let (x, y, w, h) = if l.mode == WindowMode::Maximized { (0.0, 0.0, 1.0, 1.0) } else { (l.x, l.y, l.width, l.height) };
        let i = monitors.iter().position(|m| *m == l.monitor).unwrap_or(0);
        // A gap between neighbors, and never too small to see.
        let measurement = |v: f32, every: f32| ((v.clamp(0.0, 1.0) * every) as usize).max(16).min(every as usize).saturating_sub(2);
        let (w, h) = (measurement(w, column), measurement(h, 68.0));
        let start = |v: f32, every: f32, m: usize| ((v.clamp(0.0, 1.0) * every) as usize).min((every as usize).saturating_sub(m + 2)) + 1;
        let (x0, y0) = (14 + (column * i as f32) as usize + start(x, column, w), 30 + start(y, 68.0, h));
        for y in 0..h {
            for x in 0..w {
                let corner = |v: usize, m: usize| (5.0 - (v.min(m - 1 - v) as f32 + 0.5)).max(0.0);
                let d = corner(x, w).hypot(corner(y, h));
                let border = x == 0 || y == 0 || x == w - 1 || y == h - 1 || d > 4.0;
                put(x0 + x, y0 + y, if border { [120.0; 3] } else { [250.0; 3] }, (5.5 - d).clamp(0.0, 1.0) * 0.95);
            }
        }
        let Some(icon) = icon.as_ref().filter(|i| i.bgra.len() == SIDE * SIDE * 4) else { continue };
        let side = w.min(h).saturating_sub(4).min(40);
        for y in 0..side {
            for x in 0..side {
                let strip = |v: usize| v * SIDE / side..(v + 1) * SIDE / side;
                let n = (strip(x).len() * strip(y).len()) as f32;
                let media = |c: usize| strip(y).flat_map(|py| strip(x).map(move |px| (py * SIDE + px) * 4 + c)).map(|p| f32::from(icon.bgra[p])).sum::<f32>() / n;
                let a = media(3) / 255.0;
                if a > 0.0 {
                    // The icon comes premultiplied.
                    put(x0 + (w - side) / 2 + x, y0 + (h - side) / 2 + y, [0, 1, 2].map(|c| media(c) / a), a);
                }
            }
        }
    }
    Image { width: SIDE as u32, height: SIDE as u32, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> App {
        App { id: id.into(), name: id.into(), exe: None }
    }
    fn at_place(x: f32, monitor: &str) -> WindowPlacement {
        WindowPlacement { monitor: monitor.into(), x, y: 0.0, width: 0.5, height: 1.0, mode: WindowMode::Normal }
    }
    fn saved(id: &str, x: f32) -> SavedWindow {
        SavedWindow { app: app(id), placement: at_place(x, "m") }
    }

    #[test]
    fn free_name_limits_and_the_icon_on_the_dock() {
        let mut e = State::default();
        assert!(e.save_space(vec![]).is_err() && e.pinned_apps.is_empty());
        for _ in 0..3 {
            e.save_space(vec![saved("a", 0.0)]).unwrap();
        }
        let (one, two) = (e.pinned_apps[0].id.clone(), e.pinned_apps[1].id.clone());
        e.delete_space(&two);
        e.rename_space(&one, "Trabalho");
        assert_eq!(e.pinned_apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Trabalho", "Espaço 3"]);
        e.save_space(vec![saved("a", 0.0)]).unwrap();
        assert_eq!((e.spaces[2].name.as_str(), e.spaces[2].id), ("Espaço 1", 2));
        // Off the dock it still exists, and can come back.
        e.unpin(&one);
        e.pin_app(&one);
        assert_eq!(e.pinned_apps.last().unwrap().name, "Trabalho");
        assert!(e.update_space(&one, vec![]).is_err() && e.space(&one).unwrap().windows.len() == 1);
        while e.save_space(vec![saved("a", 0.0)]).is_ok() {}
        assert_eq!(e.spaces.len(), MAX_SPACES);
        assert!(!e.missing_icons().iter().any(App::space));
    }

    #[test]
    fn from_the_file_only_what_fits_and_exists() {
        let space = |id| Space { id, name: "x".into(), windows: vec![saved("a", 0.0); 60] };
        let mut e = State::default();
        e.pinned_apps = vec![app("a"), space(1).app(), space(99).app()];
        e.bring_spaces((1..=30).map(space).collect());
        assert_eq!((e.spaces.len(), e.spaces[0].windows.len()), (MAX_SPACES, MAX_WINDOWS));
        assert_eq!(e.pinned_apps, [app("a"), space(1).app()]);
    }

    #[test]
    fn each_place_gets_the_nearest_window() {
        let (a, b, c) = (at_place(0.0, "m"), at_place(0.5, "m"), at_place(0.5, "outro"));
        assert_eq!(pair_up(&[(0, &a), (1, &b)], &[(7, at_place(0.5, "m")), (8, at_place(0.1, "m"))]), [(1, 7), (0, 8)]);
        assert_eq!(pair_up(&[(0, &b), (1, &c)], &[(7, c.clone())]), [(1, 7)], "one is missing");
        assert_eq!(pair_up(&[(4, &a)], &[(7, c.clone()), (8, b.clone())]), [(4, 8)], "one too many");
    }

    #[test]
    fn the_program_by_id_or_else_by_executable() {
        let item = |id: &str, exe: &str, j| ItemDock {
            app: App { exe: Some(exe.into()), ..app(id) },
            pinned: false,
            windows: vec![j],
            is_active: false,
            icon: None,
            mark: Default::default(),
            buttons: vec![],
        };
        let g = [item("site", r"C:\n.exe", 1), item("navegador", r"C:\n.exe", 2)];
        assert_eq!(of_program(&g, &g[1].app), [2]);
        assert_eq!(of_program(&g, &App { exe: Some(r"c:\N.EXE".into()), ..app("antigo") }), [1]);
        assert!(of_program(&g, &app("nada")).is_empty());
    }

    #[test]
    fn the_thumbnail_shows_the_arrangement_and_is_not_redone_for_nothing() {
        let green = Arc::new(Image { width: 128, height: 128, bgra: [0, 255, 0, 255].repeat(128 * 128) });
        let icons = HashMap::from([("a".to_string(), Some(green))]);
        let mut e = Space { id: 1, name: "x".into(), windows: vec![saved("a", 0.0), saved("b", 0.5)] };
        let mut made_ones = MadeOnes::new();
        let m = drawing(&e, &icons, &mut made_ones);
        let at_place = |x: usize, y: usize| &m.bgra[(y * SIDE + x) * 4..][..3];
        assert_eq!((at_place(39, 64), at_place(64, 20)[0] < 100), (&[0, 255, 0][..], true));
        assert!(at_place(89, 64).iter().all(|c| *c > 230));
        assert!(Arc::ptr_eq(&m, &drawing(&e, &icons, &mut made_ones)));
        e.windows[0].placement.mode = WindowMode::Minimized;
        assert!(!Arc::ptr_eq(&m, &drawing(&e, &icons, &mut made_ones)));
        // Absurd positions, from a hand-edited file, don't escape the drawing.
        let bad_one = |x, width| SavedWindow { app: app("a"), placement: WindowPlacement { x, y: x, width, height: width, ..super::tests::at_place(0.0, &x.to_string()) } };
        thumbnail(&(0..MAX_WINDOWS).map(|i| bad_one(i as f32 - 9.0, i as f32 - 20.0)).collect::<Vec<_>>(), &vec![icons["a"].clone(); MAX_WINDOWS]);
    }
}
