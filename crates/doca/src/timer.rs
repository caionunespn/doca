//! The dock's timer and pomodoro. The time comes from the caller.
use doca_types::Timer;
use std::time::{Duration, Instant};

const WORK: Duration = Duration::from_secs(25 * 60);
const REST_TIME: Duration = Duration::from_secs(5 * 60);

pub struct Countdown {
    total: Duration,
    /// How much is left, and since when it's been counting; `None` when stopped.
    left_over: Duration,
    since: Option<Instant>,
    pomodoro: bool,
    rest_time: bool,
}

impl Countdown {
    pub fn new_one(seconds: u32, now: Instant) -> Countdown {
        let total = Duration::from_secs(u64::from(seconds.max(1)));
        Countdown { total, left_over: total, since: Some(now), pomodoro: false, rest_time: false }
    }
    pub fn pomodoro(now: Instant) -> Countdown {
        Countdown { total: WORK, left_over: WORK, since: Some(now), pomodoro: true, rest_time: false }
    }
    fn missing(&self, now: Instant) -> Duration {
        self.left_over.saturating_sub(self.since.map_or(Duration::ZERO, |d| now.saturating_duration_since(d)))
    }
    pub fn pause_resume(&mut self, now: Instant) {
        self.left_over = self.missing(now);
        self.since = if self.since.is_some() { None } else { Some(now) };
    }
    /// Returns whether a count just reached the end. Pomodoro chains into the next.
    pub fn step(&mut self, now: Instant) -> bool {
        if self.since.is_none() || !self.missing(now).is_zero() {
            return false;
        }
        if self.pomodoro {
            self.rest_time = !self.rest_time;
            self.total = if self.rest_time { REST_TIME } else { WORK };
            (self.left_over, self.since) = (self.total, Some(now));
        } else {
            (self.left_over, self.since) = (Duration::ZERO, None);
        }
        true
    }
    pub fn counting(&self) -> bool {
        self.since.is_some()
    }
    pub fn see(&self, now: Instant) -> Timer {
        let missing = self.missing(now);
        let ended = missing.is_zero() && self.since.is_none();
        // Rounds up: starts at the full number and only shows zero at the end.
        Timer { left_over: missing.as_millis().div_ceil(1000) as u32, total: self.total.as_secs() as u32, paused: self.since.is_none() && !ended, ended, rest_time: self.rest_time }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_pauses_and_ends() {
        let t0 = Instant::now();
        let at_place = |s| t0 + Duration::from_secs(s);
        let mut c = Countdown::new_one(60, t0);
        assert_eq!((c.see(t0).left_over, c.see(at_place(20)).left_over), (60, 40));
        c.pause_resume(at_place(20));
        assert!(!c.step(at_place(500)) && c.see(at_place(500)).paused && c.see(at_place(500)).left_over == 40);
        c.pause_resume(at_place(500));
        assert!(!c.step(at_place(539)) && c.step(at_place(541)) && !c.step(at_place(542)));
        assert!(c.see(at_place(600)).ended && !c.see(at_place(600)).paused && !c.counting());
    }

    #[test]
    fn pomodoro_chains_work_and_rest() {
        let t0 = Instant::now();
        let at_place = |m: u64| t0 + Duration::from_secs(m * 60);
        let mut c = Countdown::pomodoro(t0);
        assert!(c.step(at_place(25)) && c.see(at_place(25)).rest_time && c.see(at_place(26)).left_over == 240);
        assert!(c.step(at_place(30)) && !c.see(at_place(30)).rest_time && c.see(at_place(30)).total == 1500 && c.counting());
    }
}
