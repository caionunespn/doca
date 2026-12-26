//! O que estava na tela ao abrir, pequeno e desfocado. O desfoque ao vivo do Windows vira um fundo preto para
//! quem desligou os efeitos de transparência; este funciona sempre e não custa nada enquanto está aberto.
use crate::ambiente::{em_pixels, Ambiente};
use windows::Win32::Graphics::Gdi::*;

/// Cada pixel guardado vale tantos da tela.
const REDUCAO: i32 = 8;

pub struct Foto {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    /// O canal mais forte do pixel mais claro, de 0 a 1.
    pub claro: f32,
}

/// Só faz sentido com o launchpad escondido. Fica na memória até ele fechar e não vai a lugar nenhum.
pub fn fotografar(a: &Ambiente) -> Option<Foto> {
    let (w, h) = ((a.w / REDUCAO).max(1), (a.h / REDUCAO).max(1));
    let mut bgra = em_pixels(|| unsafe {
        let tela = GetDC(None);
        let dc = CreateCompatibleDC(Some(tela));
        // Altura negativa: a primeira linha é a de cima.
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let lido = CreateDIBSection(Some(tela), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|b| {
            let antes = SelectObject(dc, b.into());
            // Pular pixels leva 28 ms em vez de 42, e o desfoque esconde a diferença.
            SetStretchBltMode(dc, COLORONCOLOR);
            let ok = StretchBlt(dc, 0, 0, w, h, Some(tela), a.x, a.y, a.w, a.h, SRCCOPY).as_bool();
            let _ = GdiFlush();
            let v = (ok && !bits.is_null()).then(|| std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec());
            SelectObject(dc, antes);
            let _ = DeleteObject(b.into());
            v
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, tela);
        lido
    })?;
    for _ in 0..3 {
        bgra = borrar(&bgra, w as usize, h as usize, 5);
        // Vira de lado: o segundo desfoque pega a outra direção e desvira.
        bgra = borrar(&bgra, h as usize, w as usize, 5);
    }
    avivar(&mut bgra);
    let claro = bgra.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).max().unwrap_or(255) as f32 / 255.0;
    Some(Foto { w: w as u32, h: h as u32, bgra, claro })
}

/// Média de `2r + 1` pixels ao longo das linhas. Devolve a imagem com linhas e colunas trocadas.
fn borrar(de: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut para = vec![0u8; de.len()];
    let n = 2 * r as u32 + 1;
    for y in 0..h {
        let linha = &de[y * w * 4..][..w * 4];
        for c in 0..3 {
            let em = |x: usize| linha[x.min(w - 1) * 4 + c] as u32;
            let mut soma = em(0) * r as u32 + (0..=r).map(em).sum::<u32>();
            for x in 0..w {
                para[(x * h + y) * 4 + c] = ((soma + n / 2) / n) as u8;
                soma = soma + em(x + r + 1) - em(x.saturating_sub(r));
            }
        }
    }
    para
}

/// O desfoque apaga as cores; devolve um pouco. Aproveita e deixa tudo opaco.
fn avivar(bgra: &mut [u8]) {
    for p in bgra.as_chunks_mut::<4>().0 {
        let cinza = (p[0] as f32 * 0.11) + (p[1] as f32 * 0.59) + (p[2] as f32 * 0.30);
        for c in &mut p[..3] {
            *c = (cinza + (*c as f32 - cinza) * 1.5).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn borrar_espalha_sem_clarear() {
        let igual = [90u8, 40, 200, 0].repeat(12 * 7);
        let b = borrar(&igual, 12, 7, 5);
        assert!(b.as_chunks::<4>().0.iter().all(|p| p[..3] == [90, 40, 200]));
        // Um ponto claro no meio de uma linha de onze.
        let mut ponto = vec![0u8; 11 * 4];
        ponto[5 * 4] = 220;
        let b = borrar(&ponto, 11, 1, 1);
        assert_eq!(b.as_chunks::<4>().0.iter().map(|p| p[0]).collect::<Vec<_>>(), [0, 0, 0, 0, 73, 73, 73, 0, 0, 0, 0]);
    }

    #[test]
    fn avivar_mantem_o_cinza() {
        let mut p = [100, 100, 100, 0, 50, 60, 120, 0];
        avivar(&mut p);
        assert!(p[0].abs_diff(100) <= 1 && p[3] == 255 && p[6] > 120 && p[4] < 50);
    }
}
