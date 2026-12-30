//! The rules with a fake clipboard, and the whole path with a real one that isn't the user's: each Windows window
//! station has its own, and the test creates one just for itself.
use super::*;
use crate::history::{tests::file_listing, Model};
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::System::Threading::*;

const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 96, 248, 95, 15, 0, 2, 135,
    1, 128, 235, 71, 186, 146, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
/// A filter that didn't find the test would also exit with zero.
const REACHED_END: i32 = 77;
const N: Names = Names { exclude: 101, ignore_it: 102, history: 103, cloud: 104, png: 105 };

#[derive(Default)]
struct FakeOne {
    /// `None` is a format that is there but can't be read.
    has: HashMap<u32, Option<Vec<u8>>>,
    broken: bool,
}
impl Area for FakeOne {
    fn formats(&self) -> Result<Vec<u32>> {
        if self.broken {
            return Err(E_FAIL.into());
        }
        Ok(self.has.keys().copied().collect())
    }
    fn read(&self, format_id: u32, gap: usize, limit: usize) -> Result<Secret> {
        let v = self.has.get(&format_id).cloned().flatten().filter(|v| v.len() <= limit).ok_or(Error::from(E_FAIL))?;
        Ok(Secret::fresh([vec![0; gap], v].concat()))
    }
}
fn fake_one(v: &[(u32, Option<&[u8]>)]) -> FakeOne {
    FakeOne { has: v.iter().map(|(f, b)| (*f, b.map(<[u8]>::to_vec))).collect(), broken: false }
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn dib() -> Vec<u8> {
    let mut b = vec![];
    for n in [40u32, 3, 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend([200; 24]);
    b
}

#[test]
fn does_not_keep_what_came_marked_nor_when_in_doubt() {
    let t = utf16("senha inventada");
    let com = |f: u32, v: Option<&[u8]>| harvest(&fake_one(&[(CF_UNICODETEXT, Some(&t)), (f, v)]), &N).is_some();
    assert!(com(999, None));
    // Presence is enough, with or without content.
    assert!(!com(N.exclude, None) && !com(N.exclude, Some(&[1])));
    assert!(!com(N.ignore_it, None) && !com(N.ignore_it, Some(&[1])));
    assert!(!com(N.history, Some(&[0; 4])) && !com(N.history, Some(&[0; 8])));
    assert!(com(N.history, Some(&[1, 0, 0, 0])));
    // The mark couldn't be read, or it came out wrong.
    assert!(!com(N.history, None) && !com(N.history, Some(&[1])) && !com(N.history, Some(&[])));
    assert!(harvest(&FakeOne { broken: true, ..fake_one(&[(CF_UNICODETEXT, Some(&t))]) }, &N).is_none());
    // Windows gave no number to one of the marks: there is no way to know if it is there.
    for n in [Names { exclude: 0, ..N }, Names { ignore_it: 0, ..N }, Names { history: 0, ..N }] {
        assert!(harvest(&fake_one(&[(CF_UNICODETEXT, Some(&t))]), &n).is_none());
    }
}

#[test]
fn chooses_the_format() {
    let kind = |v: &[(u32, Option<&[u8]>)]| harvest(&fake_one(v), &N).map(|(t, d)| (t, d.len()));
    let (t, h, d) = (utf16("oi"), file_listing(&[r"C:\a.txt"]), dib());
    assert_eq!(kind(&[(CF_UNICODETEXT, Some(&t)), (CF_DIB, Some(&d))]), Some((Kind::Text, 4)));
    assert_eq!(kind(&[(CF_UNICODETEXT, Some(&t)), (CF_HDROP, Some(&h))]), Some((Kind::Files, h.len())));
    assert_eq!(kind(&[(CF_DIB, Some(&d)), (N.png, Some(&PNG))]), Some((Kind::Png, 70)));
    assert_eq!(kind(&[(CF_DIB, Some(&d))]), Some((Kind::Bmp, 14 + d.len())));
    assert_eq!(kind(&[(CF_UNICODETEXT, Some(&utf16(" \r\n ")))]), None);
    assert_eq!(kind(&[(CF_UNICODETEXT, None)]), None);
    assert_eq!(kind(&[(CF_DIB, Some(&d[..40]))]), None);
    assert_eq!(kind(&[(CF_HDROP, Some(&[0; 30]))]), None);
    assert_eq!(kind(&[(CF_UNICODETEXT, Some(&vec![65; MAX_ITEM + 4]))]), None);
    assert_eq!(kind(&[]), None);
}

#[test]
fn images() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut b = [vec![0; image::HEADER], dib()].concat();
    image::header(&mut b).unwrap();
    let n = prepare(Kind::Bmp, Secret::fresh(b.clone())).unwrap();
    assert_eq!(n.measurement, (3, 2));
    assert_eq!(n.thumbnail.unwrap().bgra[..4], [200, 200, 200, 255]);
    // Claims more pixels than it brought, or an absurd size.
    (b[18], b[22]) = (255, 255);
    assert!(prepare(Kind::Bmp, Secret::fresh(b.clone())).is_none());
    b[18..26].fill(127);
    assert!(prepare(Kind::Bmp, Secret::fresh(b)).is_none());
    assert!(prepare(Kind::Png, Secret::fresh(b"nada disso".to_vec())).is_none());
    let d = image::to_dib(&PNG).unwrap();
    assert_eq!((d.len(), d[0], d[4], d[8], d[43]), (44, 40, 1, 1, 255));
}

// Asking for the `windows` crate feature that has this would make all the other parts recompile.
#[link(name = "user32.dll", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, seg: *const core::ffi::c_void) -> isize;
    fn GetProcessWindowStation() -> isize;
    fn SetProcessWindowStation(h: isize) -> i32;
    fn CreateDesktopW(name: *const u16, a: *const u16, b: *const core::ffi::c_void, flags: u32, access: u32, seg: *const core::ffi::c_void) -> isize;
    fn GetUserObjectInformationW(h: isize, which: i32, dest: *mut core::ffi::c_void, n: u32, needs: *mut u32) -> i32;
}
fn station_name(h: isize) -> String {
    let (mut b, mut n) = ([0u16; 128], 0);
    assert_ne!(unsafe { GetUserObjectInformationW(h, 2, b.as_mut_ptr() as _, 256, &mut n) }, 0);
    String::from_utf16_lossy(&b[..n as usize / 2 - 1])
}

/// Runs the test below in a process that starts out in the other station.
#[test]
fn the_whole_path_in_an_isolated_station() {
    isolated(&std::env::current_exe().unwrap(), "inside_the_isolated_station");
}

/// The same test under the name of the Windows snipping tool: to the watcher, what it copies is a capture.
#[test]
fn capture_in_an_isolated_station() {
    let folder = std::env::temp_dir().join(format!("doca-captura-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("SnippingTool.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let r = std::panic::catch_unwind(|| isolated(&exe, "capture_inside_the_isolated_station"));
    let _ = std::fs::remove_dir_all(folder);
    assert!(r.is_ok());
}

fn isolated(exe: &std::path::Path, sample: &str) {
    // Without a name, the station is the same for both tests: one at a time, or they fight over the clipboard.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn_no = TURN.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        const ALL_THINGS: u32 = 0x000F_037F;
        let ours_one = GetProcessWindowStation();
        let another = CreateWindowStationW(std::ptr::null(), 0, ALL_THINGS, std::ptr::null());
        assert_ne!(another, 0, "{:?}", Error::from_thread());
        let name = station_name(another);
        assert_ne!(name, station_name(ours_one));
        assert_ne!(SetProcessWindowStation(another), 0);
        let table_top = CreateDesktopW(w!("doca").0, std::ptr::null(), std::ptr::null(), 0, 0x000F_01FF, std::ptr::null());
        SetProcessWindowStation(ours_one);
        assert_ne!(table_top, 0, "{:?}", Error::from_thread());
        let mut where_to = HSTRING::from(format!("{name}\\doca")).to_vec();
        where_to.push(0);
        let mut row: Vec<u16> = format!("\"{}\" --exact area::tests::{sample} --ignored --test-threads=1", exe.display()).encode_utf16().chain([0]).collect();
        let s = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(where_to.as_mut_ptr()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(row.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &s, &mut p).unwrap();
        let ended = WaitForSingleObject(p.hProcess, 30_000);
        let mut code_text = 1;
        GetExitCodeProcess(p.hProcess, &mut code_text).unwrap();
        if ended != WAIT_OBJECT_0 {
            let _ = TerminateProcess(p.hProcess, 1);
        }
        let _ = (CloseHandle(p.hProcess), CloseHandle(p.hThread));
        assert_eq!((ended, code_text), (WAIT_OBJECT_0, REACHED_END as u32));
    }
}

fn window() -> HWND {
    unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap() }
}
fn copy_out(owner: HWND, v: &[(u32, &[u8])]) {
    let _a = Opened::open(owner).unwrap();
    unsafe { EmptyClipboard() }.unwrap();
    v.iter().for_each(|(f, b)| by_format(*f, &[b]).unwrap());
}

#[test]
#[ignore = "só dentro de uma estação de janelas própria; quem chama é o teste acima"]
fn inside_the_isolated_station() {
    // Before anything else: this is not the user's clipboard.
    assert!(!station_name(unsafe { GetProcessWindowStation() }).eq_ignore_ascii_case("WinSta0"));
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (ours_one, other, n) = (window(), window(), Names::fresh_ones());
    let wants = Arc::new(Wants::default());
    wants.keep.store(true, Ordering::Relaxed);
    let watcher = Watcher::fresh(ours_one, WM_APP, wants).unwrap();
    let comes = || watcher.arrive.recv_timeout(Duration::from_secs(3)).expect("should have arrived");
    let nothing = || assert!(watcher.arrive.recv_timeout(Duration::from_millis(250)).is_err());
    let (a, b) = (utf16("primeiro"), utf16("segundo"));

    copy_out(other, &[(CF_UNICODETEXT, &a)]);
    let text = comes();
    assert!(text.kind == Kind::Text && *text.info_data == a[..a.len() - 2]);
    for (f, v) in [(n.exclude, 1), (n.ignore_it, 1), (n.history, 0)] {
        copy_out(other, &[(CF_UNICODETEXT, &b), (f, &[v, 0, 0, 0])]);
        nothing();
    }
    copy_out(other, &[(CF_UNICODETEXT, &b), (n.history, &[1, 0, 0, 0])]);
    assert_eq!(*comes().info_data, b[..b.len() - 2]);
    copy_out(other, &[(CF_UNICODETEXT, &vec![65; MAX_ITEM + 4])]);
    nothing();
    copy_out(other, &[(CF_DIB, &dib())]);
    let image = comes();
    assert_eq!((image.kind, image.measurement), (Kind::Bmp, (3, 2)));
    copy_out(other, &[(n.png, &PNG)]);
    let png = comes();
    let h = file_listing(&[r"C:\inventado\a.txt"]);
    copy_out(other, &[(CF_HDROP, &h)]);
    let files = comes();

    // What the window itself puts comes out as it went in, marked, and doesn't come back as an item.
    let mut m = Model::default();
    for (fresh, format_id, same_as) in [(text, CF_UNICODETEXT, Some(&a)), (image, CF_DIB, Some(&dib())), (files, CF_HDROP, Some(&h)), (png, CF_DIB, None)] {
        assert!(m.keep(fresh, Instant::now()));
        assert!(put(ours_one, &n, &m.items[0]));
        nothing();
        let opened = Opened::open(other).unwrap();
        let read_result = opened.read(format_id, 0, MAX_ITEM).unwrap();
        // Windows may round the size up.
        assert!(same_as.is_none_or(|v| read_result.starts_with(v)));
        assert_eq!(opened.read(n.history, 0, 64).unwrap()[..4], [0; 4]);
        assert_eq!(opened.read(n.cloud, 0, 64).unwrap()[..4], [0; 4]);
    }

    // Off, nobody reads anymore.
    let its_window = HWND(watcher.window as _);
    drop(watcher);
    for _ in 0..100 {
        if !unsafe { IsWindow(Some(its_window)) }.as_bool() {
            std::process::exit(REACHED_END);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the watcher kept going after being turned off");
}

#[test]
#[ignore = "só dentro de uma estação de janelas própria; quem chama é o teste acima"]
fn capture_inside_the_isolated_station() {
    assert!(!station_name(unsafe { GetProcessWindowStation() }).eq_ignore_ascii_case("WinSta0"));
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (ours_one, other, n) = (window(), window(), Names::fresh_ones());
    let wants = Arc::new(Wants::default());
    let watcher = Watcher::fresh(ours_one, WM_APP, wants.clone()).unwrap();
    let comes = || watcher.captures.recv_timeout(Duration::from_secs(3)).expect("should have arrived").name;
    let nothing = || assert!(watcher.captures.recv_timeout(Duration::from_millis(250)).is_err() && watcher.arrive.try_recv().is_err());
    let image = |color: u8| [&dib()[..40], &[color; 24]].concat();

    // Nobody asked.
    copy_out(other, &[(CF_DIB, &image(1))]);
    nothing();
    // Captures only: text isn't even read, and the image doesn't go to the history.
    wants.take_capture.store(true, Ordering::Relaxed);
    copy_out(other, &[(CF_DIB, &image(2))]);
    assert!(comes().starts_with("Captura "));
    nothing();
    copy_out(other, &[(CF_UNICODETEXT, &utf16("texto"))]);
    nothing();
    copy_out(other, &[(n.png, &PNG), (CF_HDROP, &file_listing(&[r"C:\inventado\a.png"]))]);
    comes();
    // Marked, repeated right after, or put by Doca itself.
    copy_out(other, &[(CF_DIB, &image(3)), (n.exclude, &[1])]);
    nothing();
    copy_out(other, &[(CF_DIB, &image(4))]);
    comes();
    copy_out(other, &[(CF_DIB, &image(4))]);
    nothing();
    copy_out(ours_one, &[(CF_DIB, &image(5))]);
    nothing();
    // The text read from a capture comes back as ordinary text, not as another capture.
    assert!(by_text(other, &utf16("lido")[..8], false));
    nothing();
    assert!(Opened::open(other).unwrap().read(CF_UNICODETEXT, 0, 64).unwrap().starts_with(&utf16("lido")));
    assert_eq!(Opened::open(other).unwrap().read(n.cloud, 0, 64).unwrap()[..4], [0; 4], "doesn't go to the cloud");
    assert!(allowed(&Opened::open(other).unwrap(), &n).is_some(), "and stays in the history");
    assert!(by_text(other, &utf16("1234")[..8], true));
    assert!(allowed(&Opened::open(other).unwrap(), &n).is_none(), "a code stays nowhere");
    assert!(Opened::open(other).unwrap().read(CF_UNICODETEXT, 0, 64).unwrap().starts_with(&utf16("1234")));
    // Both on: it arrives on both sides.
    wants.keep.store(true, Ordering::Relaxed);
    copy_out(other, &[(CF_DIB, &image(6))]);
    comes();
    assert_eq!(watcher.arrive.recv_timeout(Duration::from_secs(3)).unwrap().kind, Kind::Bmp);
    std::process::exit(REACHED_END);
}
