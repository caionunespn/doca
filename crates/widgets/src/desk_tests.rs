//! With real windows and made-up pointer messages, which don't touch the person's pointer.
use super::*;
use crate::models;
use std::collections::BTreeMap;
use windows::Win32::System::WinRT::*;

struct Table {
    desk: Desk,
    said: Rc<RefCell<Vec<WidgetAction>>>,
    items: Vec<Item>,
    _queue: windows::System::DispatcherQueueController,
}

fn item(key: u32, id: &str, full: bool) -> Item {
    Item::new(&Placed { key, item: id.into(), full, leaves_doca: false, options: BTreeMap::new() }, models::get(id).unwrap()).unwrap()
}

fn table(ids: &[&str]) -> Table {
    std::mem::forget(Dpi::fresh());
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }) }
            .unwrap();
    let gfx = Rc::new(Gfx::new().unwrap());
    let said = Rc::new(RefCell::new(vec![]));
    let s = said.clone();
    let manner = Manner { appearance: Appearance::default(), texture: Texture::Smooth };
    let desk = Desk::new(&gfx, manner, Data::sample().status, None, Board::default(), Rc::new(move |a| s.borrow_mut().push(a))).unwrap();
    let items: Vec<Item> = ids.iter().enumerate().map(|(i, id)| item(i as u32 + 2, id, true)).collect();
    desk.show(items.clone(), None);
    Table { desk, said, items, _queue }
}

impl Table {
    fn board(&self) -> Board {
        self.desk.0.st.borrow().board.clone()
    }
    /// The window of a widget and its middle, on screen.
    fn of(&self, key: u32) -> (HWND, (i32, i32)) {
        let s = self.desk.0.st.borrow();
        let (g, w) = s.widget(key).unwrap();
        let mut r = RECT::default();
        unsafe { GetWindowRect(g.hand, &mut r) }.unwrap();
        let k = s.screens[g.screen].scale;
        let middle = |a: i32, b: i32, n: i32| ((a - b) as f32 * k) as i32 + (n as f32 * k / 2.0) as i32;
        // Near the corner, where no model has a button.
        (g.hand, (r.left + middle(w.area.x, g.bounds.x, 12), r.top + middle(w.area.y, g.bounds.y, 12)))
    }
    fn send(&self, h: HWND, m: u32, p: (i32, i32)) {
        let mut q = POINT { x: p.0, y: p.1 };
        let _ = unsafe { ScreenToClient(h, &mut q) };
        unsafe { SendMessageW(h, m, None, Some(LPARAM((q.x & 0xffff | q.y << 16) as isize))) };
    }
    fn drag(&self, key: u32, by: (i32, i32)) {
        let (h, p) = self.of(key);
        self.send(h, WM_LBUTTONDOWN, p);
        self.send(h, WM_MOUSEMOVE, (p.0 + by.0.signum() * 8, p.1 + by.1.signum() * 8));
        self.send(self.desk.center(), WM_MOUSEMOVE, (p.0 + by.0, p.1 + by.1));
    }
    fn let_go(&self) {
        self.desk.0.put_down(true);
        let _ = unsafe { ReleaseCapture() };
    }
    fn area(&self, key: u32) -> Area {
        self.desk.0.st.borrow().widget(key).unwrap().1.area
    }
    fn scale(&self) -> f32 {
        self.desk.0.st.borrow().screens[0].scale
    }
}

#[test]
fn a_drag_moves_and_says_where() {
    let t = table(&["clock"]);
    let (before, k) = (t.area(2), t.scale());
    t.said.borrow_mut().clear();
    // To the middle of the screen, away from the edges that pull.
    let size = t.desk.0.st.borrow().screens[0].size;
    let by = (size.0 / 2 - before.x - before.w / 2 - 37, size.1 / 2 - before.y - before.h / 2 + 41);
    t.drag(2, ((by.0 as f32 * k) as i32, (by.1 as f32 * k) as i32));
    t.let_go();
    let now = t.area(2);
    assert!((now.x - before.x - by.0).abs() <= 9 && (now.y - before.y - by.1).abs() <= 9, "{before:?} {by:?} {now:?}");
    assert_eq!(t.said.borrow().last(), Some(&WidgetAction::Blocks));
}

#[test]
fn removing_the_leader_leaves_the_other_where_it_was() {
    let t = table(&["calendar", "clock"]);
    let mut b = t.board();
    b.get_mut(3).unwrap().place = Place::Held { to: 2, flank: Flank::Left, along: Along { align: Align::Middle, off: 0 } };
    t.desk.show(t.items.clone(), Some(&b));
    let before = t.area(3);
    assert!(touches(before, t.area(2)).is_some());
    t.desk.show(t.items[1..].to_vec(), None);
    assert_eq!(t.area(3), before);
}

#[test]
fn a_short_slip_is_not_a_drag() {
    let t = table(&["clock"]);
    let before = t.board();
    let (h, p) = t.of(2);
    t.send(h, WM_LBUTTONDOWN, p);
    t.send(h, WM_MOUSEMOVE, (p.0 + 3, p.1 + 3));
    t.send(h, WM_LBUTTONUP, (p.0 + 3, p.1 + 3));
    assert!(t.desk.0.st.borrow().carry.is_none());
    assert_eq!(t.board(), before);
}

#[test]
fn near_another_it_attaches_and_leaves_by_dragging() {
    let t = table(&["clock", "battery"]);
    let (a, b, k) = (t.area(2), t.area(3), t.scale());
    // To its left side, almost touching.
    let to = ((a.x - b.w - 6 - b.x) as f32 * k, (a.y + 4 - b.y) as f32 * k);
    t.drag(3, (to.0 as i32, to.1 as i32));
    assert!(t.desk.0.st.borrow().carry.as_ref().unwrap().hook.is_some());
    t.let_go();
    assert_eq!(t.board().group(2), [2, 3]);
    assert_eq!(t.desk.windows().len(), 1);
    assert!(touches(t.area(3), t.area(2)).is_some());
    // The one that isn't the leader leaves alone.
    let other = if t.board().lead(2) == 2 { 3 } else { 2 };
    t.drag(other, (0, (320.0 * k) as i32));
    t.let_go();
    assert_eq!(t.board().group(2), [2]);
    assert_eq!(t.desk.windows().len(), 2);
}

#[test]
fn esc_puts_it_back_where_it_was() {
    let t = table(&["clock"]);
    let (h, _) = t.of(2);
    let (mut a, mut b) = (RECT::default(), RECT::default());
    unsafe { GetWindowRect(h, &mut a) }.unwrap();
    let before = t.board();
    t.drag(2, (-300, 200));
    let (h, _) = t.of(2);
    unsafe { SendMessageW(h, WM_KEYDOWN, Some(WPARAM(VK_ESCAPE.0 as usize)), None) };
    let _ = unsafe { ReleaseCapture() };
    unsafe { GetWindowRect(t.of(2).0, &mut b) }.unwrap();
    assert_eq!((t.board(), b), (before, a));
}

#[test]
fn over_another_it_goes_back() {
    let t = table(&["calendar", "notes"]);
    let (before, a, b, k) = (t.board(), t.area(2), t.area(3), t.scale());
    t.drag(3, (((a.x + 40 - b.x) as f32 * k) as i32, ((a.y + 40 - b.y) as f32 * k) as i32));
    t.desk.0.st.borrow_mut().carry.as_mut().unwrap().hook = None;
    t.let_go();
    assert_eq!(t.board(), before);
}

#[test]
fn repaints_only_what_changed_and_nothing_while_paused() {
    let t = table(&["clock", "usage", "notes"]);
    t.desk.0.refresh();
    let hour = |h: &str| {
        let mut s = t.desk.0.st.borrow_mut();
        s.data.status.hour = h.into();
    };
    assert_eq!(t.desk.0.refresh(), 0);
    hour("03:21");
    assert_eq!(t.desk.0.refresh(), 1);
    t.desk.pause(true);
    hour("03:22");
    assert_eq!(t.desk.0.refresh(), 0);
    t.desk.pause(false);
    assert_eq!(t.desk.0.refresh(), 0);
    t.desk.rest(true);
    hour("03:21");
    assert_eq!(t.desk.0.refresh(), 0);
    hour("03:22");
    t.desk.rest(false);
    let s = t.desk.0.st.borrow();
    assert!(spoken(&s.widget(2).unwrap().1.places).contains("03:22"));
}

#[test]
fn only_the_groups_that_changed_are_redone_and_none_is_left_behind() {
    let t = table(&["clock", "usage"]);
    let (a, b) = (t.of(2).0, t.of(3).0);
    let mut items = t.items.clone();
    items[1].full = false;
    t.desk.show(items.clone(), None);
    assert_eq!(t.of(2).0, a);
    assert_ne!(t.of(3).0, b);
    assert!(!unsafe { IsWindow(Some(b)) }.as_bool());
    items.remove(1);
    t.desk.show(items, None);
    assert_eq!(t.desk.windows().len(), 1);
    let center = t.desk.center();
    drop(t.desk);
    for h in [a, center] {
        assert!(!unsafe { IsWindow(Some(h)) }.as_bool());
    }
}

#[test]
fn the_song_buttons_answer_and_the_reader_hears_them() {
    let t = table(&["music"]);
    t.desk.data(|d| d.music = Data::sample().music);
    let (h, _) = t.of(2);
    let view = t.desk.0.heard(h).unwrap();
    let play = view.parts.iter().find(|p| p.name == doca_i18n::t("Pausar")).unwrap();
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.unwrap();
    let p = (r.left + (play.area.x + play.area.w / 2.0) as i32, r.top + (play.area.y + play.area.h / 2.0) as i32);
    t.said.borrow_mut().clear();
    t.send(h, WM_LBUTTONDOWN, p);
    t.send(h, WM_LBUTTONUP, p);
    assert_eq!(*t.said.borrow(), [WidgetAction::Music(PieceAction::Play)]);
}

#[test]
fn a_saved_place_survives_what_comes_before_the_widgets() {
    let t = table(&["clock"]);
    let mut b = t.board();
    b.get_mut(2).unwrap().below = false;
    let manner = Manner { appearance: Appearance::default(), texture: Texture::Smooth };
    let said = Rc::new(Cell::new(0));
    let s = said.clone();
    let desk = Desk::new(&t.desk.0.gfx, manner, Data::sample().status, None, b.clone(), Rc::new(move |_| s.set(s.get() + 1))).unwrap();
    // The screen and the dock are ready before the widgets.
    desk.rebuild(manner);
    desk.around(&[(t.desk.0.st.borrow().screens[0].handle, DOCK, RECT { left: 0, top: 0, right: 90, bottom: 20 })]);
    assert_eq!((said.get(), desk.windows().len(), desk.board()), (0, 0, b.clone()));
    desk.show(t.items.clone(), None);
    assert_eq!(desk.board().get(2), b.get(2));
}

#[test]
fn a_group_keeps_its_shape_on_a_screen_of_another_scale() {
    let screen = |at, scale| Screen { id: String::new(), handle: 0, at, size: (1920, 1080), scale };
    let a = |x, y| Area { x, y, w: 100, h: 60 };
    let held = [(2, a(1800, 40)), (3, a(1900, 40)), (4, a(1800, 100))];
    let there = carried(&screen((0, 0), 1.0), &screen((1920, 0), 2.0), &held, (320, 60));
    assert_eq!(there, [(2, a(100, 50)), (3, a(200, 50)), (4, a(100, 110))]);
}

/// Drags a widget to where its corner would be at `to`, in logical pixels, and says where its window went.
fn carry(t: &Table, key: u32, to: (i32, i32)) -> RECT {
    let (a, k) = (t.area(key), t.scale());
    t.drag(key, (((to.0 - a.x) as f32 * k).round() as i32, ((to.1 - a.y) as f32 * k).round() as i32));
    shown(t, key)
}
fn shown(t: &Table, key: u32) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(t.of(key).0, &mut r) }.unwrap();
    r
}

#[test]
fn it_sticks_to_the_edges_while_in_the_hand() {
    let t = table(&["clock"]);
    let (a, q) = (t.area(2), t.desk.0.st.borrow().screens[0].clone());
    let put = |x: i32, y: i32| pixels(&q, Area { x, y, ..a });
    let corner = |r: RECT| (r.left, r.top);
    // Near the corner, still held: already in place, and dropping it changes nothing.
    assert_eq!(corner(carry(&t, 2, (24 + 18, 24 + 15))), corner(put(24, 24)));
    t.let_go();
    assert_eq!((t.area(2).x, t.area(2).y, corner(shown(&t, 2))), (24, 24, corner(put(24, 24))));
    // Past the edge it stays on the screen; pulled away, it lets go.
    // Far from the middle, which pulls too.
    let low = q.size.1 / 4;
    assert_eq!(corner(carry(&t, 2, (-60, low))), corner(put(4, low)));
    let from = t.desk.0.st.borrow().carry.as_ref().unwrap().from;
    t.send(t.desk.center(), WM_MOUSEMOVE, (from.0 + (200.0 * q.scale) as i32, from.1 + (200.0 * q.scale) as i32));
    let r = shown(&t, 2);
    assert!((r.left - put(224, 224).left).abs() <= 2 && (r.top - put(224, 224).top).abs() <= 2, "{r:?}");
    t.let_go();
}

/// Each one attached to that side of the one before.
fn attached(ids: &[&str], flank: Flank) -> Table {
    let t = table(ids);
    let mut b = t.board();
    for i in &t.items[1..] {
        b.get_mut(i.key).unwrap().place = Place::Held { to: i.key - 1, flank, along: Along { align: Align::Start, off: 0 } };
    }
    t.desk.show(t.items.clone(), Some(&b));
    assert_eq!(t.desk.windows().len(), 1);
    t
}

#[test]
fn whoever_stays_gets_a_window_of_its_size() {
    for flank in [Flank::Above, Flank::Below, Flank::Left, Flank::Right] {
        let t = attached(&["clock", "battery"], flank);
        t.drag(3, (-300, 40));
        t.let_go();
        for key in [2, 3] {
            let (r, p) = (shown(&t, key), pixels(&t.desk.0.st.borrow().screens[0], t.area(key)));
            assert!((r.right - r.left - p.right + p.left).abs() <= 1 && (r.bottom - r.top - p.bottom + p.top).abs() <= 1, "{key}: {r:?} {p:?}");
        }
    }
}

#[test]
fn a_monitor_that_left_takes_no_one_along() {
    let t = table(&["clock"]);
    t.desk.0.st.borrow_mut().groups[0].screen = 7;
    t.desk.rebuild(Manner { appearance: Appearance::default(), texture: Texture::Smooth });
    assert_eq!((t.desk.windows().len(), t.desk.0.st.borrow().groups[0].screen), (1, 0));
}

#[test]
fn moving_alone_keeps_the_window_and_what_is_painted() {
    let t = table(&["clock", "battery"]);
    let (h, k) = (t.of(2).0, t.scale());
    t.drag(2, (-(400.0 * k) as i32, (260.0 * k) as i32));
    t.let_go();
    assert_eq!(t.of(2).0, h);
    let (r, a) = (shown(&t, 2), t.area(2));
    let p = pixels(&t.desk.0.st.borrow().screens[0], a);
    assert_eq!((r.left, r.top), (p.left, p.top));
}

#[test]
#[ignore = "a measure: run in release"]
fn how_long_a_move_takes() {
    let t = table(&["clock", "calendar", "music", "battery"]);
    let (_, p) = t.of(2);
    t.drag(2, (-400, 200));
    for (what, x) in [("free", -500), ("near another", 0)] {
        let mut all: Vec<f32> = (0..120)
            .map(|i| {
                let s = std::time::Instant::now();
                t.send(t.desk.center(), WM_MOUSEMOVE, (p.0 + x + i % 9, p.1 + 20 + i % 7));
                s.elapsed().as_secs_f32() * 1000.0
            })
            .collect();
        all.sort_by(f32::total_cmp);
        println!("{what}: median {:.2} ms, worst {:.2} ms", all[60], all[119]);
    }
    // What the person sees: one move per frame, going around.
    for what in ["alone", "moving"] {
        let mut all: Vec<f32> = (0..300)
            .map(|i| {
                let s = std::time::Instant::now();
                if what == "moving" {
                    t.send(t.desk.center(), WM_MOUSEMOVE, (p.0 - 700 + i * 2, p.1 + 200 + i % 90));
                }
                let _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() };
                s.elapsed().as_secs_f32() * 1000.0
            })
            .collect();
        all.sort_by(f32::total_cmp);
        println!("frame, {what}: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms", all[150], all[285], all[299]);
    }
    t.let_go();
    drop(t);
    println!("alone:");
    let t = table(&["clock"]);
    t.drag(2, (-400, 200));
    t.let_go();
    how_long_to_pick_up(&t, 2);
    drop(t);
    // Out of the group and back to it.
    println!("attached to others:");
    how_long_to_pick_up(&attached(&["clock", "music", "battery"], Flank::Below), 4);
}
fn how_long_to_pick_up(t: &Table, key: u32) {
    let (mut picks, mut drops) = (vec![], vec![]);
    for i in 0..20 {
        let s = std::time::Instant::now();
        t.drag(key, if i % 2 == 0 { (-600, 60) } else { (600, -60) });
        picks.push(s.elapsed().as_secs_f32() * 1000.0);
        let s = std::time::Instant::now();
        t.let_go();
        drops.push(s.elapsed().as_secs_f32() * 1000.0);
    }
    for (what, v) in [("pick up", &mut picks), ("drop", &mut drops)] {
        v.sort_by(f32::total_cmp);
        println!("{what}: median {:.1} ms, worst {:.1} ms", v[10], v[19]);
    }
}
