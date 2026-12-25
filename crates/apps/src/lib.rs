//! Programas instalados: lista, ícones e abertura.
use doca_tipos::{App, Imagem};

/// Tudo que está no menu Iniciar, em ordem alfabética. Lento: chamar fora da thread da interface.
pub fn listar() -> Vec<App> {
    vec![]
}
/// O ícone do app com `lado` pixels. Também serve para um app que é só um caminho de executável.
pub fn icone(_app: &App, _lado: u32) -> Option<Imagem> {
    None
}
/// Abre o app, ou mais uma janela dele.
pub fn abrir(_app: &App) -> Result<(), String> {
    Err("ainda não".into())
}
/// Abre um endereço do Windows, como `ms-settings:network`.
pub fn abrir_endereco(_uri: &str) -> Result<(), String> {
    Err("ainda não".into())
}
