//! Lista os programas, pede os ícones e grava uma folha de contato em `%TEMP%\doca-apps\folha.bmp`.
use doca_tipos::Imagem;
use std::time::Instant;

const LADO: usize = 96;
const COLUNAS: usize = 8;
const PASSO: usize = LADO + 16;

fn main() -> std::io::Result<()> {
    let t = Instant::now();
    let apps = doca_apps::listar();
    println!("{} apps em {:?}, {} com executável", apps.len(), t.elapsed(), apps.iter().filter(|a| a.exe.is_some()).count());
    let t = Instant::now();
    let icones: Vec<_> = apps.iter().map(|a| (a, doca_apps::icone(a, LADO as u32))).collect();
    let falhas: Vec<_> = icones.iter().filter(|(_, i)| i.is_none()).map(|(a, _)| &a.nome).collect();
    println!("ícones em {:?}, {} falharam {falhas:?}", t.elapsed(), falhas.len());

    // Espalha a escolha pela lista toda.
    let passo = icones.len().div_ceil(40).max(1);
    let escolhidos: Vec<_> = icones.iter().step_by(passo).filter_map(|(a, i)| Some((a, i.as_ref()?))).collect();
    for (n, linha) in escolhidos.chunks(COLUNAS).enumerate() {
        println!("linha {}: {}", n + 1, linha.iter().map(|(a, _)| a.nome.as_str()).collect::<Vec<_>>().join(" | "));
    }
    let pasta = std::env::temp_dir().join("doca-apps");
    std::fs::create_dir_all(&pasta)?;
    let arquivo = pasta.join("folha.bmp");
    std::fs::write(&arquivo, folha(&escolhidos.iter().map(|(_, i)| *i).collect::<Vec<_>>()))?;
    println!("{}", arquivo.display());
    Ok(())
}

/// Ícones sobre um fundo claro à esquerda e escuro à direita, para as bordas aparecerem nos dois.
fn folha(icones: &[&Imagem]) -> Vec<u8> {
    let (l, a) = (COLUNAS * PASSO, icones.len().div_ceil(COLUNAS) * PASSO);
    let mut px: Vec<u8> = (0..l * a).flat_map(|i| if i % l < l / 2 { [235, 225, 215, 255] } else { [50, 35, 30, 255] }).collect();
    for (n, icone) in icones.iter().enumerate() {
        let (x0, y0) = (n % COLUNAS * PASSO + 8, n / COLUNAS * PASSO + 8);
        for (i, p) in icone.bgra.as_chunks::<4>().0.iter().enumerate() {
            let d = ((y0 + i / LADO) * l + x0 + i % LADO) * 4;
            for c in 0..3 {
                px[d + c] = p[c].saturating_add((px[d + c] as u32 * (255 - p[3] as u32) / 255) as u8);
            }
        }
    }
    let mut bmp = b"BM".to_vec();
    for v in [54 + px.len() as u32, 0, 54, 40, l as u32, (a as u32).wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        bmp.extend(v.to_le_bytes());
    }
    bmp.extend(px);
    bmp
}
