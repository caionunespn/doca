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
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::UiaClientsAreListening;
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
}

impl Part {
    pub fn new(kind: Kind, name: impl Into<String>, area: Rect) -> Part {
        Part { kind, name: name.into(), area }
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

/// Where to click, by node.
type Places = Arc<Mutex<HashMap<NodeId, Part>>>;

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
        Kind::Field(text) => n.set_value(text.as_str()),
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

fn tree(v: &View, places: &Places) -> TreeUpdate {
    let ids = ids(v);
    let mut root = Node::new(Role::Window);
    root.set_label(v.title.as_str());
    root.set_children(ids.clone());
    if let Ok(mut m) = places.lock() {
        *m = ids.iter().copied().zip(v.parts.iter().cloned()).collect();
    }
    let focus = v.focus.and_then(|i| ids.get(i)).copied().unwrap_or(ROOT);
    let nodes = std::iter::once((ROOT, root)).chain(ids.into_iter().zip(v.parts.iter().map(node))).collect();
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}

/// The point to press for this request, if the part does that.
fn press_at(p: &Part, action: Action, data: Option<&ActionData>) -> Option<(f32, f32)> {
    let a = p.area;
    match (&p.kind, action, data) {
        (Kind::Slider(_), Action::SetValue, Some(ActionData::NumericValue(v))) => Some((a.x + (a.w - 1.0) * (*v as f32 / 100.0).clamp(0.0, 1.0), a.cy())),
        (Kind::Text | Kind::Title | Kind::Picture | Kind::Slider(_), ..) => None,
        (_, Action::Click, _) => Some((a.cx(), a.cy())),
        _ => None,
    }
}

struct Hands {
    window: isize,
    places: Places,
}

impl ActionHandler for Hands {
    /// Comes on a thread of the reader's; the window hears it as the pointer.
    fn do_action(&mut self, r: ActionRequest) {
        let Some((x, y)) = self.places.lock().ok().and_then(|m| press_at(m.get(&r.target_node)?, r.action, r.data.as_ref())) else { return };
        let at = LPARAM((y as i32 as isize) << 16 | (x as i32 as isize & 0xffff));
        for (m, keys) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            let _ = unsafe { PostMessageW(Some(HWND(self.window as _)), m, WPARAM(keys), at) };
        }
    }
}

struct Host {
    window: HWND,
    adapter: RefCell<Adapter>,
    view: Box<dyn Fn() -> Option<View>>,
    last: RefCell<View>,
    places: Places,
    /// Someone already asked for the tree.
    active: Cell<bool>,
    finger: Finger,
    touch: Touch,
}

/// Owns what it uses: the answer goes to Windows, which can ask again, with nothing borrowed.
struct First(View, Places);
impl ActivationHandler for First {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(&self.0, &self.1))
    }
}

/// Of the subclass and of its clock, away from the numbers the windows use.
const OURS: usize = 0xD0CA_ACCE;
/// Catches what changes without the window getting any message, only while someone listens.
const EVERY: u32 = 250;

impl Host {
    /// Tells what changed since last time.
    fn refresh(&self) {
        if !self.active.get() {
            return;
        }
        // Hidden, nothing of what was there stays behind.
        let v = if unsafe { IsWindowVisible(self.window) }.as_bool() { (self.view)() } else { Some(View::default()) };
        let Some(v) = v else { return };
        if *self.last.borrow() == v {
            return;
        }
        let events = self.adapter.borrow_mut().update_if_active(|| tree(&v, &self.places));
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
            self.last.replace((self.view)().unwrap_or_default());
        }
        let mut first = First(self.last.borrow().clone(), self.places.clone());
        let r = self.adapter.borrow_mut().handle_wm_getobject(w, l, &mut first)?;
        self.active.set(true);
        unsafe { SetTimer(Some(self.window), OURS, EVERY, None) };
        Some(r.into())
    }
}

/// From here on `window` answers screen readers with what `view` says, `None` when it can't tell right now, and
/// understands the `finger`. Ends with the window.
pub fn attach(window: HWND, finger: Finger, view: impl Fn() -> Option<View> + 'static) {
    let places = Places::default();
    let adapter = Adapter::new(accesskit_windows::HWND(window.0), false, Hands { window: window.0 as isize, places: places.clone() });
    let host = Rc::new(Host { window, adapter: RefCell::new(adapter), view: Box::new(view), last: Default::default(), places, active: Cell::new(false), finger, touch: Touch::default() });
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
        let places = Places::default();
        let t = tree(&view(&["Um", "Dois"], Some(1)), &places);
        assert_eq!((t.focus, t.nodes.len(), places.lock().unwrap().len()), (a[1], 3, 2));
        assert_eq!(tree(&view(&[], Some(3)), &places).focus, ROOT);
    }

    #[test]
    fn presses_where_the_part_is() {
        let p = |kind| Part::new(kind, "Volume", rect(100.0, 20.0, 201.0, 10.0));
        assert_eq!(press_at(&p(Kind::Switch(true)), Action::Click, None), Some((200.5, 25.0)));
        assert_eq!(press_at(&p(Kind::Slider(0.2)), Action::SetValue, Some(&ActionData::NumericValue(50.0))), Some((200.0, 25.0)));
        assert_eq!(press_at(&p(Kind::Slider(0.2)), Action::SetValue, Some(&ActionData::NumericValue(900.0))), Some((300.0, 25.0)));
        assert_eq!((press_at(&p(Kind::Slider(0.2)), Action::Click, None), press_at(&p(Kind::Text), Action::Click, None)), (None, None));
    }
}
