//! Os ícones de programas em segundo plano.
use doca_tipos::{Botao, IconeBandeja};

/// Enquanto existir, `aviso` é chamado (de outra thread) com a lista nova, só quando ela muda.
pub struct Bandeja {}
impl Bandeja {
    pub fn nova(_aviso: impl Fn(Vec<IconeBandeja>) + Send + 'static) -> Result<Bandeja, String> {
        Err("ainda não".into())
    }
    /// Repassa o clique ao programa; `x` e `y` em pixels físicos da tela.
    pub fn clicar(&self, _id: &str, _b: Botao, _x: i32, _y: i32) {}
}
