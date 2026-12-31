//! The widgets that come with Doca, written like any other item.
use doca_store::Package;

const TEXTS: [&str; 6] = [
    include_str!("models/clock.json"),
    include_str!("models/calendar.json"),
    include_str!("models/music.json"),
    include_str!("models/battery.json"),
    include_str!("models/usage.json"),
    include_str!("models/notes.json"),
];

pub fn all() -> Vec<Package> {
    TEXTS.iter().filter_map(|s| Package::read(format!("DOCA1 {}\n{s}", s.len()).as_bytes()).ok()).collect()
}

pub fn get(id: &str) -> Option<Package> {
    all().into_iter().find(|p| p.info.id == id)
}
