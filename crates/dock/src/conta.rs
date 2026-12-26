//! A matemática da ilha: onde cada ícone fica, quanto cresce e quem está sob o ponteiro.
//!
//! `espalha` leva uma posição em repouso à posição na tela. A derivada dela é o crescimento, então as
//! bordas vizinhas continuam coladas, nada se sobrepõe, e o ponto sob o ponteiro não sai do lugar: o
//! ícone acertado é o mesmo com ou sem crescimento.
use smooth_shapes::Rect;
use doca_tipos::{Juncao, TAMANHOS};
use std::f32::consts::PI;

/// Quanto o ícone sob o ponteiro ganha, se a pessoa não escolheu.
#[cfg(test)]
pub const CRESCE: f32 = 0.6;
/// Até onde o ponteiro alcança, em células.
pub const ALCANCE: f32 = 2.6;

/// Conta de referência da fórmula que o compositor roda; os testes valem para as duas.
#[cfg(test)]
pub fn espalha(u: f32, x: f32, forca: f32, alcance: f32) -> f32 {
    let t = (u - x).clamp(-alcance, alcance);
    u + forca * 0.5 * (t + alcance / PI * (PI * t / alcance).sin())
}

/// `espalha` na língua do compositor, com `l` sendo a lente (x, k, r).
pub fn formula(u: &str) -> String {
    let t = format!("Clamp({u} - l.x, -l.r, l.r)");
    format!("({u} + l.k * 0.5 * ({t} + l.r / {PI} * Sin({PI} * {t} / l.r)))")
}

/// Os centros em repouso e as bordas da ilha, em pixels inteiros à esquerda. `pega` é o que há antes do
/// primeiro ícone, além do recuo; o mesmo sobra depois do último, para os ícones ficarem no meio do vidro.
pub fn lugares(larguras: &[f32], meio: f32, recuo: f32, pega: f32) -> (Vec<f32>, f32, f32) {
    let total = larguras.iter().sum::<f32>() + 2.0 * (recuo + pega);
    let a = (meio - total / 2.0).round();
    let mut x = a + recuo + pega;
    let centros = larguras
        .iter()
        .map(|w| {
            x += w;
            x - w / 2.0
        })
        .collect();
    (centros, a, a + total)
}

/// A célula cheia, ou a maior que faz `n` ícones caberem em `livre`.
pub fn celula(n: usize, livre: f32, cheia: f32) -> f32 {
    cheia.min((livre / n.max(1) as f32).floor()).max(8.0)
}

/// A largura de cada miniatura e a altura de todas: cada uma na proporção da sua janela, e todas menores
/// por igual se a soma passa de `livre`.
pub fn miniaturas(tamanhos: &[Option<(f32, f32)>], livre: f32, maior: (f32, f32), menor: f32) -> (Vec<f32>, f32) {
    let larguras: Vec<f32> = tamanhos.iter().map(|t| t.map_or(menor, |(w, h)| (maior.1 * w / h.max(1.0)).clamp(menor, maior.0))).collect();
    let k = (livre / larguras.iter().sum::<f32>().max(1.0)).clamp(0.02, 1.0);
    (larguras.iter().map(|w| (w * k).floor()).collect(), (maior.1 * k).floor())
}

pub fn acerto(x: f32, lugares: impl Iterator<Item = (f32, f32)>) -> Option<usize> {
    lugares.enumerate().find(|(_, (c, w))| *w > 0.0 && x >= c - w / 2.0 && x < c + w / 2.0).map(|(i, _)| i)
}

/// Em que posição entre `n` fixados cai um ícone solto em `x`.
pub fn destino(x: f32, inicio: f32, celula: f32, n: usize) -> usize {
    (((x - inicio) / celula).floor().max(0.0) as usize).min(n.saturating_sub(1))
}

/// O tamanho novo da dock, em por cento, para quem puxa a ponta (que leva a outra junto) ou o separador.
pub fn puxado(de: u8, andou: f32, medida: f32) -> u8 {
    let t = f32::from(de) * (1.0 + andou / medida.max(1.0));
    let (menor, maior) = (f32::from(*TAMANHOS.start()), f32::from(*TAMANHOS.end()));
    t.round().clamp(menor, maior) as u8
}

/// Onde fica a coluna `i`, de -2 a 2: o meio é `normal`, e as pontas, os limites.
pub fn coluna(i: i8, menor: f32, normal: f32, maior: f32) -> f32 {
    let ponta = if i < 0 { menor } else { maior };
    normal + (ponta - normal) * f32::from(i.unsigned_abs().min(2)) / 2.0
}

/// De que lado dos ícones o relógio gruda, se está a menos de `perto` deles. Enquanto só encosta, vale onde ele
/// está; já por cima, vale por onde ele entrou (`antes`).
pub fn lado(icones: Rect, relogio: Rect, perto: f32, antes: Option<Juncao>) -> Option<Juncao> {
    let vao_x = (icones.x - relogio.right()).max(relogio.x - icones.right());
    let vao_y = (icones.y - relogio.bottom()).max(relogio.y - icones.bottom());
    if vao_x.max(vao_y) >= perto {
        return None;
    }
    if antes.is_some() && vao_x.max(vao_y) < 0.0 {
        return antes;
    }
    let x = (relogio.cx() - icones.cx()) / (relogio.w + icones.w);
    let y = (relogio.cy() - icones.cy()) / (relogio.h + icones.h);
    Some(match x.abs() > y.abs() {
        true if x < 0.0 => Juncao::Esquerda,
        true => Juncao::Direita,
        false if y < 0.0 => Juncao::Acima,
        false => Juncao::Abaixo,
    })
}

/// Na linha dos ícones, a barra do relógio só cabe nas pontas.
pub fn coluna_do_relogio(i: i8, juntas: bool) -> i8 {
    match i {
        _ if !juntas => i,
        ..0 => -2,
        _ => 2,
    }
}

/// A altura da linha `i`, de 0 a 4.
pub fn linha(i: u8, maior: i32) -> i32 {
    maior * i32::from(i.min(4)) / 4
}

/// Os pontos mais perto de onde a dock foi solta. No empate vale o lugar normal.
pub fn mais_perto(x: f32, sobe: i32, (menor, normal, maior): (f32, f32, f32), alto: i32) -> (i8, u8) {
    let c = [0, -1, 1, -2, 2].into_iter().min_by(|a, b| (coluna(*a, menor, normal, maior) - x).abs().total_cmp(&(coluna(*b, menor, normal, maior) - x).abs()));
    (c.unwrap_or(0), (0..=4).min_by_key(|i| (linha(*i, alto) - sobe).abs()).unwrap_or(0))
}

pub fn mover<T>(v: &mut Vec<T>, de: usize, para: usize) {
    let e = v.remove(de);
    v.insert(para, e);
}

#[cfg(test)]
mod testes {
    use super::*;
    use smooth_shapes::rect;

    const R: f32 = 180.0;

    #[test]
    fn gruda_do_lado_por_onde_chegou() {
        let i = rect(600.0, 900.0, 700.0, 80.0);
        let em = |x: f32, y: f32, antes| lado(i, rect(x - 190.0, y - 24.0, 380.0, 48.0), 16.0, antes);
        assert_eq!(em(950.0, 700.0, None), None);
        assert_eq!(em(1600.0, 940.0, None), None, "na mesma linha, mas longe");
        assert_eq!(em(700.0, 870.0, None), Some(Juncao::Acima));
        assert_eq!(em(1200.0, 1010.0, None), Some(Juncao::Abaixo));
        assert_eq!(em(1495.0, 930.0, None), Some(Juncao::Direita));
        assert_eq!(em(405.0, 950.0, None), Some(Juncao::Esquerda));
        assert_eq!(em(950.0, 940.0, Some(Juncao::Direita)), Some(Juncao::Direita));
        assert_eq!(em(950.0, 700.0, Some(Juncao::Direita)), None);
    }

    #[test]
    fn relogio_na_linha_dos_icones_vai_para_a_ponta() {
        assert_eq!([-2, -1, 0, 1, 2].map(|i| coluna_do_relogio(i, true)), [-2, -2, 2, 2, 2]);
        assert_eq!([-2, -1, 0, 1, 2].map(|i| coluna_do_relogio(i, false)), [-2, -1, 0, 1, 2]);
    }

    #[test]
    fn puxar_muda_dentro_do_limite() {
        assert_eq!(puxado(100, 0.0, 500.0), 100);
        assert_eq!(puxado(100, 55.0, 500.0), 111);
        assert_eq!(puxado(100, -9000.0, 500.0), 70);
        assert_eq!(puxado(100, 9000.0, 0.0), 130);
    }

    #[test]
    fn cai_no_ponto_mais_perto() {
        let l = (400.0, 960.0, 1200.0);
        assert_eq!([-2, -1, 0, 1, 2].map(|i| coluna(i, l.0, l.1, l.2)), [400.0, 680.0, 960.0, 1080.0, 1200.0]);
        assert_eq!([0, 1, 2, 3, 4].map(|i| linha(i, 800)), [0, 200, 400, 600, 800]);
        assert_eq!(mais_perto(970.0, 90, l, 800), (0, 0));
        assert_eq!(mais_perto(500.0, 110, l, 800), (-2, 1));
        assert_eq!(mais_perto(1100.0, 9000, l, 800), (1, 4));
        // Sem espaço para os lados, todas as colunas são o meio.
        assert_eq!(mais_perto(300.0, 0, (960.0, 960.0, 960.0), 0), (0, 0));
    }

    #[test]
    fn cresce_no_ponteiro_e_cai_suave() {
        let cresce = |d: f32| (espalha(d + 0.5, 0.0, CRESCE, R) - espalha(d - 0.5, 0.0, CRESCE, R)) - 1.0;
        assert!((cresce(0.0) - CRESCE).abs() < 1e-3);
        assert!((cresce(R / 2.0) - CRESCE / 2.0).abs() < 1e-3);
        assert!(cresce(R + 1.0).abs() < 1e-3);
        for d in 0..200 {
            assert!(cresce(d as f32) >= cresce(d as f32 + 1.0) - 1e-3, "{d}");
            assert!((cresce(d as f32) - cresce(-(d as f32))).abs() < 1e-3);
        }
    }

    #[test]
    fn ponto_sob_o_ponteiro_fica_parado_e_ninguem_se_sobrepoe() {
        let (c, a, b) = lugares(&[70.0, 70.0, 70.0, 22.0, 70.0], 960.0, 8.0, 10.0);
        assert_eq!((b - a, c[0] - a), (338.0, 53.0));
        for x in a as i32..b as i32 {
            let x = x as f32;
            assert_eq!(espalha(x, x, CRESCE, R), x);
            for w in c.windows(2) {
                assert!(espalha(w[1], x, CRESCE, R) - espalha(w[0], x, CRESCE, R) >= w[1] - w[0] - 1e-2);
            }
        }
        // O vidro alarga e continua em volta dos ícones.
        assert!(espalha(a, c[2], CRESCE, R) < a && espalha(b, c[2], CRESCE, R) > b);
    }

    #[test]
    fn acerta_as_celulas_e_ignora_quem_sai() {
        let l = [(35.0, 70.0), (70.0, 0.0), (105.0, 70.0)];
        let em = |x| acerto(x, l.iter().copied());
        assert_eq!((em(-1.0), em(0.0), em(69.9), em(70.0), em(139.9), em(140.0)), (None, Some(0), Some(0), Some(2), Some(2), None));
    }

    #[test]
    fn reordena_e_prende_nas_pontas() {
        assert_eq!([-50.0, 10.0, 75.0, 500.0].map(|x| destino(x, 0.0, 70.0, 3)), [0, 0, 1, 2]);
        let mut v = vec!['a', 'b', 'c', 'd'];
        mover(&mut v, 0, 2);
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        mover(&mut v, 3, 0);
        assert_eq!(v, ['d', 'b', 'c', 'a']);
    }

    #[test]
    fn miniaturas_na_proporcao_e_cabendo() {
        let faz = |n: usize, livre| miniaturas(&vec![Some((1920.0, 1080.0)); n], livre, (240.0, 130.0), 120.0);
        assert_eq!(faz(2, 1000.0), (vec![231.0; 2], 130.0));
        let (w, h) = faz(12, 1000.0);
        assert!(w.iter().sum::<f32>() <= 1000.0 && h < 130.0 && (w[0] / h - 16.0 / 9.0).abs() < 0.05);
        // Comprida, estreita e sem miniatura.
        assert_eq!(miniaturas(&[Some((3000.0, 500.0)), Some((100.0, 900.0)), None], 1000.0, (240.0, 130.0), 120.0).0, [240.0, 120.0, 120.0]);
    }

    #[test]
    fn encolhe_so_quando_nao_cabe() {
        assert_eq!(celula(10, 1000.0, 70.0), 70.0);
        assert_eq!(celula(20, 1000.0, 70.0), 50.0);
        assert_eq!(celula(0, 1000.0, 70.0), 70.0);
    }
}
