//! Só mostra qual desinstalador a Doca usaria para cada programa; não abre nenhum.
fn main() {
    for a in doca_apps::listar().iter().filter(|a| !a.do_windows()) {
        println!("{} => {:?}", a.nome, doca_apps::desinstalador(a));
    }
}
