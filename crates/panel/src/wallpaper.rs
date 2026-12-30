//! The glass for those who turned off Windows transparency effects: there the live blur comes out black, so the
//! background is the wallpaper, blurred just once. What is behind the panel doesn't show.
use smooth_compose::{Bitmap, Gfx, Layer};
use smooth_shapes::rect;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

/// How many screen pixels become one: half of the blur comes from this.
const REDUCES: f32 = 16.0;
/// A quarter of the size is enough for something this smooth.
const ENLARGE: f32 = 4.0;

fn read(width: f32, height: f32) -> Result<(usize, usize, Vec<u8>)> {
    unsafe {
        let mut name = [0u16; 1024];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, name.len() as u32, Some(name.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let quad = f.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        quad.GetSize(&mut w, &mut h)?;
        // shortcut: correct for the "Preencher" fit, the default; in the others the color is still close.
        let k = (width / w.max(1) as f32).max(height / h.max(1) as f32) / REDUCES;
        // A very elongated image would turn into gigabytes: less sharp, it fits. A common 8K screen comes to 130
        // thousand pixels.
        let k = k.min(((1 << 20) as f32 / (w as f32 * h as f32).max(1.0)).sqrt());
        let (w, h) = ((w as f32 * k).ceil().max(1.0) as u32, (h as f32 * k).ceil().max(1.0) as u32);
        let smaller = f.CreateBitmapScaler()?;
        smaller.Initialize(&quad, w, h, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&smaller, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0; (w * h * 4) as usize];
        c.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok((w as usize, h as usize, px))
    }
}

/// Average with the neighbors in one direction; edges repeat.
fn blurs(px: &[u8], n: usize, step: usize, radius: isize) -> Vec<u8> {
    let row = |i: usize| i / 4 / step % n;
    (0..px.len())
        .map(|i| {
            let here = row(i) as isize;
            let addition: usize = (-radius..=radius).map(|d| px[(i as isize + ((here + d).clamp(0, n as isize - 1) - here) * step as isize * 4) as usize] as usize).sum();
            (addition / (2 * radius as usize + 1)) as u8
        })
        .collect()
}

/// The wallpaper of the whole monitor. Whoever uses the brush offsets it to their window's corner.
pub fn blurred(gfx: &Rc<Gfx>, width: f32, height: f32) -> Result<Layer> {
    let (w, h, mut px) = read(width, height)?;
    for _ in 0..3 {
        px = blurs(&px, w, 1, 2);
        px = blurs(&px, h, w, 2);
    }
    // Blurring washes out colors.
    for p in px.as_chunks_mut::<4>().0 {
        let gray = p[0] as f32 * 0.07 + p[1] as f32 * 0.72 + p[2] as f32 * 0.21;
        p[..3].iter_mut().for_each(|c| *c = (gray + (*c as f32 - gray) * 1.5).clamp(0.0, 255.0) as u8);
        p[3] = 255;
    }
    let b = Bitmap::new(w as u32, h as u32, px);
    let l = gfx.layer()?;
    l.paint(width, height, 1.0 / ENLARGE, |q| q.image(&b, rect(0.0, 0.0, width, height), 0.0, 1.0))?;
    l.brush().SetScale(Vector2 { X: ENLARGE, Y: ENLARGE })?;
    Ok(l)
}

#[cfg(test)]
mod tests {
    #[test]
    fn blurs_in_each_direction() {
        // 3x2: a lit column spreads sideways and doesn't change vertically.
        let px: Vec<u8> = [0u8, 90, 0, 0, 90, 0].iter().flat_map(|v| [*v; 4]).collect();
        assert_eq!(super::blurs(&px, 3, 1, 1), [30; 24]);
        assert_eq!(super::blurs(&px, 2, 3, 1), px);
    }
}
