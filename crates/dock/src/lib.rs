//! A dock de vidro e a ilha de status, no monitor principal.
use doca_tipos::{AcaoDock, ItemDock, Janela, Status};
use smooth_compose::Gfx;
use std::rc::Rc;
use windows::core::Result;

pub struct Dock {}

impl Dock {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar a dock de volta na hora.
    pub fn nova(_gfx: &Rc<Gfx>, _acao: Rc<dyn Fn(AcaoDock)>) -> Result<Dock> {
        Ok(Dock {})
    }
    pub fn itens(&self, _itens: &[ItemDock]) {}
    /// Os títulos das janelas, para o menu de cada app.
    pub fn titulos(&self, _titulos: &[(Janela, String)]) {}
    pub fn status(&self, _s: &Status) {}
    /// Dá o pulinho no ícone enquanto o app abre.
    pub fn abrindo(&self, _id: &str) {}
    pub fn mostrar(&self, _visivel: bool) {}
    /// O monitor, a escala ou o tema mudaram: refaz medidas, vidro e pintura.
    pub fn refazer(&self) {}
    pub fn janela(&self) -> Janela {
        0
    }
    /// Pixels físicos que a dock ocupa embaixo, com a folga.
    pub fn altura(&self) -> i32 {
        0
    }
}
