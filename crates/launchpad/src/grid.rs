//! Onde cada coisa fica, em pixels lógicos. Sem nada de Windows.
use doca_types::HitKind;
use smooth_shapes::{rect, Rect};

pub const ICON: f32 = 72.0;
/// O que realça e aceita clique em volta de um ícone com nome.
const BOX_RECT: (f32, f32) = (146.0, 126.0);
const TOP_Y: f32 = 112.0;
const FOOT: f32 = 64.0;
/// O alto do cartão de uma pasta, com o nome.
const TITLE: f32 = 72.0;
const POINT: f32 = 20.0;
/// Com achados na tela, os apps cedem o resto dela.
const ROWS_WITH_HITS: usize = 2;
const CARD_VIEW: (f32, f32) = (300.0, 58.0);
const CALC: f32 = 96.0;
const SPACING: f32 = 10.0;

/// Quanto aumentar tudo para a grade ocupar qualquer monitor como ocupa um de 1536x864.
pub fn zoom(w: f32, h: f32) -> f32 {
    (w / 1536.0).min(h / 864.0).clamp(0.75, 1.6)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub w: f32,
    pub h: f32,
    pub column_count: usize,
    /// As que valem agora.
    pub rows: usize,
    all_of: usize,
    cell_size: (f32, f32),
    origin: (f32, f32),
    /// O que há acima de tudo, de uma dock no alto da tela.
    high: f32,
    /// Altura dos pontinhos quando a grade está inteira.
    dots: f32,
}

impl Grid {
    pub fn new_one(w: f32, h: f32) -> Grid {
        let (useful_w, useful_h) = (w * 0.84, h - TOP_Y - FOOT);
        let column_count = ((useful_w / BOX_RECT.0) as usize).clamp(1, 7);
        let rows = ((useful_h / BOX_RECT.1) as usize).clamp(1, 5);
        let cell_size = ((useful_w / column_count as f32).min(190.0), (useful_h / rows as f32).min(160.0));
        let origin = ((w - cell_size.0 * column_count as f32) / 2.0, TOP_Y + (useful_h - cell_size.1 * rows as f32) / 2.0);
        Grid { w, h, column_count, rows, all_of: rows, cell_size, origin, high: 0.0, dots: h - 48.0 }
    }
    /// A mesma tela com `high` tomado em cima.
    pub fn below_of(high: f32, w: f32, h: f32) -> Grid {
        let g = Grid::new_one(w, h - high);
        Grid { h, high, origin: (g.origin.0, g.origin.1 + high), dots: g.dots + high, ..g }
    }
    /// O cartão de uma pasta com tantos apps, no centro da tela, e a grade de dentro, contada a partir do canto dele.
    pub fn folder(&self, apps: usize) -> (Rect, Grid) {
        let cell_size = (154.0, 132.0);
        let column_count = apps.clamp(2, 5).min(self.column_count);
        let fit_in = (((self.h - 80.0 - TITLE - 48.0) / cell_size.1) as usize).clamp(1, 3);
        let rows = apps.div_ceil(column_count).clamp(1, fit_in);
        let foot = if apps > column_count * rows { 48.0 } else { 22.0 };
        let (w, h) = (cell_size.0 * column_count as f32 + 44.0, TITLE + cell_size.1 * rows as f32 + foot);
        (rect(0.0, 0.0, self.w, self.h).center(w, h), Grid { w, h, column_count, rows, all_of: rows, cell_size, origin: (22.0, TITLE), high: 0.0, dots: h - 38.0 })
    }
    /// Onde fica o nome num cartão desta largura, a partir do canto dele.
    pub fn title(width: f32) -> Rect {
        let w = (width - 44.0).min(340.0);
        rect((width - w) / 2.0, 20.0, w, 40.0)
    }
    /// A mesma grade, com ou sem lugar para os achados. Os ícones das primeiras linhas não saem de onde estão.
    pub fn with_hits(self, sim: bool) -> Grid {
        Grid { rows: if sim { self.all_of.min(ROWS_WITH_HITS) } else { self.all_of }, ..self }
    }
    pub fn per_page(&self) -> usize {
        self.column_count * self.rows
    }
    pub fn pages(&self, items: usize) -> usize {
        items.div_ceil(self.per_page()).max(1)
    }
    /// A caixa de um lugar da página.
    pub fn box_rect(&self, placement: usize) -> Rect {
        let (c, l) = ((placement % self.column_count) as f32, (placement / self.column_count) as f32);
        rect(self.origin.0 + c * self.cell_size.0, self.origin.1 + l * self.cell_size.1, self.cell_size.0, self.cell_size.1).center(BOX_RECT.0, BOX_RECT.1)
    }
    pub fn place_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.per_page()).find(|&i| self.box_rect(i).contains(x, y))
    }
    pub fn query(&self) -> Rect {
        rect((self.w - 300.0) / 2.0, self.high + 44.0, 300.0, 38.0)
    }
    /// A área do pontinho de uma página.
    pub fn point(&self, i: usize, pages: usize) -> Rect {
        // Com menos linhas, os pontinhos ficam logo abaixo delas, antes dos achados.
        let y = if self.rows < self.all_of { self.origin.1 + self.rows as f32 * self.cell_size.1 } else { self.dots };
        rect((self.w - pages as f32 * POINT) / 2.0 + i as f32 * POINT, y, POINT, POINT)
    }
    pub fn point_at_px(&self, x: f32, y: f32, pages: usize) -> Option<usize> {
        (0..pages).filter(|_| pages > 1).find(|&i| self.point(i, pages).contains(x, y))
    }
}

impl Grid {
    /// Um cartão para cada achado, embaixo de `apps` aplicativos: a conta na largura toda, o resto em colunas.
    /// Para no primeiro que não cabe na tela.
    pub fn cards(&self, kinds: impl IntoIterator<Item = HitKind>, apps: usize) -> Vec<Rect> {
        let x0 = self.box_rect(0).x;
        let width = self.box_rect(self.column_count - 1).right() - x0;
        let mut y = match apps {
            0 => self.box_rect(0).y,
            _ if self.pages(apps) > 1 => self.point(0, 2).bottom() + 6.0,
            _ => self.box_rect(apps - 1).bottom() + 16.0,
        };
        let column_count = (((width + SPACING) / (CARD_VIEW.0 + SPACING)) as usize).clamp(1, 3);
        let w = (width - SPACING * (column_count - 1) as f32) / column_count as f32;
        let mut column = 0;
        let mut v = vec![];
        for t in kinds {
            let r = if matches!(t, HitKind::Calc | HitKind::Timer) {
                let r = rect(x0, y, width, CALC);
                y += CALC + SPACING;
                r
            } else {
                let r = rect(x0 + column as f32 * (w + SPACING), y, w, CARD_VIEW.1);
                column = (column + 1) % column_count;
                if column == 0 {
                    y += CARD_VIEW.1 + SPACING;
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
mod tests {
    use super::*;

    #[test]
    fn seven_by_five_inside_the_screen() {
        let g = Grid::new_one(1536.0, 864.0);
        assert_eq!((g.column_count, g.rows), (7, 5));
        for i in 0..35 {
            let a = g.box_rect(i);
            assert!(a.x >= 0.0 && a.right() <= g.w && a.y >= g.query().bottom() && a.bottom() <= g.point(0, 3).y, "{i}: {a:?}");
            assert_eq!(g.place_at(a.cx(), a.cy()), Some(i));
        }
        let (a, b) = (g.box_rect(0), g.box_rect(6));
        assert!((a.x - (g.w - b.right())).abs() < 0.01);
        assert_eq!(g.place_at((a.right() + g.box_rect(1).x) / 2.0, a.cy()), None);
    }

    #[test]
    fn a_dock_at_the_top_covers_nothing() {
        let g = Grid::below_of(90.0, 1536.0, 864.0);
        assert!(g.query().y >= 90.0 && g.box_rect(0).y >= g.query().bottom());
        assert!(g.box_rect(g.per_page() - 1).bottom() <= g.point(0, 3).y && g.point(0, 3).bottom() <= g.h);
    }

    #[test]
    fn hits_fit_under_two_rows() {
        use HitKind::*;
        let fullscreen = Grid::new_one(1536.0, 864.0);
        let g = fullscreen.with_hits(true);
        assert_eq!((g.rows, g.with_hits(false)), (2, fullscreen));
        assert!((0..14).all(|i| g.box_rect(i) == fullscreen.box_rect(i)));
        let everything = [Calc, SettingPage, SettingPage, SettingPage, SettingPage, File, File, File, File, File, File];
        for apps in [0, 1, 7, 8, 14, 15, 100] {
            let v = g.cards(everything, apps);
            assert_eq!(v.len(), 11, "{apps}");
            let above = if g.pages(apps) > 1 { g.point(0, 2).bottom() } else { apps.checked_sub(1).map_or(g.query().bottom(), |a| g.box_rect(a).bottom()) };
            assert!(v.iter().all(|r| r.y > above && r.bottom() < g.h && r.x >= g.box_rect(0).x - 0.01 && r.right() <= g.box_rect(6).right() + 0.01));
            for (i, a) in v.iter().enumerate() {
                assert!(v[..i].iter().all(|b| a.x >= b.right() || a.y >= b.bottom()), "{i}");
            }
        }
        assert!(Grid::new_one(400.0, 300.0).with_hits(true).cards(everything, 9).len() < 11);
    }

    #[test]
    fn the_folder_card_contains_its_grid() {
        for screen in [Grid::new_one(1536.0, 864.0), Grid::new_one(1152.0, 2048.0), Grid::new_one(500.0, 400.0)] {
            for apps in [1, 2, 3, 5, 6, 15, 16, 80] {
                let (r, g) = screen.folder(apps);
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.w && r.bottom() <= screen.h, "{apps}: {r:?}");
                let low = if g.pages(apps) > 1 { g.point(0, 2).y } else { r.h };
                for i in 0..g.per_page() {
                    let a = g.box_rect(i);
                    assert!(a.x >= 0.0 && a.right() <= r.w && a.y >= Grid::title(r.w).bottom() && a.bottom() <= low, "{apps} {i}: {a:?}");
                }
                assert!(low < r.h || g.pages(apps) == 1);
            }
        }
        assert_eq!((folder_screen(2), folder_screen(5), folder_screen(15), folder_screen(16)), ((2, 1, 1), (5, 1, 1), (5, 3, 1), (5, 3, 2)));
    }
    fn folder_screen(apps: usize) -> (usize, usize, usize) {
        let g = Grid::new_one(1536.0, 864.0).folder(apps).1;
        (g.column_count, g.rows, g.pages(apps))
    }

    #[test]
    fn other_monitors() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (3440.0, 1440.0)] {
            let k = zoom(w, h);
            let g = Grid::new_one(w / k, h / k);
            assert_eq!((g.column_count, g.rows), (7, 5), "{w}x{h}");
        }
        let upright = Grid::new_one(864.0 / zoom(864.0, 1536.0), 1536.0 / zoom(864.0, 1536.0));
        assert!(upright.column_count < 7 && upright.box_rect(0).x >= 0.0);
        assert_eq!(Grid::new_one(200.0, 100.0).per_page(), 1);
    }

    #[test]
    fn pages_and_dots() {
        let g = Grid::new_one(1536.0, 864.0);
        assert_eq!([0, 1, 35, 36, 120].map(|n| g.pages(n)), [1, 1, 1, 2, 4]);
        let p = g.point(2, 4);
        assert_eq!(g.point_at_px(p.cx(), p.cy(), 4), Some(2));
        assert_eq!(g.point_at_px(g.w / 2.0, p.cy(), 1), None);
    }
}
