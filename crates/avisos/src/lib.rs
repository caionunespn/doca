//! As notificações que o Windows guarda.
use doca_tipos::Aviso;

/// Enquanto existir, `aviso` é chamado (de outra thread) com a lista nova, a mais recente primeiro.
pub struct Avisos {}
impl Avisos {
    /// Erro se o Windows não deixa ler as notificações.
    pub fn novo(_aviso: impl Fn(Vec<Aviso>) + Send + 'static) -> Result<Avisos, String> {
        Err("ainda não".into())
    }
    pub fn tirar(&self, _id: u32) {}
    pub fn limpar(&self) {}
}
