use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_core::Result;

pub const END: u32 = 1;
/// A WinRT operation finished.
const READY: u32 = 2;
pub const LEVEL: u32 = 4;
pub const ENDPOINT: u32 = 8;
pub const SESSION: u32 = 16;
pub const MEDIA_KIND: u32 = 32;
pub const TIME: u32 = 64;
pub const BRIGHTNESS: u32 = 128;
pub const WIRELESS: u32 = 256;

/// What changed since the last look. A thousand identical events take the same bit, so nothing piles up.
#[derive(Default)]
pub struct Signal(Mutex<u32>, Condvar);

impl Signal {
    pub fn warn(&self, bit: u32) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) |= bit;
        self.1.notify_all();
    }
    pub fn ended(&self) -> bool {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) & END != 0
    }
    /// Waits and consumes everything except `READY`. Zero if time ran out; `END` is never consumed.
    pub fn wait_until(&self, deadline: Option<Duration>) -> u32 {
        self.consume(!READY, deadline)
    }
    fn consume(&self, which_ones: u32, deadline: Option<Duration>) -> u32 {
        let which_ones = which_ones | END;
        let mut bits = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let until = deadline.map(|p| Instant::now() + p);
        while *bits & which_ones == 0 {
            bits = match until.map(|a| a.saturating_duration_since(Instant::now())) {
                None => self.1.wait(bits).unwrap_or_else(PoisonError::into_inner),
                Some(Duration::ZERO) => return 0,
                Some(left_over) => self.1.wait_timeout(bits, left_over).unwrap_or_else(PoisonError::into_inner).0,
            };
        }
        let have_come = *bits & which_ones;
        *bits &= !which_ones | END;
        have_come
    }
}

/// False if the other program doesn't answer in time or if the watcher was dropped.
pub fn wait_for(signal: &Arc<Signal>, on_end: impl FnOnce(Box<dyn FnOnce() + Send>) -> Result<()>) -> bool {
    let (sender, receives) = channel();
    let its_own = signal.clone();
    let registry = on_end(Box::new(move || {
        let _ = sender.send(());
        its_own.warn(READY);
    }));
    let until = Instant::now() + Duration::from_secs(3);
    while registry.is_ok() {
        // The bit may be from an earlier operation that was already given up on: the channel is what confirms.
        if receives.try_recv().is_ok() {
            return true;
        }
        let bits = signal.consume(READY, Some(until.saturating_duration_since(Instant::now())));
        if bits == 0 || bits & END != 0 {
            break;
        }
    }
    false
}

/// The result of a WinRT operation, as `Option`.
macro_rules! result_text {
    ($signal:expr, $operation:expr) => {{
        let operation = $operation;
        $crate::signal::wait_for($signal, |on_event| operation.when(move |_| on_event())).then(|| operation.GetResults().ok()).flatten()
    }};
}
pub(crate) use result_text;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_events_become_one_and_the_end_stays() {
        let s = Signal::default();
        (0..1000).for_each(|_| s.warn(LEVEL));
        s.warn(READY);
        assert_eq!(s.wait_until(None), LEVEL);
        assert_eq!(s.wait_until(Some(Duration::ZERO)), 0);
        assert_eq!(s.consume(READY, None), READY);
        s.warn(END);
        assert_eq!((s.wait_until(None), s.wait_until(None)), (END, END));
    }

    #[test]
    fn operation_done_and_watcher_released() {
        let s = Arc::new(Signal::default());
        assert!(wait_for(&s, |on_event| {
            let _: () = on_event();
            Ok(())
        }));
        s.warn(END);
        let mut kept = None;
        assert!(!wait_for(&s, |on_event| {
            let _: () = kept = Some(on_event);
            Ok(())
        }));
    }
}
