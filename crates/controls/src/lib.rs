//! Per-program volume, sound outputs, brightness, the music playing, Wi-Fi, Bluetooth and the external disks.
mod battery;
mod brightness;
mod drives;
mod music;
mod signal;
mod sound;
mod wireless;

pub use drives::{drives, eject};

use doca_types::{Bluetooth, ControlCommand, ControlState, Music, Volume, Wifi};
use signal::{Signal, END};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::System::Com::CoIncrementMTAUsage;

/// May take a while: call off the UI thread.
pub fn read() -> ControlState {
    com();
    let l = sound::read();
    ControlState {
        outputs: l.outputs,
        inputs: l.inputs,
        programs: l.programs,
        volume: l.volume,
        mic: l.mic,
        brightness: brightness::read(),
        music: music::read(),
        wifi: wireless::read_wifi(&Arc::default()),
        bluetooth: wireless::read_bluetooth(&Arc::default()),
    }
}

/// The connected Bluetooth devices that say their charge, from 0 to 100. May take a while: call off the UI thread.
pub fn device_charges() -> Vec<(String, u8)> {
    com();
    let v = wireless::read_bluetooth(&Default::default()).map(|b| b.devices).unwrap_or_default();
    v.into_iter().filter(|d| d.connected).filter_map(|d| Some((d.name, d.battery?))).collect()
}

/// May take a while: call off the UI thread.
pub fn act(c: ControlCommand) {
    com();
    // With no device, screen or music there is nothing to change: the watcher reports the real state.
    match c {
        ControlCommand::Volume(n) => doca_status::set_volume(n),
        ControlCommand::ToggleMute => doca_status::toggle_mute(),
        ControlCommand::UseOutput(id) => drop(sound::use_output(&id)),
        ControlCommand::Mic(n) => sound::set_mic(n),
        ControlCommand::ToggleMicMute => sound::toggle_mic_mute(),
        ControlCommand::SilenceMics(sim) => drop(sound::silence_mics(sim)),
        ControlCommand::UseInput(id) => drop(sound::use_input(&id)),
        ControlCommand::ProgramVolume(id, n) => drop(sound::program_volume(&id, n)),
        ControlCommand::ProgramMuted(id) => drop(sound::program_muted(&id)),
        ControlCommand::Brightness(n) => brightness::set_value(n),
        ControlCommand::TurnOnWifi(sim) => wireless::turn_on_wifi(sim),
        ControlCommand::ConnectWifi(profile) => wireless::connect_wifi(&profile),
        ControlCommand::DisconnectWifi => wireless::disconnect_wifi(),
        ControlCommand::TurnOnBluetooth(sim) => wireless::turn_on_bluetooth(sim),
        // A powered-off headset takes seconds to not answer, and the volume can't wait for it.
        ControlCommand::ConnectBluetooth(id, sim) => drop(std::thread::spawn(move || wireless::connect_bluetooth(&id, sim))),
        ControlCommand::PlayPause | ControlCommand::Previous | ControlCommand::NextOne | ControlCommand::SwitchTo(_) => drop(music::act(&c)),
    }
}

/// Turns the volume of the program that has one of these names (AUMID or executable path), in 2% steps. Returns how it
/// ended up, or `None` if it doesn't have sound open. May take a while: call off the UI thread.
pub fn run_program(names: &[String], steps: f32) -> Option<Volume> {
    com();
    sound::run_program(names, steps).ok().flatten()
}

/// While it exists, `notice` is called (from another thread) with the new state, only when it changes. The initial
/// state also comes through `notice`, in parts, as each one is read. Dropping waits for the notification in progress
/// to finish, so `notice` must not wait on the dropping thread.
pub struct Watcher {
    pieces: Vec<(Arc<Signal>, JoinHandle<()>)>,
}

pub fn watch(notice: impl Fn(ControlState) + Send + 'static) -> Watcher {
    com();
    let quad = Arc::new(Quad(Mutex::new((ControlState::default(), Instant::now(), Box::new(notice)))));
    // Each part has its own thread: a slow monitor or player doesn't hold up the volume.
    let pieces: [(&str, fn(&Arc<Signal>, &Quad)); 5] = [
        ("doca-som", sound::watch),
        ("doca-musica", |s, q| music::watch(s, true, |m| q.music(m))),
        ("doca-brilho", brightness::watch),
        ("doca-wifi", wireless::watch_wifi),
        ("doca-bluetooth", wireless::watch_bluetooth),
    ];
    let pieces = pieces.into_iter().filter_map(|(name, run_loop)| {
        let quad = quad.clone();
        piece(name, move |signal| run_loop(signal, &quad))
    });
    Watcher { pieces: pieces.collect() }
}

fn piece(name: &str, run_loop: impl FnOnce(&Arc<Signal>) + Send + 'static) -> Option<(Arc<Signal>, JoinHandle<()>)> {
    let signal = Arc::new(Signal::default());
    let hers = signal.clone();
    let thread = std::thread::Builder::new().name(name.into()).spawn(move || run_loop(&hers)).ok()?;
    Some((signal, thread))
}

/// Like `Watcher`, only for music: dropping waits for the notification in progress to finish.
pub struct MusicWatcher {
    _watcher: Watcher,
}

/// `notice` is called (from another thread) once at the start and when the music, the cover or the playing state changes.
/// `None` if nothing says what is playing. The position is the one at the time of the notification: a change in it alone doesn't notify.
pub fn watch_music(notice: impl Fn(Option<Music>) + Send + 'static) -> MusicWatcher {
    com();
    let pieces = piece("doca-so-musica", |signal| music::watch(signal, false, music::only_on_change(notice)));
    MusicWatcher { _watcher: Watcher { pieces: pieces.into_iter().collect() } }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.pieces.iter().for_each(|(s, _)| s.warn(END));
        // Dropped from inside the notification, the other threads may be waiting on it: they finish on their own.
        let here = std::thread::current().id();
        if self.pieces.iter().all(|(_, t)| t.thread().id() != here) {
            for (_, t) in self.pieces.drain(..) {
                let _ = t.join();
            }
        }
    }
}

/// The last state reported, when its music was measured, and who receives it.
struct Quad(Mutex<(ControlState, Instant, Box<dyn Fn(ControlState) + Send>)>);

impl Quad {
    fn sound(&self, l: sound::Reading) {
        self.switch(|c, _| {
            let fresh = ControlState { outputs: l.outputs, inputs: l.inputs, programs: l.programs, volume: l.volume, mic: l.mic, ..c.clone() };
            let changed = *c != fresh;
            *c = fresh;
            changed
        });
    }
    fn brightness(&self, brightness: Option<f32>) {
        self.switch(|c, _| std::mem::replace(&mut c.brightness, brightness) != brightness);
    }
    fn wifi(&self, wifi: Option<Wifi>) {
        self.switch(|c, _| {
            let was = std::mem::replace(&mut c.wifi, wifi);
            was != c.wifi
        });
    }
    fn bluetooth(&self, bluetooth: Option<Bluetooth>) {
        self.switch(|c, _| {
            let was = std::mem::replace(&mut c.bluetooth, bluetooth);
            was != c.bluetooth
        });
    }
    fn music(&self, music: Option<Music>) {
        self.switch(|c, measurement| {
            let changed = music::changed(c.music.as_ref(), music.as_ref(), measurement.elapsed().as_secs_f32());
            if changed {
                (c.music, *measurement) = (music, Instant::now());
            }
            changed
        });
    }
    /// The notification goes out with the lock held: one at a time, and whoever waits reports only the newest state.
    fn switch(&self, change: impl FnOnce(&mut ControlState, &mut Instant) -> bool) {
        let mut q = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (state, measurement, notice) = &mut *q;
        if change(state, measurement) {
            let mut now = state.clone();
            if let Some(m) = &mut now.music {
                m.position = music::early(m, measurement.elapsed().as_secs_f32());
            }
            notice(now);
        }
    }
}

/// Gets COM ready for any thread in the process, without changing the caller thread's mode.
fn com() {
    static ONCE_ONLY: std::sync::Once = std::sync::Once::new();
    ONCE_ONLY.call_once(|| {
        // If it fails, the following calls return an error and the field stays empty.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_only_on_change_and_with_the_position_of_now() {
        let (sender, receives) = std::sync::mpsc::channel();
        let q = Quad(Mutex::new((ControlState::default(), Instant::now(), Box::new(move |c| drop(sender.send(c))))));
        q.brightness(None);
        q.music(None);
        assert!(receives.try_recv().is_err());
        let m = Music { title: "a".into(), artist: String::new(), cover: None, playing: true, position: 10., duration: 60., can_go_back: false, can_advance: false };
        q.music(Some(m.clone()));
        assert!((receives.try_recv().unwrap().music.unwrap().position - 10.).abs() < 0.2);
        q.0.lock().unwrap().1 -= std::time::Duration::from_secs(5);
        q.music(Some(Music { position: 15.1, ..m }));
        assert!(receives.try_recv().is_err());
        q.sound(sound::Reading { volume: Some(Volume { level: 0.5, muted: false }), ..Default::default() });
        assert!((receives.try_recv().unwrap().music.unwrap().position - 15.).abs() < 0.2);
        q.sound(sound::Reading { volume: Some(Volume { level: 0.5, muted: false }), ..Default::default() });
        assert!(receives.try_recv().is_err());
    }
}
