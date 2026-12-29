//! Quantos recentes cada app tem, sem mostrar quais. Com arquivos: `recentes <parte do nome> <arquivo>...` solta-os no app.
use std::time::Instant;

fn main() {
    let apps = doca_apps::enumerate_all();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((name, files)) = args.split_first() {
        let Some(app) = apps.iter().find(|a| a.name.contains(name.as_str())) else { return println!("não há {name}") };
        return println!("{}: {:?}", app.name, doca_apps::drop_on(app, &files.iter().map(Into::into).collect::<Vec<_>>()));
    }
    let t = Instant::now();
    let com: Vec<_> = apps.iter().map(|a| (a, doca_apps::recents(a, 10).len())).filter(|x| x.1 > 0).collect();
    println!("{} de {} apps com recentes, em {:?}", com.len(), apps.len(), t.elapsed());
    com.iter().for_each(|(a, n)| println!("{n:3} {}", a.name));
    println!("Lixeira vazia: {}", doca_apps::trash_is_empty());
}
