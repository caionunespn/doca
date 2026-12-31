//! Lists the programs, asks for the icons and writes a contact sheet to `%TEMP%\doca-apps\sheet.bmp`.
use doca_types::Image;
use std::time::Instant;

const SIDE: usize = 96;
const COLUMN_COUNT: usize = 8;
const STEP: usize = SIDE + 16;

fn main() -> std::io::Result<()> {
    let t = Instant::now();
    let apps = doca_apps::enumerate_all();
    println!("{} apps in {:?}, {} with an executable", apps.len(), t.elapsed(), apps.iter().filter(|a| a.exe.is_some()).count());
    let t = Instant::now();
    let icons: Vec<_> = apps.iter().map(|a| (a, doca_apps::icon(a, SIDE as u32))).collect();
    let failures: Vec<_> = icons.iter().filter(|(_, i)| i.is_none()).map(|(a, _)| &a.name).collect();
    println!("icons in {:?}, {} failed {failures:?}", t.elapsed(), failures.len());

    // Spreads the picks across the whole list.
    let step = icons.len().div_ceil(40).max(1);
    let chosen_ones: Vec<_> = icons.iter().step_by(step).filter_map(|(a, i)| Some((a, i.as_ref()?))).collect();
    for (n, row) in chosen_ones.chunks(COLUMN_COUNT).enumerate() {
        println!("line {}: {}", n + 1, row.iter().map(|(a, _)| a.name.as_str()).collect::<Vec<_>>().join(" | "));
    }
    let folder = std::env::temp_dir().join("doca-apps");
    std::fs::create_dir_all(&folder)?;
    let file = folder.join("sheet.bmp");
    std::fs::write(&file, leaf(&chosen_ones.iter().map(|(_, i)| *i).collect::<Vec<_>>()))?;
    println!("{}", file.display());
    Ok(())
}

/// Icons over a light background on the left and a dark one on the right, so the edges show on both.
fn leaf(icons: &[&Image]) -> Vec<u8> {
    let (l, a) = (COLUMN_COUNT * STEP, icons.len().div_ceil(COLUMN_COUNT) * STEP);
    let mut px: Vec<u8> = (0..l * a).flat_map(|i| if i % l < l / 2 { [235, 225, 215, 255] } else { [50, 35, 30, 255] }).collect();
    for (n, icon) in icons.iter().enumerate() {
        let (x0, y0) = (n % COLUMN_COUNT * STEP + 8, n / COLUMN_COUNT * STEP + 8);
        for (i, p) in icon.bgra.as_chunks::<4>().0.iter().enumerate() {
            let d = ((y0 + i / SIDE) * l + x0 + i % SIDE) * 4;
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
