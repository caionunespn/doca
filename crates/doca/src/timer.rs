//! O timer da dock e o pomodoro. A hora vem de quem chama.
use doca_tipos::Timer;
use std::time::{Duration, Instant};

const TRABALHO: Duration = Duration::from_secs(25 * 60);
const DESCANSO: Duration = Duration::from_secs(5 * 60);

pub struct Contagem {
    total: Duration,
    /// Quanto falta, e desde quando está contando; `None` parada.
    resta: Duration,
    desde: Option<Instant>,
    pomodoro: bool,
    descanso: bool,
}

impl Contagem {
    pub fn nova(segundos: u32, agora: Instant) -> Contagem {
        let total = Duration::from_secs(u64::from(segundos.max(1)));
        Contagem { total, resta: total, desde: Some(agora), pomodoro: false, descanso: false }
    }
    pub fn pomodoro(agora: Instant) -> Contagem {
        Contagem { total: TRABALHO, resta: TRABALHO, desde: Some(agora), pomodoro: true, descanso: false }
    }
    fn falta(&self, agora: Instant) -> Duration {
        self.resta.saturating_sub(self.desde.map_or(Duration::ZERO, |d| agora.saturating_duration_since(d)))
    }
    pub fn pausar_continuar(&mut self, agora: Instant) {
        self.resta = self.falta(agora);
        self.desde = if self.desde.is_some() { None } else { Some(agora) };
    }
    /// Devolve se uma contagem chegou ao fim agora. O pomodoro emenda a próxima.
    pub fn passo(&mut self, agora: Instant) -> bool {
        if self.desde.is_none() || !self.falta(agora).is_zero() {
            return false;
        }
        if self.pomodoro {
            self.descanso = !self.descanso;
            self.total = if self.descanso { DESCANSO } else { TRABALHO };
            (self.resta, self.desde) = (self.total, Some(agora));
        } else {
            (self.resta, self.desde) = (Duration::ZERO, None);
        }
        true
    }
    pub fn contando(&self) -> bool {
        self.desde.is_some()
    }
    pub fn ver(&self, agora: Instant) -> Timer {
        let falta = self.falta(agora);
        let acabou = falta.is_zero() && self.desde.is_none();
        // Para cima: começa no número cheio e só mostra zero no fim.
        Timer { resta: falta.as_millis().div_ceil(1000) as u32, total: self.total.as_secs() as u32, pausado: self.desde.is_none() && !acabou, acabou, descanso: self.descanso }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conta_pausa_e_acaba() {
        let t0 = Instant::now();
        let em = |s| t0 + Duration::from_secs(s);
        let mut c = Contagem::nova(60, t0);
        assert_eq!((c.ver(t0).resta, c.ver(em(20)).resta), (60, 40));
        c.pausar_continuar(em(20));
        assert!(!c.passo(em(500)) && c.ver(em(500)).pausado && c.ver(em(500)).resta == 40);
        c.pausar_continuar(em(500));
        assert!(!c.passo(em(539)) && c.passo(em(541)) && !c.passo(em(542)));
        assert!(c.ver(em(600)).acabou && !c.ver(em(600)).pausado && !c.contando());
    }

    #[test]
    fn pomodoro_emenda_trabalho_e_descanso() {
        let t0 = Instant::now();
        let em = |m: u64| t0 + Duration::from_secs(m * 60);
        let mut c = Contagem::pomodoro(t0);
        assert!(c.passo(em(25)) && c.ver(em(25)).descanso && c.ver(em(26)).resta == 240);
        assert!(c.passo(em(30)) && !c.ver(em(30)).descanso && c.ver(em(30)).total == 1500 && c.contando());
    }
}
