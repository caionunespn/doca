//! Abre as imagens copiadas com o decodificador do Windows, que confere os tamanhos: elas vêm de qualquer lugar.
use crate::historico::Miniatura;
use crate::segredo::Segredo;
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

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

/// O primeiro quadro, em BGRA pré-multiplicado, menor se não couber em `caixa`, e a medida original.
fn abrir(b: &[u8], caixa: Option<(f32, f32)>) -> Result<((u32, u32), u32, u32, Segredo)> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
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
