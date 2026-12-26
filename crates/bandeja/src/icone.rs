//! De HICON para BGRA pré-multiplicado.
use doca_tipos::Imagem;
use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO};

/// Copia na hora: o dono pode destruir o ícone assim que Shell_NotifyIcon voltar.
pub fn copiar(hicon: isize) -> Option<Imagem> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(HICON(hicon as _), &mut info) }.ok()?;
    let (cor, mascara) = (pixels(info.hbmColor), pixels(info.hbmMask));
    unsafe {
        _ = DeleteObject(info.hbmColor.into());
        _ = DeleteObject(info.hbmMask.into());
    }
    juntar(cor, mascara?)
}

fn juntar(cor: Option<Imagem>, mut mascara: Imagem) -> Option<Imagem> {
    let mut img = match cor {
        Some(c) => c,
        None => {
            // Sem cores, a máscara traz as duas metades empilhadas: transparência e desenho.
            let meio = mascara.bgra.len() / 2;
            let bgra = mascara.bgra.split_off(meio);
            mascara.altura /= 2;
            Imagem { largura: mascara.largura, altura: mascara.altura, bgra }
        }
    };
    if img.bgra.len() != mascara.bgra.len() || img.bgra.is_empty() {
        return None;
    }
    // Ícones antigos têm o alfa todo zerado; neles vale a máscara, onde preto é opaco.
    let sem_alfa = img.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for (p, m) in img.bgra.as_chunks_mut::<4>().0.iter_mut().zip(mascara.bgra.as_chunks::<4>().0) {
        if sem_alfa {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
        for c in 0..3 {
            p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8;
        }
    }
    Some(img)
}

fn pixels(hbm: HBITMAP) -> Option<Imagem> {
    unsafe {
        let mut bm = BITMAP::default();
        // O tamanho vem de outro programa: um ícone maior que isto não é de bandeja.
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 || !(1..=256).contains(&bm.bmWidth) || !(1..=512).contains(&bm.bmHeight) {
            return None;
        }
        // Altura negativa: linhas de cima para baixo.
        let cabecalho =
            BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bm.bmWidth, biHeight: -bm.bmHeight, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: cabecalho, ..Default::default() };
        let mut bgra = vec![0u8; bm.bmWidth as usize * bm.bmHeight as usize * 4];
        let dc = GetDC(None);
        let linhas = GetDIBits(dc, hbm, 0, bm.bmHeight as u32, Some(bgra.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (linhas == bm.bmHeight).then_some(Imagem { largura: bm.bmWidth as u32, altura: bm.bmHeight as u32, bgra })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    fn img(altura: u32, bgra: &[[u8; 4]]) -> Imagem {
        Imagem { largura: 1, altura, bgra: bgra.concat() }
    }
    #[test]
    fn alfa_mascara_e_duas_cores() {
        let (preto, branco) = ([0, 0, 0, 0], [255, 255, 255, 0]);
        let r = juntar(Some(img(2, &[[200, 100, 50, 128], [9, 9, 9, 0]])), img(2, &[preto, preto])).unwrap();
        assert_eq!(r.bgra, [100, 50, 25, 128, 0, 0, 0, 0]);
        let r = juntar(Some(img(2, &[[200, 100, 50, 0], [9, 9, 9, 0]])), img(2, &[preto, branco])).unwrap();
        assert_eq!(r.bgra, [200, 100, 50, 255, 0, 0, 0, 0]);
        let r = juntar(None, img(4, &[preto, branco, branco, preto])).unwrap();
        assert_eq!((r.altura, r.bgra), (2, vec![255, 255, 255, 255, 0, 0, 0, 0]));
        assert!(juntar(Some(img(1, &[preto])), img(2, &[preto, preto])).is_none());
    }
}
