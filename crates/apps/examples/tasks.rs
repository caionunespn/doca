//! Which apps have their own tasks and what they are. `tasks <part of the name>` shows just one, and where it looked.
fn main() {
    let filter_text = std::env::args().nth(1).unwrap_or_default();
    let t = std::time::Instant::now();
    for a in doca_apps::enumerate_all().iter().filter(|a| a.name.contains(&filter_text)) {
        let v = doca_apps::tasks(a, 10);
        if !filter_text.is_empty() {
            println!("{} {:?}", a.name, doca_apps::tasks_file(a));
        }
        v.iter().for_each(|t| println!("{}: {}", a.name, t.name));
    }
    println!("{:?}", t.elapsed());
}
