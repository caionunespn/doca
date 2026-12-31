//! The pictures inside an item: PNG or JPEG, with the size read before any decoder touches them.
use crate::Refused;
use doca_types::Image;
use windows::core::Interface;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub const ICON: (u32, u32) = (512, 512);
pub const WALLPAPER: (u32, u32) = (3840, 2160);

/// Width and height, as the file declares them.
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    let n16 = |i: usize| b.get(i..i + 2).map(|p| u32::from(u16::from_be_bytes([p[0], p[1]])));
    if b.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        let n32 = |i: usize| Some(n16(i)? << 16 | n16(i + 2)?);
        return Some((n32(16)?, n32(20)?));
    }
    if !b.starts_with(b"\xff\xd8\xff") {
        return None;
    }
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xff {
            return None;
        }
        match *b.get(i + 1)? {
            0xff => i += 1,
            // The frame header; the three left out share the range but are tables.
            m @ 0xc0..=0xcf if !matches!(m, 0xc4 | 0xc8 | 0xcc) => return Some((n16(i + 7)?, n16(i + 5)?)),
            0x01 | 0xd0..=0xda => return None,
            _ => i += 2 + n16(i + 2)?.max(2) as usize,
        }
    }
}

pub fn check(name: &str, b: &[u8], limit: (u32, u32)) -> Result<(), Refused> {
    let fits = size(b).is_some_and(|(w, h)| (1..=limit.0).contains(&w) && (1..=limit.1).contains(&h));
    fits.then_some(()).ok_or_else(|| Refused::Picture(name.into()))
}

/// Needs COM on this thread. `fit` is the size it comes out at.
pub fn decode(b: &[u8], limit: (u32, u32), fit: Option<(u32, u32)>) -> Result<Image, Refused> {
    check("", b, limit)?;
    let read = || -> windows::core::Result<Image> {
        unsafe {
            let maker: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let flow = maker.CreateStream()?;
            flow.InitializeFromMemory(b)?;
            // Only these two decoders, whatever else is installed.
            let which = if b[0] == 0x89 { &CLSID_WICPngDecoder } else { &CLSID_WICJpegDecoder };
            let decoder: IWICBitmapDecoder = CoCreateInstance(which, None, CLSCTX_INPROC_SERVER)?;
            decoder.Initialize(&flow, WICDecodeMetadataCacheOnDemand)?;
            let frame: IWICBitmapSource = decoder.GetFrame(0)?.cast()?;
            let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)?;
            let (mut width, mut height) = (0, 0);
            source.GetSize(&mut width, &mut height)?;
            if size(b) != Some((width, height)) {
                return Err(windows::Win32::Foundation::E_BOUNDS.into());
            }
            let source = match fit {
                Some(f) if f != (width, height) => {
                    let smaller = maker.CreateBitmapScaler()?;
                    smaller.Initialize(&source, f.0, f.1, WICBitmapInterpolationModeFant)?;
                    (width, height) = f;
                    smaller.cast()?
                }
                _ => source,
            };
            let mut bgra = vec![0; width as usize * height as usize * 4];
            source.CopyPixels(std::ptr::null(), width * 4, &mut bgra)?;
            Ok(Image { width, height, bgra })
        }
    };
    read().map_err(|_| Refused::Picture(String::new()))
}
