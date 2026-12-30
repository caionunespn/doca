//! The buttons a program puts under its thumbnail (ThumbBarAddButtons and the calls around it), such as play and pause.
//! The memory layout and the image list reading come from WinRust (MIT or Apache-2.0, github.com/HuhDept/WinRust).
use crate::icon;
use doca_types::{Image, ThumbButton};
use std::sync::Arc;
use windows::core::{s, w, Interface, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::ApplicationInstallationAndServicing::{ActivateActCtx, CreateActCtxW, DeactivateActCtx, ReleaseActCtx, ACTCTXW};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::WindowsProgramming::{ACTCTX_FLAG_HMODULE_VALID, ACTCTX_FLAG_RESOURCE_NAME_VALID};
use windows::Win32::UI::Shell::{SHCreateMemStream, THBF_DISABLED, THBF_DISMISSONCLICK, THBF_HIDDEN, THBF_NONINTERACTIVE, THB_BITMAP, THB_FLAGS, THB_ICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

/// A THUMBBUTTON on the wire: mask, id, image, icon, 260 letters of tooltip and flags.
const SIZE: usize = 540;
const FLAGS_AT: usize = 536;
/// Windows shows no more than this.
const MOST: usize = 7;
const MOST_IMAGES: i32 = 256;
const MOST_BYTES: usize = 16 << 20;

/// What a call says about one button; `None` is what it leaves as it was.
pub struct Said {
    id: u32,
    bitmap: Option<u32>,
    icon: Option<Option<Arc<Image>>>,
    flags: Option<i32>,
}

#[derive(Default)]
pub struct Stored {
    id: u32,
    bitmap: Option<u32>,
    icon: Option<Arc<Image>>,
    flags: i32,
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// `copy` runs before the sender goes on, because it destroys the icons right after.
pub fn parse(b: &[u8], copy: impl Fn(isize) -> Option<Image>) -> Vec<Said> {
    let n = (word(b, 0).unwrap_or(0) as usize).min(MOST);
    let one = |i: usize| {
        let b = b.get(4 + i * SIZE..4 + (i + 1) * SIZE)?;
        let mask = word(b, 0)? as i32;
        // The handle crosses as 32 bits and is widened with its sign.
        let icon = if mask & THB_ICON.0 != 0 { Some(word(b, 12)? as i32 as isize) } else { None };
        Some(Said {
            id: word(b, 4)?,
            bitmap: if mask & THB_BITMAP.0 != 0 { word(b, 8) } else { None },
            icon: icon.map(|h| if h == 0 { None } else { copy(h).map(Arc::new) }),
            flags: if mask & THB_FLAGS.0 != 0 { word(b, FLAGS_AT).map(|f| f as i32) } else { None },
        })
    };
    (0..n).map_while(one).collect()
}

pub fn merge(have: &mut Vec<Stored>, said: Vec<Said>) {
    for s in said {
        let i = have.iter().position(|b| b.id == s.id).unwrap_or_else(|| {
            have.push(Stored { id: s.id, ..Default::default() });
            have.len() - 1
        });
        let b = &mut have[i];
        if s.bitmap.is_some() {
            // Pointing at the list drops an icon given before.
            (b.bitmap, b.icon) = (s.bitmap, None);
        }
        if let Some(icon) = s.icon {
            b.icon = icon;
        }
        b.flags = s.flags.unwrap_or(b.flags);
    }
    have.truncate(MOST);
}

pub fn shown(have: &[Stored], images: &[Option<Arc<Image>>]) -> Vec<ThumbButton> {
    let button = |b: &Stored| {
        let icon = b.icon.clone().or_else(|| images.get(b.bitmap? as usize)?.clone())?;
        let on = |f: i32| b.flags & f != 0;
        Some(ThumbButton { id: b.id, icon, enabled: !on(THBF_DISABLED.0), clickable: !on(THBF_DISABLED.0 | THBF_NONINTERACTIVE.0), closes: on(THBF_DISMISSONCLICK.0) })
    };
    have.iter().filter(|b| b.flags & THBF_HIDDEN.0 == 0).filter_map(button).collect()
}

type Read = unsafe extern "system" fn(*mut core::ffi::c_void) -> isize;
type Count = unsafe extern "system" fn(isize) -> i32;
type Icon = unsafe extern "system" fn(isize, i32, u32) -> HICON;
type Destroy = unsafe extern "system" fn(isize) -> i32;

/// The version 6 one: the default one in a program without a manifest refuses what shell32 writes.
fn list_calls() -> Option<(Read, Count, Icon, Destroy)> {
    static CALLS: std::sync::OnceLock<Option<(Read, Count, Icon, Destroy)>> = std::sync::OnceLock::new();
    *CALLS.get_or_init(|| unsafe {
        // The manifest inside shell32 asks for it.
        let info = ACTCTXW {
            cbSize: size_of::<ACTCTXW>() as u32,
            dwFlags: ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_HMODULE_VALID,
            lpResourceName: PCWSTR(124 as _),
            hModule: LoadLibraryExW(w!("shell32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?,
            ..Default::default()
        };
        let context: HANDLE = CreateActCtxW(&info).ok()?;
        let mut cookie = 0;
        let on = ActivateActCtx(Some(context), &mut cookie).is_ok();
        let dll = LoadLibraryExW(w!("comctl32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if on {
            _ = DeactivateActCtx(0, cookie);
        }
        ReleaseActCtx(context);
        let dll = dll.ok()?;
        // SAFETY: the signatures are the ones in commctrl.h.
        Some((
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Read>(GetProcAddress(dll, s!("ImageList_Read"))?),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Count>(GetProcAddress(dll, s!("ImageList_GetImageCount"))?),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Icon>(GetProcAddress(dll, s!("ImageList_GetIcon"))?),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Destroy>(GetProcAddress(dll, s!("ImageList_Destroy"))?),
        ))
    })
}

/// The images of ThumbBarSetImageList: a length and what ImageList_Write wrote.
pub fn images(b: &[u8]) -> Option<Vec<Option<Arc<Image>>>> {
    let n = word(b, 0)? as usize;
    let written = b.get(4..4 + n).filter(|w| !w.is_empty() && n <= MOST_BYTES)?;
    let (read, count, icon, destroy) = list_calls()?;
    unsafe {
        let stream = SHCreateMemStream(Some(written))?;
        let list = read(stream.as_raw());
        if list == 0 {
            return None;
        }
        let one = |i| {
            let h = icon(list, i, 1);
            let image = icon::copy_out(h.0 as isize).map(Arc::new);
            _ = DestroyIcon(h);
            image
        };
        let all = (0..count(list).clamp(0, MOST_IMAGES)).map(one).collect();
        destroy(list);
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(buttons: &[(i32, u32, u32, i32, i32)]) -> Vec<u8> {
        let mut b = (buttons.len() as u32).to_le_bytes().to_vec();
        for (mask, id, bitmap, icon, flags) in buttons {
            let mut one = vec![0u8; SIZE];
            for (at, v) in [(0, *mask as u32), (4, *id), (8, *bitmap), (12, *icon as u32), (FLAGS_AT, *flags as u32)] {
                one[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            b.extend(one);
        }
        b
    }
    fn image(v: u8) -> Image {
        Image { width: 1, height: 1, bgra: vec![v; 4] }
    }

    #[test]
    fn an_update_changes_only_what_it_brings() {
        let copy = |h: isize| Some(image(h as u8));
        let mut have = vec![];
        merge(&mut have, parse(&wire(&[(THB_ICON.0 | THB_FLAGS.0, 1, 0, 5, 0), (THB_BITMAP.0, 2, 0, 0, 0), (THB_ICON.0, 3, 0, 9, 0)]), copy));
        let list = [Some(Arc::new(image(7)))];
        let icons = |v: Vec<ThumbButton>| v.iter().map(|b| (b.id, b.icon.bgra[0], b.clickable)).collect::<Vec<_>>();
        assert_eq!(icons(shown(&have, &list)), [(1, 5, true), (2, 7, true), (3, 9, true)]);
        merge(&mut have, parse(&wire(&[(THB_FLAGS.0, 1, 0, 0, THBF_DISABLED.0), (THB_FLAGS.0, 3, 0, 0, THBF_HIDDEN.0)]), copy));
        assert_eq!(icons(shown(&have, &list)), [(1, 5, false), (2, 7, true)], "the icon stays, the hidden one leaves");
        assert_eq!(icons(shown(&have, &[])), [(1, 5, false)], "without the list there is nothing to draw");
    }

    #[test]
    fn short_or_strange_memory_gives_what_fits() {
        let mut b = wire(&[(THB_ICON.0, 1, 0, 5, 0), (THB_ICON.0, 2, 0, 5, 0)]);
        b.truncate(4 + SIZE + 20);
        assert_eq!(parse(&b, |_| None).len(), 1);
        b[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&b, |_| None).len(), 1);
        assert!(parse(&[], |_| None).is_empty() && images(&[]).is_none() && images(&[9, 0, 0, 0, 1]).is_none() && images(&[4, 0, 0, 0, 1, 2, 3, 4]).is_none());
        assert!(list_calls().is_some());
    }
}
