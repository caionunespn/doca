//! What was on screen at opening, small and blurred. Windows live blur turns into a black background for people who
//! turned off transparency effects; this one always works and costs nothing while open.
use crate::ambience::{in_pixels, Ambience};
use windows::Win32::Graphics::Gdi::*;

/// Each stored pixel is worth this many on screen.
const REDUCTION: i32 = 8;

pub struct Photo {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    /// The strongest channel of the brightest pixel, from 0 to 1.
    pub light: f32,
}

/// Only makes sense with the launchpad hidden. Stays in memory until it closes and goes nowhere.
pub fn take_photo(a: &Ambience) -> Option<Photo> {
    let (w, h) = ((a.w / REDUCTION).max(1), (a.h / REDUCTION).max(1));
    let mut bgra = in_pixels(|| unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        // Negative height: the first row is the top one.
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let read_result = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|b| {
            let before = SelectObject(dc, b.into());
            // Skipping pixels takes 28 ms instead of 42, and the blur hides the difference.
            SetStretchBltMode(dc, COLORONCOLOR);
            let ok = StretchBlt(dc, 0, 0, w, h, Some(screen), a.x, a.y, a.w, a.h, SRCCOPY).as_bool();
            let _ = GdiFlush();
            let v = (ok && !bits.is_null()).then(|| std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec());
            SelectObject(dc, before);
            let _ = DeleteObject(b.into());
            v
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        read_result
    })?;
    for _ in 0..3 {
        bgra = blur(&bgra, w as usize, h as usize, 5);
        // Turns it sideways: the second blur takes the other direction and turns it back.
        bgra = blur(&bgra, h as usize, w as usize, 5);
    }
    brighten(&mut bgra);
    let light = bgra.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).max().unwrap_or(255) as f32 / 255.0;
    Some(Photo { w: w as u32, h: h as u32, bgra, light })
}

/// Average of `2r + 1` pixels along the rows. Returns the image with rows and columns swapped.
fn blur(de: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut dest = vec![0u8; de.len()];
    let n = 2 * r as u32 + 1;
    for y in 0..h {
        let row = &de[y * w * 4..][..w * 4];
        for c in 0..3 {
            let at_place = |x: usize| row[x.min(w - 1) * 4 + c] as u32;
            let mut addition = at_place(0) * r as u32 + (0..=r).map(at_place).sum::<u32>();
            for x in 0..w {
                dest[(x * h + y) * 4 + c] = ((addition + n / 2) / n) as u8;
                addition = addition + at_place(x + r + 1) - at_place(x.saturating_sub(r));
            }
        }
    }
    dest
}

/// The blur washes out colors; this gives some back. While at it, makes everything opaque.
fn brighten(bgra: &mut [u8]) {
    for p in bgra.as_chunks_mut::<4>().0 {
        let gray = (p[0] as f32 * 0.11) + (p[1] as f32 * 0.59) + (p[2] as f32 * 0.30);
        for c in &mut p[..3] {
            *c = (gray + (*c as f32 - gray) * 1.5).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurring_spreads_without_lightening() {
        let same_as = [90u8, 40, 200, 0].repeat(12 * 7);
        let b = blur(&same_as, 12, 7, 5);
        assert!(b.as_chunks::<4>().0.iter().all(|p| p[..3] == [90, 40, 200]));
        // One bright dot in the middle of a row of eleven.
        let mut point = vec![0u8; 11 * 4];
        point[5 * 4] = 220;
        let b = blur(&point, 11, 1, 1);
        assert_eq!(b.as_chunks::<4>().0.iter().map(|p| p[0]).collect::<Vec<_>>(), [0, 0, 0, 0, 73, 73, 73, 0, 0, 0, 0]);
    }

    #[test]
    fn brightening_keeps_gray() {
        let mut p = [100, 100, 100, 0, 50, 60, 120, 0];
        brighten(&mut p);
        assert!(p[0].abs_diff(100) <= 1 && p[3] == 255 && p[6] > 120 && p[4] < 50);
    }
}
