//! Hora, rede, bateria e volume.
use doca_tipos::Status;

pub fn ler() -> Status {
    Status::default()
}
/// De 0 a 1.
pub fn definir_volume(_nivel: f32) {}
pub fn alternar_mudo() {}
/// Enquanto existir, `aviso` é chamado (de outra thread) com o estado novo, só quando ele muda.
pub struct Vigia {}
pub fn vigiar(_aviso: impl Fn(Status) + Send + 'static) -> Vigia {
    Vigia {}
}
