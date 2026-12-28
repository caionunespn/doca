//! As contas do calendário. Dia da semana: 0 é domingo.
use doca_idioma::{t, tf};
use windows::core::PCWSTR;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MESES: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
pub const DIAS: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mes {
    pub ano: i32,
    /// De 1 a 12.
    pub mes: u32,
}

impl Mes {
    pub fn andar(self, n: i32) -> Mes {
        let t = self.ano * 12 + self.mes as i32 - 1 + n;
        Mes { ano: t.div_euclid(12), mes: t.rem_euclid(12) as u32 + 1 }
    }
    pub fn dias(self) -> u32 {
        let a = self.ano;
        match self.mes {
            2 if a % 4 == 0 && (a % 100 != 0 || a % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    /// O dia da semana do dia 1, pela conta de Sakamoto.
    pub fn comeca(self) -> u32 {
        let a = if self.mes < 3 { self.ano - 1 } else { self.ano };
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][self.mes as usize - 1];
        (a + a.div_euclid(4) - a.div_euclid(100) + a.div_euclid(400) + t + 1).rem_euclid(7) as u32
    }
    pub fn nome(self) -> String {
        tf("{} de {}", &[&t(MESES[self.mes as usize - 1]), &self.ano])
    }
    /// Seis semanas a partir de `inicio`: o dia, e se é deste mês.
    pub fn grade(self, inicio: u32) -> [(u32, bool); 42] {
        let antes = (self.comeca() + 7 - inicio) % 7;
        let (n, n_antes) = (self.dias(), self.andar(-1).dias());
        std::array::from_fn(|i| {
            let i = i as u32;
            if i < antes {
                (n_antes - antes + i + 1, false)
            } else if i - antes < n {
                (i - antes + 1, true)
            } else {
                (i - antes - n + 1, false)
            }
        })
    }
}

pub fn hoje() -> (Mes, u32) {
    let t = unsafe { GetLocalTime() };
    (Mes { ano: t.wYear as i32, mes: (t.wMonth as u32).clamp(1, 12) }, t.wDay as u32)
}

/// O dia em que a semana começa nas configurações da pessoa.
pub fn inicio() -> u32 {
    let mut b = [0u16; 4];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut b)) };
    do_windows(if n > 0 { b[0] } else { b'6' as u16 })
}

/// O Windows conta a partir da segunda.
fn do_windows(c: u16) -> u32 {
    ((c as u32).wrapping_sub(b'0' as u32).min(6) + 1) % 7
}

#[cfg(test)]
mod testes {
    use super::*;
    const fn m(ano: i32, mes: u32) -> Mes {
        Mes { ano, mes }
    }
    #[test]
    fn meses_e_bissextos() {
        assert_eq!([m(2024, 2), m(2026, 2), m(1900, 2), m(2000, 2), m(2026, 4), m(2026, 12)].map(Mes::dias), [29, 28, 28, 29, 30, 31]);
        assert_eq!(m(2026, 12).andar(1), m(2027, 1));
        assert_eq!(m(2026, 1).andar(-1), m(2025, 12));
        assert_eq!(m(2026, 5).andar(-17), m(2024, 12));
        assert_eq!(m(2026, 3).nome(), "março de 2026");
    }
    #[test]
    fn tudo_tem_traducao() {
        let faltam: Vec<_> = MESES.iter().chain(&DIAS).chain(crate::plano::ATALHOS.iter().map(|a| &a.1)).filter(|s| !doca_idioma::falta(s).is_empty()).collect();
        assert!(faltam.is_empty(), "{faltam:?}");
    }
    #[test]
    fn dia_da_semana() {
        // 1/12/2026 terça, 1/2/2024 quinta, 1/1/2000 sábado, 1/2/2026 domingo.
        assert_eq!([m(2026, 12), m(2024, 2), m(2000, 1), m(2026, 2)].map(Mes::comeca), [2, 4, 6, 0]);
    }
    #[test]
    fn grade_segue_o_inicio() {
        let g = m(2026, 12).grade(0);
        assert_eq!(&g[..4], [(29, false), (30, false), (1, true), (2, true)]);
        assert_eq!((g[32], g[33]), ((31, true), (1, false)));
        assert_eq!(&m(2026, 12).grade(1)[..2], [(30, false), (1, true)]);
        // Começa no próprio dia: nenhum dia do mês anterior.
        assert_eq!(m(2026, 2).grade(0)[0], (1, true));
        assert_eq!(m(2026, 2).grade(1)[0], (26, false));
        for inicio in 0..7 {
            assert_eq!(m(2024, 2).grade(inicio).iter().filter(|d| d.1).count(), 29);
        }
    }
    #[test]
    fn inicio_do_windows() {
        assert_eq!(b"056".map(|c| do_windows(c as u16)), [1, 6, 0]);
        assert!(inicio() < 7);
    }
}
