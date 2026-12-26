//! Onde cada coisa fica, em pixels lógicos. Sem nada de Windows.
use doca_tipos::TipoAchado;
use smooth_shapes::{rect, Rect};

pub const ICONE: f32 = 72.0;
/// O que realça e aceita clique em volta de um ícone com nome.
const CAIXA: (f32, f32) = (146.0, 126.0);
const TOPO: f32 = 112.0;
const PE: f32 = 64.0;
/// O alto do cartão de uma pasta, com o nome.
const TITULO: f32 = 72.0;
const PONTO: f32 = 20.0;
/// Com achados na tela, os apps cedem o resto dela.
const LINHAS_COM_ACHADOS: usize = 2;
const CARTAO: (f32, f32) = (300.0, 58.0);
const CONTA: f32 = 96.0;
const VAO: f32 = 10.0;

/// Quanto aumentar tudo para a grade ocupar qualquer monitor como ocupa um de 1536x864.
pub fn zoom(w: f32, h: f32) -> f32 {
    (w / 1536.0).min(h / 864.0).clamp(0.75, 1.6)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub w: f32,
    pub h: f32,
    pub colunas: usize,
    /// As que valem agora.
    pub linhas: usize,
    todas: usize,
    celula: (f32, f32),
    origem: (f32, f32),
    /// O que há acima de tudo, de uma dock no alto da tela.
    alto: f32,
    /// Altura dos pontinhos quando a grade está inteira.
    pontos: f32,
}

impl Grade {
    pub fn nova(w: f32, h: f32) -> Grade {
        let (util_w, util_h) = (w * 0.84, h - TOPO - PE);
        let colunas = ((util_w / CAIXA.0) as usize).clamp(1, 7);
        let linhas = ((util_h / CAIXA.1) as usize).clamp(1, 5);
        let celula = ((util_w / colunas as f32).min(190.0), (util_h / linhas as f32).min(160.0));
        let origem = ((w - celula.0 * colunas as f32) / 2.0, TOPO + (util_h - celula.1 * linhas as f32) / 2.0);
        Grade { w, h, colunas, linhas, todas: linhas, celula, origem, alto: 0.0, pontos: h - 48.0 }
    }
    /// A mesma tela com `alto` tomado em cima.
    pub fn abaixo_de(alto: f32, w: f32, h: f32) -> Grade {
        let g = Grade::nova(w, h - alto);
        Grade { h, alto, origem: (g.origem.0, g.origem.1 + alto), pontos: g.pontos + alto, ..g }
    }
    /// O cartão de uma pasta com tantos apps, no centro da tela, e a grade de dentro, contada a partir do canto dele.
    pub fn pasta(&self, apps: usize) -> (Rect, Grade) {
        let celula = (154.0, 132.0);
        let colunas = apps.clamp(2, 5).min(self.colunas);
        let cabem = (((self.h - 80.0 - TITULO - 48.0) / celula.1) as usize).clamp(1, 3);
        let linhas = apps.div_ceil(colunas).clamp(1, cabem);
        let pe = if apps > colunas * linhas { 48.0 } else { 22.0 };
        let (w, h) = (celula.0 * colunas as f32 + 44.0, TITULO + celula.1 * linhas as f32 + pe);
        (rect(0.0, 0.0, self.w, self.h).center(w, h), Grade { w, h, colunas, linhas, todas: linhas, celula, origem: (22.0, TITULO), alto: 0.0, pontos: h - 38.0 })
    }
    /// Onde fica o nome num cartão desta largura, a partir do canto dele.
    pub fn titulo(largura: f32) -> Rect {
        let w = (largura - 44.0).min(340.0);
        rect((largura - w) / 2.0, 20.0, w, 40.0)
    }
    /// A mesma grade, com ou sem lugar para os achados. Os ícones das primeiras linhas não saem de onde estão.
    pub fn com_achados(self, sim: bool) -> Grade {
        Grade { linhas: if sim { self.todas.min(LINHAS_COM_ACHADOS) } else { self.todas }, ..self }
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
        rect((self.w - 300.0) / 2.0, self.alto + 44.0, 300.0, 38.0)
    }
    /// A área do pontinho de uma página.
    pub fn ponto(&self, i: usize, paginas: usize) -> Rect {
        // Com menos linhas, os pontinhos ficam logo abaixo delas, antes dos achados.
        let y = if self.linhas < self.todas { self.origem.1 + self.linhas as f32 * self.celula.1 } else { self.pontos };
        rect((self.w - paginas as f32 * PONTO) / 2.0 + i as f32 * PONTO, y, PONTO, PONTO)
    }
    pub fn ponto_em(&self, x: f32, y: f32, paginas: usize) -> Option<usize> {
        (0..paginas).filter(|_| paginas > 1).find(|&i| self.ponto(i, paginas).contains(x, y))
    }
}

impl Grade {
    /// Um cartão para cada achado, embaixo de `apps` aplicativos: a conta na largura toda, o resto em colunas.
    /// Para no primeiro que não cabe na tela.
    pub fn cartoes(&self, tipos: impl IntoIterator<Item = TipoAchado>, apps: usize) -> Vec<Rect> {
        let x0 = self.caixa(0).x;
        let largura = self.caixa(self.colunas - 1).right() - x0;
        let mut y = match apps {
            0 => self.caixa(0).y,
            _ if self.paginas(apps) > 1 => self.ponto(0, 2).bottom() + 6.0,
            _ => self.caixa(apps - 1).bottom() + 16.0,
        };
        let colunas = (((largura + VAO) / (CARTAO.0 + VAO)) as usize).clamp(1, 3);
        let w = (largura - VAO * (colunas - 1) as f32) / colunas as f32;
        let mut coluna = 0;
        let mut v = vec![];
        for t in tipos {
            let r = if matches!(t, TipoAchado::Conta | TipoAchado::Timer) {
                let r = rect(x0, y, largura, CONTA);
                y += CONTA + VAO;
                r
            } else {
                let r = rect(x0 + coluna as f32 * (w + VAO), y, w, CARTAO.1);
                coluna = (coluna + 1) % colunas;
                if coluna == 0 {
                    y += CARTAO.1 + VAO;
                }
                r
            };
            if r.bottom() > self.h - 24.0 {
                break;
            }
            v.push(r);
        }
        v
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
    fn dock_no_alto_nao_cobre_nada() {
        let g = Grade::abaixo_de(90.0, 1536.0, 864.0);
        assert!(g.busca().y >= 90.0 && g.caixa(0).y >= g.busca().bottom());
        assert!(g.caixa(g.por_pagina() - 1).bottom() <= g.ponto(0, 3).y && g.ponto(0, 3).bottom() <= g.h);
    }

    #[test]
    fn achados_cabem_embaixo_de_duas_linhas() {
        use TipoAchado::*;
        let cheia = Grade::nova(1536.0, 864.0);
        let g = cheia.com_achados(true);
        assert_eq!((g.linhas, g.com_achados(false)), (2, cheia));
        assert!((0..14).all(|i| g.caixa(i) == cheia.caixa(i)));
        let todos = [Conta, Configuracao, Configuracao, Configuracao, Configuracao, Arquivo, Arquivo, Arquivo, Arquivo, Arquivo, Arquivo];
        for apps in [0, 1, 7, 8, 14, 15, 100] {
            let v = g.cartoes(todos, apps);
            assert_eq!(v.len(), 11, "{apps}");
            let acima = if g.paginas(apps) > 1 { g.ponto(0, 2).bottom() } else { apps.checked_sub(1).map_or(g.busca().bottom(), |a| g.caixa(a).bottom()) };
            assert!(v.iter().all(|r| r.y > acima && r.bottom() < g.h && r.x >= g.caixa(0).x - 0.01 && r.right() <= g.caixa(6).right() + 0.01));
            for (i, a) in v.iter().enumerate() {
                assert!(v[..i].iter().all(|b| a.x >= b.right() || a.y >= b.bottom()), "{i}");
            }
        }
        assert!(Grade::nova(400.0, 300.0).com_achados(true).cartoes(todos, 9).len() < 11);
    }

    #[test]
    fn o_cartao_da_pasta_contem_a_grade_dele() {
        for tela in [Grade::nova(1536.0, 864.0), Grade::nova(1152.0, 2048.0), Grade::nova(500.0, 400.0)] {
            for apps in [1, 2, 3, 5, 6, 15, 16, 80] {
                let (r, g) = tela.pasta(apps);
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= tela.w && r.bottom() <= tela.h, "{apps}: {r:?}");
                let baixo = if g.paginas(apps) > 1 { g.ponto(0, 2).y } else { r.h };
                for i in 0..g.por_pagina() {
                    let a = g.caixa(i);
                    assert!(a.x >= 0.0 && a.right() <= r.w && a.y >= Grade::titulo(r.w).bottom() && a.bottom() <= baixo, "{apps} {i}: {a:?}");
                }
                assert!(baixo < r.h || g.paginas(apps) == 1);
            }
        }
        assert_eq!((tela_pasta(2), tela_pasta(5), tela_pasta(15), tela_pasta(16)), ((2, 1, 1), (5, 1, 1), (5, 3, 1), (5, 3, 2)));
    }
    fn tela_pasta(apps: usize) -> (usize, usize, usize) {
        let g = Grade::nova(1536.0, 864.0).pasta(apps).1;
        (g.colunas, g.linhas, g.paginas(apps))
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
