//! A matemática da ilha: onde cada ícone fica, quanto cresce e quem está sob o ponteiro.
//!
//! `spread` leva uma posição em repouso à posição na tela. A derivada dela é o crescimento, então as
//! bordas vizinhas continuam coladas, nada se sobrepõe, e o ponto sob o ponteiro não sai do lugar: o
//! ícone acertado é o mesmo com ou sem crescimento.
use doca_types::{Joint, SIZES};
use smooth_shapes::Rect;
use std::f32::consts::PI;

/// Quanto o ícone sob o ponteiro ganha, se a pessoa não escolheu.
#[cfg(test)]
pub const GROWS: f32 = 0.6;
/// Até onde o ponteiro alcança, em células.
pub const REACH: f32 = 2.6;

/// Conta de referência da fórmula que o compositor roda; os testes valem para as duas.
#[cfg(test)]
pub fn spread(u: f32, x: f32, strength: f32, reach: f32) -> f32 {
    let t = (u - x).clamp(-reach, reach);
    u + strength * 0.5 * (t + reach / PI * (PI * t / reach).sin())
}

/// `spread` na língua do compositor, com `l` sendo a lente (x, k, r).
pub fn formula(u: &str) -> String {
    let t = format!("Clamp({u} - l.x, -l.r, l.r)");
    format!("({u} + l.k * 0.5 * ({t} + l.r / {PI} * Sin({PI} * {t} / l.r)))")
}

/// Os centros em repouso e as bordas da ilha, em pixels inteiros à esquerda. `grip` é o que há antes do
/// primeiro ícone, além do recuo; o mesmo sobra depois do último, para os ícones ficarem no meio do vidro.
pub fn placements(widths: &[f32], middle: f32, indent: f32, grip: f32) -> (Vec<f32>, f32, f32) {
    let total = widths.iter().sum::<f32>() + 2.0 * (indent + grip);
    let a = (middle - total / 2.0).round();
    let mut x = a + indent + grip;
    let centers = widths
        .iter()
        .map(|w| {
            x += w;
            x - w / 2.0
        })
        .collect();
    (centers, a, a + total)
}

/// A célula cheia, ou a maior que faz `n` ícones caberem em `free`.
pub fn cell_size(n: usize, free: f32, fullscreen: f32) -> f32 {
    fullscreen.min((free / n.max(1) as f32).floor()).max(8.0)
}

/// A largura de cada miniatura e a altura de todas: cada uma na proporção da sua janela, e todas menores
/// por igual se a soma passa de `free`.
pub fn thumbnails(sizes: &[Option<(f32, f32)>], free: f32, larger: (f32, f32), smaller: f32) -> (Vec<f32>, f32) {
    let widths: Vec<f32> = sizes.iter().map(|t| t.map_or(smaller, |(w, h)| (larger.1 * w / h.max(1.0)).clamp(smaller, larger.0))).collect();
    let k = (free / widths.iter().sum::<f32>().max(1.0)).clamp(0.02, 1.0);
    (widths.iter().map(|w| (w * k).floor()).collect(), (larger.1 * k).floor())
}

pub fn adjustment(x: f32, placements: impl Iterator<Item = (f32, f32)>) -> Option<usize> {
    placements.enumerate().find(|(_, (c, w))| *w > 0.0 && x >= c - w / 2.0 && x < c + w / 2.0).map(|(i, _)| i)
}

/// Em que posição entre `n` fixados cai um ícone solto em `x`.
pub fn destination(x: f32, start: f32, cell_size: f32, n: usize) -> usize {
    (((x - start) / cell_size).floor().max(0.0) as usize).min(n.saturating_sub(1))
}

/// O tamanho novo da dock, em por cento, para quem puxa a ponta (que leva a outra junto) ou o separador.
pub fn pulled(de: u8, has_moved: f32, measurement: f32) -> u8 {
    let t = f32::from(de) * (1.0 + has_moved / measurement.max(1.0));
    let (smaller, larger) = (f32::from(*SIZES.start()), f32::from(*SIZES.end()));
    t.round().clamp(smaller, larger) as u8
}

/// Onde fica a coluna `i`, de -2 a 2: o meio é `normal`, e as pontas, os limites.
pub fn column(i: i8, smaller: f32, normal: f32, larger: f32) -> f32 {
    let tip = if i < 0 { smaller } else { larger };
    normal + (tip - normal) * f32::from(i.unsigned_abs().min(2)) / 2.0
}

/// De que lado dos ícones o relógio gruda, se está a menos de `near` deles. Enquanto só encosta, vale onde ele
/// está; já por cima, vale por onde ele entrou (`before`).
pub fn side(icons: Rect, clock: Rect, near: f32, before: Option<Joint>) -> Option<Joint> {
    let spacing_x = (icons.x - clock.right()).max(clock.x - icons.right());
    let spacing_y = (icons.y - clock.bottom()).max(clock.y - icons.bottom());
    if spacing_x.max(spacing_y) >= near {
        return None;
    }
    if before.is_some() && spacing_x.max(spacing_y) < 0.0 {
        return before;
    }
    let x = (clock.cx() - icons.cx()) / (clock.w + icons.w);
    let y = (clock.cy() - icons.cy()) / (clock.h + icons.h);
    Some(match x.abs() > y.abs() {
        true if x < 0.0 => Joint::Left,
        true => Joint::Right,
        false if y < 0.0 => Joint::Above,
        false => Joint::Below,
    })
}

/// Na linha dos ícones, a barra do relógio só cabe nas pontas.
pub fn column_of_clock(i: i8, joined: bool) -> i8 {
    match i {
        _ if !joined => i,
        ..0 => -2,
        _ => 2,
    }
}

/// A altura da linha `i`, de 0 a 4.
pub fn row(i: u8, larger: i32) -> i32 {
    larger * i32::from(i.min(4)) / 4
}

/// Os pontos mais perto de onde a dock foi solta. No empate vale o lugar normal.
pub fn nearest(x: f32, rises: i32, (smaller, normal, larger): (f32, f32, f32), high: i32) -> (i8, u8) {
    let c = [0, -1, 1, -2, 2].into_iter().min_by(|a, b| (column(*a, smaller, normal, larger) - x).abs().total_cmp(&(column(*b, smaller, normal, larger) - x).abs()));
    (c.unwrap_or(0), (0..=4).min_by_key(|i| (row(*i, high) - rises).abs()).unwrap_or(0))
}

pub fn move_by<T>(v: &mut Vec<T>, de: usize, dest: usize) {
    let e = v.remove(de);
    v.insert(dest, e);
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    const R: f32 = 180.0;

    #[test]
    fn sticks_on_the_side_it_came_from() {
        let i = rect(600.0, 900.0, 700.0, 80.0);
        let at_place = |x: f32, y: f32, before| side(i, rect(x - 190.0, y - 24.0, 380.0, 48.0), 16.0, before);
        assert_eq!(at_place(950.0, 700.0, None), None);
        assert_eq!(at_place(1600.0, 940.0, None), None, "na mesma linha, mas longe");
        assert_eq!(at_place(700.0, 870.0, None), Some(Joint::Above));
        assert_eq!(at_place(1200.0, 1010.0, None), Some(Joint::Below));
        assert_eq!(at_place(1495.0, 930.0, None), Some(Joint::Right));
        assert_eq!(at_place(405.0, 950.0, None), Some(Joint::Left));
        assert_eq!(at_place(950.0, 940.0, Some(Joint::Right)), Some(Joint::Right));
        assert_eq!(at_place(950.0, 700.0, Some(Joint::Right)), None);
    }

    #[test]
    fn the_clock_on_the_icon_row_goes_to_the_end() {
        assert_eq!([-2, -1, 0, 1, 2].map(|i| column_of_clock(i, true)), [-2, -2, 2, 2, 2]);
        assert_eq!([-2, -1, 0, 1, 2].map(|i| column_of_clock(i, false)), [-2, -1, 0, 1, 2]);
    }

    #[test]
    fn pulling_changes_within_the_limit() {
        assert_eq!(pulled(100, 0.0, 500.0), 100);
        assert_eq!(pulled(100, 55.0, 500.0), 111);
        assert_eq!(pulled(100, -9000.0, 500.0), 70);
        assert_eq!(pulled(100, 9000.0, 0.0), 130);
    }

    #[test]
    fn falls_on_the_nearest_dot() {
        let l = (400.0, 960.0, 1200.0);
        assert_eq!([-2, -1, 0, 1, 2].map(|i| column(i, l.0, l.1, l.2)), [400.0, 680.0, 960.0, 1080.0, 1200.0]);
        assert_eq!([0, 1, 2, 3, 4].map(|i| row(i, 800)), [0, 200, 400, 600, 800]);
        assert_eq!(nearest(970.0, 90, l, 800), (0, 0));
        assert_eq!(nearest(500.0, 110, l, 800), (-2, 1));
        assert_eq!(nearest(1100.0, 9000, l, 800), (1, 4));
        // Sem espaço para os lados, todas as colunas são o meio.
        assert_eq!(nearest(300.0, 0, (960.0, 960.0, 960.0), 0), (0, 0));
    }

    #[test]
    fn grows_at_the_pointer_and_falls_gently() {
        let grows = |d: f32| (spread(d + 0.5, 0.0, GROWS, R) - spread(d - 0.5, 0.0, GROWS, R)) - 1.0;
        assert!((grows(0.0) - GROWS).abs() < 1e-3);
        assert!((grows(R / 2.0) - GROWS / 2.0).abs() < 1e-3);
        assert!(grows(R + 1.0).abs() < 1e-3);
        for d in 0..200 {
            assert!(grows(d as f32) >= grows(d as f32 + 1.0) - 1e-3, "{d}");
            assert!((grows(d as f32) - grows(-(d as f32))).abs() < 1e-3);
        }
    }

    #[test]
    fn the_point_under_the_pointer_stays_put_and_nobody_overlaps() {
        let (c, a, b) = placements(&[70.0, 70.0, 70.0, 22.0, 70.0], 960.0, 8.0, 10.0);
        assert_eq!((b - a, c[0] - a), (338.0, 53.0));
        for x in a as i32..b as i32 {
            let x = x as f32;
            assert_eq!(spread(x, x, GROWS, R), x);
            for w in c.windows(2) {
                assert!(spread(w[1], x, GROWS, R) - spread(w[0], x, GROWS, R) >= w[1] - w[0] - 1e-2);
            }
        }
        // O vidro alarga e continua em volta dos ícones.
        assert!(spread(a, c[2], GROWS, R) < a && spread(b, c[2], GROWS, R) > b);
    }

    #[test]
    fn hits_the_cells_and_ignores_who_leaves() {
        let l = [(35.0, 70.0), (70.0, 0.0), (105.0, 70.0)];
        let at_place = |x| adjustment(x, l.iter().copied());
        assert_eq!((at_place(-1.0), at_place(0.0), at_place(69.9), at_place(70.0), at_place(139.9), at_place(140.0)), (None, Some(0), Some(0), Some(2), Some(2), None));
    }

    #[test]
    fn reorders_and_clamps_at_the_ends() {
        assert_eq!([-50.0, 10.0, 75.0, 500.0].map(|x| destination(x, 0.0, 70.0, 3)), [0, 0, 1, 2]);
        let mut v = vec!['a', 'b', 'c', 'd'];
        move_by(&mut v, 0, 2);
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        move_by(&mut v, 3, 0);
        assert_eq!(v, ['d', 'b', 'c', 'a']);
    }

    #[test]
    fn thumbnails_in_aspect_and_fitting() {
        let does = |n: usize, free| thumbnails(&vec![Some((1920.0, 1080.0)); n], free, (240.0, 130.0), 120.0);
        assert_eq!(does(2, 1000.0), (vec![231.0; 2], 130.0));
        let (w, h) = does(12, 1000.0);
        assert!(w.iter().sum::<f32>() <= 1000.0 && h < 130.0 && (w[0] / h - 16.0 / 9.0).abs() < 0.05);
        // Comprida, estreita e sem miniatura.
        assert_eq!(thumbnails(&[Some((3000.0, 500.0)), Some((100.0, 900.0)), None], 1000.0, (240.0, 130.0), 120.0).0, [240.0, 120.0, 120.0]);
    }

    #[test]
    fn shrinks_only_when_it_does_not_fit() {
        assert_eq!(cell_size(10, 1000.0, 70.0), 70.0);
        assert_eq!(cell_size(20, 1000.0, 70.0), 50.0);
        assert_eq!(cell_size(0, 1000.0, 70.0), 70.0);
    }
}
