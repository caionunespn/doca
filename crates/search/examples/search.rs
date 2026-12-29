//! Measures the search. Only counts and times: the file names are the person's. busca [textos...]
use doca_types::HitKind::*;
use std::time::Instant;

fn main() {
    let mut texts: Vec<String> = std::env::args().skip(1).collect();
    if texts.is_empty() {
        texts = ["doc", "docu", "foto", "rel", "configuracao", "configuração", "a'b", "100%", "_a_", "[ab", "xqzwv", "15% de 300", "wifi", "co"].map(Into::into).into();
    }
    for t in &texts {
        let i = Instant::now();
        let v = doca_search::search(t, &|| true);
        let time = i.elapsed();
        let n = |kind| v.iter().filter(|a| a.kind == kind).count();
        let icons = v.iter().filter(|a| a.icon.is_some()).count();
        println!("{t:14} {time:>10.1?}: {} calculation, {} settings, {} files, {icons} icons", n(Calc), n(SettingPage), n(File));
    }
    // The text changes 30 ms later.
    let i = Instant::now();
    let v = doca_search::search("doc", &|| i.elapsed().as_millis() < 30);
    println!("gave up in {:.1?} with {}", i.elapsed(), v.len());
}
