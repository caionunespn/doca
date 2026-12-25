//! Quando a roda ou o touchpad viram a página.
use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

const PASSO: i32 = WHEEL_DELTA as i32;
/// Girando sem parar, a roda de um mouse vira uma página a cada tanto.
const ENTRE_PAGINAS: u32 = 200;
/// Um silêncio destes separa um gesto do touchpad do seguinte; a inércia vem sem buracos.
const SILENCIO: u32 = 150;
/// Antes disto os dedos ainda podem estar acelerando no mesmo gesto.
const OUTRO_GESTO: u32 = 400;

#[derive(Clone, Copy, Default)]
pub struct Roda {
    soma: i32,
    ultimo: u32,
    /// Quando este gesto virou a página, e o menor avanço desde então.
    virou: Option<(u32, i32)>,
    /// Já veio algum avanço que não é de um dente inteiro: é um touchpad.
    fino: bool,
}

impl Roda {
    /// `agora` é a hora da mensagem, em ms. Devolve para que lado virar: 1 é para a frente.
    pub fn girar(&mut self, delta: i32, agora: u32) -> Option<i32> {
        if agora.wrapping_sub(self.ultimo) > SILENCIO {
            *self = Roda::default();
        }
        self.ultimo = agora;
        self.fino |= delta % PASSO != 0;
        if let Some((quando, menor)) = self.virou {
            let desde = agora.wrapping_sub(quando);
            // A inércia só perde força; se ganhou, são os dedos de novo.
            let de_novo = if self.fino { desde > OUTRO_GESTO && delta.abs() >= 20 && delta.abs() > 3 * menor } else { desde >= ENTRE_PAGINAS };
            if !de_novo {
                self.virou = Some((quando, menor.min(delta.abs())));
                return None;
            }
            (self.virou, self.soma) = (None, 0);
        }
        // Inverter o sentido começa a conta de novo.
        self.soma = if self.soma.signum() == -delta.signum() { delta } else { self.soma + delta };
        if self.soma.abs() < PASSO {
            return None;
        }
        self.virou = Some((agora, delta.abs()));
        Some(-self.soma.signum())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn viradas(gestos: impl IntoIterator<Item = (u32, i32)>) -> Vec<i32> {
        let mut r = Roda::default();
        gestos.into_iter().filter_map(|(t, d)| r.girar(d, t)).collect()
    }
    /// Dedos por 100 ms e a inércia morrendo por mais de um segundo.
    fn deslize(inicio: u32) -> impl Iterator<Item = (u32, i32)> {
        (0..130).map(move |i| (inicio + i * 10, if i < 10 { -45 } else { -((60.0 * 0.96f32.powi(i as i32 - 10)) as i32).max(1) }))
    }

    #[test]
    fn um_deslize_vira_uma_pagina_so() {
        assert_eq!(viradas(deslize(1000)), [1]);
    }
    #[test]
    fn outro_deslize_vira_outra_mesmo_no_fim_da_inercia() {
        assert_eq!(viradas(deslize(1000).chain(deslize(2600))), [1, 1]);
        assert_eq!(viradas(deslize(1000).take(80).chain(deslize(1810))), [1, 1]);
    }
    #[test]
    fn a_roda_do_mouse_vira_uma_por_dente() {
        assert_eq!(viradas([(1000, -120), (1500, -120), (2000, 120)]), [1, 1, -1]);
        // Girando rápido, no máximo uma a cada 200 ms.
        assert_eq!(viradas((0..10).map(|i| (1000 + i * 50, -120))), [1, 1, 1]);
    }
    #[test]
    fn pouco_nao_vira() {
        assert!(viradas([(1000, -50), (1010, -50), (1020, 50), (1030, 50)]).is_empty());
    }
}
