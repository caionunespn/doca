//! A dock é sempre pensada deitada na borda de baixo. Em pé num dos lados da tela, a cena inteira vira de uma vez e
//! o que tem de ser lido (ícones, letras, miniaturas) desvira; as contas continuam as mesmas.
use doca_types::Side;
use smooth_shapes::{rect, Rect};
use windows_numerics::Matrix4x4;

/// O retângulo da cena, dentro de uma caixa com `tall` de altura, como se vê na tela.
pub fn to_screen(side: Side, tall: f32, r: Rect) -> Rect {
    match side {
        Side::Bottom => r,
        Side::Top => rect(r.x, tall - r.bottom(), r.w, r.h),
        Side::Left => rect(tall - r.bottom(), r.x, r.h, r.w),
        Side::Right => rect(r.y, r.x, r.h, r.w),
    }
}
/// A volta de `to_screen`.
pub fn of_screen(side: Side, tall: f32, r: Rect) -> Rect {
    match side {
        Side::Bottom => r,
        Side::Top => rect(r.x, tall - r.bottom(), r.w, r.h),
        Side::Left => rect(r.y, tall - r.right(), r.h, r.w),
        Side::Right => rect(r.y, r.x, r.h, r.w),
    }
}
pub fn screen_point(side: Side, tall: f32, (x, y): (f32, f32)) -> (f32, f32) {
    let r = of_screen(side, tall, rect(x, y, 0.0, 0.0));
    (r.x, r.y)
}

fn matrix(m11: f32, m12: f32, m21: f32, m22: f32, m41: f32, m42: f32) -> Matrix4x4 {
    Matrix4x4 { M11: m11, M12: m12, M21: m21, M22: m22, M33: 1.0, M41: m41, M42: m42, M44: 1.0, ..Default::default() }
}
/// Vira a cena.
pub fn turns_into(side: Side, tall: f32) -> Matrix4x4 {
    match side {
        Side::Bottom => matrix(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        Side::Top => matrix(1.0, 0.0, 0.0, -1.0, 0.0, tall),
        Side::Left => matrix(0.0, 1.0, -1.0, 0.0, tall, 0.0),
        Side::Right => matrix(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
    }
}
/// Põe de pé, dentro da cena virada, o que está numa caixa com `tall` de altura na cena.
pub fn unflip(side: Side, tall: f32) -> Matrix4x4 {
    match side {
        Side::Bottom => matrix(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        Side::Top => matrix(1.0, 0.0, 0.0, -1.0, 0.0, tall),
        Side::Left => matrix(0.0, -1.0, 1.0, 0.0, 0.0, tall),
        Side::Right => matrix(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let r = rect(100.0, 900.0, 300.0, 70.0);
        for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
            assert_eq!(of_screen(side, 1920.0, to_screen(side, 1920.0, r)), r);
            // As matrizes dizem o mesmo que as contas.
            let applies = |m: Matrix4x4, x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M41, x * m.M12 + y * m.M22 + m.M42);
            let (x, y) = applies(turns_into(side, 1920.0), r.cx(), r.cy());
            assert_eq!((x, y), to_screen(side, 1920.0, r).center_point());
            assert_eq!(applies(unflip(side, 1920.0), x, y), r.center_point());
        }
        // Encostada embaixo na cena, encostada no lado na tela, e de cima para baixo nos dois.
        assert_eq!(to_screen(Side::Left, 1920.0, rect(10.0, 1850.0, 50.0, 70.0)), rect(0.0, 10.0, 70.0, 50.0));
        assert_eq!(to_screen(Side::Right, 1920.0, rect(10.0, 1850.0, 50.0, 70.0)), rect(1850.0, 10.0, 70.0, 50.0));
    }
}
