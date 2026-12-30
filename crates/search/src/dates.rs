//! Math with days: "hoje + 90", "25/12/2026 - hoje".
use crate::simplify;
use doca_i18n::{region, t, tf};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, DATE_LONGDATE, LOCALE_SSHORTDATE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows_core::{HSTRING, PCWSTR};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Date {
    year: i64,
    month: i64,
    day: i64,
}

#[derive(Debug, PartialEq)]
enum Answer {
    Day(Date),
    Days(i64),
}

pub fn calculate(text: &str) -> Option<String> {
    let now = unsafe { GetLocalTime() };
    let today = Date { year: now.wYear.into(), month: now.wMonth.into(), day: now.wDay.into() };
    match calc(text, today, month_first())? {
        Answer::Day(d) => write_out(d),
        Answer::Days(1) => Some(t("1 dia").into()),
        Answer::Days(n) => Some(tf("{} dias", &[&n])),
    }
}

/// Whether the person writes the month before the day, as in the United States.
fn month_first() -> bool {
    let mut b = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(&HSTRING::from(region()), LOCALE_SSHORTDATE, Some(&mut b)) };
    b[..n.max(0) as usize].iter().find(|c| matches!(**c as u8, b'd' | b'M')) == Some(&(b'M' as u16))
}

fn write_out(d: Date) -> Option<String> {
    let t = SYSTEMTIME { wYear: d.year as u16, wMonth: d.month as u16, wDay: d.day as u16, ..Default::default() };
    let mut b = [0u16; 128];
    let n = unsafe { GetDateFormatEx(&HSTRING::from(region()), DATE_LONGDATE, Some(&t), PCWSTR::null(), Some(&mut b), PCWSTR::null()) };
    (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
}

fn calc(text: &str, today: Date, month_first: bool) -> Option<Answer> {
    let text = text.trim();
    // The sign needs a spot after the date, which may also have hyphens.
    text.char_indices().filter(|(_, c)| matches!(c, '+' | '-' | '−')).find_map(|(i, c)| {
        let a = date(&text[..i], today, month_first)?;
        let b = &text[i + c.len_utf8()..];
        if c != '+' {
            if let Some(b) = date(b, today, month_first) {
                return Some(Answer::Days(a.number() - b.number()));
            }
        }
        // `simplify` would lose a second sign, and the answer would be the opposite one.
        if !b.trim_start().starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let b = simplify(b);
        let end = b.find(|c: char| !c.is_ascii_digit()).unwrap_or(b.len());
        let n: i64 = b[..end].parse().ok().filter(|n| *n <= 100_000)?;
        let n = if c == '+' { n } else { -n };
        let measurement = b[end..].trim();
        let d = match which(measurement, [t("dia dias semana semanas mês meses ano anos"), "day days week weeks month months year years"]) {
            None if measurement.is_empty() => Date::from_number(a.number() + n),
            Some(0 | 1) => Date::from_number(a.number() + n),
            Some(2 | 3) => Date::from_number(a.number() + 7 * n),
            Some(4 | 5) => a.plus_months(n),
            Some(6 | 7) => a.plus_months(12 * n),
            _ => return None,
        };
        // The years Windows can write.
        (1601..=9999).contains(&d.year).then_some(Answer::Day(d))
    })
}

/// Where in the lists, in the current language or in English, the word is. It has already been through `simplify`.
fn which(word: &str, listings: [&str; 2]) -> Option<usize> {
    listings.iter().find_map(|l| l.split(' ').position(|p| simplify(p) == word))
}

fn date(s: &str, today: Date, month_first: bool) -> Option<Date> {
    let s = s.trim();
    if let Some(i) = which(&simplify(s), [t("ontem hoje amanhã"), "yesterday today tomorrow"]) {
        return Some(Date::from_number(today.number() + i as i64 - 1));
    }
    ['/', '-', '.'].into_iter().find_map(|sep| {
        let p: Vec<&str> = s.split(sep).collect();
        let [a, b, c] = p[..] else { return None };
        if p.iter().any(|p| !(1..=4).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let n = |s: &str| s.parse::<i64>().ok();
        let (year, x, y) = match (a.len(), c.len()) {
            (4, _) => (n(a)?, n(b)?, n(c)?),
            (_, 4) if month_first && sep == '/' => (n(c)?, n(a)?, n(b)?),
            (_, 4) => (n(c)?, n(b)?, n(a)?),
            _ => return None,
        };
        let d = Date { year, month: x, day: y };
        ((1601..=9999).contains(&year) && (1..=12).contains(&x) && y >= 1 && Date::from_number(d.number()) == d).then_some(d)
    })
}

impl Date {
    /// Days since 1/1/1970. This is Howard Hinnant's calendar math, with the year starting in March.
    fn number(self) -> i64 {
        let a = if self.month <= 2 { self.year - 1 } else { self.year };
        let was = a.div_euclid(400);
        let of_year = (153 * ((self.month + 9) % 12) + 2) / 5 + self.day - 1;
        let of_era = a.rem_euclid(400) * 365 + a.rem_euclid(400) / 4 - a.rem_euclid(400) / 100 + of_year;
        was * 146_097 + of_era - 719_468
    }
    fn from_number(n: i64) -> Date {
        let n = n + 719_468;
        let (was, of_era) = (n.div_euclid(146_097), n.rem_euclid(146_097));
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let m = (5 * of_year + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        Date { year: year + was * 400 + i64::from(month <= 2), month, day: of_year - (153 * m + 2) / 5 + 1 }
    }
    /// January 31 plus one month is the last day of February.
    fn plus_months(self, n: i64) -> Date {
        let m = self.year * 12 + self.month - 1 + n;
        let first_item = |m: i64| Date { year: m.div_euclid(12), month: m.rem_euclid(12) + 1, day: 1 };
        let days = first_item(m + 1).number() - first_item(m).number();
        Date { day: self.day.min(days), ..first_item(m) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: i64, month: i64, day: i64) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn sums_with_days() {
        let today = d(2026, 12, 29);
        for (t, r) in [
            ("hoje + 90", Answer::Day(d(2027, 3, 29))),
            ("today+3", Answer::Day(d(2027, 1, 1))),
            ("hoje - 2 semanas", Answer::Day(d(2026, 12, 15))),
            ("amanhã + 1 dia", Answer::Day(d(2026, 12, 31))),
            ("31/01/2027 + 1 mês", Answer::Day(d(2027, 2, 28))),
            ("2024-02-29 + 1 ano", Answer::Day(d(2025, 2, 28))),
            ("25/12/2027 - hoje", Answer::Days(361)),
            ("2027-01-01 - 2026-12-31", Answer::Days(1)),
        ] {
            assert_eq!(calc(t, today, false), Some(r), "{t}");
        }
        assert_eq!(calc("12/25/2027 - today", today, true), Some(Answer::Days(361)));
        for t in [
            "",
            "hoje",
            "hoje +",
            "2026-12-25",
            "31/02/2027 + 1",
            "10 - 5",
            "10/5/2 + 1",
            "hoje + 5 maçãs",
            "hoje + 99999999999",
            "hoje * 2",
            "2026-12-29 + -2",
            "2026-12-29 - -2",
            "13/13/2027 - hoje",
        ] {
            assert_eq!(calc(t, today, false), None, "{t}");
        }
    }

    #[test]
    fn number_round_trips() {
        assert_eq!((d(1970, 1, 1).number(), d(2000, 3, 1).number()), (0, 11_017));
        for n in (-134_000..2_900_000).step_by(37) {
            assert_eq!(Date::from_number(n).number(), n);
        }
    }

    #[test]
    fn windows_writes_it() {
        assert!(calculate("hoje + 90").is_some_and(|s| s.contains("20")));
    }
}
