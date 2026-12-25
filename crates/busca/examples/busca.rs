//! Mede a busca. Só quantidades e tempos: os nomes dos arquivos são da pessoa.
//! busca [textos...]
use doca_tipos::TipoAchado::*;
use std::time::Instant;

fn main() {
    let mut textos: Vec<String> = std::env::args().skip(1).collect();
    if textos.is_empty() {
        textos = ["doc", "docu", "foto", "rel", "configuracao", "configuração", "a'b", "100%", "_a_", "[ab", "xqzwv", "15% de 300", "wifi", "co"].map(Into::into).into();
    }
    for t in &textos {
        let i = Instant::now();
        let v = doca_busca::buscar(t, &|| true);
        let tempo = i.elapsed();
        let n = |tipo| v.iter().filter(|a| a.tipo == tipo).count();
        let icones = v.iter().filter(|a| a.icone.is_some()).count();
        println!("{t:14} {tempo:>10.1?}: {} conta, {} configurações, {} arquivos, {icones} ícones", n(Conta), n(Configuracao), n(Arquivo));
    }
    // O texto muda 30 ms depois.
    let i = Instant::now();
    let v = doca_busca::buscar("doc", &|| i.elapsed().as_millis() < 30);
    println!("desistiu em {:.1?} com {}", i.elapsed(), v.len());
}
