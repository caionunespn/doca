//! A tela cheia de aplicativos, com busca.
use doca_tipos::{AcaoLaunchpad, ItemLaunchpad};
use smooth_compose::Gfx;
use std::rc::Rc;
use windows::core::Result;

pub struct Launchpad {}

impl Launchpad {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar o launchpad de volta na hora.
    pub fn novo(_gfx: &Rc<Gfx>, _acao: Rc<dyn Fn(AcaoLaunchpad)>) -> Result<Launchpad> {
        Ok(Launchpad {})
    }
    /// Pode chegar com ele aberto, por exemplo quando os ícones terminam de carregar.
    pub fn itens(&self, _itens: &[ItemLaunchpad]) {}
    pub fn abrir(&self) {}
    pub fn fechar(&self) {}
    pub fn aberto(&self) -> bool {
        false
    }
    pub fn refazer(&self) {}
}
