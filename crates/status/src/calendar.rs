//! The calendar math. Weekday: 0 is Sunday.
use doca_i18n::{t, tf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, ENUM_DATE_FORMATS_FLAGS, LOCALE_IFIRSTDAYOFWEEK, LOCALE_SMONTHDAY};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
pub const DAYS: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Month {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
}

impl Month {
    pub fn floor_level(self, n: i32) -> Month {
        let t = self.year * 12 + self.month as i32 - 1 + n;
        Month { year: t.div_euclid(12), month: t.rem_euclid(12) as u32 + 1 }
    }
    pub fn days(self) -> u32 {
        let a = self.year;
        match self.month {
            2 if a % 4 == 0 && (a % 100 != 0 || a % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    /// The weekday of day 1, using Sakamoto's method.
    pub fn starts(self) -> u32 {
        let a = if self.month < 3 { self.year - 1 } else { self.year };
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][self.month as usize - 1];
        (a + a.div_euclid(4) - a.div_euclid(100) + a.div_euclid(400) + t + 1).rem_euclid(7) as u32
    }
    pub fn name(self) -> String {
        tf("{} de {}", &[&t(MONTHS[self.month as usize - 1]), &self.year])
    }
    /// Six weeks from `start`: the day, and whether it belongs to this month.
    pub fn grid(self, start: u32) -> [(u32, bool); 42] {
        let before = (self.starts() + 7 - start) % 7;
        let (n, n_before) = (self.days(), self.floor_level(-1).days());
        std::array::from_fn(|i| {
            let i = i as u32;
            if i < before {
                (n_before - before + i + 1, false)
            } else if i - before < n {
                (i - before + 1, true)
            } else {
                (i - before - n + 1, false)
            }
        })
    }
}

/// How this region writes today, in full.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// "31".
    pub day: String,
    /// "quinta-feira".
    pub weekday: String,
    /// "dezembro".
    pub month: String,
    /// "quinta-feira, 31 de dezembro".
    pub whole: String,
}

pub fn written() -> Written {
    let now = unsafe { GetLocalTime() };
    let region = HSTRING::from(doca_i18n::region());
    let day_and_month = crate::text(|b| unsafe { GetLocaleInfoEx(&region, LOCALE_SMONTHDAY, Some(b)) });
    let day_and_month = if day_and_month.is_empty() { "d MMMM".into() } else { day_and_month };
    let whole = if day_and_month.contains(['月', '월']) { format!("{day_and_month} dddd") } else { format!("dddd, {day_and_month}") };
    let write = |format: &str| crate::text(|b| unsafe { GetDateFormatEx(&region, ENUM_DATE_FORMATS_FLAGS(0), Some(&now), &HSTRING::from(format), Some(b), PCWSTR::null()) });
    Written { day: now.wDay.to_string(), weekday: write("dddd"), month: write("MMMM"), whole: write(&whole) }
}

pub fn today() -> (Month, u32) {
    let t = unsafe { GetLocalTime() };
    (Month { year: t.wYear as i32, month: (t.wMonth as u32).clamp(1, 12) }, t.wDay as u32)
}

/// The day the week starts on in the person's settings.
pub fn start() -> u32 {
    let mut b = [0u16; 4];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut b)) };
    of_windows_ui(if n > 0 { b[0] } else { b'6' as u16 })
}

/// Windows counts from Monday.
fn of_windows_ui(c: u16) -> u32 {
    ((c as u32).wrapping_sub(b'0' as u32).min(6) + 1) % 7
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn m(year: i32, month: u32) -> Month {
        Month { year, month }
    }
    #[test]
    fn months_and_leap_years() {
        assert_eq!([m(2024, 2), m(2026, 2), m(1900, 2), m(2000, 2), m(2026, 4), m(2026, 12)].map(Month::days), [29, 28, 28, 29, 30, 31]);
        assert_eq!(m(2026, 12).floor_level(1), m(2027, 1));
        assert_eq!(m(2026, 1).floor_level(-1), m(2025, 12));
        assert_eq!(m(2026, 5).floor_level(-17), m(2024, 12));
        assert_eq!(m(2026, 3).name(), "março de 2026");
    }
    #[test]
    fn everything_has_a_translation() {
        let remaining: Vec<_> = MONTHS.iter().chain(&DAYS).filter(|s| !doca_i18n::missing(s).is_empty()).collect();
        assert!(remaining.is_empty(), "{remaining:?}");
    }
    #[test]
    fn weekday() {
        // 2026-12-1 Tuesday, 2024-2-1 Thursday, 2000-1-1 Saturday, 2026-2-1 Sunday.
        assert_eq!([m(2026, 12), m(2024, 2), m(2000, 1), m(2026, 2)].map(Month::starts), [2, 4, 6, 0]);
    }
    #[test]
    fn the_grid_follows_start() {
        let g = m(2026, 12).grid(0);
        assert_eq!(&g[..4], [(29, false), (30, false), (1, true), (2, true)]);
        assert_eq!((g[32], g[33]), ((31, true), (1, false)));
        assert_eq!(&m(2026, 12).grid(1)[..2], [(30, false), (1, true)]);
        // Starts on the day itself: no days from the previous month.
        assert_eq!(m(2026, 2).grid(0)[0], (1, true));
        assert_eq!(m(2026, 2).grid(1)[0], (26, false));
        for start in 0..7 {
            assert_eq!(m(2024, 2).grid(start).iter().filter(|d| d.1).count(), 29);
        }
    }
    #[test]
    fn windows_start() {
        assert_eq!(b"056".map(|c| of_windows_ui(c as u16)), [1, 6, 0]);
        assert!(start() < 7);
    }
}
