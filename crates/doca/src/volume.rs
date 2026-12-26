//! A roda no ícone de um programa. Numa thread só dela: achar as sessões de som leva mais que um giro da roda.
use doca_tipos::Volume;
use std::sync::mpsc::{channel, Sender};

#[derive(Debug, PartialEq)]
pub struct Giro {
    pub id: String,
    pub nomes: Vec<String>,
    pub passos: f32,
}

/// `diz` recebe o app e como ficou o volume, só se ele está com o som aberto.
pub fn comecar(diz: impl Fn(String, Volume) + Send + 'static) -> Sender<Giro> {
    let (envia, recebe) = channel::<Giro>();
    std::thread::spawn(move || {
        while let Ok(g) = recebe.recv() {
            for g in juntar(std::iter::once(g).chain(recebe.try_iter())) {
                if let Some(v) = doca_controles::rodar_programa(&g.nomes, g.passos) {
                    diz(g.id, v);
                }
            }
        }
    });
    envia
}

/// Os giros seguidos no mesmo ícone e para o mesmo lado viram um só: subir e descer tira do mudo, e a soma daria zero.
fn juntar(giros: impl Iterator<Item = Giro>) -> Vec<Giro> {
    let mut v: Vec<Giro> = vec![];
    for g in giros {
        match v.last_mut() {
            Some(u) if u.id == g.id && u.passos * g.passos > 0.0 => u.passos += g.passos,
            _ => v.push(g),
        }
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn giros_seguidos_viram_um() {
        let g = |id: &str, passos| Giro { id: id.into(), nomes: vec![], passos };
        assert_eq!(juntar([g("a", 1.0), g("a", 1.0), g("a", -0.5), g("b", 1.0), g("a", 1.0)].into_iter()), [g("a", 2.0), g("a", -0.5), g("b", 1.0), g("a", 1.0)]);
    }
}
