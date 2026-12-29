use super::*;
use std::cell::{Cell, RefCell};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AUTO: u32 = ABS_AUTOHIDE | ABS_ALWAYSONTOP;

struct Fake {
    file: PathBuf,
    bars: RefCell<Vec<Window>>,
    visible: Cell<bool>,
    state: Cell<u32>,
    refuse_hiding: bool,
    /// Show and hide requests only take effect after a `wait_until`, as on Windows.
    queue: RefCell<Vec<bool>>,
    /// Explorer comes back after this many waits.
    back_in: Cell<Option<u32>>,
    all_made: RefCell<Vec<String>>,
}

impl Fake {
    fn fresh(name: &str, state: u32) -> Fake {
        let folder = folder(name);
        Fake {
            file: folder.join("Doca").join("barra.json"),
            bars: vec![1, 2].into(),
            visible: true.into(),
            state: state.into(),
            refuse_hiding: false,
            queue: vec![].into(),
            back_in: None.into(),
            all_made: vec![].into(),
        }
    }
    fn notes_down(&self, text: &str) {
        std::fs::create_dir_all(self.file.parent().unwrap()).unwrap();
        std::fs::write(&self.file, text).unwrap();
    }
    fn settle(&self) {
        for v in self.queue.borrow_mut().drain(..) {
            self.visible.set(v);
        }
    }
    fn normal(&self, state: u32) -> bool {
        self.settle();
        self.visible.get() && self.state.get() == state && !self.file.exists()
    }
}

impl TaskbarSystem for Fake {
    fn bars(&self) -> Vec<Window> {
        self.bars.borrow().clone()
    }
    fn state(&self) -> Option<u32> {
        (!self.bars.borrow().is_empty()).then(|| self.state.get())
    }
    fn set_state(&self, state: u32) {
        self.all_made.borrow_mut().push(format!("estado {state} anotado={}", self.file.exists()));
        self.state.set(state);
    }
    fn show(&self, bar: Window, sim: bool) -> bool {
        self.all_made.borrow_mut().push(format!("mostrar {bar} {sim} anotado={}", self.file.exists()));
        if !sim && self.refuse_hiding && bar == 2 {
            return false;
        }
        self.queue.borrow_mut().push(sim);
        true
    }
    fn visible(&self, _: Window) -> bool {
        self.visible.get()
    }
    fn wait_until(&self) {
        self.settle();
        if let Some(n) = self.back_in.get() {
            self.back_in.set(n.checked_sub(1));
            if n == 0 {
                *self.bars.borrow_mut() = vec![7];
            }
        }
    }
}

fn folder(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("doca-barra-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn notes_before_touching_and_gives_back() {
    for original in [0, ABS_ALWAYSONTOP, AUTO] {
        let s = Fake::fresh(&format!("ordem{original}"), original);
        hide_with(&s, &s.file).unwrap();
        let turns_on = original | ABS_AUTOHIDE;
        assert_eq!(*s.all_made.borrow(), [format!("estado {turns_on} anotado=true"), "mostrar 1 false anotado=true".into(), "mostrar 2 false anotado=true".into()]);
        assert!(!s.file.with_extension("tmp").exists());
        s.settle();
        assert!(!s.visible.get());
        restore_with(&s, &s.file).unwrap();
        assert!(s.normal(original));
    }
}

#[test]
fn hiding_again_keeps_the_state_of_the_user() {
    let s = Fake::fresh("dupla", ABS_ALWAYSONTOP);
    hide_with(&s, &s.file).unwrap();
    // Explorer restarted: new taskbar, visible, with our auto-hide.
    s.settle();
    *s.bars.borrow_mut() = vec![9];
    s.visible.set(true);
    hide_with(&s, &s.file).unwrap();
    s.settle();
    assert!(!s.visible.get());
    assert_eq!(read(&s.file), Ok(Some(ABS_ALWAYSONTOP)));
    restore_with(&s, &s.file).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn restoring_is_idempotent_and_without_a_note_touches_nothing() {
    let s = Fake::fresh("idem", AUTO);
    restore_with(&s, &s.file).unwrap();
    assert!(s.all_made.borrow().is_empty());
    hide_with(&s, &s.file).unwrap();
    restore_with(&s, &s.file).unwrap();
    let n = s.all_made.borrow().len();
    restore_with(&s, &s.file).unwrap();
    assert_eq!(s.all_made.borrow().len(), n);
}

#[test]
fn a_hide_still_queued_does_not_fool_the_check() {
    let s = Fake::fresh("fila", ABS_ALWAYSONTOP);
    hide_with(&s, &s.file).unwrap();
    assert!(s.visible.get(), "the request has not been handled yet");
    restore_with(&s, &s.file).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn a_corrupt_note_gives_the_default() {
    for (i, text) in ["", "{", "[]", r#"{"estado":"x"}"#, r#"{"estado":99}"#, "\0\0\0"].iter().enumerate() {
        let s = Fake::fresh(&format!("corrompida{i}"), AUTO);
        s.visible.set(false);
        s.notes_down(text);
        restore_with(&s, &s.file).unwrap();
        assert!(s.normal(DEFAULT_ONE), "{text:?}");
    }
}

#[test]
fn an_unreadable_note_shows_the_taskbar_and_stays() {
    let s = Fake::fresh("ilegivel", AUTO);
    s.visible.set(false);
    // A folder in place of the file: it exists and can't be read.
    std::fs::create_dir_all(&s.file).unwrap();
    assert!(hide_with(&s, &s.file).is_err());
    assert!(s.all_made.borrow().is_empty());
    assert!(restore_with(&s, &s.file).is_err());
    assert!(s.visible.get() && pending_in(&s.file));
}

#[test]
fn without_explorer_keeps_the_note() {
    let s = Fake::fresh("ausente", ABS_ALWAYSONTOP);
    hide_with(&s, &s.file).unwrap();
    s.settle();
    s.bars.borrow_mut().clear();
    assert!(restore_with(&s, &s.file).is_err());
    assert!(pending_in(&s.file));
    // Comes back in the middle of the wait.
    s.back_in.set(Some(3));
    restore_with(&s, &s.file).unwrap();
    assert!(s.normal(ABS_ALWAYSONTOP));
    // Absent when hiding: don't note or touch.
    s.bars.borrow_mut().clear();
    s.all_made.borrow_mut().clear();
    assert!(hide_with(&s, &s.file).is_err());
    assert!(s.all_made.borrow().is_empty() && !s.file.exists());
}

#[test]
fn failing_to_note_does_not_hide() {
    let s = Fake::fresh("semdisco", ABS_ALWAYSONTOP);
    // A file where the folder should be.
    std::fs::write(s.file.parent().unwrap(), "").unwrap();
    assert!(hide_with(&s, &s.file).is_err());
    assert!(s.all_made.borrow().is_empty() && s.visible.get());
}

#[test]
fn half_hiding_is_undone() {
    let s = Fake { refuse_hiding: true, ..Fake::fresh("metade", ABS_ALWAYSONTOP) };
    assert!(hide_with(&s, &s.file).is_err());
    assert!(s.normal(ABS_ALWAYSONTOP));
}

#[test]
fn reads_the_real_state() {
    let s = Windows;
    println!("bars {:?}, state {:?}", s.bars(), s.state());
    if let Some(e) = s.state() {
        assert!(e <= AUTO);
    }
}

#[test]
fn guard_arguments() {
    let reads = |t: &str| guard::creation_in_arguments(t.split(' ').map(String::from));
    assert_eq!(reads("doca.exe --guarda 12 345"), Some(345));
    assert_eq!(reads("doca.exe --guarda 12"), None);
    assert_eq!(reads("doca.exe"), None);
}

fn helper() -> Child {
    Command::new(std::env::current_exe().unwrap()).args(["--exact", "tests::helper_process", "--ignored"]).stdout(Stdio::null()).spawn().unwrap()
}

#[test]
#[ignore = "só serve de processo para os testes do guarda"]
fn helper_process() {
    std::thread::sleep(Duration::from_secs(20));
}

#[test]
fn the_guard_waits_for_the_process_to_die_and_insists() {
    let rating = folder("guarda").join("barra.json");
    std::fs::write(&rating, "{}").unwrap();
    let mut child = helper();
    let pid = child.id();
    let created_at = guard::creation(windows::Win32::Foundation::HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&child)));
    assert!(created_at.is_some());
    let n2 = rating.clone();
    let guard = std::thread::spawn(move || {
        let times_n = Cell::new(0);
        guard::wait_and_restore(pid, created_at, || {
            times_n.set(times_n.get() + 1);
            times_n.get() == 2 && std::fs::remove_file(&n2).is_ok()
        });
        times_n.get()
    });
    std::thread::sleep(Duration::from_millis(500));
    assert!(!guard.is_finished() && rating.exists());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(guard.join().unwrap(), 2);
    assert!(!rating.exists());
}

#[test]
fn the_guard_does_not_wait_for_a_foreign_or_missing_pid() {
    let mut child = helper();
    let start = Instant::now();
    let times_n = Cell::new(0);
    let calc = || {
        times_n.set(times_n.get() + 1);
        true
    };
    // The creation time doesn't match: the pid was reused.
    guard::wait_and_restore(child.id(), Some(1), calc);
    // Pids are multiples of 4; this one doesn't exist.
    guard::wait_and_restore(u32::MAX, Some(1), calc);
    let took = start.elapsed();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(times_n.get(), 2);
    assert!(took < Duration::from_secs(5));
}
