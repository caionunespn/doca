//! Onde cada coisa fica, em pixels lógicos. Sem nada de Windows.
use smooth_shapes::{rect, Rect};

pub const ICONE: f32 = 72.0;
/// O que realça e aceita clique em volta de um ícone com nome.
const CAIXA: (f32, f32) = (146.0, 126.0);
const TOPO: f32 = 112.0;
const PE: f32 = 64.0;
const PONTO: f32 = 20.0;

/// Quanto aumentar tudo para a grade ocupar qualquer monitor como ocupa um de 1536x864.
pub fn zoom(w: f32, h: f32) -> f32 {
    (w / 1536.0).min(h / 864.0).clamp(0.75, 1.6)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub w: f32,
    pub h: f32,
    pub colunas: usize,
    pub linhas: usize,
    celula: (f32, f32),
    origem: (f32, f32),
}

impl Grade {
    pub fn nova(w: f32, h: f32) -> Grade {
        let (util_w, util_h) = (w * 0.84, h - TOPO - PE);
        let colunas = ((util_w / CAIXA.0) as usize).clamp(1, 7);
        let linhas = ((util_h / CAIXA.1) as usize).clamp(1, 5);
        let celula = ((util_w / colunas as f32).min(190.0), (util_h / linhas as f32).min(160.0));
        let origem = ((w - celula.0 * colunas as f32) / 2.0, TOPO + (util_h - celula.1 * linhas as f32) / 2.0);
        Grade { w, h, colunas, linhas, celula, origem }
    }
    pub fn por_pagina(&self) -> usize {
        self.colunas * self.linhas
    }
    pub fn paginas(&self, itens: usize) -> usize {
        itens.div_ceil(self.por_pagina()).max(1)
    }
    /// A caixa de um lugar da página.
    pub fn caixa(&self, lugar: usize) -> Rect {
        let (c, l) = ((lugar % self.colunas) as f32, (lugar / self.colunas) as f32);
        rect(self.origem.0 + c * self.celula.0, self.origem.1 + l * self.celula.1, self.celula.0, self.celula.1).center(CAIXA.0, CAIXA.1)
    }
    pub fn lugar_em(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.por_pagina()).find(|&i| self.caixa(i).contains(x, y))
    }
    pub fn busca(&self) -> Rect {
        rect((self.w - 300.0) / 2.0, 44.0, 300.0, 38.0)
    }
    /// A área do pontinho de uma página.
    pub fn ponto(&self, i: usize, paginas: usize) -> Rect {
        rect((self.w - paginas as f32 * PONTO) / 2.0 + i as f32 * PONTO, self.h - 48.0, PONTO, PONTO)
    }
    pub fn ponto_em(&self, x: f32, y: f32, paginas: usize) -> Option<usize> {
        (0..paginas).filter(|_| paginas > 1).find(|&i| self.ponto(i, paginas).contains(x, y))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sete_por_cinco_dentro_da_tela() {
        let g = Grade::nova(1536.0, 864.0);
        assert_eq!((g.colunas, g.linhas), (7, 5));
        for i in 0..35 {
            let a = g.caixa(i);
            assert!(a.x >= 0.0 && a.right() <= g.w && a.y >= g.busca().bottom() && a.bottom() <= g.ponto(0, 3).y, "{i}: {a:?}");
            assert_eq!(g.lugar_em(a.cx(), a.cy()), Some(i));
        }
        let (a, b) = (g.caixa(0), g.caixa(6));
        assert!((a.x - (g.w - b.right())).abs() < 0.01);
        assert_eq!(g.lugar_em((a.right() + g.caixa(1).x) / 2.0, a.cy()), None);
    }

    #[test]
    fn outros_monitores() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (3440.0, 1440.0)] {
            let k = zoom(w, h);
            let g = Grade::nova(w / k, h / k);
            assert_eq!((g.colunas, g.linhas), (7, 5), "{w}x{h}");
        }
        let em_pe = Grade::nova(864.0 / zoom(864.0, 1536.0), 1536.0 / zoom(864.0, 1536.0));
        assert!(em_pe.colunas < 7 && em_pe.caixa(0).x >= 0.0);
        assert_eq!(Grade::nova(200.0, 100.0).por_pagina(), 1);
    }

    #[test]
    fn paginas_e_pontos() {
        let g = Grade::nova(1536.0, 864.0);
        assert_eq!([0, 1, 35, 36, 120].map(|n| g.paginas(n)), [1, 1, 1, 2, 4]);
        let p = g.ponto(2, 4);
        assert_eq!(g.ponto_em(p.cx(), p.cy(), 4), Some(2));
        assert_eq!(g.ponto_em(g.w / 2.0, p.cy(), 1), None);
    }
}
