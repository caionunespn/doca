//! The widgets that come with Doca, written like any other item.
use doca_store::Package;

const TEXTS: [&str; 6] = [
    include_str!("models/relogio.json"),
    include_str!("models/calendario.json"),
    include_str!("models/musica.json"),
    include_str!("models/bateria.json"),
    include_str!("models/uso.json"),
    include_str!("models/notas.json"),
];

pub fn all() -> Vec<Package> {
    TEXTS.iter().filter_map(|s| Package::read(format!("DOCA1 {}\n{s}", s.len()).as_bytes()).ok()).collect()
}

pub fn get(id: &str) -> Option<Package> {
    all().into_iter().find(|p| p.info.id == id)
}
