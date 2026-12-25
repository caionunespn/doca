//! Volume por programa, saídas de som, brilho e a música tocando.
use doca_tipos::{Controle, Controles};

pub fn ler() -> Controles {
    Controles::default()
}
/// Pode demorar: chamar fora da thread da interface.
pub fn agir(_c: Controle) {}
/// Enquanto existir, `aviso` é chamado (de outra thread) com o estado novo, só quando ele muda.
pub struct Vigia {}
pub fn vigiar(_aviso: impl Fn(Controles) + Send + 'static) -> Vigia {
    Vigia {}
}
