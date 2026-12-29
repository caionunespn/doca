//! Os controles que a pessoa está mexendo: o que ela pôs vale mais que o estado que chega, e os valores
//! saem com calma.
use crate::plan::Ctl;
use std::time::{Duration, Instant};

pub const BETWEEN: Duration = Duration::from_millis(33);
/// Tempo para o sistema confirmar o valor depois de solto.
const DELAY: Duration = Duration::from_millis(900);

const STOPPED: Duration = Duration::from_millis(250);

struct Hand {
    ctl: Ctl,
    value: f32,
    stirred: Instant,
    sent: Option<Instant>,
    pending: bool,
}

#[derive(Default)]
pub struct Hands {
    v: Vec<Hand>,
    /// O que está sob o dedo não vence.
    pub held_one: Option<Ctl>,
}

impl Hands {
    /// Devolve se o valor já deve sair; senão ele sai em `overdue` ou `drop_on`.
    pub fn move_by(&mut self, ctl: &Ctl, value: f32, now: Instant) -> bool {
        let i = self.v.iter().position(|m| m.ctl == *ctl).unwrap_or_else(|| {
            self.v.push(Hand { ctl: ctl.clone(), value: f32::NAN, stirred: now, sent: None, pending: false });
            self.v.len() - 1
        });
        let m = &mut self.v[i];
        m.stirred = now;
        if m.value == value {
            return false;
        }
        m.value = value;
        m.pending = true;
        m.leaves_out(now)
    }
    pub fn overdue(&mut self, now: Instant) -> Vec<(Ctl, f32)> {
        let held_one = self.held_one.as_ref();
        self.v
            .iter_mut()
            .filter_map(|m| {
                // A roda e as setas não soltam a música: vale quando param.
                let has_stopped = m.ctl == Ctl::Time && held_one != Some(&Ctl::Time) && now >= m.stirred + STOPPED;
                let goes = m.pending && (has_stopped || m.leaves_out(now));
                m.pending &= !goes;
                goes.then(|| (m.ctl.clone(), m.value))
            })
            .collect()
    }
    /// O dedo saiu: devolve o último valor, se ele ainda não foi.
    pub fn drop_on(&mut self, now: Instant) -> Option<(Ctl, f32)> {
        let ctl = self.held_one.take()?;
        let m = self.v.iter_mut().find(|m| m.ctl == ctl)?;
        m.stirred = now;
        std::mem::take(&mut m.pending).then_some((ctl, m.value))
    }
    pub fn value(&self, ctl: &Ctl) -> Option<f32> {
        self.v.iter().find(|m| m.ctl == *ctl).map(|m| m.value)
    }
    /// Esquece quem já esperou demais. Devolve se esqueceu alguém.
    pub fn run_out(&mut self, now: Instant) -> bool {
        let n = self.v.len();
        self.v.retain(|m| m.pending || self.held_one.as_ref() == Some(&m.ctl) || now < m.stirred + DELAY);
        self.v.len() != n
    }
    /// O sistema disse um valor; se é o pedido, não há mais o que segurar.
    pub fn arrived(&mut self, ctl: &Ctl, value: f32) {
        self.v.retain(|m| m.ctl != *ctl || m.pending || self.held_one.as_ref() == Some(ctl) || (m.value - value).abs() > 0.006);
    }
    pub fn forget(&mut self, ctl: &Ctl) {
        self.v.retain(|m| m.ctl != *ctl);
    }
    pub fn blank(&self) -> bool {
        self.v.is_empty()
    }
}

impl Hand {
    fn leaves_out(&mut self, now: Instant) -> bool {
        // Buscar dezenas de vezes por segundo engasga o tocador: a música só pula ao soltar.
        let goes = self.ctl != Ctl::Time && self.sent.is_none_or(|e| now >= e + BETWEEN);
        if goes {
            self.sent = Some(now);
            self.pending = false;
        }
        goes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: Duration = Duration::from_millis(1);
    #[test]
    fn at_most_thirty_a_second_and_the_last_always_goes() {
        let (t, mut m) = (Instant::now(), Hands::default());
        m.held_one = Some(Ctl::Volume);
        let mut n = 0;
        for i in 0..1000 {
            n += m.move_by(&Ctl::Volume, i as f32 / 1000.0, t + MS * i) as u32;
        }
        assert!((28..=31).contains(&n), "{n}");
        let end = m.drop_on(t + MS * 1000);
        assert_eq!(end, Some((Ctl::Volume, 0.999)));
        assert_eq!(m.drop_on(t + MS * 1001), None);
    }
    #[test]
    fn an_old_state_does_not_pull() {
        let (t, mut m) = (Instant::now(), Hands::default());
        m.held_one = Some(Ctl::Brightness);
        assert!(m.move_by(&Ctl::Brightness, 0.8, t));
        m.arrived(&Ctl::Brightness, 0.3);
        assert!(!m.run_out(t + DELAY * 3));
        assert_eq!(m.value(&Ctl::Brightness), Some(0.8));
        m.drop_on(t);
        m.arrived(&Ctl::Brightness, 0.3);
        assert_eq!(m.value(&Ctl::Brightness), Some(0.8));
        m.arrived(&Ctl::Brightness, 0.8);
        assert!(m.blank());
    }
    #[test]
    fn without_an_answer_goes_back_to_the_state() {
        let (t, mut m) = (Instant::now(), Hands::default());
        m.move_by(&Ctl::Volume, 0.5, t);
        assert!(!m.run_out(t + MS) && m.run_out(t + DELAY));
    }
    #[test]
    fn music_only_on_release() {
        let (t, mut m) = (Instant::now(), Hands::default());
        m.held_one = Some(Ctl::Time);
        assert!(!m.move_by(&Ctl::Time, 0.5, t) && m.overdue(t + DELAY).is_empty());
        assert_eq!(m.drop_on(t), Some((Ctl::Time, 0.5)));
        m.move_by(&Ctl::Time, 0.6, t);
        assert!(m.overdue(t + MS * 100).is_empty());
        assert_eq!(m.overdue(t + STOPPED), [(Ctl::Time, 0.6)]);
    }
}
