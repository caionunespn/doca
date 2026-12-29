//! Abre as imagens copiadas com o decodificador do Windows, que confere os tamanhos: elas vêm de qualquer lugar.
use crate::history::Thumbnail;
use crate::secret::Secret;
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_CUR};

/// O BITMAPFILEHEADER, que falta num DIB copiado para ele ser um arquivo BMP.
pub const HEADER: usize = 14;
/// O dobro do que aparece, para escalas até 200%.
const LARGER: (f32, f32) = (224.0, 136.0);
/// Mais que isto é uma imagem feita para esgotar a memória.
const PIXELS: u64 = 100_000_000;

/// Preenche os 14 primeiros bytes de `b`; o resto é o DIB.
pub fn header(b: &mut [u8]) -> Option<()> {
    let n32 = |i: usize| b.get(HEADER + i..HEADER + i + 4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    let (size, bits, kind, palette_colors) = (n32(0)?, n32(12)? >> 16, n32(16)?, n32(32)?);
    if size < 40 {
        return None;
    }
    // Só no cabeçalho antigo as máscaras vêm fora dele.
    let masks = match (size, kind) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let palette_of = if palette_colors == 0 && bits <= 8 { 1 << bits } else { palette_colors };
    let pixels = (HEADER as u32).checked_add(size)?.checked_add(masks)?.checked_add(palette_of.checked_mul(4)?)?;
    let total = b.len() as u32;
    if pixels >= total {
        return None;
    }
    b[..2].copy_from_slice(b"BM");
    b[2..6].copy_from_slice(&total.to_le_bytes());
    b[10..14].copy_from_slice(&pixels.to_le_bytes());
    Some(())
}

/// O primeiro quadro e a medida dele.
fn quad(f: &IWICImagingFactory, b: &[u8]) -> Result<(IWICBitmapFrameDecode, u32, u32)> {
    unsafe {
        // Só estes dois: outro formato disfarçado não chega a um decodificador qualquer.
        let which = if b.starts_with(b"BM") { &CLSID_WICBmpDecoder } else { &CLSID_WICPngDecoder };
        let flow = f.CreateStream()?;
        flow.InitializeFromMemory(b)?;
        let d: IWICBitmapDecoder = CoCreateInstance(which, None, CLSCTX_INPROC_SERVER)?;
        d.Initialize(&flow, WICDecodeMetadataCacheOnDemand)?;
        let quad = d.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        quad.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > PIXELS {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        Ok((quad, w, h))
    }
}

/// O primeiro quadro, em BGRA pré-multiplicado, menor se não couber em `box_rect`, e a medida original.
pub fn open(b: &[u8], box_rect: Option<(f32, f32)>) -> Result<((u32, u32), u32, u32, Secret)> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (quad, w, h) = quad(&f, b)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&quad, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut source: IWICBitmapSource = c.cast()?;
        let k = box_rect.map_or(1.0, |c| (c.0 / w as f32).min(c.1 / h as f32).min(1.0));
        let (mw, mh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        if k < 1.0 {
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&source, mw, mh, WICBitmapInterpolationModeFant)?;
            source = s.cast()?;
        }
        let mut px = Secret::fresh(vec![0; mw as usize * mh as usize * 4]);
        source.CopyPixels(std::ptr::null(), mw * 4, px.stir())?;
        Ok(((w, h), mw, mh, px))
    }
}

pub fn thumbnail(b: &[u8]) -> Option<((u32, u32), Thumbnail)> {
    let (measurement, width, height, bgra) = open(b, Some(LARGER)).ok()?;
    Some((measurement, Thumbnail { width, height, bgra }))
}

/// Só os buffers de dentro do codificador do Windows ficam sem ser apagados.
pub fn to_png(b: &[u8]) -> Result<Secret> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (quad, w, h) = quad(&f, b)?;
        // Um PNG de três bytes por pixel não passa disto nem quando nada se comprime.
        let mut png = Secret::fresh(vec![0; w as usize * h as usize * 4 + (64 << 10)]);
        let flow = f.CreateStream()?;
        flow.InitializeFromMemory(png.stir())?;
        let c = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        c.Initialize(&flow, WICBitmapEncoderNoCache)?;
        let mut fresh = None;
        c.CreateNewFrame(&mut fresh, std::ptr::null_mut())?;
        let fresh = fresh.ok_or(Error::from(windows::Win32::Foundation::E_FAIL))?;
        fresh.Initialize(None)?;
        fresh.SetSize(w, h)?;
        fresh.SetPixelFormat(&mut { GUID_WICPixelFormat24bppBGR })?;
        fresh.WriteSource(&quad, std::ptr::null())?;
        fresh.Commit()?;
        c.Commit()?;
        let mut n = 0;
        flow.Seek(0, STREAM_SEEK_CUR, Some(&mut n))?;
        Ok(Secret::fresh(png.get(..n as usize).unwrap_or_default().to_vec()))
    }
}

/// O CF_DIB para os programas que não leem PNG, sobre branco: eles ignoram a transparência.
pub fn to_dib(png: &[u8]) -> Option<Secret> {
    let (_, w, h, px) = open(png, None).ok()?;
    let mut d = Vec::with_capacity(40 + px.len());
    for n in [40, w, h, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        d.extend(n.to_le_bytes());
    }
    // De baixo para cima.
    for row in px.chunks_exact(w as usize * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            let missing = 255 - p[3];
            d.extend([p[0].saturating_add(missing), p[1].saturating_add(missing), p[2].saturating_add(missing), 255]);
        }
    }
    Some(Secret::fresh(d))
}
