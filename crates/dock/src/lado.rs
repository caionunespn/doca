//! A dock é sempre pensada deitada na borda de baixo. Em pé num dos lados da tela, a cena inteira vira de uma vez e
//! o que tem de ser lido (ícones, letras, miniaturas) desvira; as contas continuam as mesmas.
use doca_tipos::Lado;
use smooth_shapes::{rect, Rect};
use windows_numerics::Matrix4x4;

/// O retângulo da cena, dentro de uma caixa com `alta` de altura, como se vê na tela.
pub fn para_tela(lado: Lado, alta: f32, r: Rect) -> Rect {
    match lado {
        Lado::Embaixo => r,
        Lado::Cima => rect(r.x, alta - r.bottom(), r.w, r.h),
        Lado::Esquerda => rect(alta - r.bottom(), r.x, r.h, r.w),
        Lado::Direita => rect(r.y, r.x, r.h, r.w),
    }
}
/// A volta de `para_tela`.
pub fn da_tela(lado: Lado, alta: f32, r: Rect) -> Rect {
    match lado {
        Lado::Embaixo => r,
        Lado::Cima => rect(r.x, alta - r.bottom(), r.w, r.h),
        Lado::Esquerda => rect(r.y, alta - r.right(), r.h, r.w),
        Lado::Direita => rect(r.y, r.x, r.h, r.w),
    }
}
pub fn ponto_da_tela(lado: Lado, alta: f32, (x, y): (f32, f32)) -> (f32, f32) {
    let r = da_tela(lado, alta, rect(x, y, 0.0, 0.0));
    (r.x, r.y)
}

fn matriz(m11: f32, m12: f32, m21: f32, m22: f32, m41: f32, m42: f32) -> Matrix4x4 {
    Matrix4x4 { M11: m11, M12: m12, M21: m21, M22: m22, M33: 1.0, M41: m41, M42: m42, M44: 1.0, ..Default::default() }
}
/// Vira a cena.
pub fn vira(lado: Lado, alta: f32) -> Matrix4x4 {
    match lado {
        Lado::Embaixo => matriz(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        Lado::Cima => matriz(1.0, 0.0, 0.0, -1.0, 0.0, alta),
        Lado::Esquerda => matriz(0.0, 1.0, -1.0, 0.0, alta, 0.0),
        Lado::Direita => matriz(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
    }
}
/// Põe de pé, dentro da cena virada, o que está numa caixa com `alta` de altura na cena.
pub fn desvira(lado: Lado, alta: f32) -> Matrix4x4 {
    match lado {
        Lado::Embaixo => matriz(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        Lado::Cima => matriz(1.0, 0.0, 0.0, -1.0, 0.0, alta),
        Lado::Esquerda => matriz(0.0, -1.0, 1.0, 0.0, 0.0, alta),
        Lado::Direita => matriz(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vai_e_volta() {
        let r = rect(100.0, 900.0, 300.0, 70.0);
        for lado in [Lado::Embaixo, Lado::Cima, Lado::Esquerda, Lado::Direita] {
            assert_eq!(da_tela(lado, 1920.0, para_tela(lado, 1920.0, r)), r);
            // As matrizes dizem o mesmo que as contas.
            let aplica = |m: Matrix4x4, x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M41, x * m.M12 + y * m.M22 + m.M42);
            let (x, y) = aplica(vira(lado, 1920.0), r.cx(), r.cy());
            assert_eq!((x, y), para_tela(lado, 1920.0, r).center_point());
            assert_eq!(aplica(desvira(lado, 1920.0), x, y), r.center_point());
        }
        // Encostada embaixo na cena, encostada no lado na tela, e de cima para baixo nos dois.
        assert_eq!(para_tela(Lado::Esquerda, 1920.0, rect(10.0, 1850.0, 50.0, 70.0)), rect(0.0, 10.0, 70.0, 50.0));
        assert_eq!(para_tela(Lado::Direita, 1920.0, rect(10.0, 1850.0, 50.0, 70.0)), rect(1850.0, 10.0, 70.0, 50.0));
    }
}
