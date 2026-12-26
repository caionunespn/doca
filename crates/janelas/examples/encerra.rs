//! `encerra area` mostra a área de trabalho por um instante e volta; `encerra` abre um Mapa de Caracteres e o encerra.
use std::time::Duration;

fn main() {
    let dorme = |ms| std::thread::sleep(Duration::from_millis(ms));
    let minimizadas = || doca_janelas::listar().iter().filter(|j| j.minimizada).count();
    if std::env::args().nth(1).as_deref() == Some("area") {
        let antes = minimizadas();
        doca_janelas::area_de_trabalho();
        dorme(1200);
        let durante = minimizadas();
        doca_janelas::area_de_trabalho();
        dorme(1200);
        println!("minimizadas: {antes}, {durante}, {} de {}", minimizadas(), doca_janelas::listar().len());
        return;
    }
    let mut p = std::process::Command::new("charmap.exe").spawn().unwrap();
    dorme(1500);
    let dele = doca_janelas::listar().into_iter().find(|j| j.exe.as_ref().is_some_and(|e| e.ends_with("charmap.exe"))).expect("não abriu");
    let alvo = doca_janelas::alvo(dele.id).unwrap().expect("a janela sumiu");
    println!("{:?}, saiu com {:?}", alvo.encerrar(), p.wait());
    println!("de novo: {:?}, sem janela: {}", alvo.encerrar(), doca_janelas::alvo(dele.id).unwrap().is_none());
}
