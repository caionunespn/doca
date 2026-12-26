//! Abre as imagens copiadas com o decodificador do Windows, que confere os tamanhos: elas vêm de qualquer lugar.
use crate::historico::Miniatura;
use crate::segredo::Segredo;
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_CUR};

/// O BITMAPFILEHEADER, que falta num DIB copiado para ele ser um arquivo BMP.
pub const CABECALHO: usize = 14;
/// O dobro do que aparece, para escalas até 200%.
const MAIOR: (f32, f32) = (224.0, 136.0);
/// Mais que isto é uma imagem feita para esgotar a memória.
const PIXELS: u64 = 100_000_000;

/// Preenche os 14 primeiros bytes de `b`; o resto é o DIB.
pub fn cabecalho(b: &mut [u8]) -> Option<()> {
    let n32 = |i: usize| b.get(CABECALHO + i..CABECALHO + i + 4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    let (tamanho, bits, tipo, cores) = (n32(0)?, n32(12)? >> 16, n32(16)?, n32(32)?);
    if tamanho < 40 {
        return None;
    }
    // Só no cabeçalho antigo as máscaras vêm fora dele.
    let mascaras = match (tamanho, tipo) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let paleta = if cores == 0 && bits <= 8 { 1 << bits } else { cores };
    let pixels = (CABECALHO as u32).checked_add(tamanho)?.checked_add(mascaras)?.checked_add(paleta.checked_mul(4)?)?;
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
fn quadro(f: &IWICImagingFactory, b: &[u8]) -> Result<(IWICBitmapFrameDecode, u32, u32)> {
    unsafe {
        // Só estes dois: outro formato disfarçado não chega a um decodificador qualquer.
        let qual = if b.starts_with(b"BM") { &CLSID_WICBmpDecoder } else { &CLSID_WICPngDecoder };
        let fluxo = f.CreateStream()?;
        fluxo.InitializeFromMemory(b)?;
        let d: IWICBitmapDecoder = CoCreateInstance(qual, None, CLSCTX_INPROC_SERVER)?;
        d.Initialize(&fluxo, WICDecodeMetadataCacheOnDemand)?;
        let quadro = d.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        quadro.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w as u64 * h as u64 > PIXELS {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        Ok((quadro, w, h))
    }
}

/// O primeiro quadro, em BGRA pré-multiplicado, menor se não couber em `caixa`, e a medida original.
pub fn abrir(b: &[u8], caixa: Option<(f32, f32)>) -> Result<((u32, u32), u32, u32, Segredo)> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (quadro, w, h) = quadro(&f, b)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&quadro, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut fonte: IWICBitmapSource = c.cast()?;
        let k = caixa.map_or(1.0, |c| (c.0 / w as f32).min(c.1 / h as f32).min(1.0));
        let (mw, mh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        if k < 1.0 {
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&fonte, mw, mh, WICBitmapInterpolationModeFant)?;
            fonte = s.cast()?;
        }
        let mut px = Segredo::novo(vec![0; mw as usize * mh as usize * 4]);
        fonte.CopyPixels(std::ptr::null(), mw * 4, px.mexer())?;
        Ok(((w, h), mw, mh, px))
    }
}

pub fn miniatura(b: &[u8]) -> Option<((u32, u32), Miniatura)> {
    let (medida, largura, altura, bgra) = abrir(b, Some(MAIOR)).ok()?;
    Some((medida, Miniatura { largura, altura, bgra }))
}

/// Só os buffers de dentro do codificador do Windows ficam sem ser apagados.
pub fn para_png(b: &[u8]) -> Result<Segredo> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (quadro, w, h) = quadro(&f, b)?;
        // Um PNG de três bytes por pixel não passa disto nem quando nada se comprime.
        let mut png = Segredo::novo(vec![0; w as usize * h as usize * 4 + (64 << 10)]);
        let fluxo = f.CreateStream()?;
        fluxo.InitializeFromMemory(png.mexer())?;
        let c = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        c.Initialize(&fluxo, WICBitmapEncoderNoCache)?;
        let mut novo = None;
        c.CreateNewFrame(&mut novo, std::ptr::null_mut())?;
        let novo = novo.ok_or(Error::from(windows::Win32::Foundation::E_FAIL))?;
        novo.Initialize(None)?;
        novo.SetSize(w, h)?;
        novo.SetPixelFormat(&mut { GUID_WICPixelFormat24bppBGR })?;
        novo.WriteSource(&quadro, std::ptr::null())?;
        novo.Commit()?;
        c.Commit()?;
        let mut n = 0;
        fluxo.Seek(0, STREAM_SEEK_CUR, Some(&mut n))?;
        Ok(Segredo::novo(png.get(..n as usize).unwrap_or_default().to_vec()))
    }
}

/// O CF_DIB para os programas que não leem PNG, sobre branco: eles ignoram a transparência.
pub fn para_dib(png: &[u8]) -> Option<Segredo> {
    let (_, w, h, px) = abrir(png, None).ok()?;
    let mut d = Vec::with_capacity(40 + px.len());
    for n in [40, w, h, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        d.extend(n.to_le_bytes());
    }
    // De baixo para cima.
    for linha in px.chunks_exact(w as usize * 4).rev() {
        for p in linha.as_chunks::<4>().0 {
            let falta = 255 - p[3];
            d.extend([p[0].saturating_add(falta), p[1].saturating_add(falta), p[2].saturating_add(falta), 255]);
        }
    }
    Some(Segredo::novo(d))
}
