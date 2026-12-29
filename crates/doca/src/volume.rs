//! A roda no ícone de um programa. Numa thread só dela: achar as sessões de som leva mais que um giro da roda.
use doca_types::Volume;
use std::sync::mpsc::{channel, Sender};

#[derive(Debug, PartialEq)]
pub struct Turn {
    pub id: String,
    pub names: Vec<String>,
    pub steps: f32,
}

/// `says` recebe o app e como ficou o volume, só se ele está com o som aberto.
pub fn begin(says: impl Fn(String, Volume) + Send + 'static) -> Sender<Turn> {
    let (sender, receives) = channel::<Turn>();
    std::thread::spawn(move || {
        while let Ok(g) = receives.recv() {
            for g in join_up(std::iter::once(g).chain(receives.try_iter())) {
                if let Some(v) = doca_controls::run_program(&g.names, g.steps) {
                    says(g.id, v);
                }
            }
        }
    });
    sender
}

/// Os giros seguidos no mesmo ícone e para o mesmo lado viram um só: subir e descer tira do mudo, e a soma daria zero.
fn join_up(turns: impl Iterator<Item = Turn>) -> Vec<Turn> {
    let mut v: Vec<Turn> = vec![];
    for g in turns {
        match v.last_mut() {
            Some(u) if u.id == g.id && u.steps * g.steps > 0.0 => u.steps += g.steps,
            _ => v.push(g),
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_in_a_row_become_one() {
        let g = |id: &str, steps| Turn { id: id.into(), names: vec![], steps };
        assert_eq!(join_up([g("a", 1.0), g("a", 1.0), g("a", -0.5), g("b", 1.0), g("a", 1.0)].into_iter()), [g("a", 2.0), g("a", -0.5), g("b", 1.0), g("a", 1.0)]);
    }
}
