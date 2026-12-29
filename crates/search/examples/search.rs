//! Mede a busca. Só quantidades e tempos: os nomes dos arquivos são da pessoa.
//! busca [textos...]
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
        println!("{t:14} {time:>10.1?}: {} conta, {} configurações, {} arquivos, {icons} ícones", n(Calc), n(SettingPage), n(File));
    }
    // O texto muda 30 ms depois.
    let i = Instant::now();
    let v = doca_search::search("doc", &|| i.elapsed().as_millis() < 30);
    println!("desistiu em {:.1?} com {}", i.elapsed(), v.len());
}
