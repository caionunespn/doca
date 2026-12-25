//! O que a busca acha além dos aplicativos: contas, Configurações e arquivos. Nada de internet.
use doca_tipos::Achado;

/// Pode demorar: chamar fora da thread da interface. `ainda` diz se o texto continua valendo.
pub fn buscar(_texto: &str, _ainda: &dyn Fn() -> bool) -> Vec<Achado> {
    vec![]
}
/// Abre o arquivo ou a configuração; numa conta, copia o resultado.
pub fn abrir(_a: &Achado) -> Result<(), String> {
    Err("ainda não".into())
}
