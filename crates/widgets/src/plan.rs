//! Which widgets there are and where each one goes. No windows here.
use crate::layout::{any, area, Asks};
use doca_store::Package;
use doca_types::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Survives unplugging it.
    pub id: String,
    pub handle: isize,
    /// Its corner, in pixels.
    pub at: (i32, i32),
    /// In logical pixels.
    pub size: (i32, i32),
    pub scale: f32,
}

/// A widget the person put on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: u32,
    pub name: String,
    pub spec: WidgetSpec,
    pub full: bool,
    pub leaves_doca: bool,
    pub options: BTreeMap<String, bool>,
}

impl Item {
    pub fn new(p: &Placed, package: Package) -> Option<Item> {
        let Content::Widget(spec) = package.content else { return None };
        Some(Item { key: p.key, name: package.info.name, spec: *spec, full: p.full, leaves_doca: p.leaves_doca, options: p.options.clone() })
    }
    pub fn form(&self) -> &Form {
        if self.full {
            &self.spec.full
        } else {
            &self.spec.compact
        }
    }
    pub fn asks<'a>(&'a self, upright: bool, notes: &'a str) -> Asks<'a> {
        Asks { form: self.form(), options: &self.spec.options, chosen: &self.options, upright, notes }
    }
    pub fn size(&self, upright: bool) -> (i32, i32) {
        let (w, h) = area(self.form().size, upright);
        (w as i32, h as i32)
    }
    pub fn turns(&self) -> bool {
        let (w, h) = self.form().size.area();
        w != h
    }
    /// What of Doca this widget shows too.
    pub fn repeats(&self, upright: bool) -> Duties {
        let asks = self.asks(upright, "");
        let has = |is: &dyn Fn(&Piece) -> bool| any(&asks, is);
        let says = |wanted: &[Datum]| has(&|p| matches!(p, Piece::Text { value, .. } if bits(value).unwrap_or_default().iter().any(|b| matches!(b, Bit::Datum(d) if wanted.contains(d)))));
        let fills =
            |l: &[Level]| has(&|p| matches!(p, Piece::Bar { value } | Piece::Ring { value } if l.contains(value)) || matches!(p, Piece::Chart { values } if values.iter().any(|v| l.contains(v))));
        Duties {
            clock: says(&[Datum::Hour]),
            calendar: has(&|p| matches!(p, Piece::Month { .. })) || (says(&[Datum::Day]) && !says(&[Datum::Hour])),
            music: has(&|p| matches!(p, Piece::Button { .. } | Piece::Cover {})) || says(&[Datum::Title]),
            battery: says(&[Datum::Battery]) || fills(&[Level::Battery]),
            usage: says(&[Datum::Processor, Datum::Memory]) || fills(&[Level::Processor, Level::Memory]),
        }
    }
    /// Lying or standing.
    fn uses(&self, is: &dyn Fn(&Piece) -> bool) -> bool {
        [false, true].iter().any(|u| any(&self.asks(*u, ""), is))
    }
    pub fn has_notes(&self) -> bool {
        self.uses(&|p| matches!(p, Piece::Notes {}))
    }
    pub fn has_devices(&self) -> bool {
        self.uses(&|p| matches!(p, Piece::Devices {}))
    }
    /// Shows how far the song is, which changes by itself.
    pub fn follows_song(&self) -> bool {
        self.uses(&|p| matches!(p, Piece::Bar { value: Level::Position } | Piece::Ring { value: Level::Position }) || matches!(p, Piece::Text { value, .. } if value.contains("{music.position}")))
    }
}

/// What the bar and the panel stop showing, because a widget does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Duties {
    pub clock: bool,
    pub calendar: bool,
    pub music: bool,
    pub battery: bool,
    pub usage: bool,
}

/// Each one with whether it stands.
pub fn duties<'a>(items: impl IntoIterator<Item = (&'a Item, bool)>) -> Duties {
    items.into_iter().filter(|i| i.0.leaves_doca).map(|(i, upright)| i.repeats(upright)).fold(Duties::default(), |a, b| Duties {
        clock: a.clock || b.clock,
        calendar: a.calendar || b.calendar,
        music: a.music || b.music,
        battery: a.battery || b.battery,
        usage: a.usage || b.usage,
    })
}

/// Whether a widget starts by taking its part out of Doca. A maximized window covers the widgets, and without the time
/// or the battery the person would be lost.
pub fn starts_leaving(i: &Item) -> bool {
    let r = i.repeats(false);
    r.calendar || r.music || r.usage
}

/// The room left between the dock and a widget attached to it.
pub const DOCK_GAP: i32 = 6;

/// Where everything is on each screen, with the dock and the bar where they already are. Puts the new ones in the
/// board, takes out the ones that are gone, and answers also which didn't find room.
pub fn settle(board: &mut Board, items: &[Item], screens: &[Screen], fixed: &[(usize, u32, Area)]) -> (Vec<Spots>, Vec<u32>) {
    let Some(first) = screens.first() else { return (vec![], vec![]) };
    // Each monitor may have its dock, and the widgets hold on to the first one: the others only take their room. One
    // on a monitor just unplugged is still in the list until the docks say where they are now.
    let (mut held, mut others) = (vec![], vec![]);
    for f in fixed.iter().filter(|f| f.0 < screens.len()) {
        let known = held.iter().any(|h: &(usize, u32, Area)| h.1 == f.1);
        if known { &mut others } else { &mut held }.push(*f);
    }
    let fixed = held;
    let sizes: BTreeMap<u32, (i32, i32)> = fixed.iter().map(|f| (f.1, (f.2.w, f.2.h))).collect();
    let size = |b: &Block| items.iter().find(|i| i.key == b.key).map(|i| i.size(b.upright)).or_else(|| sizes.get(&b.key).copied()).unwrap_or_default();
    board.mend(&first.id);
    let gone: Vec<u32> = board.0.iter().map(|b| b.key).filter(|k| *k > BAR && items.iter().all(|i| i.key != *k)).collect();
    for k in gone {
        let on = screens.iter().map(|s| (s, board.solve(&s.id, s.size, &size))).find(|(_, v)| v.iter().any(|p| p.0 == k));
        let (s, spots) = on.unwrap_or((first, vec![]));
        board.remove(k, &s.id, s.size, &spots);
    }
    for (s, key, a) in &fixed {
        if board.get(*key).is_none() {
            let middle = Along { align: Align::Middle, off: 0 };
            board.0.push(Block { key: *key, place: Place::Free { monitor: screens[*s].id.clone(), x: middle, y: middle }, upright: a.h > a.w, below: false, reserves: false });
        }
        board.loosen(*key, &screens[*s].id, screens[*s].size, *a);
    }

    // On a monitor that isn't there, or attached to a dock that isn't: it shows on the main one, and the board
    // remembers where it was.
    let mut now = board.clone();
    let there: Vec<u32> = fixed.iter().map(|f| f.1).collect();
    now.0.retain(|b| b.key > BAR || there.contains(&b.key));
    let mut guests = vec![];
    let keys: Vec<u32> = now.0.iter().map(|b| b.key).collect();
    for b in &mut now.0 {
        let end = Along { align: Align::End, off: -24 };
        match &mut b.place {
            Place::Held { to, .. } if !keys.contains(to) => {
                b.place = Place::Free { monitor: first.id.clone(), x: end, y: end };
                guests.push(b.key);
            }
            Place::Free { monitor, .. } if screens.iter().all(|s| s.id != *monitor) => {
                *monitor = first.id.clone();
                guests.push(b.key);
            }
            _ => {}
        }
    }
    let mut spots: Vec<Spots> = screens.iter().map(|s| now.solve(&s.id, s.size, &size)).collect();
    for (i, s) in screens.iter().enumerate() {
        // The dock's groups first: the others give way.
        let mut roots: Vec<u32> = now.0.iter().map(|b| b.key).filter(|k| now.root(*k) == *k && spots[i].iter().any(|p| p.0 == *k)).collect();
        roots.sort_by_key(|k| now.lead(*k) > BAR);
        let docks: Vec<Area> = others.iter().filter(|f| f.0 == i).map(|f| f.2).collect();
        let mut taken = docks.clone();
        for r in roots {
            let g = now.group(r);
            let mine: Vec<Area> = spots[i].iter().filter(|p| g.contains(&p.0)).map(|p| p.1).collect();
            let covers = |v: &[Area]| v.iter().any(|a| taken.iter().any(|t| overlap(*a, *t)));
            let mut moved = mine.clone();
            if r > BAR && covers(&mine) {
                let whole = Area::around(mine.iter().copied());
                let everyone: Vec<Area> = spots[i].iter().filter(|p| !g.contains(&p.0)).map(|p| p.1).chain(docks.iter().copied()).collect();
                if let Some(to) = free_place((whole.w, whole.h), s.size, &everyone) {
                    let (dx, dy) = (to.x - whole.x, to.y - whole.y);
                    moved = mine.iter().map(|a| a.moved(dx, dy)).collect();
                    for p in spots[i].iter_mut().filter(|p| g.contains(&p.0)) {
                        p.1 = p.1.moved(dx, dy);
                    }
                    if let Some(a) = spots[i].iter().find(|p| p.0 == r).map(|p| p.1).filter(|_| !guests.contains(&r)) {
                        board.loosen(r, &s.id, s.size, a);
                    }
                }
            }
            taken.extend(moved);
        }
    }

    let mut without = vec![];
    for i in items.iter().filter(|i| board.get(i.key).is_none()).collect::<Vec<_>>() {
        let taken = |n: usize| spots[n].iter().map(|p| p.1).chain(others.iter().filter(|f| f.0 == n).map(|f| f.2)).collect::<Vec<_>>();
        let place = screens.iter().enumerate().find_map(|(n, s)| Some((n, s, free_place(i.size(false), s.size, &taken(n))?)));
        let Some((n, s, a)) = place else {
            without.push(i.key);
            continue;
        };
        let start = Along { align: Align::Start, off: 0 };
        board.0.push(Block { key: i.key, place: Place::Free { monitor: s.id.clone(), x: start, y: start }, upright: false, below: true, reserves: false });
        board.loosen(i.key, &s.id, s.size, a);
        spots[n].push((i.key, a));
    }
    (spots, without)
}

/// The widgets that share one glass: those that touch, among the ones of the same group.
pub fn together(board: &Board, spots: &[(u32, Area)]) -> Vec<Spots> {
    let mut out: Vec<Spots> = vec![];
    for p in spots.iter().filter(|p| p.0 > BAR) {
        let near = |g: &Spots| g.iter().any(|q| board.root(q.0) == board.root(p.0) && touches(p.1, q.1).is_some());
        let (joins, mut rest): (Vec<_>, Vec<_>) = out.into_iter().partition(near);
        rest.push(joins.into_iter().flatten().chain([*p]).collect());
        out = rest;
    }
    out
}

/// The marks between the blocks of one glass: from, to.
pub fn seams(v: &[(u32, Area)]) -> Vec<(i32, i32, i32, i32)> {
    const SHORT: i32 = 14;
    let mut out = vec![];
    for (i, (_, a)) in v.iter().enumerate() {
        for (_, b) in &v[i + 1..] {
            let (x, y) = ((a.x.max(b.x) + SHORT, a.right().min(b.right()) - SHORT), (a.y.max(b.y) + SHORT, a.bottom().min(b.bottom()) - SHORT));
            match touches(*a, *b) {
                Some(Flank::Left) if y.0 < y.1 => out.push((b.x, y.0, b.x, y.1)),
                Some(Flank::Right) if y.0 < y.1 => out.push((a.x, y.0, a.x, y.1)),
                Some(Flank::Above) if x.0 < x.1 => out.push((x.0, b.y, x.1, b.y)),
                Some(Flank::Below) if x.0 < x.1 => out.push((x.0, a.y, x.1, a.y)),
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;

    fn screen(id: &str) -> Screen {
        Screen { id: id.into(), handle: 1, at: (0, 0), size: (1536, 864), scale: 1.25 }
    }
    fn item(key: u32, id: &str, full: bool) -> Item {
        let p = models::get(id).unwrap();
        Item::new(&Placed { key, item: id.into(), full, leaves_doca: true, options: Default::default() }, p).unwrap()
    }
    fn dock() -> (usize, u32, Area) {
        (0, DOCK, Area { x: 468, y: 780, w: 600, h: 78 })
    }
    fn all() -> Vec<Item> {
        ["clock", "calendar", "music", "battery", "usage", "notes"].iter().enumerate().map(|(i, id)| item(i as u32 + 2, id, true)).collect()
    }
    fn all_of(v: &[Item]) -> Duties {
        duties(v.iter().map(|i| (i, false)))
    }
    fn clear(spots: &[(u32, Area)]) -> bool {
        spots.iter().enumerate().all(|(i, a)| spots[i + 1..].iter().all(|b| !overlap(a.1, b.1)))
    }

    #[test]
    fn everyone_finds_a_place_and_keeps_it() {
        let (mut b, screens) = (Board::default(), [screen("a")]);
        let (spots, without) = settle(&mut b, &all(), &screens, &[dock()]);
        assert!(without.is_empty() && spots[0].len() == 7 && clear(&spots[0]));
        let before = b.clone();
        assert_eq!(settle(&mut b, &all(), &screens, &[dock()]).0[0].len(), 7);
        assert_eq!(b, before);
        // Without room it says so, and doesn't cover anyone.
        let many: Vec<_> = (2..32).map(|k| item(k, "calendar", true)).collect();
        let (spots, without) = settle(&mut Board::default(), &many, &screens, &[dock()]);
        assert!(clear(&spots[0]) && without.len() + spots[0].len() == 31 && !without.is_empty());
    }

    #[test]
    fn widget_of_a_gone_monitor_goes_and_returns() {
        let (mut b, screens) = (Board::default(), [screen("a"), screen("b")]);
        settle(&mut b, &all(), &screens, &[]);
        let far = Area { x: 1196, y: 24, w: 316, h: 150 };
        b.loosen(4, "b", (1536, 864), far);
        let before = b.clone();
        let (spots, _) = settle(&mut b, &all(), &screens[..1], &[]);
        assert!(spots[0].len() == 6 && clear(&spots[0]));
        assert_eq!(b, before);
        assert_eq!(settle(&mut b, &all(), &screens, &[]).0[1], [(4, far)]);
    }

    #[test]
    fn a_dock_of_an_unplugged_monitor_is_ignored() {
        let far = (1, BAR, Area { x: 0, y: 0, w: 300, h: 40 });
        let (spots, _) = settle(&mut Board::default(), &all(), &[screen("a")], &[dock(), far]);
        assert_eq!(spots[0].len(), 7);
    }

    #[test]
    fn a_dock_on_each_monitor_keeps_the_widget_on_the_first() {
        let (mut b, screens) = (Board::default(), [screen("a"), screen("b")]);
        settle(&mut b, &[item(2, "clock", false)], &screens, &[dock()]);
        b.get_mut(2).unwrap().place = Place::Held { to: DOCK, flank: Flank::Right, along: Along { align: Align::Middle, off: 0 } };
        let second = (1, DOCK, Area { x: 400, y: 700, w: 700, h: 100 });
        let (spots, _) = settle(&mut b, &[item(2, "clock", false)], &screens, &[dock(), second]);
        assert!(spots[0].iter().any(|p| p.0 == 2) && spots[1].is_empty());
        // And nobody lands on the second one's dock.
        b.loosen(2, "b", screens[1].size, Area { x: 500, y: 720, w: 180, h: 60 });
        let (spots, _) = settle(&mut b, &[item(2, "clock", false)], &screens, &[dock(), second]);
        assert!(spots[1].iter().all(|p| !overlap(p.1, second.2)) && spots[1].len() == 1);
    }

    #[test]
    fn a_new_widget_leaves_the_other_dock_alone() {
        let screens = [screen("a")];
        // Two docks on the same monitor only for a moment, with the second one where a widget would go.
        let corner = settle(&mut Board::default(), &[item(2, "clock", false)], &screens, &[dock()]).0[0].iter().find(|p| p.0 == 2).unwrap().1;
        let (spots, _) = settle(&mut Board::default(), &[item(2, "clock", false)], &screens, &[dock(), (0, DOCK, corner)]);
        assert!(!overlap(spots[0].iter().find(|p| p.0 == 2).unwrap().1, corner));
    }

    #[test]
    fn removing_the_holder_keeps_the_others_on_their_monitor() {
        let (mut b, screens) = (Board::default(), [screen("a"), screen("b")]);
        let v = [item(2, "clock", false), item(3, "clock", false)];
        settle(&mut b, &v, &screens, &[]);
        b.loosen(2, "b", screens[1].size, Area { x: 500, y: 400, w: 150, h: 67 });
        b.get_mut(3).unwrap().place = Place::Held { to: 2, flank: Flank::Below, along: Along { align: Align::Start, off: 0 } };
        settle(&mut b, &v, &screens, &[]);
        let now = settle(&mut b, &v[1..], &screens, &[]).0;
        assert_eq!((now[0].len(), now[1].iter().map(|p| p.0).collect::<Vec<_>>()), (0, vec![3]));
    }

    #[test]
    fn attached_to_the_dock_it_goes_along() {
        let (mut b, screens) = (Board::default(), [screen("a")]);
        settle(&mut b, &[item(2, "clock", false)], &screens, &[dock()]);
        b.get_mut(2).unwrap().place = Place::Held { to: DOCK, flank: Flank::Right, along: Along { align: Align::Middle, off: 0 } };
        let at = |b: &mut Board, x| settle(b, &[item(2, "clock", false)], &screens, &[(0, DOCK, Area { x, ..dock().2 })]).0[0].iter().find(|p| p.0 == 2).unwrap().1;
        assert_eq!((at(&mut b, 468).x, at(&mut b, 400).x), (1068, 1000));
        // Without the dock it stays on the screen, and goes back to it later.
        let (spots, _) = settle(&mut b, &[item(2, "clock", false)], &screens, &[]);
        assert_eq!(spots[0].len(), 1);
        assert_eq!(at(&mut b, 468).x, 1068);
    }

    #[test]
    fn changing_form_keeps_it_inside_the_monitor() {
        let (mut b, screens) = (Board::default(), [screen("a")]);
        settle(&mut b, &[item(2, "clock", false), item(3, "notes", false)], &screens, &[]);
        b.loosen(2, "a", (1536, 864), Area { x: 1380, y: 790, w: 150, h: 67 });
        b.loosen(3, "a", (1536, 864), Area { x: 1220, y: 700, w: 150, h: 150 });
        let (spots, _) = settle(&mut b, &[item(2, "clock", true), item(3, "notes", false)], &screens, &[]);
        assert!(clear(&spots[0]) && spots[0].iter().all(|p| p.1.x >= 4 && p.1.right() <= 1532 && p.1.bottom() <= 860), "{spots:?}");
    }

    #[test]
    fn what_leaves_doca_comes_back() {
        let mut v = all();
        assert_eq!(all_of(&v), Duties { clock: true, calendar: true, music: true, battery: true, usage: true });
        v.iter_mut().for_each(|i| i.leaves_doca = starts_leaving(i));
        assert_eq!(all_of(&v), Duties { calendar: true, music: true, usage: true, ..Default::default() });
        assert_eq!(all_of(&v[..0]), Duties::default());
        // The clock shows the day too, and even so doesn't replace the calendar.
        assert_eq!(item(2, "clock", true).repeats(false), Duties { clock: true, ..Default::default() });
        assert_eq!(item(2, "notes", true).repeats(false), Duties::default());
        assert_eq!(
            [item(2, "music", true).follows_song(), item(2, "music", false).follows_song(), item(2, "battery", true).has_devices(), item(2, "battery", false).has_devices()],
            [true, false, true, false]
        );
    }

    #[test]
    fn only_neighbors_share_the_glass() {
        let (mut b, screens) = (Board::default(), [screen("a")]);
        settle(&mut b, &all(), &screens, &[]);
        b.get_mut(4).unwrap().place = Place::Held { to: 2, flank: Flank::Below, along: Along { align: Align::Start, off: 0 } };
        let (spots, _) = settle(&mut b, &all(), &screens, &[]);
        let mut sizes: Vec<_> = together(&b, &spots[0]).iter().map(Vec::len).collect();
        sizes.sort();
        assert_eq!(sizes, [1, 1, 1, 1, 2]);
        let pair: Spots = spots[0].iter().filter(|p| p.0 == 2 || p.0 == 4).copied().collect();
        let line = seams(&pair)[0];
        assert!(line.1 == line.3 && line.2 - line.0 == 316 - 28);
    }
}
