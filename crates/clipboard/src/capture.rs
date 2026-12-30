//! The screen capture just taken: how to recognize one, its thumbnail and its text. All in memory only.
use crate::area::{self, CF_DIB, DIB_PIXELS};
use crate::history::{Kind, Thumbnail};
use crate::image;
use crate::secret::{zero_text, Secret};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use windows::core::*;
use windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::DataExchange::GetClipboardOwner;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::WinRT::IMemoryBufferByteAccess;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SNAPSHOT};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW};

const CF_BITMAP: u32 = 2;
const CF_PALETTE: u32 = 9;
const CF_DIBV5: u32 = 17;
/// The Windows 11 and 10 snipping tools.
const FOR_CAPTURE: [&str; 2] = ["SnippingTool.exe", "ScreenClippingHost.exe"];
/// Twice what shows in the dock, for scales up to 200%.
const LARGER: (f32, f32) = (472.0, 264.0);

/// `owner` is the program that put the image there. When in doubt, it is not a capture.
pub fn is_screenshot(owner: Option<&str>, did_press: bool, formats: &[u32]) -> bool {
    match owner {
        Some(name) => FOR_CAPTURE.iter().any(|c| c.eq_ignore_ascii_case(name)),
        // The PrintScreen key belongs to Windows itself, which only puts the raw image and doesn't stay as owner.
        None => did_press && formats.contains(&CF_DIB) && formats.iter().all(|f| [CF_BITMAP, CF_DIB, CF_PALETTE, CF_DIBV5].contains(f)),
    }
}

/// PrintScreen is pressed, or has been since the last query. Only this key, and only when the clipboard changes.
pub fn did_press() -> bool {
    unsafe { GetAsyncKeyState(VK_SNAPSHOT.0 as i32) != 0 }
}

/// The executable of whoever put what is on the clipboard: empty if it can't be told, `None` if there is no owner.
pub fn owner() -> Option<String> {
    unsafe {
        let window = GetClipboardOwner().ok()?;
        let mut process_of = 0;
        GetWindowThreadProcessId(window, Some(&mut process_of));
        let name = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of).and_then(|p| {
            let mut b = vec![0u16; 32768];
            let mut n = b.len() as u32;
            let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
            let _ = CloseHandle(p);
            r.map(|_| Path::new(&String::from_utf16_lossy(&b[..n as usize])).file_name().unwrap_or_default().to_string_lossy().into_owned())
        });
        Some(name.unwrap_or_default())
    }
}

/// To recognize the same image without keeping it.
pub fn digest(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

pub struct Capture {
    pub(crate) png: Secret,
    /// `None` above the limit: then only the PNG goes.
    pub(crate) dib: Option<Secret>,
    thumbnail: Thumbnail,
    pub(crate) name: String,
}

/// The text found in a capture, in UTF-16; erased on drop.
pub struct Text(Secret);

pub enum ReadResult {
    Text(Text),
    Nothing,
    /// Windows has no reader for any of the user's languages.
    NoLanguage,
    Failed,
}

impl Capture {
    /// Already with everything a drag may ask for: when it happens, the UI is the one waiting.
    pub(crate) fn new_one(kind: Kind, info_data: Secret) -> Option<Capture> {
        let (measurement, width, height, bgra) = image::open(&info_data, Some(LARGER)).ok()?;
        let fits = measurement.0 as u64 * measurement.1 as u64 <= DIB_PIXELS;
        let (png, dib) = match kind {
            Kind::Png => {
                let dib = if fits { image::to_dib(&info_data) } else { None };
                (info_data, dib)
            }
            Kind::Bmp => (image::to_png(&info_data).ok()?, fits.then(|| Secret::fresh(info_data[image::HEADER..].to_vec()))),
            _ => return None,
        };
        let t = unsafe { GetLocalTime() };
        let name = format!("{} {}-{:02}-{:02} {:02}.{:02}.png", doca_i18n::t("Captura"), t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
        Some(Capture { png, dib, thumbnail: Thumbnail { width, height, bgra }, name })
    }

    /// A made-up one, for the example.
    #[doc(hidden)]
    pub fn fictitious_one(i: doca_types::Image) -> Option<Capture> {
        let n = crate::fictitious(crate::Fictitious::Image(i))?;
        Capture::new_one(n.kind, n.info_data)
    }

    /// Width, height and premultiplied BGRA pixels. Whoever copies them erases the copy.
    pub fn thumbnail(&self) -> (u32, u32, &[u8]) {
        (self.thumbnail.width, self.thumbnail.height, &self.thumbnail.bgra)
    }

    /// Reads the text on another thread; when done, `message` reaches `tell`.
    pub fn read_text(self: &Arc<Self>, tell: HWND, message: u32) -> Receiver<ReadResult> {
        let (sender, receives) = channel();
        let (c, tell) = (self.clone(), tell.0 as isize);
        std::thread::spawn(move || {
            com();
            let read_result = read(&c.png).unwrap_or(ReadResult::Failed);
            drop(c);
            if sender.send(read_result).is_ok() {
                let _ = unsafe { PostMessageW(Some(HWND(tell as _)), message, WPARAM(0), LPARAM(0)) };
            }
        });
        receives
    }
}

/// Puts the text on the clipboard as an ordinary copy. `false` if another program is holding it.
pub fn copy_text(owner: HWND, t: &Text) -> bool {
    area::by_text(owner, &t.0, false)
}
/// `private`: out of every history, ours and Windows'. Never in the cloud. `owner` is a window of this process.
pub fn copy(owner: doca_types::Window, text: &str, private: bool) -> bool {
    let mut v: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let did = area::by_text(HWND(owner as _), &v, private);
    crate::zero_out(&mut v);
    did
}

/// Gets COM ready for any thread in the process, without changing the caller thread's mode.
fn com() {
    static ONCE_ONLY: std::sync::Once = std::sync::Once::new();
    ONCE_ONLY.call_once(|| {
        // If it fails, the following calls return an error.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn read(png: &[u8]) -> Result<ReadResult> {
    let larger = OcrEngine::MaxImageDimension()? as f32;
    let Ok(reader) = OcrEngine::TryCreateFromUserProfileLanguages() else { return Ok(ReadResult::NoLanguage) };
    let (_, w, h, px) = image::open(png, Some((larger, larger)))?;
    let b = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    in_the_pixels(&b, |dest, step| {
        for (de, dest) in px.chunks_exact(w as usize * 4).zip(dest.chunks_mut(step)) {
            dest[..de.len()].copy_from_slice(de);
        }
    })?;
    drop(px);
    let read_result = reader.RecognizeAsync(&b).and_then(|r| r.join());
    let _ = in_the_pixels(&b, |p, _| crate::zero_out(p));
    let _ = b.Close();
    let rows: Vec<String> = read_result?.Lines()?.into_iter().filter_map(|l| Some(l.Text().ok()?.to_string())).collect();
    // The right size from the start, so no copies are left along the way.
    let mut v = Vec::with_capacity(rows.iter().map(|l| (l.len() + 2) * 2).sum());
    for l in &rows {
        if !v.is_empty() {
            v.extend([b'\r', 0, b'\n', 0]);
        }
        v.extend(l.encode_utf16().flat_map(u16::to_le_bytes));
    }
    rows.into_iter().for_each(zero_text);
    Ok(if v.is_empty() { ReadResult::Nothing } else { ReadResult::Text(Text(Secret::fresh(v))) })
}

/// `f` gets the image memory and how many bytes each row takes in it.
fn in_the_pixels(b: &SoftwareBitmap, f: impl FnOnce(&mut [u8], usize)) -> Result<()> {
    let latch = b.LockBuffer(BitmapBufferAccessMode::ReadWrite)?;
    let plan = latch.GetPlaneDescription(0)?;
    let memory = latch.CreateReference()?;
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    // SAFETY: the memory belongs to the image and is only valid while the lock exists, until the end of this function.
    unsafe {
        memory.cast::<IMemoryBufferByteAccess>()?.GetBuffer(&mut p, &mut n)?;
        let all_things = std::slice::from_raw_parts_mut(p, n as usize);
        f(all_things.get_mut(plan.StartIndex as usize..).unwrap_or_default(), plan.Stride.max(1) as usize);
    }
    memory.Close()?;
    latch.Close()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::*;

    /// A white DIB with this black text, as Windows would put it.
    pub fn dib_with(text: &str, w: i32, h: i32) -> Vec<u8> {
        unsafe {
            let info = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(None, &BITMAPINFO { bmiHeader: info, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let letter = CreateFontW(-48, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let (b0, l0) = (SelectObject(dc, b.into()), SelectObject(dc, letter.into()));
            let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<_>>(), &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, b0);
            SelectObject(dc, l0);
            let _ = (DeleteObject(b.into()), DeleteObject(letter.into()), DeleteDC(dc));
            [40, w as u32, h as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).chain(px).collect()
        }
    }
    pub fn with_text(text: &str) -> Capture {
        let mut b = [vec![0; image::HEADER], dib_with(text, 640, 160)].concat();
        image::header(&mut b).unwrap();
        Capture::new_one(Kind::Bmp, Secret::fresh(b)).unwrap()
    }

    #[test]
    fn what_counts_as_a_capture() {
        let raw_one = [CF_BITMAP, CF_DIB, CF_DIBV5];
        assert!(is_screenshot(Some("SnippingTool.exe"), false, &raw_one) && is_screenshot(Some("snippingtool.EXE"), false, &[50001]) && is_screenshot(Some("ScreenClippingHost.exe"), false, &raw_one));
        assert!(is_screenshot(None, true, &raw_one));
        // Another program, even with the key; one that couldn't be seen; nobody, without the key; or larger than the
        // raw image.
        assert!(!is_screenshot(Some("chrome.exe"), true, &raw_one) && !is_screenshot(Some(""), true, &raw_one));
        assert!(!is_screenshot(None, false, &raw_one) && !is_screenshot(None, true, &[CF_BITMAP, CF_DIB, 50001]) && !is_screenshot(None, true, &[]));
    }

    #[test]
    fn thumbnail_png_and_dib_of_the_same_image() {
        com();
        let c = with_text("Doca");
        let (w, h, px) = c.thumbnail();
        assert_eq!((w, h, px.len()), (472, 118, 472 * 118 * 4));
        assert!(c.png.starts_with(b"\x89PNG") && c.name.starts_with("Captura 20") && c.name.ends_with(".png"));
        // From a PNG to the DIB and back, the pixels are the same.
        assert!(image::to_dib(&c.png).unwrap()[40..] == c.dib.as_ref().unwrap()[40..].iter().enumerate().map(|(i, b)| if i % 4 == 3 { 255 } else { *b }).collect::<Vec<_>>());
    }

    #[test]
    fn reads_the_text_or_says_there_is_none() {
        com();
        match read(&with_text("Bom dia 2026").png).unwrap() {
            ReadResult::Text(t) => assert_eq!(String::from_utf16(&t.0.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()).unwrap(), "Bom dia 2026"),
            ReadResult::NoLanguage => return eprintln!("no OCR language on this machine: nothing to test"),
            _ => panic!("didn't read"),
        }
        assert!(matches!(read(&with_text(" ").png).unwrap(), ReadResult::Nothing));
        assert!(read(b"nada disso").is_err());
    }
}
