//! What a screen reader hears in each window. Doca paints everything by hand, so for Windows each window is empty:
//! this crate tells it which parts there are, where, and which one has the focus. A window describes itself in one
//! function and joins with one line; what the reader asks for comes back as a click at the middle of the part, so
//! there is no second way of doing anything. Until some reader shows up nothing is computed. The finger goes through
//! here too, for the same reason: see `touch`.
mod touch;
use accesskit::{Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, Node, NodeId, Role, Toggled, TreeId, TreeInfo, TreeUpdate};
use accesskit_windows::Adapter;
use smooth_shapes::Rect;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
pub use touch::Finger;
use touch::Touch;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::UiaClientsAreListening;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Button,
    Tab(bool),
    Text,
    Title,
    /// With what is written in it.
    Field(String),
    Switch(bool),
    /// One of a few, and whether it's the current one.
    Choice(bool),
    /// From 0 to 1, along the area.
    Slider(f32),
    /// A drawing whose pieces can be dragged.
    Picture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    /// In pixels, inside the window that takes the pointer.
    pub area: Rect,
    /// How far from each end of the area a slider's knob stops.
    pub ends: f32,
}

impl Part {
    pub fn new(kind: Kind, name: impl Into<String>, area: Rect) -> Part {
        Part { kind, name: name.into(), area, ends: 0.0 }
    }
    pub fn ends(self, ends: f32) -> Part {
        Part { ends, ..self }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub title: String,
    pub parts: Vec<Part>,
    /// Position in `parts` of the one the keyboard acts on.
    pub focus: Option<usize>,
}

const ROOT: NodeId = NodeId(0);

/// The same part keeps its number while the others come and go; that is how the reader knows the focus moved.
fn ids(v: &View) -> Vec<NodeId> {
    let mut repeated = HashMap::new();
    v.parts
        .iter()
        .map(|p| {
            let mut h = DefaultHasher::new();
            (std::mem::discriminant(&p.kind), &p.name).hash(&mut h);
            let n: &mut u64 = repeated.entry(h.finish()).or_default();
            *n += 1;
            n.hash(&mut h);
            NodeId(h.finish() | 1)
        })
        .collect()
}

fn node(p: &Part) -> Node {
    let mut n = Node::new(match p.kind {
        Kind::Button => Role::Button,
        Kind::Tab(_) => Role::Tab,
        Kind::Text => Role::Label,
        Kind::Title => Role::Heading,
        Kind::Field(_) => Role::TextInput,
        Kind::Switch(_) => Role::Switch,
        Kind::Choice(_) => Role::RadioButton,
        Kind::Slider(_) => Role::Slider,
        Kind::Picture => Role::Image,
    });
    // A label's text is its value.
    if p.kind == Kind::Text {
        n.set_value(p.name.as_str());
    } else {
        n.set_label(p.name.as_str());
    }
    let a = p.area;
    n.set_bounds(accesskit::Rect { x0: a.x.into(), y0: a.y.into(), x1: a.right().into(), y1: a.bottom().into() });
    match &p.kind {
        Kind::Text | Kind::Title | Kind::Picture => return n,
        Kind::Tab(sim) => n.set_selected(*sim),
        Kind::Switch(sim) | Kind::Choice(sim) => n.set_toggled(Toggled::from(*sim)),
        Kind::Field(text) => {
            n.set_value(text.as_str());
            n.add_action(Action::SetValue);
        }
        Kind::Slider(v) => {
            n.set_min_numeric_value(0.0);
            n.set_max_numeric_value(100.0);
            n.set_numeric_value((v * 100.0).round().into());
            n.add_action(Action::SetValue);
            return n;
        }
        Kind::Button => {}
    }
    n.add_action(Action::Click);
    n
}

fn tree(v: &View) -> TreeUpdate {
    let ids = ids(v);
    let mut root = Node::new(Role::Window);
    root.set_label(v.title.as_str());
    root.set_children(ids.clone());
    let focus = v.focus.and_then(|i| ids.get(i)).copied().unwrap_or(ROOT);
    let parts = v.parts.iter().map(|p| {
        let mut n = node(p);
        // Only where the keyboard walks.
        if v.focus.is_some() && press_at(p, None).is_some() {
            n.add_action(Action::Focus);
        }
        n
    });
    let nodes = std::iter::once((ROOT, root)).chain(ids.into_iter().zip(parts)).collect();
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}

/// The point to press on this part, with the value from 0 to 1 when that is the request.
fn press_at(p: &Part, value: Option<f32>) -> Option<(f32, f32)> {
    let a = p.area;
    match (&p.kind, value) {
        (Kind::Slider(_), Some(v)) => Some((a.x + p.ends + (a.w - (2.0 * p.ends).max(1.0)) * v.clamp(0.0, 1.0), a.cy())),
        (Kind::Text | Kind::Title | Kind::Picture | Kind::Slider(_), _) | (_, Some(_)) => None,
        _ => Some((a.cx(), a.cy())),
    }
}

/// The request on its way to the window: the node, and the value in thousandths or one of these.
const PRESS: isize = -1;
const WRITE: isize = -2;
const FOCUS: isize = -3;

fn request() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("DocaLeitorPede")) })
}

/// What the reader wants written, until the window comes for it.
type Text = Arc<Mutex<Option<String>>>;

struct Hands {
    window: isize,
    text: Text,
}

impl ActionHandler for Hands {
    /// Comes on a thread of the reader's; only the window's knows where the part is by now.
    fn do_action(&mut self, r: ActionRequest) {
        let value = match (r.action, r.data) {
            (Action::Click, _) => PRESS,
            (Action::Focus, _) => FOCUS,
            (Action::SetValue, Some(ActionData::Value(v))) => {
                *self.text.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.into());
                WRITE
            }
            (Action::SetValue, Some(ActionData::NumericValue(v))) => (v.clamp(0.0, 100.0) * 10.0).round() as isize,
            _ => return,
        };
        let _ = unsafe { PostMessageW(Some(HWND(self.window as _)), request(), WPARAM(r.target_node.0 as usize), LPARAM(value)) };
    }
}

struct Host {
    window: HWND,
    adapter: RefCell<Adapter>,
    view: Box<dyn Fn() -> Option<View>>,
    last: RefCell<View>,
    /// Someone already asked for the tree.
    active: Cell<bool>,
    text: Text,
    /// On the way to a part, the ones it goes through are not news.
    passing: Cell<bool>,
    finger: Finger,
    touch: Touch,
}

/// Owns what it uses: the answer goes to Windows, which can ask again, with nothing borrowed.
struct First(View);
impl ActivationHandler for First {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(&self.0))
    }
}

/// Of the subclass and of its clock, away from the numbers the windows use.
const OURS: usize = 0xD0CA_ACCE;
/// Catches what changes without the window getting any message, only while someone listens.
const EVERY: u32 = 250;

impl Host {
    /// Hidden, nothing of what was there stays behind.
    fn now(&self) -> Option<View> {
        if unsafe { IsWindowVisible(self.window) }.as_bool() {
            (self.view)()
        } else {
            Some(View::default())
        }
    }
    /// The window hears it as the pointer. A part that left in the meantime, or that is another one now, isn't pressed.
    fn press(&self, node: NodeId, value: Option<f32>) {
        let Some((x, y)) = self.now().and_then(|v| press_at(&v.parts[ids(&v).iter().position(|i| *i == node)?], value)) else { return };
        let at = LPARAM((y as i32 as isize) << 16 | (x.round() as i32 as isize & 0xffff));
        for (m, keys) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            unsafe { SendMessageW(self.window, m, Some(WPARAM(keys)), Some(at)) };
        }
    }
    /// As if typed over what was there.
    fn write(&self, node: NodeId) {
        const SELECT_ALL: u16 = 1;
        const ERASE: u16 = 8;
        // Of two requests in a row, the first one already took the newest text.
        let Some(text) = self.text.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let is_field = |v: View| ids(&v).iter().position(|i| *i == node).is_some_and(|i| matches!(v.parts[i].kind, Kind::Field(_)));
        if !self.now().is_some_and(is_field) {
            return;
        }
        self.press(node, None);
        let plain: String = text.chars().filter(|c| !c.is_control()).collect();
        for unit in [SELECT_ALL, ERASE].into_iter().chain(plain.encode_utf16()) {
            unsafe { SendMessageW(self.window, WM_CHAR, Some(WPARAM(unit.into())), Some(LPARAM(1))) };
        }
    }
    /// Walks there with Tab, which each window already understands. Where Tab does nothing, stays.
    fn walk(&self, node: NodeId) {
        // A list that rolls has more than what is in sight, but not this much.
        const FAR: usize = 1000;
        let at = || self.now().and_then(|v| ids(&v).get(v.focus?).copied());
        let Some(start) = at() else { return };
        self.passing.set(true);
        let mut here = start;
        for _ in 0..FAR {
            if here == node {
                break;
            }
            unsafe { SendMessageW(self.window, WM_KEYDOWN, Some(WPARAM(VK_TAB.0.into())), Some(LPARAM(1))) };
            match at() {
                Some(next) if next != here && next != start => here = next,
                _ => break,
            }
        }
        self.passing.set(false);
        self.refresh();
    }
    /// Tells what changed since last time.
    fn refresh(&self) {
        if !self.active.get() || self.passing.get() {
            return;
        }
        let Some(v) = self.now() else { return };
        if *self.last.borrow() == v {
            return;
        }
        let events = self.adapter.borrow_mut().update_if_active(|| tree(&v));
        self.last.replace(v);
        // Windows can ask again in the middle of this.
        if let Some(e) = events {
            e.raise();
        }
    }
    /// Whether at the point there is something a finger drags.
    fn holds(&self, x: f32, y: f32) -> bool {
        (self.view)().is_some_and(|v| v.parts.iter().any(|p| matches!(p.kind, Kind::Slider(_) | Kind::Picture) && p.area.contains(x, y)))
    }
    fn focus(&self, sim: bool) {
        let events = self.adapter.borrow_mut().update_window_focus_state(sim);
        if let Some(e) = events {
            e.raise();
        }
    }
    fn answer(&self, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if self.active.get() {
            self.refresh();
        } else {
            self.last.replace(self.now().unwrap_or_default());
        }
        let mut first = First(self.last.borrow().clone());
        let r = self.adapter.borrow_mut().handle_wm_getobject(w, l, &mut first)?;
        self.active.set(true);
        unsafe { SetTimer(Some(self.window), OURS, EVERY, None) };
        Some(r.into())
    }
}

/// From here on `window` answers screen readers with what `view` says, `None` when it can't tell right now, and
/// understands the `finger`. Ends with the window.
pub fn attach(window: HWND, finger: Finger, view: impl Fn() -> Option<View> + 'static) {
    attach_with(Text::default(), window, finger, view)
}
fn attach_with(text: Text, window: HWND, finger: Finger, view: impl Fn() -> Option<View> + 'static) {
    let adapter = Adapter::new(accesskit_windows::HWND(window.0), false, Hands { window: window.0 as isize, text: text.clone() });
    let host = Rc::new(Host {
        window,
        adapter: RefCell::new(adapter),
        view: Box::new(view),
        last: Default::default(),
        active: Cell::new(false),
        text,
        passing: Cell::new(false),
        finger,
        touch: Touch::default(),
    });
    unsafe {
        let p = Rc::into_raw(host);
        if !SetWindowSubclass(window, Some(listens), OURS, p as usize).as_bool() {
            drop(Rc::from_raw(p));
        }
    }
}

unsafe extern "system" fn listens(window: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, host: usize) -> LRESULT {
    let p = host as *const Host;
    // The message may destroy the window; this copy holds until the end.
    Rc::increment_strong_count(p);
    let host = Rc::from_raw(p);
    match m {
        WM_GESTURENOTIFY => {
            host.touch.begins(window, l, host.finger, |x, y| host.holds(x, y));
            DefSubclassProc(window, m, w, l)
        }
        WM_GESTURE if host.touch.slides(window, l, host.finger) => LRESULT(0),
        _ if host.touch.is_echo(m, l) => LRESULT(0),
        _ if m == request() => {
            let node = NodeId(w.0 as u64);
            match l.0 {
                WRITE => host.write(node),
                FOCUS => host.walk(node),
                v => host.press(node, (v >= 0).then_some(v as f32 / 1000.0)),
            }
            LRESULT(0)
        }
        WM_GETOBJECT => host.answer(w, l).unwrap_or_else(|| DefSubclassProc(window, m, w, l)),
        WM_TIMER if w.0 == OURS => {
            if UiaClientsAreListening().as_bool() {
                host.refresh();
            } else {
                // Whoever comes back asks for the tree again.
                let _ = KillTimer(Some(window), OURS);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(window, Some(listens), OURS);
            Rc::decrement_strong_count(p);
            DefSubclassProc(window, m, w, l)
        }
        _ => {
            let r = DefSubclassProc(window, m, w, l);
            host.touch.lifts(window, m, l);
            match m {
                WM_SETFOCUS | WM_KILLFOCUS => host.focus(m == WM_SETFOCUS),
                // The arrows must be heard right away.
                WM_KEYDOWN | WM_CHAR => host.refresh(),
                _ => {}
            }
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    fn view(names: &[&str], focus: Option<usize>) -> View {
        View { title: "Janela".into(), parts: names.iter().enumerate().map(|(i, n)| Part::new(Kind::Button, *n, rect(10.0, 40.0 * i as f32, 100.0, 40.0))).collect(), focus }
    }

    #[test]
    fn a_part_keeps_its_number_when_others_come_and_go() {
        let (a, b) = (ids(&view(&["Um", "Dois", "Dois"], None)), ids(&view(&["Zero", "Um", "Dois"], None)));
        assert_eq!((a[0], a[1]), (b[1], b[2]));
        assert_ne!(a[1], a[2], "two with the same name");
        let t = tree(&view(&["Um", "Dois"], Some(1)));
        assert_eq!((t.focus, t.nodes.len()), (a[1], 3));
        assert_eq!(tree(&view(&[], Some(3))).focus, ROOT);
    }

    #[test]
    fn presses_where_the_part_is() {
        let p = |kind| Part::new(kind, "Volume", rect(100.0, 20.0, 201.0, 10.0));
        assert_eq!(press_at(&p(Kind::Switch(true)), None), Some((200.5, 25.0)));
        assert_eq!(press_at(&p(Kind::Slider(0.2)), Some(0.5)), Some((200.0, 25.0)));
        assert_eq!(press_at(&p(Kind::Slider(0.2)), Some(9.0)), Some((300.0, 25.0)));
        assert_eq!(press_at(&p(Kind::Slider(0.2)).ends(10.0), Some(0.0)), Some((110.0, 25.0)), "the knob stops before the end");
        assert_eq!(press_at(&p(Kind::Slider(0.2)).ends(10.0), Some(1.0)), Some((291.0, 25.0)));
        assert_eq!((press_at(&p(Kind::Slider(0.2)), None), press_at(&p(Kind::Text), None), press_at(&p(Kind::Button), Some(0.5))), (None, None, None));
    }

    /// A field and two buttons, in a window that walks with Tab.
    #[test]
    fn the_reader_writes_in_a_field_and_moves_the_focus() {
        #[derive(Default)]
        struct State {
            text: String,
            chosen: bool,
            focus: usize,
        }
        thread_local!(static S: RefCell<State> = RefCell::default());
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            S.with_borrow_mut(|s| match (m, w.0) {
                (WM_KEYDOWN, _) => s.focus = (s.focus + 1) % 3,
                (WM_LBUTTONDOWN, _) => s.focus = (l.0 >> 16) as usize / 40,
                (WM_CHAR, 1) => s.chosen = true,
                (WM_CHAR, 8) if s.chosen => (s.text, s.chosen) = Default::default(),
                (WM_CHAR, c) => s.text.push(char::from_u32(c as u32).unwrap()),
                _ => {}
            });
            DefWindowProcW(h, m, w, l)
        }
        let window = unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DocaLeitorTeste"), ..Default::default() };
            RegisterClassW(&class);
            // Off every screen: hidden windows have nothing to say.
            CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.lpszClassName, w!(""), WS_POPUP | WS_VISIBLE, -9000, 0, 100, 120, None, None, None, None).unwrap()
        };
        let now = || {
            S.with_borrow(|s| {
                let mut v = view(&["Nome", "Salvar", "Voltar"], Some(s.focus));
                v.parts[0].kind = Kind::Field(s.text.clone());
                v
            })
        };
        S.with_borrow_mut(|s| s.text = "antes".into());
        let text = Text::default();
        attach_with(text.clone(), window, Finger::Drags, move || Some(now()));
        let ids = ids(&now());
        let mut hands = Hands { window: window.0 as isize, text };
        let mut ask = |action, target_node, data| {
            hands.do_action(ActionRequest { action, target_node, target_tree: TreeId::ROOT, data });
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, Some(window), 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            S.with_borrow(|s| (s.text.clone(), s.focus))
        };
        let write = |s: &str| Some(ActionData::Value(s.into()));
        assert_eq!(ask(Action::Focus, ids[2], None), ("antes".into(), 2));
        assert_eq!(ask(Action::SetValue, ids[0], write("Maré\n2")), ("Maré2".into(), 0), "over what was there, without line breaks");
        assert_eq!(ask(Action::SetValue, ids[1], write("x")), ("Maré2".into(), 0), "a button has no text");
        assert_eq!(ask(Action::SetValue, ids[0], write("")), (String::new(), 0));
        // Two in a row, before the window came for the first.
        let _ = unsafe { PostMessageW(Some(window), request(), WPARAM(ids[0].0 as usize), LPARAM(WRITE)) };
        S.with_borrow_mut(|s| s.text = "fica".into());
        assert_eq!(ask(Action::Click, ids[0], None).0, "fica");
        assert_eq!(ask(Action::Focus, NodeId(7), None).1, 0, "one that left: goes around and back");
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
