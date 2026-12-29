//! Quando a roda ou o touchpad viram a página.
use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

const STEP: i32 = WHEEL_DELTA as i32;
/// Girando sem parar, a roda de um mouse vira uma página a cada tanto.
const BETWEEN_PAGES: u32 = 200;
/// Um silêncio destes separa um gesto do touchpad do seguinte; a inércia vem sem buracos.
const SILENCE_LEN: u32 = 150;
/// Antes disto os dedos ainda podem estar acelerando no mesmo gesto.
const OTHER_GESTURE: u32 = 400;

#[derive(Clone, Copy, Default)]
pub struct Wheel {
    addition: i32,
    last_item: u32,
    /// Quando este gesto virou a página, e o menor avanço desde então.
    has_turned: Option<(u32, i32)>,
    /// Já veio algum avanço que não é de um dente inteiro: é um touchpad.
    fine: bool,
}

impl Wheel {
    /// `now` é a hora da mensagem, em ms. Devolve para que lado virar: 1 é para a frente.
    pub fn spin(&mut self, delta: i32, now: u32) -> Option<i32> {
        if now.wrapping_sub(self.last_item) > SILENCE_LEN {
            *self = Wheel::default();
        }
        self.last_item = now;
        self.fine |= delta % STEP != 0;
        if let Some((when, smaller)) = self.has_turned {
            let since = now.wrapping_sub(when);
            // A inércia só perde força; se ganhou, são os dedos de novo.
            let anew = if self.fine { since > OTHER_GESTURE && delta.abs() >= 20 && delta.abs() > 3 * smaller } else { since >= BETWEEN_PAGES };
            if !anew {
                self.has_turned = Some((when, smaller.min(delta.abs())));
                return None;
            }
            (self.has_turned, self.addition) = (None, 0);
        }
        // Inverter o sentido começa a conta de novo.
        self.addition = if self.addition.signum() == -delta.signum() { delta } else { self.addition + delta };
        if self.addition.abs() < STEP {
            return None;
        }
        self.has_turned = Some((now, delta.abs()));
        Some(-self.addition.signum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(gestures: impl IntoIterator<Item = (u32, i32)>) -> Vec<i32> {
        let mut r = Wheel::default();
        gestures.into_iter().filter_map(|(t, d)| r.spin(d, t)).collect()
    }
    /// Dedos por 100 ms e a inércia morrendo por mais de um segundo.
    fn swipe(start: u32) -> impl Iterator<Item = (u32, i32)> {
        (0..130).map(move |i| (start + i * 10, if i < 10 { -45 } else { -((60.0 * 0.96f32.powi(i as i32 - 10)) as i32).max(1) }))
    }

    #[test]
    fn one_swipe_turns_a_single_page() {
        assert_eq!(turned(swipe(1000)), [1]);
    }
    #[test]
    fn another_swipe_turns_another_even_at_the_end_of_the_inertia() {
        assert_eq!(turned(swipe(1000).chain(swipe(2600))), [1, 1]);
        assert_eq!(turned(swipe(1000).take(80).chain(swipe(1810))), [1, 1]);
    }
    #[test]
    fn the_mouse_wheel_turns_one_per_notch() {
        assert_eq!(turned([(1000, -120), (1500, -120), (2000, 120)]), [1, 1, -1]);
        // Girando rápido, no máximo uma a cada 200 ms.
        assert_eq!(turned((0..10).map(|i| (1000 + i * 50, -120))), [1, 1, 1]);
    }
    #[test]
    fn a_little_does_not_turn() {
        assert!(turned([(1000, -50), (1010, -50), (1020, 50), (1030, 50)]).is_empty());
    }
}
