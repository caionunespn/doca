//! Quais apps têm tarefas próprias e quais são. `tarefas <parte do nome>` mostra só um, e onde se procurou.
fn main() {
    let filtro = std::env::args().nth(1).unwrap_or_default();
    let t = std::time::Instant::now();
    for a in doca_apps::listar().iter().filter(|a| a.nome.contains(&filtro)) {
        let v = doca_apps::tarefas(a, 10);
        if !filtro.is_empty() {
            println!("{} {:?}", a.nome, doca_apps::arquivo_das_tarefas(a));
        }
        v.iter().for_each(|t| println!("{}: {}", a.nome, t.nome));
    }
    println!("{:?}", t.elapsed());
}
