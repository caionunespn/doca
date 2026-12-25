//! A barra de tarefas do Windows: esconder, e sempre conseguir devolver.
use doca_tipos::Janela;

/// Anota o estado atual em disco e só então esconde a barra em todos os monitores.
pub fn esconder() -> Result<(), String> {
    Err("ainda não".into())
}
/// Devolve o que a anotação diz e a apaga. Sem anotação, não faz nada. Pode ser chamada de novo.
pub fn restaurar() {}
/// Existe uma anotação: a barra é nossa para devolver.
pub fn pendente() -> bool {
    false
}
/// Inicia o processo guarda (`exe --guarda <pid>`), fora da árvore deste processo.
pub fn iniciar_guarda() -> Result<(), String> {
    Err("ainda não".into())
}
/// O que o processo guarda faz: espera `pid` acabar e devolve a barra.
pub fn guardar(_pid: u32) {}
/// Reserva `altura` pixels físicos embaixo do monitor principal, para as janelas maximizadas.
pub fn reservar(_janela: Janela, _altura: i32) {}
pub fn liberar(_janela: Janela) {}
