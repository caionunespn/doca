//! `terminate desktop` shows the desktop for a moment and comes back; `terminate` opens a Character Map and terminates it.
use std::time::Duration;

fn main() {
    let sleeps = |ms| std::thread::sleep(Duration::from_millis(ms));
    let minimized_ones = || doca_windows::enumerate_all().iter().filter(|j| j.minimized).count();
    if std::env::args().nth(1).as_deref() == Some("desktop") {
        let before = minimized_ones();
        doca_windows::desktop();
        sleeps(1200);
        let during = minimized_ones();
        doca_windows::desktop();
        sleeps(1200);
        println!("minimized: {before}, {during}, {} of {}", minimized_ones(), doca_windows::enumerate_all().len());
        return;
    }
    let mut p = std::process::Command::new("charmap.exe").spawn().unwrap();
    sleeps(1500);
    let its_own = doca_windows::enumerate_all().into_iter().find(|j| j.exe.as_ref().is_some_and(|e| e.ends_with("charmap.exe"))).expect("didn't open");
    let target = doca_windows::target(its_own.id).unwrap().expect("the window is gone");
    println!("{:?}, came out with {:?}", target.terminate(), p.wait());
    println!("again: {:?}, without window: {}", target.terminate(), doca_windows::target(its_own.id).unwrap().is_none());
}
