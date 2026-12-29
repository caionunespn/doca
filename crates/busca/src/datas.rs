//! Contas com dias: "hoje + 90", "25/12/2026 - hoje".
use crate::simples;
use doca_idioma::{regiao, t, tf};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, DATE_LONGDATE, LOCALE_SSHORTDATE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows_core::{HSTRING, PCWSTR};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Data {
    ano: i64,
    mes: i64,
    dia: i64,
}

#[derive(Debug, PartialEq)]
enum Resposta {
    Dia(Data),
    Dias(i64),
}

pub fn calcular(texto: &str) -> Option<String> {
    let agora = unsafe { GetLocalTime() };
    let hoje = Data { ano: agora.wYear.into(), mes: agora.wMonth.into(), dia: agora.wDay.into() };
    match conta(texto, hoje, mes_antes())? {
        Resposta::Dia(d) => escrever(d),
        Resposta::Dias(1) => Some(t("1 dia").into()),
        Resposta::Dias(n) => Some(tf("{} dias", &[&n])),
    }
}

/// Se a pessoa escreve o mês antes do dia, como nos Estados Unidos.
fn mes_antes() -> bool {
    let mut b = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(regiao()), LOCALE_SSHORTDATE, Some(&mut b)) };
    b[..n.max(0) as usize].iter().find(|c| matches!(**c as u8, b'd' | b'M')) == Some(&(b'M' as u16))
}

fn escrever(d: Data) -> Option<String> {
    let t = SYSTEMTIME { wYear: d.ano as u16, wMonth: d.mes as u16, wDay: d.dia as u16, ..Default::default() };
    let mut b = [0u16; 128];
    let n = unsafe { GetDateFormatEx(&HSTRING::from(regiao()), DATE_LONGDATE, Some(&t), PCWSTR::null(), Some(&mut b), PCWSTR::null()) };
    (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
}

fn conta(texto: &str, hoje: Data, mes_antes: bool) -> Option<Resposta> {
    let texto = texto.trim();
    // O sinal precisa de um lugar depois da data, que também pode ter hífens.
    texto.char_indices().filter(|(_, c)| matches!(c, '+' | '-' | '−')).find_map(|(i, c)| {
        let a = data(&texto[..i], hoje, mes_antes)?;
        let b = &texto[i + c.len_utf8()..];
        if c != '+' {
            if let Some(b) = data(b, hoje, mes_antes) {
                return Some(Resposta::Dias(a.numero() - b.numero()));
            }
        }
        let b = simples(b);
        let fim = b.find(|c: char| !c.is_ascii_digit()).unwrap_or(b.len());
        let n: i64 = b[..fim].parse().ok().filter(|n| *n <= 100_000)?;
        let n = if c == '+' { n } else { -n };
        let medida = b[fim..].trim();
        let d = match qual(medida, [t("dia dias semana semanas mês meses ano anos"), "day days week weeks month months year years"]) {
            None if medida.is_empty() => Data::do_numero(a.numero() + n),
            Some(0 | 1) => Data::do_numero(a.numero() + n),
            Some(2 | 3) => Data::do_numero(a.numero() + 7 * n),
            Some(4 | 5) => a.mais_meses(n),
            Some(6 | 7) => a.mais_meses(12 * n),
            _ => return None,
        };
        // Os anos que o Windows sabe escrever.
        (1601..=9999).contains(&d.ano).then_some(Resposta::Dia(d))
    })
}

/// Em que lugar das listas, na língua em uso ou em inglês, está a palavra. Ela já passou por `simples`.
fn qual(palavra: &str, listas: [&str; 2]) -> Option<usize> {
    listas.iter().find_map(|l| l.split(' ').position(|p| simples(p) == palavra))
}

fn data(s: &str, hoje: Data, mes_antes: bool) -> Option<Data> {
    let s = s.trim();
    if let Some(i) = qual(&simples(s), [t("ontem hoje amanhã"), "yesterday today tomorrow"]) {
        return Some(Data::do_numero(hoje.numero() + i as i64 - 1));
    }
    ['/', '-', '.'].into_iter().find_map(|sep| {
        let p: Vec<&str> = s.split(sep).collect();
        let [a, b, c] = p[..] else { return None };
        if p.iter().any(|p| !(1..=4).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let n = |s: &str| s.parse::<i64>().ok();
        let (ano, x, y) = match (a.len(), c.len()) {
            (4, _) => (n(a)?, n(b)?, n(c)?),
            (_, 4) if mes_antes && sep == '/' => (n(c)?, n(a)?, n(b)?),
            (_, 4) => (n(c)?, n(b)?, n(a)?),
            _ => return None,
        };
        let d = Data { ano, mes: x, dia: y };
        ((1601..=9999).contains(&ano) && (1..=12).contains(&x) && y >= 1 && Data::do_numero(d.numero()) == d).then_some(d)
    })
}

impl Data {
    /// Dias desde 1/1/1970. É a conta de calendário de Howard Hinnant, com o ano começando em março.
    fn numero(self) -> i64 {
        let a = if self.mes <= 2 { self.ano - 1 } else { self.ano };
        let era = a.div_euclid(400);
        let do_ano = (153 * ((self.mes + 9) % 12) + 2) / 5 + self.dia - 1;
        let da_era = a.rem_euclid(400) * 365 + a.rem_euclid(400) / 4 - a.rem_euclid(400) / 100 + do_ano;
        era * 146_097 + da_era - 719_468
    }
    fn do_numero(n: i64) -> Data {
        let n = n + 719_468;
        let (era, da_era) = (n.div_euclid(146_097), n.rem_euclid(146_097));
        let ano = (da_era - da_era / 1460 + da_era / 36_524 - da_era / 146_096) / 365;
        let do_ano = da_era - (365 * ano + ano / 4 - ano / 100);
        let m = (5 * do_ano + 2) / 153;
        let mes = if m < 10 { m + 3 } else { m - 9 };
        Data { ano: ano + era * 400 + i64::from(mes <= 2), mes, dia: do_ano - (153 * m + 2) / 5 + 1 }
    }
    /// 31 de janeiro mais um mês é o último dia de fevereiro.
    fn mais_meses(self, n: i64) -> Data {
        let m = self.ano * 12 + self.mes - 1 + n;
        let primeiro = |m: i64| Data { ano: m.div_euclid(12), mes: m.rem_euclid(12) + 1, dia: 1 };
        let dias = primeiro(m + 1).numero() - primeiro(m).numero();
        Data { dia: self.dia.min(dias), ..primeiro(m) }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(ano: i64, mes: i64, dia: i64) -> Data {
        Data { ano, mes, dia }
    }

    #[test]
    fn contas_com_dias() {
        let hoje = d(2026, 12, 29);
        for (t, r) in [
            ("hoje + 90", Resposta::Dia(d(2027, 3, 29))),
            ("today+3", Resposta::Dia(d(2027, 1, 1))),
            ("hoje - 2 semanas", Resposta::Dia(d(2026, 12, 15))),
            ("amanhã + 1 dia", Resposta::Dia(d(2026, 12, 31))),
            ("31/01/2027 + 1 mês", Resposta::Dia(d(2027, 2, 28))),
            ("2024-02-29 + 1 ano", Resposta::Dia(d(2025, 2, 28))),
            ("25/12/2027 - hoje", Resposta::Dias(361)),
            ("2027-01-01 - 2026-12-31", Resposta::Dias(1)),
        ] {
            assert_eq!(conta(t, hoje, false), Some(r), "{t}");
        }
        assert_eq!(conta("12/25/2027 - today", hoje, true), Some(Resposta::Dias(361)));
        for t in ["", "hoje", "hoje +", "2026-12-25", "31/02/2027 + 1", "10 - 5", "10/5/2 + 1", "hoje + 5 maçãs", "hoje + 99999999999", "hoje * 2", "13/13/2027 - hoje"] {
            assert_eq!(conta(t, hoje, false), None, "{t}");
        }
    }

    #[test]
    fn numero_vai_e_volta() {
        assert_eq!((d(1970, 1, 1).numero(), d(2000, 3, 1).numero()), (0, 11_017));
        for n in (-134_000..2_900_000).step_by(37) {
            assert_eq!(Data::do_numero(n).numero(), n);
        }
    }

    #[test]
    fn o_windows_escreve() {
        assert!(calcular("hoje + 90").is_some_and(|s| s.contains("20")));
    }
}
