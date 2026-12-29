//! `encerra area` mostra a área de trabalho por um instante e volta; `encerra` abre um Mapa de Caracteres e o encerra.
use std::time::Duration;

fn main() {
    let sleeps = |ms| std::thread::sleep(Duration::from_millis(ms));
    let minimized_ones = || doca_windows::enumerate_all().iter().filter(|j| j.minimized).count();
    if std::env::args().nth(1).as_deref() == Some("area") {
        let before = minimized_ones();
        doca_windows::desktop();
        sleeps(1200);
        let during = minimized_ones();
        doca_windows::desktop();
        sleeps(1200);
        println!("minimizadas: {before}, {during}, {} de {}", minimized_ones(), doca_windows::enumerate_all().len());
        return;
    }
    let mut p = std::process::Command::new("charmap.exe").spawn().unwrap();
    sleeps(1500);
    let its_own = doca_windows::enumerate_all().into_iter().find(|j| j.exe.as_ref().is_some_and(|e| e.ends_with("charmap.exe"))).expect("não abriu");
    let target = doca_windows::target(its_own.id).unwrap().expect("a janela sumiu");
    println!("{:?}, saiu com {:?}", target.terminate(), p.wait());
    println!("de novo: {:?}, sem janela: {}", target.terminate(), doca_windows::target(its_own.id).unwrap().is_none());
}
