//! What the widgets can show, already read by others: nothing here asks Windows for anything but the time.
use doca_i18n::t;
use doca_status::calendar::{self, Month, Written};
use doca_types::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Points in the chart: one every three seconds, two minutes in all.
pub const POINTS: usize = 40;
/// A little less than the three seconds between readings: other news, like the volume, also arrives in between.
const SAMPLE: Duration = Duration::from_millis(2500);

#[derive(Clone, Debug)]
pub struct Data {
    pub status: Status,
    pub music: Option<Music>,
    /// When `music` arrived, to know where it is now.
    pub since: Instant,
    pub month: (Month, u32),
    pub written: Written,
    /// Processor and memory, the oldest first.
    pub history: [Vec<f32>; 2],
    /// When the last point went into the chart.
    sampled: Instant,
    /// Name and charge, from 0 to 100, of what is connected through Bluetooth.
    pub devices: Vec<(String, u8)>,
}

impl Data {
    pub fn now(status: Status) -> Data {
        let mut d = Data {
            status: Status::default(),
            music: None,
            since: Instant::now(),
            month: calendar::today(),
            written: calendar::written(),
            history: Default::default(),
            sampled: Instant::now(),
            devices: vec![],
        };
        d.status(status);
        d
    }
    pub fn status(&mut self, s: Status) {
        // The day turns with the clock, and the language can change.
        if s.hour != self.status.hour || s.date != self.status.date {
            (self.month, self.written) = (calendar::today(), calendar::written());
        }
        if self.history[0].is_empty() || self.sampled.elapsed() >= SAMPLE {
            self.sampled = Instant::now();
            for (v, n) in self.history.iter_mut().zip([s.usage.processor, s.usage.memory]) {
                if v.len() >= POINTS {
                    v.remove(0);
                }
                v.push(n);
            }
        }
        self.status = s;
    }
    pub fn music(&mut self, m: Option<Music>) {
        (self.music, self.since) = (m, Instant::now());
    }

    /// In seconds.
    fn position(&self) -> Option<f32> {
        let m = self.music.as_ref().filter(|m| m.duration > 0.0)?;
        let passed = if m.playing { self.since.elapsed().as_secs_f32() } else { 0.0 };
        Some((m.position + passed).clamp(0.0, m.duration))
    }

    pub fn level(&self, l: Level) -> Option<f32> {
        match l {
            Level::Battery => self.status.battery.as_ref().map(|b| b.charge),
            Level::Processor => Some(self.status.usage.processor),
            Level::Memory => Some(self.status.usage.memory),
            Level::Position => Some(self.position()? / self.music.as_ref()?.duration),
        }
    }

    pub fn series(&self, l: Level) -> &[f32] {
        match l {
            Level::Processor => &self.history[0],
            Level::Memory => &self.history[1],
            _ => &[],
        }
    }

    /// `Err` with what to say in its place, smaller.
    pub fn text(&self, d: Datum) -> Result<String, &'static str> {
        let percent = |v: f32| format!("{}%", (v * 100.0).round());
        let battery = self.status.battery.as_ref();
        Ok(match d {
            Datum::Hour => self.status.hour.clone(),
            Datum::Date => capital(&self.written.whole),
            Datum::Day => self.written.day.clone(),
            Datum::Weekday => self.written.weekday.clone(),
            Datum::Month => self.written.month.clone(),
            Datum::Battery => percent(battery.ok_or_else(|| t("Sem bateria"))?.charge),
            Datum::Charging => if battery.is_some_and(|b| b.charging) { t("Carregando") } else { "" }.into(),
            Datum::Processor => percent(self.status.usage.processor),
            Datum::Memory => percent(self.status.usage.memory),
            Datum::Title => self.music.as_ref().ok_or_else(|| t("Nada tocando"))?.title.clone(),
            Datum::Artist => self.music.as_ref().map(|m| m.artist.clone()).unwrap_or_default(),
            Datum::Position => self.position().map(|s| format!("{}:{:02}", s as u32 / 60, s as u32 % 60)).unwrap_or_default(),
        })
    }

    /// For the store and the tests.
    pub fn sample() -> Data {
        let status = Status { hour: "14:32".into(), battery: Some(Battery { charge: 0.78, charging: false }), usage: Usage { processor: 0.12, memory: 0.46 }, ..Default::default() };
        let cover: Vec<u8> = (0..64 * 64).flat_map(|i| [90 + (i / 64) as u8 * 2, 60 + (i % 64) as u8, 200 - (i / 64) as u8 * 2, 255]).collect();
        let wave = |base: f32, s: f32| (0..POINTS).map(|i| base + 0.10 * (i as f32 * 0.55 + s).sin() + 0.07 * (i as f32 * 1.4 + s * 2.0).sin()).collect();
        Data {
            status,
            music: Some(Music {
                title: "Mata adentro".into(),
                artist: "Clara Vento".into(),
                cover: Some(Arc::new(Image { width: 64, height: 64, bgra: cover })),
                playing: true,
                position: 74.0,
                duration: 195.0,
                can_go_back: true,
                can_advance: true,
            }),
            since: Instant::now(),
            sampled: Instant::now(),
            month: (Month { year: 2026, month: 12 }, 31),
            written: Written { day: "31".into(), weekday: "quinta-feira".into(), month: "dezembro".into(), whole: "quinta-feira, 31 de dezembro".into() },
            history: [wave(0.22, 1.0), wave(0.46, 3.0)],
            devices: vec![(t("Fone").into(), 64), (t("Mouse").into(), 40), (t("Teclado").into(), 91)],
        }
    }
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|a| a.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_notices_in_a_row_are_one_point_in_the_chart() {
        let mut d = Data::now(Status::default());
        (0..30).for_each(|_| d.status(Status::default()));
        assert_eq!(d.history[0].len(), 1);
        d.sampled -= SAMPLE;
        d.status(Status::default());
        assert_eq!(d.history[0].len(), 2);
    }
}
