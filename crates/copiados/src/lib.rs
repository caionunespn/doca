//! O histórico do que foi copiado, só na memória, e a janela para colar de novo.
use smooth_compose::Gfx;
use std::rc::Rc;
use windows::core::Result;

pub struct Copiados {}

impl Copiados {
    /// Na thread da interface. Só guarda enquanto `guardar(true)`; começa desligado.
    pub fn novo(_gfx: &Rc<Gfx>) -> Result<Copiados> {
        Ok(Copiados {})
    }
    /// Desligar apaga tudo.
    pub fn guardar(&self, _sim: bool) {}
    /// Abre no centro, embaixo, com o fundo neste ponto da tela em pixels físicos.
    pub fn abrir(&self, _fundo: i32) {}
    pub fn fechar(&self) {}
    pub fn aberto(&self) -> bool {
        false
    }
    pub fn refazer(&self) {}
}
