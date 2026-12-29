//! Creates a test notification, checks that it shows up, removes only that one and measures the idle watcher. Only the
//! count of the person's notifications is printed.
use doca_notices::Notices;
use doca_types::Notice;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use windows::core::h;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (sender, listings) = channel();
    let t = Instant::now();
    let notices = Notices::fresh(move |l| drop(sender.send(l)))?;
    println!("opened in {:?}", t.elapsed());
    let first_one = listings.recv_timeout(Duration::from_secs(5))?;
    println!(
        "first list in {:?}: {} notifications, {} without app, {} without name, {} without title",
        t.elapsed(),
        first_one.len(),
        calc(&first_one, |a| a.app.is_empty()),
        calc(&first_one, |a| a.name.is_empty()),
        calc(&first_one, |a| a.title.is_empty())
    );

    let xml = XmlDocument::new()?;
    xml.LoadXml(h!("<toast><visual><binding template='ToastGeneric'><text>teste da Doca</text><text>linha 1</text><text>linha 2</text></binding></visual><audio silent='true'/></toast>"))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetSuppressPopup(true)?;
    let powershell = h!(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe");
    let t = Instant::now();
    ToastNotificationManager::CreateToastNotifierWithId(powershell)?.Show(&toast)?;
    let Some((list, a)) = delay(&listings, |l| l.iter().find(|a| a.title == "teste da Doca").cloned()) else {
        return Err("a de teste não apareceu".into());
    };
    println!(
        "the test one showed up in {:?}; in front: {}; right text: {}; right app: {}; name: {}; time: {}",
        t.elapsed(),
        list[0].id == a.id,
        a.text == "linha 1\nlinha 2",
        powershell == a.app.as_str(),
        a.name,
        a.hour
    );

    let t = Instant::now();
    notices.remove(a.id);
    let left_already = delay(&listings, |l| l.iter().all(|x| x.id != a.id).then_some(()));
    println!("removed: {} in {:?}; {} left", left_already.is_some(), t.elapsed(), left_already.map_or(0, |s| s.0.len()));

    let (c, t) = (cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(35));
    println!("idle {:?}: {} ms of CPU, {} new lists", t.elapsed(), (cpu() - c) / 10_000, listings.try_iter().count());
    let t = Instant::now();
    drop(notices);
    println!("shut down in {:?}; thread alive: {}", t.elapsed(), listings.try_recv() != Err(std::sync::mpsc::TryRecvError::Disconnected));
    Ok(())
}

fn calc(l: &[Notice], f: impl Fn(&Notice) -> bool) -> usize {
    l.iter().filter(|a| f(a)).count()
}

fn delay<T>(listings: &Receiver<Vec<Notice>>, f: impl Fn(&[Notice]) -> Option<T>) -> Option<(Vec<Notice>, T)> {
    let end = Instant::now() + Duration::from_secs(8);
    while let Ok(l) = listings.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if let Some(r) = f(&l) {
            return Some((l, r));
        }
    }
    None
}

fn cpu() -> u64 {
    let [mut c, mut s, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut s, &mut k, &mut u) };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    n(k) + n(u)
}
