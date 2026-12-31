//! Blocks: the dock, the bar and each widget, loose or attached to one another. Only the math; in logical pixels from
//! the monitor's corner.
use serde::{Deserialize, Serialize};

pub const DOCK: u32 = 0;
pub const BAR: u32 = 1;
/// What a group keeps from the screen's edges.
const EDGE: i32 = 4;
/// How close a block in hand must be to attach.
const NEAR: i32 = 30;
/// How close to a tip or to the middle it aligns.
const ALIGNS: i32 = 26;
/// Blocks attach only along at least this much, and overlap at most `SLACK`: attached, some grow a little.
const CONTACT: i32 = 20;
const SLACK: i32 = 10;
/// Farther than any screen goes.
const FAR: i32 = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    #[serde(rename = "Inicio")]
    Start,
    #[serde(rename = "Meio")]
    Middle,
    #[serde(rename = "Fim")]
    End,
}

/// A place along a length: that way it holds when either one changes size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Along {
    #[serde(rename = "ponto")]
    pub align: Align,
    #[serde(rename = "distancia", default)]
    pub off: i32,
}

impl Along {
    fn at(self, whole: i32, part: i32) -> i32 {
        let free = whole.saturating_sub(part);
        let start = match self.align {
            Align::Start => 0,
            Align::Middle => free / 2,
            Align::End => free,
        };
        // The file may have been edited by hand, and a chain of these is added up.
        start.saturating_add(self.off.clamp(-FAR, FAR))
    }
    /// The one nearest to `x`, which is kept exactly.
    fn from(x: i32, whole: i32, part: i32) -> Along {
        let middle = x + part / 2;
        let align = if middle < whole * 9 / 25 {
            Align::Start
        } else if middle > whole * 16 / 25 {
            Align::End
        } else {
            Align::Middle
        };
        Along { align, off: x - Along { align, off: 0 }.at(whole, part) }
    }
}

/// The side of the other block this one is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flank {
    #[serde(rename = "Acima")]
    Above,
    #[serde(rename = "Abaixo")]
    Below,
    #[serde(rename = "Esquerda")]
    Left,
    #[serde(rename = "Direita")]
    Right,
}

impl Flank {
    const ALL: [Flank; 4] = [Flank::Above, Flank::Below, Flank::Left, Flank::Right];
    fn beside(self) -> bool {
        matches!(self, Flank::Left | Flank::Right)
    }
    fn opposite(self) -> Flank {
        match self {
            Flank::Above => Flank::Below,
            Flank::Below => Flank::Above,
            Flank::Left => Flank::Right,
            Flank::Right => Flank::Left,
        }
    }
    /// The same side after the group stands up or lies down.
    fn turned(self) -> Flank {
        match self {
            Flank::Above => Flank::Left,
            Flank::Below => Flank::Right,
            Flank::Left => Flank::Above,
            Flank::Right => Flank::Below,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    #[serde(rename = "Solto")]
    Free { monitor: String, x: Along, y: Along },
    #[serde(rename = "Preso")]
    Held {
        #[serde(rename = "a")]
        to: u32,
        #[serde(rename = "lado")]
        flank: Flank,
        #[serde(rename = "ao_longo")]
        along: Along,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    #[serde(rename = "chave")]
    pub key: u32,
    #[serde(rename = "lugar")]
    pub place: Place,
    #[serde(rename = "em_pe", default)]
    pub upright: bool,
    /// Behind every window, instead of in front.
    #[serde(rename = "abaixo", default)]
    pub below: bool,
    /// Maximized windows stop before it.
    #[serde(rename = "reserva", default)]
    pub reserves: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn moved(self, dx: i32, dy: i32) -> Area {
        Area { x: self.x + dx, y: self.y + dy, ..self }
    }
    fn overlaps(self, o: Area, slack: i32) -> bool {
        self.right().min(o.right()) - self.x.max(o.x) > slack && self.bottom().min(o.bottom()) - self.y.max(o.y) > slack
    }
    pub fn around(v: impl IntoIterator<Item = Area>) -> Area {
        v.into_iter()
            .reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                Area { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
            })
            .unwrap_or_default()
    }
    fn fits(self, screen: (i32, i32)) -> bool {
        self.w <= screen.0 - 2 * EDGE && self.h <= screen.1 - 2 * EDGE
    }
}

/// Where `a` touches `b`: the side of `b` it is on.
pub fn touches(a: Area, b: Area) -> Option<Flank> {
    let beside = a.bottom().min(b.bottom()) - a.y.max(b.y) >= CONTACT;
    let stacked = a.right().min(b.right()) - a.x.max(b.x) >= CONTACT;
    match () {
        _ if beside && a.right() == b.x => Some(Flank::Left),
        _ if beside && a.x == b.right() => Some(Flank::Right),
        _ if stacked && a.bottom() == b.y => Some(Flank::Above),
        _ if stacked && a.y == b.bottom() => Some(Flank::Below),
        _ => None,
    }
}

/// `me`, on this flank of `holder`, slid along it only as far as it takes not to cover the ones already there: one of
/// them may have grown.
fn beside(me: Area, holder: Area, flank: Flank, there: &[(u32, Area)], screen: (i32, i32)) -> Area {
    let covers = |m: &Area| there.iter().any(|p| m.overlaps(p.1, SLACK));
    if !covers(&me) {
        return me;
    }
    let next_to = |p: &(u32, Area)| if flank.beside() { [(me.x, p.1.y - me.h), (me.x, p.1.bottom())] } else { [(p.1.x - me.w, me.y), (p.1.right(), me.y)] };
    let places = there.iter().flat_map(next_to).map(|(x, y)| Area { x, y, ..me }).filter(|m| !covers(m) && touches(*m, holder).is_some());
    let out = |m: &Area| m.x < EDGE || m.y < EDGE || m.right() > screen.0 - EDGE || m.bottom() > screen.1 - EDGE;
    places.min_by_key(|m| (out(m), (m.x - me.x).abs() + (m.y - me.y).abs())).unwrap_or(me)
}

/// Where each block of a monitor is.
pub type Spots = Vec<(u32, Area)>;

pub fn spot(s: &[(u32, Area)], key: u32) -> Option<Area> {
    s.iter().find(|p| p.0 == key).map(|p| p.1)
}

/// Where what is in hand would attach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hook {
    pub key: u32,
    pub to: u32,
    pub flank: Flank,
    pub along: Along,
    /// Where `key` ends up.
    pub area: Area,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Board(pub Vec<Block>);

impl Board {
    pub fn get(&self, key: u32) -> Option<&Block> {
        self.0.iter().find(|b| b.key == key)
    }
    pub fn get_mut(&mut self, key: u32) -> Option<&mut Block> {
        self.0.iter_mut().find(|b| b.key == key)
    }
    fn holder(&self, key: u32) -> Option<u32> {
        match self.get(key)?.place {
            Place::Held { to, .. } => Some(to),
            Place::Free { .. } => None,
        }
    }
    /// The file may have been edited by hand: repeated keys, and blocks held by no one or in a circle, would hang the
    /// rest of the math.
    pub fn mend(&mut self, monitor: &str) {
        let mut seen = Vec::new();
        self.0.retain(|b| {
            !seen.contains(&b.key) && {
                seen.push(b.key);
                true
            }
        });
        for key in seen {
            let mut at = Some(key);
            let mut steps = 0;
            while let Some(k) = at.filter(|_| steps <= self.0.len()) {
                steps += 1;
                at = if self.get(k).is_some() { self.holder(k) } else { break };
            }
            let lost = at.is_some();
            if let Some(b) = self.get_mut(key).filter(|_| lost) {
                let middle = Along { align: Align::Middle, off: 0 };
                b.place = Place::Free { monitor: monitor.into(), x: middle, y: middle };
            }
        }
    }

    pub fn root(&self, mut key: u32) -> u32 {
        while let Some(to) = self.holder(key) {
            key = to;
        }
        key
    }
    pub fn group(&self, key: u32) -> Vec<u32> {
        let root = self.root(key);
        self.0.iter().map(|b| b.key).filter(|k| self.root(*k) == root).collect()
    }
    /// Whose layer and reservation hold for the group, and who takes it along: the dock, or the bar, or the first one.
    pub fn lead(&self, key: u32) -> u32 {
        let g = self.group(key);
        [DOCK, BAR].into_iter().find(|k| g.contains(k)).unwrap_or_else(|| self.root(key))
    }

    /// Where each block of this monitor goes. No group leaves the screen.
    pub fn solve(&self, monitor: &str, screen: (i32, i32), size: &dyn Fn(&Block) -> (i32, i32)) -> Spots {
        let mut out = Spots::new();
        for root in &self.0 {
            let Place::Free { monitor: m, x, y } = &root.place else { continue };
            if m != monitor {
                continue;
            }
            let (w, h) = size(root);
            let from = out.len();
            out.push((root.key, Area { x: x.at(screen.0, w), y: y.at(screen.1, h), w, h }));
            let mut next = from;
            while let Some(&(key, a)) = out.get(next) {
                next += 1;
                for b in &self.0 {
                    let Place::Held { to, flank, along } = b.place else { continue };
                    if to != key {
                        continue;
                    }
                    let (w, h) = size(b);
                    let (x, y) = match flank {
                        Flank::Left => (a.x - w, a.y + along.at(a.h, h)),
                        Flank::Right => (a.right(), a.y + along.at(a.h, h)),
                        Flank::Above => (a.x + along.at(a.w, w), a.y - h),
                        Flank::Below => (a.x + along.at(a.w, w), a.bottom()),
                    };
                    let me = beside(Area { x, y, w, h }, a, flank, &out[from..], screen);
                    out.push((b.key, me));
                }
            }
            let g = Area::around(out[from..].iter().map(|p| p.1));
            let inside = |at: i32, long: i32, whole: i32| at.min(whole - EDGE - long).max(EDGE) - at;
            let (dx, dy) = (inside(g.x, g.w, screen.0), inside(g.y, g.h, screen.1));
            out[from..].iter_mut().for_each(|p| p.1 = p.1.moved(dx, dy));
        }
        out
    }

    /// Leaves a block loose at `a`. Whoever is attached to it goes along.
    pub fn loosen(&mut self, key: u32, monitor: &str, screen: (i32, i32), a: Area) {
        if let Some(b) = self.get_mut(key) {
            b.place = Place::Free { monitor: monitor.into(), x: Along::from(a.x, screen.0, a.w), y: Along::from(a.y, screen.1, a.h) };
        }
    }
    /// Takes one block out of the group. Those attached to it look for another neighbor; without one, they stay where
    /// they are.
    pub fn pull(&mut self, key: u32, monitor: &str, screen: (i32, i32), spots: &[(u32, Area)]) {
        let others: Vec<_> = self.group(key).into_iter().filter(|k| *k != key).collect();
        let orphans: Vec<_> = others.iter().copied().filter(|k| self.holder(*k) == Some(key)).collect();
        for k in orphans.iter().chain([&key]) {
            if let Some(a) = spot(spots, *k) {
                self.loosen(*k, monitor, screen, a);
            }
        }
        for k in orphans {
            let Some(a) = spot(spots, k) else { continue };
            let found = others.iter().filter(|o| self.root(**o) != self.root(k)).find_map(|o| {
                let b = spot(spots, *o)?;
                Some((*o, touches(a, b)?, b))
            });
            if let (Some((to, flank, b)), Some(me)) = (found, self.get_mut(k)) {
                let off = if flank.beside() { a.y - b.y } else { a.x - b.x };
                me.place = Place::Held { to, flank, along: Along { align: Align::Start, off } };
            }
        }
    }
    /// Takes a block out for good, or because its monitor is gone.
    pub fn remove(&mut self, key: u32, monitor: &str, screen: (i32, i32), spots: &[(u32, Area)]) {
        self.pull(key, monitor, screen, spots);
        self.0.retain(|b| b.key != key && !matches!(b.place, Place::Held { to, .. } if to == key));
    }

    /// Where `moving` would attach. It must fit the screen and not cover anyone.
    pub fn hook(&self, moving: &[u32], screen: (i32, i32), spots: &[(u32, Area)]) -> Option<Hook> {
        let (hand, still): (Vec<_>, Vec<_>) = spots.iter().partition(|p| moving.contains(&p.0));
        let mut best: Option<(i32, Hook)> = None;
        for &(key, a) in &hand {
            for &(to, b) in &still {
                for flank in Flank::ALL {
                    let away = match flank {
                        Flank::Left => b.x - a.right(),
                        Flank::Right => b.right() - a.x,
                        Flank::Above => b.y - a.bottom(),
                        Flank::Below => b.bottom() - a.y,
                    };
                    let (at, part, start, whole) = if flank.beside() { (a.y, a.h, b.y, b.h) } else { (a.x, a.w, b.x, b.w) };
                    let shared = (at + part).min(start + whole) - at.max(start);
                    if away.abs() > NEAR || shared < CONTACT.min(part / 2) || best.is_some_and(|b| b.0 <= away.abs()) {
                        continue;
                    }
                    let mut along = Along { align: Align::Start, off: at - start };
                    let mut near = ALIGNS;
                    for align in [Align::Start, Align::End, Align::Middle] {
                        let v = Along { align, off: 0 };
                        let far = (start + v.at(whole, part) - at).abs();
                        if far < near {
                            (near, along) = (far, v);
                        }
                    }
                    let slides = start + along.at(whole, part) - at;
                    let (dx, dy) = if flank.beside() { (away, slides) } else { (slides, away) };
                    let covers = hand.iter().any(|h| still.iter().any(|s| h.1.moved(dx, dy).overlaps(s.1, SLACK)));
                    let g = self.group(to);
                    let whole = Area::around(still.iter().filter(|s| g.contains(&s.0)).map(|s| s.1).chain(hand.iter().map(|h| h.1.moved(dx, dy))));
                    if !covers && whole.fits(screen) {
                        best = Some((away.abs(), Hook { key, to, flank, along, area: a.moved(dx, dy) }));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }
    /// Attaches the group of `h.key` by that block, which becomes the one the rest of its group hangs from.
    pub fn attach(&mut self, h: Hook, spots: &[(u32, Area)]) {
        if self.root(h.to) == self.root(h.key) {
            return;
        }
        let (mut key, mut place) = (h.key, Place::Held { to: h.to, flank: h.flank, along: h.along });
        while let Some(b) = self.get_mut(key) {
            let Place::Held { to, flank, .. } = std::mem::replace(&mut b.place, place) else { break };
            let off = match (spot(spots, key), spot(spots, to)) {
                (Some(a), Some(b)) if flank.beside() => b.y - a.y,
                (Some(a), Some(b)) => b.x - a.x,
                _ => 0,
            };
            place = Place::Held { to: key, flank: flank.opposite(), along: Along { align: Align::Start, off } };
            key = to;
        }
    }

    /// Stands the block up, or lays it down; whoever leads takes the group. Without room, nothing changes.
    pub fn turn(&mut self, key: u32, monitor: &str, screen: (i32, i32), size: &dyn Fn(&Block) -> (i32, i32)) -> bool {
        let Some(upright) = self.get(key).map(|b| !b.upright) else { return false };
        let before = self.clone();
        let all = self.lead(key) == key;
        let group = self.group(key);
        for b in self.0.iter_mut().filter(|b| if all { group.contains(&b.key) } else { b.key == key }) {
            b.upright = upright;
            match &mut b.place {
                Place::Held { flank, .. } if all => *flank = flank.turned(),
                _ => {}
            }
        }
        let spots = self.solve(monitor, screen, size);
        let mine = || spots.iter().filter(|p| group.contains(&p.0));
        let covers = mine().enumerate().any(|(i, a)| mine().skip(i + 1).any(|b| a.1.overlaps(b.1, 0)));
        let fits = Area::around(mine().map(|p| p.1)).fits(screen);
        if covers || !fits {
            *self = before;
        }
        !covers && fits
    }

    /// How much of each edge the groups that reserve space keep: left, top, right, bottom. Windows only gives whole
    /// strips, so each group takes the edge it touches along the most.
    pub fn strips(&self, screen: (i32, i32), spots: &[(u32, Area)]) -> [i32; 4] {
        let mut out = [0; 4];
        for (root, _) in spots.iter().filter(|p| self.root(p.0) == p.0) {
            if !self.get(self.lead(*root)).is_some_and(|b| b.reserves) {
                continue;
            }
            let g = self.group(*root);
            let a = Area::around(spots.iter().filter(|p| g.contains(&p.0)).map(|p| p.1));
            // From the edge to the group, how much it would take and how long it is there.
            let edges = [(a.x, a.right(), a.h), (a.y, a.bottom(), a.w), (screen.0 - a.right(), screen.0 - a.x, a.h), (screen.1 - a.bottom(), screen.1 - a.y, a.w)];
            let touched = edges.iter().enumerate().filter(|(_, e)| e.0 < 48);
            if let Some((i, e)) = touched.max_by(|(_, p), (_, q)| (i64::from(p.2) * i64::from(q.1)).cmp(&(i64::from(q.2) * i64::from(p.1)))) {
                out[i] = out[i].max(e.1);
            }
        }
        out
    }
}

/// What a new block keeps from the others and from the edges.
const APART: i32 = 24;

/// The first place for something this big, from the top right corner down and then leftward. `None`: no room.
pub fn free_place(size: (i32, i32), screen: (i32, i32), taken: &[Area]) -> Option<Area> {
    let ends = |f: &dyn Fn(&Area) -> [i32; 2], first: i32, last: i32| {
        let mut v: Vec<i32> = taken.iter().flat_map(f).chain([first, last]).filter(|x| (APART..=last.max(first)).contains(x)).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let (right, low) = (screen.0 - APART - size.0, screen.1 - APART - size.1);
    if right < APART || low < APART {
        return None;
    }
    let xs = ends(&|a| [a.x - APART - size.0, a.right() + APART], APART, right);
    let ys = ends(&|a| [a.bottom() + APART, a.y - APART - size.1], APART, low);
    let clear = |a: &Area| taken.iter().all(|t| !Area { x: a.x - APART, y: a.y - APART, w: a.w + 2 * APART, h: a.h + 2 * APART }.overlaps(*t, 0));
    xs.iter().rev().flat_map(|x| ys.iter().map(|y| Area { x: *x, y: *y, w: size.0, h: size.1 })).find(clear)
}

/// Pulls a loose block to the edges, from up to `pull` away, and to the middle of the screen, from closer. Never lets
/// it out.
pub fn snapped(a: Area, screen: (i32, i32), pull: i32) -> Area {
    let along = |at: i32, long: i32, whole: i32| {
        let edges = [APART, whole - APART - long, EDGE, whole - EDGE - long].map(|t| (t, pull));
        let near = edges.into_iter().chain([((whole - long) / 2, pull.min(12))]).filter(|(t, p)| (t - at).abs() <= *p).min_by_key(|(t, _)| (t - at).abs());
        near.map_or(at, |n| n.0).min(whole - EDGE - long).max(EDGE)
    };
    Area { x: along(a.x, a.w, screen.0), y: along(a.y, a.h, screen.1), ..a }
}

pub fn overlap(a: Area, b: Area) -> bool {
    a.overlaps(b, SLACK)
}

/// The outline of attached blocks, clockwise, one list per loop. A hole comes out counterclockwise.
pub fn outline(v: &[Area]) -> Vec<Vec<(i32, i32)>> {
    let cuts = |f: &dyn Fn(&Area) -> [i32; 2]| {
        let mut c: Vec<i32> = v.iter().flat_map(f).collect();
        c.sort_unstable();
        c.dedup();
        c
    };
    let (xs, ys) = (cuts(&|a| [a.x, a.right()]), cuts(&|a| [a.y, a.bottom()]));
    let full = |i: Option<usize>, j: Option<usize>| {
        let (Some(i), Some(j)) = (i, j) else { return false };
        let (Some(x), Some(y)) = (xs.get(i + 1), ys.get(j + 1)) else { return false };
        v.iter().any(|a| a.x <= xs[i] && a.right() >= *x && a.y <= ys[j] && a.bottom() >= *y)
    };
    let mut edges = Vec::new();
    for i in 0..xs.len().saturating_sub(1) {
        for j in 0..ys.len().saturating_sub(1) {
            if !full(Some(i), Some(j)) {
                continue;
            }
            let (l, t, r, b) = (xs[i], ys[j], xs[i + 1], ys[j + 1]);
            let sides = [
                (full(Some(i), j.checked_sub(1)), (l, t), (r, t)),
                (full(Some(i + 1), Some(j)), (r, t), (r, b)),
                (full(Some(i), Some(j + 1)), (r, b), (l, b)),
                (full(i.checked_sub(1), Some(j)), (l, b), (l, t)),
            ];
            edges.extend(sides.into_iter().filter(|s| !s.0).map(|s| (s.1, s.2)));
        }
    }
    let mut out = Vec::new();
    while let Some((start, mut at)) = edges.pop() {
        let mut p = vec![start];
        while at != start {
            let Some(i) = edges.iter().position(|e| e.0 == at) else { break };
            p.push(at);
            at = edges.swap_remove(i).1;
        }
        // Only the corners.
        let n = p.len();
        let bends = |i: usize| {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            (a.0 == b.0) != (b.0 == c.0)
        };
        out.push((0..n).filter(|i| bends(*i)).map(|i| p[i]).collect());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_widget_never_covers_another() {
        let screen = (1536, 864);
        let mut v = vec![];
        for i in 0..40 {
            let size = [(316, 150), (150, 150), (316, 316), (158, 67)][i % 4];
            let Some(a) = free_place(size, screen, &v) else { continue };
            assert!(v.iter().all(|b| !a.overlaps(*b, 0)) && a.x >= 24 && a.y >= 24 && a.right() <= 1512 && a.bottom() <= 840, "{a:?}");
            v.push(a);
        }
        assert!(v.len() >= 12, "{}", v.len());
        assert_eq!((v[0].x, v[0].y), (1536 - 24 - 316, 24));
        // Full: says so instead of covering.
        assert_eq!(free_place((316, 316), screen, &[Area { x: 0, y: 0, w: 1536, h: 700 }]), None);
        assert_eq!(free_place((3000, 10), screen, &[]), None);
    }

    #[test]
    fn a_loose_block_sticks_to_edges_and_middle() {
        let at = |x, y| {
            let a = snapped(Area { x, y, w: 100, h: 100 }, (1000, 800), 28);
            (a.x, a.y)
        };
        // The edges pull from farther than the middle does.
        assert_eq!([at(52, 330), at(53, 648), at(10, 338)], [(24, 330), (53, 676), (4, 350)]);
        assert_eq!([at(30, 341), at(-50, 900), at(200, 200)], [(24, 350), (4, 696), (200, 200)]);
    }

    const SCREEN: (i32, i32) = (1536, 864);
    const M: &str = "m";

    /// 2 is 316x150, 3 is 316x316, 4 is 150x67.
    fn size(b: &Block) -> (i32, i32) {
        let (w, h) = match b.key {
            DOCK => (514, 66),
            BAR => (186, 66),
            3 => (316, 316),
            4 => (158, 66),
            _ => (316, 158),
        };
        if b.upright {
            (h, w)
        } else {
            (w, h)
        }
    }
    fn free(key: u32, x: i32, y: i32) -> Block {
        let mut b =
            Board(vec![Block { key, place: Place::Held { to: key, flank: Flank::Left, along: Along { align: Align::Start, off: 0 } }, upright: false, below: key > BAR, reserves: key == DOCK }]);
        let (w, h) = size(&b.0[0]);
        b.loosen(key, M, SCREEN, Area { x, y, w, h });
        b.0.remove(0)
    }
    fn held(key: u32, to: u32, flank: Flank) -> Block {
        Block { place: Place::Held { to, flank, along: Along { align: Align::Start, off: 0 } }, ..free(key, 0, 0) }
    }
    fn solve(b: &Board) -> Spots {
        b.solve(M, SCREEN, &size)
    }
    fn at(b: &Board, key: u32) -> Area {
        spot(&solve(b), key).unwrap()
    }
    /// Clock, calendar, usage and battery on the right, with the dock and the bar below.
    fn column() -> Board {
        Board(vec![free(DOCK, 511, 787), free(BAR, 1339, 787), free(2, 1209, 11), held(3, 2, Flank::Below), held(5, 3, Flank::Below), held(4, 5, Flank::Below)])
    }

    #[test]
    fn loose_ones_stay_where_dropped() {
        for (x, y) in [(11, 11), (600, 300), (1209, 700)] {
            let b = Board(vec![free(2, x, y)]);
            assert_eq!(at(&b, 2), Area { x, y, w: 316, h: 158 });
        }
        // On a smaller screen, the one on the right stays on the right.
        let b = Board(vec![free(2, 1209, 11)]);
        assert_eq!(spot(&b.solve(M, (1280, 720), &size), 2).unwrap().right(), 1280 - 11);
        assert!(b.solve("other", SCREEN, &size).is_empty());
    }

    #[test]
    fn attached_ones_touch_and_do_not_cover() {
        let s = solve(&column());
        assert_eq!(s.len(), 6);
        for (i, a) in s.iter().enumerate() {
            assert!(s[i + 1..].iter().all(|b| !a.1.overlaps(b.1, 0)));
        }
        assert_eq!(touches(spot(&s, 3).unwrap(), spot(&s, 2).unwrap()), Some(Flank::Below));
    }

    #[test]
    fn no_group_leaves_the_screen() {
        let mut b = column();
        b.loosen(2, M, SCREEN, Area { x: 1500, y: 800, w: 316, h: 158 });
        let g = Area::around(b.group(2).iter().map(|k| at(&b, *k)));
        assert!(g.x >= EDGE && g.y >= EDGE && g.right() <= SCREEN.0 - EDGE && g.bottom() <= SCREEN.1 - EDGE);
    }

    #[test]
    fn one_that_grew_pushes_its_neighbor_along() {
        let mut b = Board(vec![free(DOCK, 400, 700), held(2, DOCK, Flank::Above), held(3, DOCK, Flank::Above)]);
        let grown = |big: i32| move |b: &Block| [(600, 80), (big, 60), (100, 60)][[DOCK, 2, 3].iter().position(|k| *k == b.key).unwrap()];
        if let Place::Held { along, .. } = &mut b.get_mut(3).unwrap().place {
            along.off = 120;
        }
        let at = |big: i32| b.solve(M, SCREEN, &grown(big)).iter().map(|p| p.1).collect::<Vec<_>>();
        let x = at(100)[0].x;
        assert_eq!((at(100)[2].x, at(200)[1].x, at(200)[2].x), (x + 120, x, x + 200));
        assert_eq!(touches(at(200)[2], at(200)[0]), Some(Flank::Above));
    }

    /// The file may have been edited by hand.
    #[test]
    fn huge_distances_do_not_overflow() {
        let mut b = column();
        for k in &mut b.0 {
            match &mut k.place {
                Place::Held { along, .. } => along.off = i32::MAX,
                Place::Free { x, y, .. } => (x.off, y.off) = (i32::MAX, i32::MIN),
            }
        }
        assert_eq!(solve(&b).len(), b.0.len());
    }

    #[test]
    fn a_circle_or_a_missing_holder_becomes_loose() {
        let mut b = Board(vec![held(2, 3, Flank::Below), held(3, 2, Flank::Below), held(4, 9, Flank::Left), held(5, 5, Flank::Left), free(2, 0, 0), free(6, 0, 0), held(7, 6, Flank::Right)]);
        b.mend(M);
        assert_eq!(b.0.iter().map(|b| b.key).collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7]);
        assert_eq!(solve(&b).len(), 6);
        assert_eq!(b.root(7), 6);
        let good = column();
        let mut same = good.clone();
        same.mend(M);
        assert_eq!(same, good);
    }

    #[test]
    fn the_dock_leads_then_the_bar_then_the_first() {
        let mut b = column();
        assert_eq!(b.lead(4), 2);
        b.0[1] = held(BAR, 4, Flank::Right);
        assert_eq!(b.lead(2), BAR);
        b.0[0] = held(DOCK, 2, Flank::Left);
        assert_eq!(b.lead(2), DOCK);
    }

    #[test]
    fn pulling_from_the_middle_keeps_the_others_in_place() {
        let mut b = column();
        let before = solve(&b);
        b.pull(3, M, SCREEN, &before);
        assert_eq!(solve(&b).iter().map(|p| spot(&before, p.0) == Some(p.1)).collect::<Vec<_>>(), [true; 6]);
        assert_eq!((b.group(3), b.root(4), b.root(5)), (vec![3], 5, 5));
        // Side by side, the orphan finds the other neighbor.
        let mut b = Board(vec![free(3, 600, 100), held(2, 3, Flank::Below), held(4, 2, Flank::Right)]);
        b.0[2].place = Place::Held { to: 3, flank: Flank::Right, along: Along { align: Align::End, off: 40 } };
        let s = solve(&b);
        b.pull(3, M, SCREEN, &s);
        assert_eq!(b.group(4), [2, 4]);
        assert_eq!(solve(&b).iter().map(|p| spot(&s, p.0) == Some(p.1)).collect::<Vec<_>>(), [true; 3]);
    }

    #[test]
    fn removing_loses_only_that_one() {
        let mut b = column();
        let s = solve(&b);
        b.remove(5, M, SCREEN, &s);
        assert_eq!(b.0.len(), 5);
        assert_eq!(at(&b, 4), spot(&s, 4).unwrap());
    }

    #[test]
    fn hooks_on_the_nearest_side() {
        let place = |x, y| {
            let b = Board(vec![free(DOCK, 511, 787), free(4, x, y)]);
            b.hook(&[4], SCREEN, &solve(&b)).map(|h| (h.flank, h.along.align, h.area))
        };
        assert_eq!(place(1040, 790), Some((Flank::Right, Align::Start, Area { x: 1025, y: 787, w: 158, h: 66 })));
        assert_eq!(place(515, 700), Some((Flank::Above, Align::Start, Area { x: 511, y: 721, w: 158, h: 66 })));
        assert_eq!(place(600, 200), None);
        // Far from the tips, it stays where it was dropped.
        assert_eq!(place(600, 715).unwrap().2.x, 600);
    }

    #[test]
    fn no_hook_over_another_block_or_off_the_screen() {
        // The bar is already at the dock's end.
        let b = Board(vec![free(DOCK, 511, 787), held(BAR, DOCK, Flank::Right), free(4, 1030, 790)]);
        assert!(b.hook(&[4], SCREEN, &solve(&b)).is_none_or(|h| h.to != DOCK || h.flank != Flank::Right));
        // A tall column has no room for the calendar below.
        let b = Board(vec![free(3, 11, 11), held(6, 3, Flank::Below), held(7, 6, Flank::Below), free(2, 11, 700)]);
        assert_eq!(b.hook(&[2], SCREEN, &solve(&b)).map(|h| h.flank).filter(|f| *f == Flank::Below), None);
    }

    #[test]
    fn attaching_a_group_by_its_tip_keeps_its_shape() {
        let mut b = column();
        b.loosen(DOCK, M, SCREEN, Area { x: 100, y: 400, w: 514, h: 66 });
        let s = solve(&b);
        let area = spot(&s, 4).unwrap();
        b.attach(Hook { key: 4, to: DOCK, flank: Flank::Right, along: Along { align: Align::End, off: 0 }, area }, &s);
        assert_eq!(b.group(DOCK).len(), 5);
        let (now, tip) = (solve(&b), at(&b, 4));
        for k in [2, 3, 5] {
            let (a, w) = (spot(&s, k).unwrap(), spot(&now, k).unwrap());
            assert_eq!((w.x - tip.x, w.y - tip.y), (a.x - area.x, a.y - area.y), "{k}");
        }
        // Attaching to its own group would make a circle.
        let same = b.clone();
        b.attach(Hook { key: DOCK, to: 4, flank: Flank::Left, along: Along { align: Align::Start, off: 0 }, area }, &now);
        assert_eq!(b, same);
    }

    #[test]
    fn turning_takes_the_group_only_if_it_fits() {
        let mut b = Board(vec![free(DOCK, 400, 787), held(BAR, DOCK, Flank::Right)]);
        let lying = b.clone();
        assert!(b.turn(DOCK, M, SCREEN, &size));
        assert!(b.0.iter().all(|b| b.upright));
        assert_eq!(touches(at(&b, BAR), at(&b, DOCK)), Some(Flank::Below));
        assert!(b.turn(DOCK, M, SCREEN, &size));
        assert_eq!(b.0[1].place, Place::Held { to: DOCK, flank: Flank::Right, along: Along { align: Align::Start, off: 0 } });
        assert_eq!(b, lying);
        b.0.push(held(2, BAR, Flank::Right));
        let before = b.clone();
        assert!(!b.turn(DOCK, M, SCREEN, &size));
        assert_eq!(b, before);
    }

    #[test]
    fn each_group_reserves_one_strip() {
        let mut b = column();
        assert_eq!(b.strips(SCREEN, &solve(&b)), [0, 0, 0, 77]);
        b.get_mut(2).unwrap().reserves = true;
        assert_eq!(b.strips(SCREEN, &solve(&b)), [0, 0, 327, 77]);
        // Only whoever leads counts.
        b.get_mut(2).unwrap().reserves = false;
        b.get_mut(3).unwrap().reserves = true;
        assert_eq!(b.strips(SCREEN, &solve(&b)), [0, 0, 0, 77]);
    }

    #[test]
    fn outline_follows_the_steps() {
        let a = |x, y, w, h| Area { x, y, w, h };
        assert_eq!(outline(&[a(0, 0, 10, 10), a(10, 0, 5, 10)])[0].len(), 4);
        let step = outline(&[a(0, 0, 316, 158), a(0, 158, 158, 66)]);
        assert_eq!((step.len(), step[0].len()), (1, 6));
        assert!(step[0].contains(&(158, 158)));
        // Four around an empty middle.
        let ring = outline(&[a(0, 0, 30, 10), a(0, 20, 30, 10), a(0, 10, 10, 10), a(20, 10, 10, 10)]);
        assert_eq!(ring.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        assert!(outline(&[]).is_empty());
    }
}
