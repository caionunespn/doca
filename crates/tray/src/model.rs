//! The Shell_NotifyIcon request as it arrives on the wire and the icon list it builds. No Windows calls. The data
//! layout was checked against ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell).
use doca_types::{Button, Image, TrayIcon, Window};
use std::sync::Arc;
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP};

/// Windows' own volume, network and power, which the dock already shows: 7820ae73, 74 and
/// 75-23e3-4229-82c1-e41cb67d5b9c.
const OF_SYSTEM: [u128; 3] = [0x7820ae73_23e3_4229_82c1_e41cb67d5b9c, 0x7820ae74_23e3_4229_82c1_e41cb67d5b9c, 0x7820ae75_23e3_4229_82c1_e41cb67d5b9c];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Guid(u128),
    Window(Window, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub action: NOTIFY_ICON_MESSAGE,
    pub key_id: Key,
    pub window: Window,
    uid: u32,
    /// `None` in each field the request doesn't ask to change.
    callback: Option<u32>,
    /// Icon identifier; 0 removes what was there.
    pub hicon: Option<isize>,
    hint: Option<String>,
    /// State and mask.
    state: Option<(u32, u32)>,
    version: Option<u32>,
}

/// Identifiers come in 32 bits and are valid in 64 with the sign extended.
fn identifier(v: u32) -> isize {
    v as i32 as isize
}

/// Reads signature, action and 32-bit NOTIFYICONDATA. `None` if the mandatory start is missing; fields that didn't fit
/// in the received or declared size count as not sent.
pub fn decode(info_data: &[u8]) -> Option<Request> {
    let action = NOTIFY_ICON_MESSAGE(number(info_data, 4)?);
    let nid = info_data.get(8..)?;
    let declared = number(nid, 0)? as usize;
    let nid = &nid[..nid.len().min(declared)];
    let (window, uid, marks) = (identifier(number(nid, 4)?), number(nid, 8)?, NOTIFY_ICON_DATA_FLAGS(number(nid, 12)?));
    let has = |m: NOTIFY_ICON_DATA_FLAGS| marks.0 & m.0 != 0;
    let callback = number(nid, 16)?;
    let hicon = identifier(number(nid, 20)?);
    let guid = if has(NIF_GUID) { guid(nid.get(936..952)?) } else { 0 };
    Some(Request {
        action,
        key_id: if guid != 0 { Key::Guid(guid) } else { Key::Window(window, uid) },
        window,
        uid,
        callback: has(NIF_MESSAGE).then_some(callback),
        hicon: has(NIF_ICON).then_some(hicon),
        hint: has(NIF_TIP).then(|| text(&nid[24..nid.len().min(280)])),
        state: if has(NIF_STATE) { number(nid, 280).zip(number(nid, 284)) } else { None },
        version: number(nid, 800),
    })
}

fn number(d: &[u8], at_place: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at_place..at_place + 4)?.try_into().ok()?))
}

fn guid(d: &[u8]) -> u128 {
    let mut b = [0u8; 16];
    b.copy_from_slice(d);
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    u128::from_be_bytes(b)
}

fn text(d: &[u8]) -> String {
    let u: Vec<u16> = d.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes([p[0], p[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&u)
}

struct Item {
    key_id: Key,
    window: Window,
    uid: u32,
    callback: u32,
    version: u32,
    state: u32,
    hint: String,
    icon: Option<Arc<Image>>,
}

#[derive(Default)]
pub struct Model(Vec<Item>);

impl Model {
    /// `image` is the copy of `p.hicon`; `accepted`, Explorer's reply.
    pub fn apply(&mut self, p: Request, image: Option<Arc<Image>>, accepted: bool, is_alive: impl Fn(Window) -> bool) {
        let hit = self.0.iter().position(|i| i.key_id == p.key_id);
        if p.action == NIM_DELETE {
            if let Some(i) = hit {
                self.0.remove(i);
            }
            return;
        }
        if p.action == NIM_SETVERSION {
            if let (Some(i), Some(v @ 0..=4)) = (hit, p.version) {
                self.0[i].version = v;
            }
            return;
        }
        // An accepted NIM_MODIFY for an icon we don't know is from one that was already there and didn't hear
        // TaskbarCreated.
        let fresh = p.action == NIM_ADD || (p.action == NIM_MODIFY && accepted && p.callback.is_some() && p.hicon.is_some());
        if p.action != NIM_ADD && p.action != NIM_MODIFY {
            return;
        }
        let i = match hit {
            Some(i) => i,
            None if fresh && is_alive(p.window) => {
                self.0.push(Item { key_id: p.key_id, window: p.window, uid: p.uid, callback: 0, version: 0, state: 0, hint: String::new(), icon: None });
                self.0.len() - 1
            }
            None => return,
        };
        let item = &mut self.0[i];
        if p.action == NIM_ADD {
            // Explorer rejects what already exists; it only counts if from the same owner, or if the old one died.
            if !accepted && item.window != p.window && is_alive(item.window) {
                return;
            }
            item.window = p.window;
            item.uid = p.uid;
            // If accepted, it starts from zero. If rejected, Explorer keeps the version from before us, and the only
            // clue is this field.
            if accepted {
                (item.version, item.state) = (0, 0);
            } else if let Some(v @ 1..=4) = p.version {
                item.version = v;
            }
        }
        if let Some(r) = p.callback {
            item.callback = r;
        }
        if p.hicon.is_some() {
            item.icon = image;
        }
        if let Some(d) = p.hint {
            item.hint = d;
        }
        if let Some((state, mask)) = p.state {
            item.state = item.state & !mask | state & mask;
        }
    }

    pub fn remove_dead_ones(&mut self, is_alive: impl Fn(Window) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|i| is_alive(i.window));
        self.0.len() != before
    }

    pub fn list(&self) -> Vec<TrayIcon> {
        self.0
            .iter()
            .filter(|i| i.state & NIS_HIDDEN.0 == 0 && !matches!(i.key_id, Key::Guid(g) if OF_SYSTEM.contains(&g)))
            .map(|i| TrayIcon { id: name(i.key_id), hint: i.hint.clone(), icon: i.icon.clone() })
            .collect()
    }

    /// The window and the messages (code, wParam, lParam) of a click, in the order Explorer sends them. The second
    /// click of a double click doesn't repeat the first, which already went as `LeftButton`.
    pub fn on_click(&self, id: &str, b: Button, x: i32, y: i32) -> Option<(Window, Vec<(u32, usize, isize)>)> {
        let i = self.0.iter().find(|i| name(i.key_id) == id).filter(|i| i.callback != 0)?;
        let (press_down, lets_go, chooses) = match b {
            Button::LeftButton => (WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT),
            Button::Double => (WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT),
            Button::RightButton => (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU),
        };
        let pair = |low: u32, high: u32| (low & 0xffff) | (high << 16);
        let events = [press_down, lets_go, chooses].into_iter().take(if i.version >= 3 { 3 } else { 2 });
        let messages = events.map(|e| if i.version >= 4 { (i.callback, pair(x as u32, y as u32) as usize, pair(e, i.uid) as i32 as isize) } else { (i.callback, i.uid as usize, e as isize) });
        Some((i.window, messages.collect()))
    }
}

fn name(c: Key) -> String {
    match c {
        Key::Guid(g) => format!("{g:032x}"),
        Key::Window(j, uid) => format!("{j:x}:{uid}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(action: NOTIFY_ICON_MESSAGE, marks: u32, uid: u32) -> Vec<u8> {
        let mut d = vec![0u8; 8 + 956];
        let mut put = |at_place: usize, v: u32| d[at_place..at_place + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x34753423);
        put(4, action.0);
        put(8, 956);
        put(12, 0x10);
        put(16, uid);
        put(20, marks);
        put(24, 0x8001);
        put(28, 0xffff_fff0);
        for (i, c) in "Olá".encode_utf16().enumerate() {
            d[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        d
    }
    fn put(mut d: Vec<u8>, at_place: usize, v: u32) -> Vec<u8> {
        d[8 + at_place..12 + at_place].copy_from_slice(&v.to_le_bytes());
        d
    }
    fn image(v: u8) -> Option<Arc<Image>> {
        Some(Arc::new(Image { width: 1, height: 1, bgra: vec![v; 4] }))
    }
    const ALL_THINGS: u32 = 1 | 2 | 4;

    #[test]
    fn reads_the_wire() {
        let p = decode(&wire(NIM_ADD, ALL_THINGS, 7)).unwrap();
        assert_eq!((p.action, p.key_id, p.callback, p.hicon, p.hint.as_deref()), (NIM_ADD, Key::Window(0x10, 7), Some(0x8001), Some(-16), Some("Olá")));
        assert_eq!(p.state, None);
        let mut g = wire(NIM_ADD, NIF_GUID.0, 7);
        g[8 + 936..8 + 952].copy_from_slice(&[0x73, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d, 0x5b, 0x9c]);
        assert_eq!(decode(&g).unwrap().key_id, Key::Guid(OF_SYSTEM[0]));
    }

    #[test]
    fn short_or_malformed_wire() {
        // No received or declared size may crash the read.
        let integer_part = wire(NIM_ADD, u32::MAX, 7);
        for n in 0..=integer_part.len() {
            let r = decode(&integer_part[..n]);
            assert!(n >= 8 + 952 || r.is_none(), "without the promised GUID, {n}");
            _ = decode(&put(integer_part.clone(), 0, n as u32));
        }
        let without_guid = wire(NIM_ADD, ALL_THINGS | NIF_STATE.0, 7);
        for n in 0..=without_guid.len() {
            assert_eq!(decode(&without_guid[..n]).is_some(), n >= 8 + 24, "{n}");
        }
        assert!(decode(&put(without_guid.clone(), 0, u32::MAX)).is_some());
        // The oldest struct: 64-char tooltip and nothing after.
        let p = decode(&put(without_guid, 0, 152)).unwrap();
        assert_eq!((p.hint.as_deref(), p.state, p.version), (Some("Olá"), None, None));
        // Tooltip without the trailing zero.
        let mut fullscreen = wire(NIM_ADD, ALL_THINGS, 7);
        fullscreen[32..].fill(b'a');
        assert_eq!(decode(&fullscreen).unwrap().hint.unwrap().chars().count(), 128);
    }

    #[test]
    fn adds_changes_and_removes() {
        let mut m = Model::default();
        let mut does = |d: Vec<u8>, img, accepted| {
            m.apply(decode(&d).unwrap(), img, accepted, |_| true);
            m.list()
        };
        assert!(does(wire(NIM_MODIFY, 4, 1), None, true).is_empty(), "incomplete change for an unknown one");
        assert!(does(wire(NIM_MODIFY, ALL_THINGS, 1), image(1), false).is_empty(), "change rejected");
        assert_eq!(does(wire(NIM_MODIFY, ALL_THINGS, 1), image(1), true).len(), 1, "was already in Explorer");
        assert_eq!(does(wire(NIM_ADD, ALL_THINGS, 1), image(1), false).len(), 1, "registered again");
        assert_eq!(does(wire(NIM_ADD, ALL_THINGS, 2), image(2), true).len(), 2);
        let l = does(wire(NIM_MODIFY, 2, 2), image(3), true);
        assert_eq!((l[1].icon.clone(), l[1].hint.as_str()), (image(3), "Olá"), "only the icon changed");
        let hides = put(put(wire(NIM_MODIFY, 8, 2), 280, 1), 284, 1);
        assert_eq!(does(hides, None, true).len(), 1);
        assert_eq!(does(put(wire(NIM_MODIFY, 8, 2), 284, 1), None, true).len(), 2, "came back");
        assert_eq!(does(wire(NIM_DELETE, 0, 1), None, true).len(), 1);
        assert!(!m.remove_dead_ones(|_| true));
        assert!(m.remove_dead_ones(|_| false) && m.list().is_empty());
    }

    #[test]
    fn hides_the_system_ones() {
        let mut m = Model::default();
        let mut p = decode(&wire(NIM_ADD, ALL_THINGS, 1)).unwrap();
        p.key_id = Key::Guid(OF_SYSTEM[2]);
        m.apply(p, None, true, |_| true);
        assert!(m.list().is_empty());
    }

    #[test]
    fn click_according_to_the_version() {
        let mut m = Model::default();
        m.apply(decode(&wire(NIM_ADD, ALL_THINGS, 5)).unwrap(), None, true, |_| true);
        let version = |m: &mut Model, v| m.apply(decode(&put(wire(NIM_SETVERSION, 0, 5), 800, v)).unwrap(), None, true, |_| true);
        assert_eq!(m.on_click("10:5", Button::LeftButton, 1, 2).unwrap(), (0x10, vec![(0x8001, 5, 0x201), (0x8001, 5, 0x202)]));
        version(&mut m, 3);
        assert_eq!(m.on_click("10:5", Button::RightButton, 1, 2).unwrap().1[2], (0x8001, 5, 0x7b));
        version(&mut m, 4);
        assert_eq!(m.on_click("10:5", Button::RightButton, -1, 2).unwrap().1[2], (0x8001, 0x2ffff, 0x5007b));
        assert_eq!(m.on_click("10:5", Button::Double, 1, 2).unwrap().1[0], (0x8001, 0x20001, 0x50203));
        version(&mut m, 9);
        assert_eq!(m.on_click("10:5", Button::LeftButton, 1, 2).unwrap().1.len(), 3, "invalid version is ignored");
        assert!(m.on_click("outro", Button::LeftButton, 1, 2).is_none());
    }
}
