//! As janelas abertas: lista, ações e aviso de mudanças.
use doca_tipos::{Janela, JanelaInfo};

pub fn listar() -> Vec<JanelaInfo> {
    vec![]
}
/// Traz para a frente, restaurando se estiver minimizada.
pub fn ativar(_j: Janela) {}
pub fn minimizar(_j: Janela) {}
/// Pede para fechar, como o X.
pub fn fechar(_j: Janela) {}
/// Há uma janela em tela cheia no monitor principal, em primeiro plano?
pub fn tela_cheia() -> bool {
    false
}
/// Enquanto existir, `aviso` é chamado (de outra thread, já com rajadas juntadas) quando algo muda.
pub struct Vigia {}
pub fn vigiar(_aviso: impl Fn() + Send + 'static) -> Vigia {
    Vigia {}
}
