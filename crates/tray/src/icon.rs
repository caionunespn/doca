//! From HICON to premultiplied BGRA.
use doca_types::Image;
use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO};

/// Copies right away: the owner may destroy the icon as soon as Shell_NotifyIcon returns.
pub fn copy_out(hicon: isize) -> Option<Image> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(HICON(hicon as _), &mut info) }.ok()?;
    let (color, mask) = (pixels(info.hbmColor), pixels(info.hbmMask));
    unsafe {
        _ = DeleteObject(info.hbmColor.into());
        _ = DeleteObject(info.hbmMask.into());
    }
    join_up(color, mask?)
}

fn join_up(color: Option<Image>, mut mask: Image) -> Option<Image> {
    let mut img = match color {
        Some(c) => c,
        None => {
            // With no colors, the mask holds both halves stacked: transparency and drawing.
            let middle = mask.bgra.len() / 2;
            let bgra = mask.bgra.split_off(middle);
            mask.height /= 2;
            Image { width: mask.width, height: mask.height, bgra }
        }
    };
    if img.bgra.len() != mask.bgra.len() || img.bgra.is_empty() {
        return None;
    }
    // Old icons have alpha all zero; for them the mask applies, where black is opaque.
    let without_alpha = img.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for (p, m) in img.bgra.as_chunks_mut::<4>().0.iter_mut().zip(mask.bgra.as_chunks::<4>().0) {
        if without_alpha {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
        for c in 0..3 {
            p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8;
        }
    }
    Some(img)
}

fn pixels(hbm: HBITMAP) -> Option<Image> {
    unsafe {
        let mut bm = BITMAP::default();
        // The size comes from another program: an icon larger than this is not a tray icon.
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 || !(1..=256).contains(&bm.bmWidth) || !(1..=512).contains(&bm.bmHeight) {
            return None;
        }
        // Negative height: rows from top to bottom.
        let header =
            BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bm.bmWidth, biHeight: -bm.bmHeight, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bgra = vec![0u8; bm.bmWidth as usize * bm.bmHeight as usize * 4];
        let dc = GetDC(None);
        let rows = GetDIBits(dc, hbm, 0, bm.bmHeight as u32, Some(bgra.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (rows == bm.bmHeight).then_some(Image { width: bm.bmWidth as u32, height: bm.bmHeight as u32, bgra })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img(height: u32, bgra: &[[u8; 4]]) -> Image {
        Image { width: 1, height, bgra: bgra.concat() }
    }
    #[test]
    fn alpha_mask_and_two_colors() {
        let (black, white) = ([0, 0, 0, 0], [255, 255, 255, 0]);
        let r = join_up(Some(img(2, &[[200, 100, 50, 128], [9, 9, 9, 0]])), img(2, &[black, black])).unwrap();
        assert_eq!(r.bgra, [100, 50, 25, 128, 0, 0, 0, 0]);
        let r = join_up(Some(img(2, &[[200, 100, 50, 0], [9, 9, 9, 0]])), img(2, &[black, white])).unwrap();
        assert_eq!(r.bgra, [200, 100, 50, 255, 0, 0, 0, 0]);
        let r = join_up(None, img(4, &[black, white, white, black])).unwrap();
        assert_eq!((r.height, r.bgra), (2, vec![255, 255, 255, 255, 0, 0, 0, 0]));
        assert!(join_up(Some(img(1, &[black])), img(2, &[black, black])).is_none());
    }
}
