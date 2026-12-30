//! The notifications Windows keeps.
mod code;

use doca_types::Notice;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, SYSTEMTIME, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows_core::{Result as Res, PCWSTR};

const MAXIMUM: usize = 50;
/// Without a package, Windows refuses the `NotificationChanged` event (0x80070490). Listing costs about 45 ms of CPU,
/// so what says something changed is the timestamp of the file where Windows keeps notifications. Nothing in it is
/// read.
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// Even without it changing.
const VERIFY: Duration = Duration::from_secs(30);
/// Without the file.
const VERIFY_WITHOUT_FILE: Duration = Duration::from_secs(5);
/// What `Notices::fresh` answers when the person said no.
pub const DENIED: &str = "O Windows não deixa a Doca ler as notificações. Para liberar, abra Configurações > Privacidade e segurança > \
Notificações e ligue o acesso dos aplicativos às notificações.";

enum Request {
    Remove(u32),
    Clear,
}

/// A Windows event that resets itself.
struct Event(HANDLE);
// SAFETY: an event can be signaled and waited on from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}
impl Event {
    fn fresh() -> Res<Event> {
        unsafe { CreateEventW(None, false, false, None) }.map(Event)
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// While it exists, `notice` is called (from another thread) with the new list, newest first. Dropping waits for the
/// current notice to finish, so `notice` must not wait on the thread doing the drop.
pub struct Notices {
    requests: Option<Sender<Request>>,
    wake: Arc<Event>,
    watcher: Option<JoinHandle<()>>,
}

impl Notices {
    /// Error if Windows won't let us read notifications. If the person hasn't decided yet, waits for their answer:
    /// don't call from the window thread.
    pub fn fresh(notice: impl Fn(Vec<Notice>) + Send + 'static) -> Result<Notices, String> {
        Notices::up_to(MAXIMUM, notice)
    }
    fn up_to(maximum: usize, notice: impl Fn(Vec<Notice>) + Send + 'static) -> Result<Notices, String> {
        let wake = Arc::new(Event::fresh().map_err(|e| format!("Não deu para vigiar as notificações: {e}"))?);
        let wakes = wake.clone();
        let (requests, receives) = channel();
        let (answers, answer) = channel();
        let watcher = std::thread::Builder::new()
            .name("doca-avisos".into())
            .spawn(move || match open() {
                Ok(listener_iface) => {
                    let _ = answers.send(Ok(()));
                    watch(&listener_iface, &receives, &wakes, maximum, notice);
                }
                Err(e) => {
                    let _ = answers.send(Err(e));
                }
            })
            .map_err(|e| format!("Não deu para vigiar as notificações: {e}"))?;
        answer.recv().map_err(|_| "A leitura das notificações parou sozinha.".to_string())??;
        Ok(Notices { requests: Some(requests), wake, watcher: Some(watcher) })
    }
    pub fn remove(&self, id: u32) {
        self.ask_for(Request::Remove(id));
    }
    pub fn clear(&self) {
        self.ask_for(Request::Clear);
    }
    fn ask_for(&self, request: Request) {
        if let Some(p) = &self.requests {
            let _ = p.send(request);
            let _ = unsafe { SetEvent(self.wake.0) };
        }
    }
}

/// While it exists, `notice` is called (from another thread) with who sent each sign-in code that arrives, and the
/// code. The notifications already there don't count. Errors and waits like `Notices::fresh`.
pub fn watch_codes(notice: impl Fn(String, String) + Send + 'static) -> Result<Notices, String> {
    let seen = std::cell::RefCell::new(None);
    // All of them: past a limit, an old one that comes back into the list would look new.
    Notices::up_to(usize::MAX, move |all| {
        codes(&mut seen.borrow_mut(), &all).into_iter().for_each(|(who, code)| notice(who, code));
    })
}

fn codes(seen: &mut Option<HashSet<u32>>, all: &[Notice]) -> Vec<(String, String)> {
    arrived(seen, all).into_iter().filter_map(|n| Some((n.name.clone(), code::login_code(&format!("{}\n{}", n.title, n.text))?))).collect()
}

/// The ones that weren't in the last list; on the first one, none.
fn arrived<'a>(seen: &mut Option<HashSet<u32>>, all: &'a [Notice]) -> Vec<&'a Notice> {
    let before = seen.replace(all.iter().map(|n| n.id).collect());
    all.iter().filter(|n| before.as_ref().is_some_and(|b| !b.contains(&n.id))).collect()
}

impl Drop for Notices {
    fn drop(&mut self) {
        self.requests = None;
        let _ = unsafe { SetEvent(self.wake.0) };
        if let Some(v) = self.watcher.take() {
            // If the one dropping is `notice` itself, waiting for it would deadlock.
            if v.thread().id() != std::thread::current().id() {
                let _ = v.join();
            }
        }
    }
}

fn open() -> Result<UserNotificationListener, String> {
    let failed = |e: windows_core::Error| format!("O Windows não abriu a lista de notificações: {e}");
    let listener_iface = UserNotificationListener::Current().map_err(failed)?;
    let mut access = listener_iface.GetAccessStatus().map_err(failed)?;
    if access == Access::Unspecified {
        access = listener_iface.RequestAccessAsync().and_then(|o| o.join()).map_err(failed)?;
    }
    if access == Access::Allowed {
        Ok(listener_iface)
    } else {
        Err(DENIED.into())
    }
}

/// A notification already read, with its time as a FILETIME (UTC).
struct ReadOne {
    created_at: i64,
    notice: Notice,
}

fn watch(listener_iface: &UserNotificationListener, requests: &Receiver<Request>, wake: &Event, maximum: usize, notice: impl Fn(Vec<Notice>)) {
    let mut read_ones: Vec<ReadOne> = vec![];
    let mut previous_day = None;
    let file = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Notifications\wpndatabase.db-wal"));
    let mark = || file.as_ref().and_then(|a| std::fs::metadata(a).ok()?.modified().ok());
    loop {
        // Before listing, so we don't miss one that arrives in the middle.
        let view = mark();
        let today = unsafe { GetLocalTime() };
        let day = (today.wYear, today.wMonth, today.wDay);
        if let Some(now) = enumerate_all(listener_iface) {
            let changed = refresh(&mut read_ones, &now, |n| n.0, |n| read(n.0, &n.1));
            // When the day rolls over, the time of older ones becomes a date.
            if changed || previous_day != Some(day) {
                previous_day = Some(day);
                notice(assemble(&read_ones, maximum, |created_at| local(created_at).map(|t| when(&t, &today, PCWSTR::null())).unwrap_or_default()));
            }
        }
        let since = Instant::now();
        let deadline = if view.is_some() { VERIFY } else { VERIFY_WITHOUT_FILE };
        loop {
            let reason = unsafe { WaitForSingleObject(wake.0, LOOK_EVERY.as_millis() as u32) };
            if reason == WAIT_FAILED {
                return;
            }
            if reason == WAIT_OBJECT_0 || mark() != view || since.elapsed() >= deadline {
                break;
            }
        }
        loop {
            match requests.try_recv() {
                Ok(Request::Remove(id)) => drop(listener_iface.RemoveNotification(id)),
                // `ClearNotifications` removes nothing for an unpackaged program; one by one, they go.
                Ok(Request::Clear) => enumerate_all(listener_iface).into_iter().flatten().for_each(|(id, _)| drop(listener_iface.RemoveNotification(id))),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }
}

/// `None` on a transient failure; empty if permission was revoked midway.
fn enumerate_all(listener_iface: &UserNotificationListener) -> Option<Vec<(u32, UserNotification)>> {
    match listener_iface.GetNotificationsAsync(NotificationKinds::Toast).and_then(|o| o.join()) {
        Ok(v) => Some(v.into_iter().filter_map(|n| Some((n.Id().ok()?, n))).collect()),
        Err(_) => (listener_iface.GetAccessStatus() != Ok(Access::Allowed)).then(Vec::new),
    }
}

/// Forgets the ones that left and reads only the new ones. Says whether anything changed.
fn refresh<N>(read_ones: &mut Vec<ReadOne>, now: &[N], id: impl Fn(&N) -> u32, read: impl Fn(&N) -> ReadOne) -> bool {
    let ids: HashSet<u32> = now.iter().map(&id).collect();
    let before = read_ones.len();
    read_ones.retain(|l| ids.contains(&l.notice.id));
    let have_left = read_ones.len() != before;
    let known: HashSet<u32> = read_ones.iter().map(|l| l.notice.id).collect();
    let stayed = read_ones.len();
    read_ones.extend(now.iter().filter(|n| !known.contains(&id(n))).map(read));
    have_left || read_ones.len() != stayed
}

fn assemble(read_ones: &[ReadOne], maximum: usize, hour: impl Fn(i64) -> String) -> Vec<Notice> {
    let mut order: Vec<&ReadOne> = read_ones.iter().collect();
    order.sort_by_key(|l| std::cmp::Reverse((l.created_at, l.notice.id)));
    order.into_iter().take(maximum).map(|l| Notice { hour: hour(l.created_at), ..l.notice.clone() }).collect()
}

fn read(id: u32, n: &UserNotification) -> ReadOne {
    let program = n.AppInfo();
    let app = program.as_ref().ok().and_then(|p| p.AppUserModelId().ok()).unwrap_or_default().to_string();
    let name = program.ok().and_then(|p| p.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default().to_string();
    let (title, text) = separate(&texts(n).unwrap_or_default());
    let created_at = n.CreationTime().map(|t| t.UniversalTime).unwrap_or_default();
    ReadOne { created_at, notice: Notice { id, app, name, title, text, hour: String::new() } }
}

fn texts(n: &UserNotification) -> Res<Vec<String>> {
    let model = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    model.GetTextElements()?.into_iter().map(|t| Ok(t.Text()?.to_string())).collect()
}

/// The first written line is the title; the rest is the text.
fn separate(texts: &[String]) -> (String, String) {
    let mut rows = texts.iter().flat_map(|t| t.lines()).map(str::trim).filter(|l| !l.is_empty());
    let title = rows.next().unwrap_or_default().to_string();
    (title, rows.collect::<Vec<_>>().join("\n"))
}

fn local(created_at: i64) -> Res<SYSTEMTIME> {
    let f = FILETIME { dwLowDateTime: created_at as u32, dwHighDateTime: (created_at >> 32) as u32 };
    let (mut utc, mut local) = Default::default();
    unsafe {
        FileTimeToSystemTime(&f, &mut utc)?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local)?;
    }
    Ok(local)
}

/// The short time, or the short date if not today. A null language is the user's.
fn when(t: &SYSTEMTIME, today: &SYSTEMTIME, language: PCWSTR) -> String {
    let mut b = [0u16; 80];
    let n = if (t.wYear, t.wMonth, t.wDay) == (today.wYear, today.wMonth, today.wDay) {
        unsafe { GetTimeFormatEx(language, TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut b)) }
    } else {
        unsafe { GetDateFormatEx(language, DATE_SHORTDATE, Some(t), PCWSTR::null(), Some(&mut b), PCWSTR::null()) }
    };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_core::w;

    fn read_one(id: u32, created_at: i64) -> ReadOne {
        ReadOne { created_at, notice: Notice { id, app: String::new(), name: String::new(), title: String::new(), text: String::new(), hour: String::new() } }
    }

    #[test]
    fn the_first_line_is_the_title() {
        let s = |v: &[&str]| separate(&v.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&["Ana", "oi", "tudo bem?"]), ("Ana".into(), "oi\ntudo bem?".into()));
        assert_eq!(s(&["", " Ana\r\noi "]), ("Ana".into(), "oi".into()));
        assert_eq!(s(&["só título"]), ("só título".into(), String::new()));
        assert_eq!(s(&[]), (String::new(), String::new()));
    }

    #[test]
    fn newest_first_and_at_most_fifty() {
        let read_ones: Vec<_> = (0..60).map(|i| read_one(i, (i as i64 * 7) % 60)).collect();
        let r = assemble(&read_ones, MAXIMUM, |c| c.to_string());
        assert_eq!(r.iter().map(|a| a.hour.clone()).collect::<Vec<_>>(), (10..60).rev().map(|c| c.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn only_what_arrives_after_the_first_list() {
        let all = |ids: &[u32]| ids.iter().map(|i| read_one(*i, 0).notice).collect::<Vec<_>>();
        let mut seen = None;
        let mut ids = |now: &[u32]| arrived(&mut seen, &all(now)).iter().map(|n| n.id).collect::<Vec<_>>();
        assert_eq!(ids(&[1, 2]), [0; 0]);
        assert_eq!(ids(&[3, 1, 2]), [3]);
        assert_eq!(ids(&[3]), [0; 0]);
        assert_eq!(ids(&[4, 3]), [4]);
    }

    #[test]
    fn time_for_today_and_date_for_other_days() {
        let t = SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 24, wHour: 14, wMinute: 32, ..Default::default() };
        assert_eq!(when(&t, &t, w!("de-DE")), "14:32");
        assert_eq!(when(&t, &SYSTEMTIME { wDay: 25, ..t }, w!("de-DE")), "24.12.2026");
        assert_eq!(when(&t, &SYSTEMTIME { wYear: 2027, ..t }, w!("de-DE")), "24.12.2026");
    }

    #[test]
    fn reads_only_the_new_ones() {
        let mut read_ones = vec![];
        let mut step = |now: &[u32]| {
            let did_read = std::cell::RefCell::new(vec![]);
            let changed = refresh(
                &mut read_ones,
                now,
                |n| *n,
                |n| {
                    did_read.borrow_mut().push(*n);
                    read_one(*n, 0)
                },
            );
            (changed, did_read.into_inner(), read_ones.iter().map(|l| l.notice.id).collect::<Vec<_>>())
        };
        assert_eq!(step(&[1, 2]), (true, vec![1, 2], vec![1, 2]));
        assert_eq!(step(&[2, 1]), (false, vec![], vec![1, 2]));
        assert_eq!(step(&[2, 3]), (true, vec![3], vec![2, 3]));
        assert_eq!(step(&[2]), (true, vec![], vec![2]));
        assert_eq!(step(&[]), (true, vec![], vec![]));
    }

    #[test]
    fn each_code_is_told_once_and_an_old_one_never() {
        let n = |id, title: &str, text: &str| Notice { name: "Banco".into(), title: title.into(), text: text.into(), ..read_one(id, 0).notice };
        let told = |v: &[&str]| v.iter().map(|c| ("Banco".to_string(), c.to_string())).collect::<Vec<_>>();
        let (old, new, talk) = (n(1, "Seu código é 111222", ""), n(2, "Banco", "Seu código é 482913"), n(3, "Ana", "chego às 14:30"));
        let mut seen = None;
        assert_eq!(codes(&mut seen, std::slice::from_ref(&old)), []);
        assert_eq!(codes(&mut seen, &[talk.clone(), new.clone(), old.clone()]), told(&["482913"]));
        assert_eq!(codes(&mut seen, &[talk, new, old]), []);
    }

    /// Shows a real notification on the screen, so only on request: `cargo test -p doca-notices -- --ignored`.
    #[test]
    #[ignore = "shows a notification"]
    fn a_real_notification_with_a_code() {
        let allowed = UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()) == Ok(Access::Allowed);
        assert!(allowed, "Windows does not let programs read notifications here");
        let (says, listens) = channel();
        let w = watch_codes(move |_, code| _ = says.send(code)).unwrap();
        // The first list has to be read before.
        std::thread::sleep(Duration::from_secs(2));
        let script = r#"$null=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]
$null=[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime]
$x=New-Object Windows.Data.Xml.Dom.XmlDocument
$x.LoadXml('<toast><visual><binding template="ToastGeneric"><text>Teste da Doca</text><text>Your verification code is 482913</text></binding></visual><audio silent="true"/></toast>')
$t=New-Object Windows.UI.Notifications.ToastNotification $x
$t.ExpirationTime=[DateTimeOffset]::Now.AddSeconds(20)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe').Show($t)"#;
        assert!(std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).status().unwrap().success());
        // Only whether it came: the ones of the person are never written anywhere.
        let limit = Instant::now() + Duration::from_secs(15);
        let mut came = false;
        while let (false, Some(left)) = (came, limit.checked_duration_since(Instant::now())) {
            came = listens.recv_timeout(left).is_ok_and(|c| c == "482913");
        }
        drop(w);
        assert!(came, "the code did not come");
    }
}
