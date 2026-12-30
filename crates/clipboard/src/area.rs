//! The clipboard: what is accepted from it, who reports that it changed and how to put something there.
use crate::capture::{self, Capture};
use crate::history::{paths, Fresh, Item, Kind, MAX_ITEM, MAX_LISTING};
use crate::image;
use crate::secret::Secret;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// The formats that only have a name. Zero if Windows didn't give a number.
#[derive(Clone, Copy)]
pub struct Names {
    /// Two ways of saying "this is not to be kept".
    exclude: u32,
    ignore_it: u32,
    /// A value of 0 means "don't keep".
    history: u32,
    cloud: u32,
    png: u32,
}

impl Names {
    pub fn fresh_ones() -> Names {
        let n = |s: PCWSTR| unsafe { RegisterClipboardFormatW(s) };
        Names {
            exclude: n(w!("ExcludeClipboardContentFromMonitorProcessing")),
            ignore_it: n(w!("Clipboard Viewer Ignore")),
            history: n(w!("CanIncludeInClipboardHistory")),
            cloud: n(w!("CanUploadToCloudClipboard")),
            png: n(w!("PNG")),
        }
    }
}

/// What is read from it; in tests, a fake one.
pub trait Area {
    fn formats(&self) -> Result<Vec<u32>>;
    /// With `gap` zeroed bytes in front. Also an error if it exceeds `limit`.
    fn read(&self, format_id: u32, gap: usize, limit: usize) -> Result<Secret>;
}

/// The formats present, or `None` if whoever copied doesn't want it kept. When in doubt, don't keep.
fn allowed(a: &impl Area, n: &Names) -> Option<Vec<u32>> {
    if [n.exclude, n.ignore_it, n.history].contains(&0) {
        return None;
    }
    let formats = a.formats().ok()?;
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(n.exclude) || has(n.ignore_it) {
        return None;
    }
    if has(n.history) && a.read(n.history, 0, 64).ok()?.first_chunk().is_none_or(|v: &[u8; 4]| *v == [0; 4]) {
        return None;
    }
    Some(formats)
}

/// `None` for what is not kept.
pub fn harvest(a: &impl Area, n: &Names) -> Option<(Kind, Secret)> {
    let formats = allowed(a, n)?;
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(CF_HDROP) {
        let d = a.read(CF_HDROP, 0, MAX_LISTING).ok()?;
        return (!paths(&d).is_empty()).then_some((Kind::Files, d));
    }
    if has(CF_UNICODETEXT) {
        let d = a.read(CF_UNICODETEXT, 0, MAX_ITEM + 2).ok()?;
        let letters = d.as_chunks::<2>().0;
        let end = letters.iter().position(|c| *c == [0, 0]).unwrap_or(letters.len());
        let white = |c: &[u8; 2]| char::from_u32(u16::from_le_bytes(*c) as u32).is_some_and(char::is_whitespace);
        if !letters[..end].iter().all(white) {
            return Some((Kind::Text, if end * 2 == d.len() { d } else { Secret::fresh(d[..end * 2].to_vec()) }));
        }
    }
    picture_of(a, n, &formats, MAX_ITEM)
}

/// Larger than in the history, because there is only one at a time: a full 5K screen, uncompressed, is 59 MB.
const MAX_CAPTURE: usize = 64 << 20;

/// Only the image, even if a file or text comes with it.
fn harvest_image(a: &impl Area, n: &Names) -> Option<(Kind, Secret)> {
    picture_of(a, n, &allowed(a, n)?, MAX_CAPTURE)
}

fn picture_of(a: &impl Area, n: &Names, formats: &[u32], larger: usize) -> Option<(Kind, Secret)> {
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(n.png) {
        return a.read(n.png, 0, larger).ok().map(|d| (Kind::Png, d));
    }
    if has(CF_DIB) {
        let mut d = a.read(CF_DIB, image::HEADER, larger - image::HEADER).ok()?;
        image::header(d.stir())?;
        return Some((Kind::Bmp, d));
    }
    None
}

/// Measures it and makes the thumbnail; `None` if the image doesn't open.
pub fn prepare(kind: Kind, info_data: Secret) -> Option<Fresh> {
    let (measurement, thumbnail) = match kind {
        Kind::Png | Kind::Bmp => {
            let (measurement, m) = image::thumbnail(&info_data)?;
            (measurement, Some(m))
        }
        _ => ((0, 0), None),
    };
    Some(Fresh { kind, info_data, thumbnail, measurement })
}

/// The real one, opened. Closes on leaving scope.
struct Opened;

impl Opened {
    /// Another program may be holding it for a few moments.
    fn open(owner: HWND) -> Option<Opened> {
        (0..12).find_map(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            unsafe { OpenClipboard(Some(owner)) }.ok().map(|_| Opened)
        })
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
impl Area for Opened {
    fn formats(&self) -> Result<Vec<u32>> {
        let (mut v, mut f) = (vec![], 0);
        unsafe {
            loop {
                SetLastError(ERROR_SUCCESS);
                f = EnumClipboardFormats(f);
                if f == 0 {
                    return GetLastError().ok().map(|_| v);
                }
                v.push(f);
            }
        }
    }
    fn read(&self, format_id: u32, gap: usize, limit: usize) -> Result<Secret> {
        unsafe {
            let h = HGLOBAL(GetClipboardData(format_id)?.0);
            let n = GlobalSize(h);
            if n == 0 || n > limit {
                return Err(E_BOUNDS.into());
            }
            let p = GlobalLock(h) as *const u8;
            if p.is_null() {
                return Err(Error::from_thread());
            }
            let mut v = Vec::with_capacity(gap + n);
            v.resize(gap, 0);
            v.extend_from_slice(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(h);
            Ok(Secret::fresh(v))
        }
    }
}

/// A copy in the memory Windows passes from one program to another.
pub fn global(fragments: &[&[u8]]) -> Result<HGLOBAL> {
    unsafe {
        let n: usize = fragments.iter().map(|p| p.len()).sum();
        let h = GlobalAlloc(GMEM_MOVEABLE, n)?;
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            let e = Error::from_thread();
            let _ = GlobalFree(Some(h));
            return Err(e);
        }
        let mut at_place = 0;
        for b in fragments {
            std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(at_place), b.len());
            at_place += b.len();
        }
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

fn by_format(format_id: u32, fragments: &[&[u8]]) -> Result<()> {
    unsafe {
        let h = global(fragments)?;
        // If it worked, the memory now belongs to Windows.
        SetClipboardData(format_id, Some(HANDLE(h.0))).map(|_| ()).inspect_err(|_| {
            let _ = GlobalFree(Some(h));
        })
    }
}

/// Headroom over a 5K screen; it is 80 MB uncompressed, twice.
pub const DIB_PIXELS: u64 = 20_000_000;

/// Copies again. The watcher knows it was Doca because `owner` ends up as the owner.
pub fn put(owner: HWND, n: &Names, item: &Item) -> bool {
    let d = &item.fresh.info_data;
    // Before opening: decoding takes a while, and others would wait. This is on the window thread: above the limit
    // only the PNG goes.
    let fits = item.fresh.measurement.0 as u64 * item.fresh.measurement.1 as u64 <= DIB_PIXELS;
    let dib = if item.fresh.kind == Kind::Png && fits { image::to_dib(d) } else { None };
    let Some(_opened) = Opened::open(owner) else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    // It has been there once: it doesn't go to the Windows history or the cloud again. First of all, so there is never
    // content without the mark.
    for f in [n.history, n.cloud] {
        if f == 0 || by_format(f, &[&[0; 4]]).is_err() {
            return false;
        }
    }
    match item.fresh.kind {
        Kind::Text => by_format(CF_UNICODETEXT, &[d, &[0, 0]]),
        Kind::Files => by_format(CF_HDROP, &[d]),
        Kind::Bmp => by_format(CF_DIB, &[&d[image::HEADER..]]),
        Kind::Png => {
            let png = by_format(n.png, &[d]);
            dib.map_or(png, |b| by_format(CF_DIB, &[&b]))
        }
    }
    .is_ok()
}

/// Puts a string, in UTF-16 and without the trailing zero, like an ordinary copy.
pub fn by_text(owner: HWND, text: &[u8], private: bool) -> bool {
    let Some(_opened) = Opened::open(owner) else { return false };
    let Names { cloud, history, exclude, .. } = Names::fresh_ones();
    if [cloud, history, exclude].contains(&0) {
        return false;
    }
    // The text of a screen doesn't go to the cloud. It stays in the history, like everything the user copies, unless
    // it's `private`.
    let marks: &[u32] = if private { &[cloud, history, exclude] } else { &[cloud] };
    unsafe { EmptyClipboard() }.and_then(|_| marks.iter().try_for_each(|m| by_format(*m, &[&[0; 4]]))).and_then(|_| by_format(CF_UNICODETEXT, &[text, &[0, 0]])).is_ok()
}

/// What matters to the watcher. Changes while the watch is running.
#[derive(Default)]
pub struct Wants {
    pub keep: AtomicBool,
    pub take_capture: AtomicBool,
}

/// While it exists, whatever is copied arrives. On a thread of its own: the program that copied may be slow to
/// deliver, and that must not freeze the bar.
pub struct Watcher {
    window: isize,
    pub arrive: Receiver<Fresh>,
    pub captures: Receiver<Capture>,
}

struct Rank {
    names: Names,
    wants: Arc<Wants>,
    commands: Sender<Fresh>,
    capture: Sender<Capture>,
    /// The last one, summarized: the same program sometimes reports the same copy twice.
    last_one: Cell<Option<(Instant, u64)>>,
    tell: isize,
    message: u32,
}

/// Two equal captures closer than this are the same notification.
const REPEATS: Duration = Duration::from_secs(2);

thread_local! {
    static RANK: RefCell<Option<Rank>> = const { RefCell::new(None) };
}

impl Watcher {
    /// Each item put into `arrive` or `captures` is followed by `message` to `tell`.
    pub fn fresh(tell: HWND, message: u32, wants: Arc<Wants>) -> Result<Watcher> {
        let (says, listens) = channel();
        let (capture, captures) = channel();
        let (commands, arrive) = channel();
        let tell = tell.0 as isize;
        std::thread::spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            RANK.set(Some(Rank { names: Names::fresh_ones(), wants, commands, capture, last_one: Cell::new(None), tell, message }));
            let made_one = create();
            let worked = made_one.is_ok();
            let _ = says.send(made_one.map(|h| h.0 as isize));
            let mut m = MSG::default();
            while worked && GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            RANK.take();
            if com {
                CoUninitialize();
            }
        });
        let window = listens.recv().map_err(|_| Error::from(E_FAIL))??;
        Ok(Watcher { window, arrive, captures })
    }
}

impl Drop for Watcher {
    /// Doesn't wait: if the thread is in the middle of a read, what it brings has nowhere to go anymore and is erased
    /// right there.
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.window as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn create() -> Result<HWND> {
    let module = HINSTANCE::from(GetModuleHandleW(None)?);
    let class_name = WNDCLASSW { lpfnWndProc: Some(process_it), hInstance: module, lpszClassName: w!("DocaCopiadosVigia"), ..Default::default() };
    // Zero the second time; if it is another error, creating the window fails.
    RegisterClassW(&class_name);
    let h = CreateWindowExW(WINDOW_EX_STYLE(0), class_name.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module), None)?;
    AddClipboardFormatListener(h).inspect_err(|_| {
        let _ = DestroyWindow(h);
    })?;
    Ok(h)
}

unsafe extern "system" fn process_it(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            RANK.with_borrow(|p| {
                let Some(p) = p else { return };
                let (keep, take_capture) = (p.wants.keep.load(Ordering::Relaxed), p.wants.take_capture.load(Ordering::Relaxed));
                // Before opening, and always: the answer also counts having been pressed since the last query.
                let did_press = take_capture && capture::did_press();
                let (harvested, print) = {
                    let Some(a) = Opened::open(h) else { return };
                    // What the window itself put there for pasting.
                    if GetClipboardOwner().is_ok_and(|d| d.0 as isize == p.tell) {
                        return;
                    }
                    let print = take_capture && a.formats().is_ok_and(|f| capture::is_screenshot(capture::owner().as_deref(), did_press, &f));
                    (if keep { harvest(&a, &p.names) } else { None }, if print { harvest_image(&a, &p.names) } else { None })
                };
                if let Some((t, d)) = print {
                    let now = (Instant::now(), capture::digest(&d));
                    let repeated = p.last_one.replace(Some(now)).is_some_and(|u| u.1 == now.1 && now.0 - u.0 < REPEATS);
                    if let Some(c) = (!repeated).then(|| Capture::new_one(t, d)).flatten() {
                        if p.capture.send(c).is_ok() {
                            let _ = PostMessageW(Some(HWND(p.tell as _)), p.message, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                if let Some(fresh) = harvested.and_then(|(t, d)| prepare(t, d)) {
                    if p.commands.send(fresh).is_ok() {
                        let _ = PostMessageW(Some(HWND(p.tell as _)), p.message, WPARAM(0), LPARAM(0));
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = RemoveClipboardFormatListener(h);
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
