//! O painel de vidro acima da ilha da direita: controles, segundo plano e avisos.
use doca_tipos::{AcaoPainel, Aviso, Controles, IconeBandeja};
use smooth_compose::Gfx;
use std::rc::Rc;
use windows::core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aba {
    /// Música, volumes, brilho e os ícones de segundo plano.
    Controles,
    /// Calendário do mês e notificações.
    Avisos,
}

pub struct Painel {}

impl Painel {
    /// Na thread da interface. As ações saem por `acao`, que não pode chamar o painel de volta na hora.
    pub fn novo(_gfx: &Rc<Gfx>, _acao: Rc<dyn Fn(AcaoPainel)>) -> Result<Painel> {
        Ok(Painel {})
    }
    /// Os dados podem chegar com ele aberto ou fechado.
    pub fn controles(&self, _c: &Controles) {}
    pub fn bandeja(&self, _icones: &[IconeBandeja]) {}
    /// `None`: o Windows não deixou ler as notificações.
    pub fn avisos(&self, _avisos: Option<&[Aviso]>) {}
    /// Encosta a direita e o fundo do painel neste ponto da tela, em pixels físicos.
    pub fn abrir(&self, _aba: Aba, _direita: i32, _fundo: i32) {}
    pub fn fechar(&self) {}
    pub fn aberto(&self) -> Option<Aba> {
        None
    }
    pub fn refazer(&self) {}
}
