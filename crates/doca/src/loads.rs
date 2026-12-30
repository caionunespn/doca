//! How much CPU and memory each program uses, and how to calm or end one of them.
use crate::relief::{processes, ProcessOf};
use doca_i18n::t;
use doca_types::{App, Image, Load};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{Owned, PWSTR};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;

/// The browser embedded in other programs: counts toward whoever opened it.
const EMBEDDED: &str = "msedgewebview2.exe";
const STEP: Duration = Duration::from_secs(2);
/// How many get in at a time. The ones already in keep going: without them, the card would take them as closed.
const HOW_MANY_OF: usize = 40;

/// The calmed processes; `None` after Doca started exiting.
static CALMED: Mutex<Option<Vec<IsCalm>>> = Mutex::new(Some(vec![]));

#[derive(Clone, Debug, PartialEq)]
struct IsCalm {
    exe: String,
    id: u32,
    born: u64,
    /// Whatever it opened from here on inherited the low priority.
    since: u64,
    /// The previous one.
    priority: PROCESS_CREATION_FLAGS,
}

/// While it exists, measures from time to time.
#[derive(Clone)]
pub struct Watcher(Sender<()>);

impl Watcher {
    /// Doesn't wait for the next time.
    pub fn now(&self) {
        _ = self.0.send(());
    }
}

/// `names`: how the person knows each executable, with the path in lowercase.
pub fn watch(names: HashMap<String, String>, tell: impl Fn(Vec<Load>) + Send + 'static) -> Watcher {
    let (asks, requests) = channel::<()>();
    std::thread::spawn(move || {
        let mut seen: HashMap<String, (String, Option<Arc<Image>>)> = HashMap::new();
        let mut before = measure();
        // Short, so the card isn't left empty.
        let mut delay = Duration::from_millis(700);
        loop {
            if requests.recv_timeout(delay) == Err(std::sync::mpsc::RecvTimeoutError::Disconnected) {
                return;
            }
            // Two requests in a row would give too short a measurement.
            std::thread::sleep(Duration::from_millis(300).saturating_sub(before.when.elapsed()));
            let now = measure();
            let mut n = 0;
            let mut v = weigh(&before, &now);
            v.retain(|p| {
                n += 1;
                n <= HOW_MANY_OF || seen.contains_key(&p.id)
            });
            for p in &mut v {
                let (name, icon) = seen.entry(p.id.clone()).or_insert_with(|| {
                    let app = App { id: p.id.clone(), name: String::new(), exe: Some(p.id.clone().into()) };
                    (names.get(&p.id.to_lowercase()).cloned().unwrap_or_else(|| doca_apps::name(Path::new(&p.id))), doca_apps::icon(&app, 48).map(Arc::new))
                });
                (p.name, p.icon) = (name.clone(), icon.clone());
            }
            tell(v);
            before = now;
            delay = STEP;
        }
    });
    Watcher(asks)
}

struct Measurement {
    when: Instant,
    de: Vec<One>,
}

/// A process, with the program it counts toward.
struct One {
    id: u32,
    born: u64,
    exe: String,
    /// In hundredths of a microsecond of CPU since it was born.
    spent: u64,
    memory: u64,
}

fn opens(id: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Owned<HANDLE>> {
    unsafe { OpenProcess(access, false, id).ok().map(|h| Owned::new(h)) }
}

/// The same process that was measured, not another one that may have taken its number.
fn open_this(id: u32, born: u64, access: PROCESS_ACCESS_RIGHTS) -> Option<Owned<HANDLE>> {
    opens(id, access | PROCESS_QUERY_LIMITED_INFORMATION).filter(|h| times(**h).is_some_and(|t| t.0 == born))
}

/// Those that won't open, from the system or another account, are left out.
fn measure() -> Measurement {
    let everything = processes();
    let mut de: Vec<One> = everything.iter().filter_map(|p| one(p.id)).collect();
    let owners: Vec<Option<String>> = everything.iter().map(|p| owner(p, &everything).and_then(|d| de.iter().find(|u| u.id == d)).map(|u| u.exe.clone())).collect();
    for (p, owner) in everything.iter().zip(owners) {
        if let (Some(d), Some(u)) = (owner, de.iter_mut().find(|u| u.id == p.id)) {
            u.exe = d;
        }
    }
    Measurement { when: Instant::now(), de }
}

/// The program that opened this embedded browser, going through its other processes.
fn owner(p: &ProcessOf, everything: &[ProcessOf]) -> Option<u32> {
    let mut current = p;
    // The number of a parent that already exited may come back on another one, and form a loop.
    for _ in 0..8 {
        if !current.name.eq_ignore_ascii_case(EMBEDDED) {
            return (current.id != p.id).then_some(current.id);
        }
        current = everything.iter().find(|x| x.id == current.parent)?;
    }
    None
}

fn one(id: u32) -> Option<One> {
    let h = opens(id, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (born, spent) = times(*h)?;
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        // The private one, as in Task Manager.
        let memory = if K32GetProcessMemoryInfo(*h, (&raw mut m).cast(), m.cb).as_bool() { m.PrivateWorkingSetSize as u64 } else { 0 };
        Some(One { id, born, exe: path(*h)?, spent, memory })
    }
}

fn path(h: HANDLE) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()? };
    Some(String::from_utf16_lossy(&b[..n as usize]))
}

fn times(h: HANDLE) -> Option<(u64, u64)> {
    let mut t = [FILETIME::default(); 4];
    let [born, left_already, kernel_time, its_own] = &mut t;
    unsafe { GetProcessTimes(h, born, left_already, kernel_time, its_own).ok()? };
    Some((number(&t[0]), number(&t[2]) + number(&t[3])))
}

fn number(t: &FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

fn weigh(before: &Measurement, now: &Measurement) -> Vec<Load> {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let had_some = now.when.duration_since(before.when).as_nanos() as f32 / 100.0 * processors as f32;
    let calmed = CALMED.lock().unwrap_or_else(PoisonError::into_inner);
    add_up(&before.de, &now.de, had_some, |u| calmed.iter().flatten().any(|c| c.id == u.id && c.born == u.born))
}

fn add_up(before: &[One], now: &[One], had_some: f32, is_calm: impl Fn(&One) -> bool) -> Vec<Load> {
    let was: HashMap<(u32, u64), u64> = before.iter().map(|u| ((u.id, u.born), u.spent)).collect();
    let mut addition: HashMap<String, Load> = HashMap::new();
    let myself = std::env::current_exe().unwrap_or_default();
    // Doca itself can't be closed from here either.
    let fixed = |exe: &str| myself.as_os_str().eq_ignore_ascii_case(exe) || App { id: String::new(), name: String::new(), exe: Some(exe.into()) }.of_windows_ui();
    for u in now {
        // A newborn's is all from now.
        let spent = u.spent.saturating_sub(was.get(&(u.id, u.born)).copied().unwrap_or(0));
        let p = addition.entry(u.exe.to_lowercase()).or_insert_with(|| Load { id: u.exe.clone(), of_windows_ui: fixed(&u.exe), ..Default::default() });
        p.processor += spent as f32 / had_some.max(1.0);
        p.memory += u.memory;
        p.is_calm |= is_calm(u);
    }
    let mut v: Vec<Load> = addition.into_values().collect();
    v.iter_mut().for_each(|p| p.processor = p.processor.min(1.0));
    v.sort_by(|a, b| (b.processor, b.memory).partial_cmp(&(a.processor, a.memory)).unwrap_or(std::cmp::Ordering::Equal));
    // Those using lots of memory while idle would end up at the back of the line.
    let mut by_memory = v.split_off(v.len().min(HOW_MANY_OF / 2));
    by_memory.sort_by_key(|p| std::cmp::Reverse(p.memory));
    v.extend(by_memory);
    v
}

/// Efficiency mode: efficiency cores and low priority. shortcut: applies to the processes the program has now; the
/// ones it opens later only join if the person asks again.
pub fn calm_down(exe: &str, sim: bool) {
    let mut guard = CALMED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(calmed) = guard.as_mut() else { return };
    let (of_this, others) = std::mem::take(calmed).into_iter().partition(|c| c.exe.eq_ignore_ascii_case(exe));
    *calmed = others;
    if !sim {
        return drop_on(of_this);
    }
    calmed.extend(of_this);
    for u in measure().de.into_iter().filter(|u| u.exe.eq_ignore_ascii_case(exe)) {
        if calmed.iter().any(|c| c.id == u.id && c.born == u.born) {
            continue;
        }
        let Some(h) = open_this(u.id, u.born, PROCESS_SET_INFORMATION) else { continue };
        let priority = PROCESS_CREATION_FLAGS(unsafe { GetPriorityClass(*h) });
        if priority.0 != 0 && power_saving(*h, true) {
            let since = number(&unsafe { GetSystemTimeAsFileTime() });
            _ = unsafe { SetPriorityClass(*h, IDLE_PRIORITY_CLASS) };
            calmed.push(IsCalm { exe: u.exe, id: u.id, born: u.born, since, priority });
        }
    }
}

/// On exit: what keeps running must not stay slow with no one to undo it.
pub fn release_all() {
    drop_on(CALMED.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default());
}

fn drop_on(calmed: Vec<IsCalm>) {
    if calmed.is_empty() {
        return;
    }
    let alive: Vec<_> = processes().iter().filter_map(|p| Some((p.id, p.parent, times(*opens(p.id, PROCESS_QUERY_LIMITED_INFORMATION)?)?.0))).collect();
    for c in with_heirs(calmed, &alive) {
        let Some(h) = open_this(c.id, c.born, PROCESS_SET_INFORMATION) else { continue };
        power_saving(*h, false);
        // A different priority was chosen by the program itself.
        if unsafe { GetPriorityClass(*h) } == IDLE_PRIORITY_CLASS.0 {
            _ = unsafe { SetPriorityClass(*h, c.priority) };
        }
    }
}

/// With the ones they opened since then, and the ones those opened. `alive`: number, parent and when it was born.
fn with_heirs(mut v: Vec<IsCalm>, alive: &[(u32, u32, u64)]) -> Vec<IsCalm> {
    let mut i = 0;
    while let Some(c) = v.get(i).cloned() {
        for &(id, _, born) in alive.iter().filter(|(_, parent, born)| *parent == c.id && *born >= c.since) {
            if !v.iter().any(|o| o.id == id) {
                v.push(IsCalm { id, born, since: born, ..c.clone() });
            }
        }
        i += 1;
    }
    v
}

fn power_saving(h: HANDLE, sim: bool) -> bool {
    // Without the mask, Windows goes back to deciding on its own.
    let which_ones = if sim { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: which_ones, StateMask: which_ones };
    unsafe { SetProcessInformation(h, ProcessPowerThrottling, (&raw const s).cast(), size_of_val(&s) as u32).is_ok() }
}

/// Held open: meanwhile, none of their numbers passes to another process.
pub fn processes_of(exe: &str) -> Vec<Owned<HANDLE>> {
    measure().de.iter().filter(|u| u.exe.eq_ignore_ascii_case(exe)).filter_map(|u| open_this(u.id, u.born, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)).collect()
}

pub fn terminate(targets: Vec<Owned<HANDLE>>) -> Result<(), String> {
    if targets.is_empty() {
        return Err(t("o Windows não deixa").into());
    }
    // One that already exited when the main one ended is not an error.
    let errors: Vec<_> = targets.iter().filter_map(|h| unsafe { TerminateProcess(**h, 1) }.err()).collect();
    match errors.into_iter().next() {
        Some(e) if targets.iter().all(|h| unsafe { WaitForSingleObject(**h, 0) }.0 != 0) => Err(e.message()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_per_program_only_what_is_new() {
        let u = |id, exe: &str, spent, memory| One { id, born: id.into(), exe: exe.into(), spent, memory };
        let v = add_up(&[u(1, "a", 100, 5), u(2, "b", 0, 5)], &[u(1, "a", 200, 5), u(3, "A", 50, 7), u(2, "b", 10, 1)], 1000.0, |u| u.id == 3);
        assert_eq!(v.iter().map(|p| (p.id.as_str(), (p.processor * 100.0).round(), p.memory, p.is_calm)).collect::<Vec<_>>(), [("a", 15.0, 12, true), ("b", 1.0, 1, false)]);
    }

    #[test]
    fn the_embedded_browser_belongs_to_who_opened_it() {
        let p = |id, parent, name: &str| ProcessOf { id, parent, name: name.into() };
        let v = [p(1, 0, "teams.exe"), p(2, 1, EMBEDDED), p(3, 2, EMBEDDED), p(4, 99, EMBEDDED), p(5, 1, "outro.exe")];
        assert_eq!(v.iter().map(|p| owner(p, &v)).collect::<Vec<_>>(), [None, Some(1), Some(1), None, None]);
    }

    #[test]
    fn who_was_born_of_a_calmed_one_also_goes_back() {
        let c = |id, born, since| IsCalm { exe: "a".into(), id, born, since, priority: NORMAL_PRIORITY_CLASS };
        // 2 already existed; 3 and grandchild 4 didn't; 5 belongs to another.
        let alive = [(1, 0, 10), (2, 1, 20), (3, 1, 60), (4, 3, 70), (5, 9, 80)];
        assert_eq!(with_heirs(vec![c(1, 10, 50)], &alive), [c(1, 10, 50), c(3, 60, 60), c(4, 70, 70)]);
    }

    /// On a program from right here, which no one is using.
    #[test]
    fn calms_and_gives_back() {
        let copy_of = std::env::temp_dir().join(format!("doca-pesos-{}.exe", std::process::id()));
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &copy_of).unwrap();
        let mut child = std::process::Command::new(&copy_of).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let exe = copy_of.to_string_lossy().into_owned();
        let priority = || unsafe { GetPriorityClass(*opens(child.id(), PROCESS_QUERY_LIMITED_INFORMATION).unwrap()) };
        let was = priority();
        calm_down(&exe, true);
        let calm = priority();
        calm_down(&exe, false);
        let (returned_msg, targets) = (priority(), processes_of(&exe));
        let end = terminate(targets);
        _ = child.wait();
        _ = std::fs::remove_file(&copy_of);
        assert_eq!((calm, returned_msg), (IDLE_PRIORITY_CLASS.0, was));
        assert_eq!(end, Ok(()));
    }
}
