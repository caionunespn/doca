//! O vidro de quem desligou as transparências do Windows: ali o desfoque ao vivo vem preto, então o
//! fundo é o papel de parede, borrado uma vez só. O que está atrás do painel não aparece.
use smooth_compose::{Bitmap, Gfx, Layer};
use smooth_shapes::rect;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

/// Quantos pixels da tela viram um: metade do desfoque sai daqui.
const REDUZ: f32 = 16.0;
/// Um quarto do tamanho basta para algo tão liso.
const AMPLIA: f32 = 4.0;

fn ler(largura: f32, altura: f32) -> Result<(usize, usize, Vec<u8>)> {
    unsafe {
        let mut nome = [0u16; 1024];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, nome.len() as u32, Some(nome.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let quadro = f.CreateDecoderFromFilename(PCWSTR(nome.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        quadro.GetSize(&mut w, &mut h)?;
        // shortcut: vale para o ajuste "Preencher", o padrão; nos outros a cor continua parecida.
        let k = (largura / w.max(1) as f32).max(altura / h.max(1) as f32) / REDUZ;
        let (w, h) = ((w as f32 * k).ceil().max(1.0) as u32, (h as f32 * k).ceil().max(1.0) as u32);
        // Uma imagem muito comprida viraria gigabytes; uma tela 8K comum dá 130 mil.
        if w as u64 * h as u64 > 1 << 20 {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        let menor = f.CreateBitmapScaler()?;
        menor.Initialize(&quadro, w, h, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&menor, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0; (w * h * 4) as usize];
        c.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok((w as usize, h as usize, px))
    }
}

/// Média com os vizinhos numa direção; as bordas se repetem.
fn borra(px: &[u8], n: usize, passo: usize, raio: isize) -> Vec<u8> {
    let linha = |i: usize| i / 4 / passo % n;
    (0..px.len())
        .map(|i| {
            let aqui = linha(i) as isize;
            let soma: usize = (-raio..=raio).map(|d| px[(i as isize + ((aqui + d).clamp(0, n as isize - 1) - aqui) * passo as isize * 4) as usize] as usize).sum();
            (soma / (2 * raio as usize + 1)) as u8
        })
        .collect()
}

/// O papel de parede do monitor inteiro. Quem usa o pincel o desloca até o canto da sua janela.
pub fn borrado(gfx: &Rc<Gfx>, largura: f32, altura: f32) -> Result<Layer> {
    let (w, h, mut px) = ler(largura, altura)?;
    for _ in 0..3 {
        px = borra(&px, w, 1, 2);
        px = borra(&px, h, w, 2);
    }
    // Borrar lava as cores.
    for p in px.as_chunks_mut::<4>().0 {
        let cinza = p[0] as f32 * 0.07 + p[1] as f32 * 0.72 + p[2] as f32 * 0.21;
        p[..3].iter_mut().for_each(|c| *c = (cinza + (*c as f32 - cinza) * 1.5).clamp(0.0, 255.0) as u8);
        p[3] = 255;
    }
    let b = Bitmap::new(w as u32, h as u32, px);
    let l = gfx.layer()?;
    l.paint(largura, altura, 1.0 / AMPLIA, |q| q.image(&b, rect(0.0, 0.0, largura, altura), 0.0, 1.0))?;
    l.brush().SetScale(Vector2 { X: AMPLIA, Y: AMPLIA })?;
    Ok(l)
}

#[cfg(test)]
mod testes {
    #[test]
    fn borra_em_cada_direcao() {
        // 3x2: uma coluna acesa espalha para os lados e não muda na vertical.
        let px: Vec<u8> = [0u8, 90, 0, 0, 90, 0].iter().flat_map(|v| [*v; 4]).collect();
        assert_eq!(super::borra(&px, 3, 1, 1), [30; 24]);
        assert_eq!(super::borra(&px, 2, 3, 1), px);
    }
}
