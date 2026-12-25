//! Quantos recentes cada app tem, sem mostrar quais. Com arquivos: `recentes <parte do nome> <arquivo>...` solta-os no app.
use std::time::Instant;

fn main() {
    let apps = doca_apps::listar();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((nome, arquivos)) = args.split_first() {
        let Some(app) = apps.iter().find(|a| a.nome.contains(nome.as_str())) else { return println!("não há {nome}") };
        return println!("{}: {:?}", app.nome, doca_apps::soltar(app, &arquivos.iter().map(Into::into).collect::<Vec<_>>()));
    }
    let t = Instant::now();
    let com: Vec<_> = apps.iter().map(|a| (a, doca_apps::recentes(a, 10).len())).filter(|x| x.1 > 0).collect();
    println!("{} de {} apps com recentes, em {:?}", com.len(), apps.len(), t.elapsed());
    com.iter().for_each(|(a, n)| println!("{n:3} {}", a.nome));
    println!("Lixeira vazia: {}", doca_apps::lixeira_vazia());
}
