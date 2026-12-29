//! Só mostra qual desinstalador a Doca usaria para cada programa; não abre nenhum.
fn main() {
    for a in doca_apps::enumerate_all().iter().filter(|a| !a.of_windows_ui()) {
        println!("{} => {:?}", a.name, doca_apps::uninstaller(a));
    }
}
