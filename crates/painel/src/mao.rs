//! Os controles que a pessoa está mexendo: o que ela pôs vale mais que o estado que chega, e os valores
//! saem com calma.
use crate::plano::Ctl;
use std::time::{Duration, Instant};

pub const ENTRE: Duration = Duration::from_millis(33);
/// Tempo para o sistema confirmar o valor depois de solto.
const ESPERA: Duration = Duration::from_millis(900);

const PARADO: Duration = Duration::from_millis(250);

struct Mao {
    ctl: Ctl,
    valor: f32,
    mexeu: Instant,
    enviado: Option<Instant>,
    pendente: bool,
}

#[derive(Default)]
pub struct Maos {
    v: Vec<Mao>,
    /// O que está sob o dedo não vence.
    pub presa: Option<Ctl>,
}

impl Maos {
    /// Devolve se o valor já deve sair; senão ele sai em `vencidos` ou `soltar`.
    pub fn mover(&mut self, ctl: &Ctl, valor: f32, agora: Instant) -> bool {
        let i = self.v.iter().position(|m| m.ctl == *ctl).unwrap_or_else(|| {
            self.v.push(Mao { ctl: ctl.clone(), valor: f32::NAN, mexeu: agora, enviado: None, pendente: false });
            self.v.len() - 1
        });
        let m = &mut self.v[i];
        m.mexeu = agora;
        if m.valor == valor {
            return false;
        }
        m.valor = valor;
        m.pendente = true;
        m.sai(agora)
    }
    pub fn vencidos(&mut self, agora: Instant) -> Vec<(Ctl, f32)> {
        let presa = self.presa.as_ref();
        self.v
            .iter_mut()
            .filter_map(|m| {
                // A roda e as setas não soltam a música: vale quando param.
                let parou = m.ctl == Ctl::Tempo && presa != Some(&Ctl::Tempo) && agora >= m.mexeu + PARADO;
                let vai = m.pendente && (parou || m.sai(agora));
                m.pendente &= !vai;
                vai.then(|| (m.ctl.clone(), m.valor))
            })
            .collect()
    }
    /// O dedo saiu: devolve o último valor, se ele ainda não foi.
    pub fn soltar(&mut self, agora: Instant) -> Option<(Ctl, f32)> {
        let ctl = self.presa.take()?;
        let m = self.v.iter_mut().find(|m| m.ctl == ctl)?;
        m.mexeu = agora;
        std::mem::take(&mut m.pendente).then_some((ctl, m.valor))
    }
    pub fn valor(&self, ctl: &Ctl) -> Option<f32> {
        self.v.iter().find(|m| m.ctl == *ctl).map(|m| m.valor)
    }
    /// Esquece quem já esperou demais. Devolve se esqueceu alguém.
    pub fn vencer(&mut self, agora: Instant) -> bool {
        let n = self.v.len();
        self.v.retain(|m| m.pendente || self.presa.as_ref() == Some(&m.ctl) || agora < m.mexeu + ESPERA);
        self.v.len() != n
    }
    /// O sistema disse um valor; se é o pedido, não há mais o que segurar.
    pub fn chegou(&mut self, ctl: &Ctl, valor: f32) {
        self.v.retain(|m| m.ctl != *ctl || m.pendente || self.presa.as_ref() == Some(ctl) || (m.valor - valor).abs() > 0.006);
    }
    pub fn esquecer(&mut self, ctl: &Ctl) {
        self.v.retain(|m| m.ctl != *ctl);
    }
    pub fn vazio(&self) -> bool {
        self.v.is_empty()
    }
}

impl Mao {
    fn sai(&mut self, agora: Instant) -> bool {
        // Buscar dezenas de vezes por segundo engasga o tocador: a música só pula ao soltar.
        let vai = self.ctl != Ctl::Tempo && self.enviado.is_none_or(|e| agora >= e + ENTRE);
        if vai {
            self.enviado = Some(agora);
            self.pendente = false;
        }
        vai
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    const MS: Duration = Duration::from_millis(1);
    #[test]
    fn no_maximo_trinta_por_segundo_e_o_ultimo_sempre_sai() {
        let (t, mut m) = (Instant::now(), Maos::default());
        m.presa = Some(Ctl::Volume);
        let mut n = 0;
        for i in 0..1000 {
            n += m.mover(&Ctl::Volume, i as f32 / 1000.0, t + MS * i) as u32;
        }
        assert!((28..=31).contains(&n), "{n}");
        let fim = m.soltar(t + MS * 1000);
        assert_eq!(fim, Some((Ctl::Volume, 0.999)));
        assert_eq!(m.soltar(t + MS * 1001), None);
    }
    #[test]
    fn estado_velho_nao_puxa() {
        let (t, mut m) = (Instant::now(), Maos::default());
        m.presa = Some(Ctl::Brilho);
        assert!(m.mover(&Ctl::Brilho, 0.8, t));
        m.chegou(&Ctl::Brilho, 0.3);
        assert!(!m.vencer(t + ESPERA * 3));
        assert_eq!(m.valor(&Ctl::Brilho), Some(0.8));
        m.soltar(t);
        m.chegou(&Ctl::Brilho, 0.3);
        assert_eq!(m.valor(&Ctl::Brilho), Some(0.8));
        m.chegou(&Ctl::Brilho, 0.8);
        assert!(m.vazio());
    }
    #[test]
    fn sem_resposta_volta_ao_estado() {
        let (t, mut m) = (Instant::now(), Maos::default());
        m.mover(&Ctl::Volume, 0.5, t);
        assert!(!m.vencer(t + MS) && m.vencer(t + ESPERA));
    }
    #[test]
    fn musica_so_ao_soltar() {
        let (t, mut m) = (Instant::now(), Maos::default());
        m.presa = Some(Ctl::Tempo);
        assert!(!m.mover(&Ctl::Tempo, 0.5, t) && m.vencidos(t + ESPERA).is_empty());
        assert_eq!(m.soltar(t), Some((Ctl::Tempo, 0.5)));
        m.mover(&Ctl::Tempo, 0.6, t);
        assert!(m.vencidos(t + MS * 100).is_empty());
        assert_eq!(m.vencidos(t + PARADO), [(Ctl::Tempo, 0.6)]);
    }
}
