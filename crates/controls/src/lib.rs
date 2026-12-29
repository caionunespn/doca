//! Volume por programa, saídas de som, brilho, a música tocando, Wi-Fi e Bluetooth.
mod brightness;
mod music;
mod signal;
mod sound;
mod wireless;

use doca_types::{Bluetooth, ControlCommand, ControlState, Music, Volume, Wifi};
use signal::{Signal, END};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::System::Com::CoIncrementMTAUsage;

/// Pode demorar: chamar fora da thread da interface.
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

/// Pode demorar: chamar fora da thread da interface.
pub fn act(c: ControlCommand) {
    com();
    // Sem dispositivo, tela ou música não há o que mudar: o vigia conta o estado real.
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
        // Um fone desligado leva segundos para não responder, e o volume não pode esperar por ele.
        ControlCommand::ConnectBluetooth(id, sim) => drop(std::thread::spawn(move || wireless::connect_bluetooth(&id, sim))),
        ControlCommand::PlayPause | ControlCommand::Previous | ControlCommand::NextOne | ControlCommand::SwitchTo(_) => drop(music::act(&c)),
    }
}

/// Gira o volume do programa que tem um destes nomes (AUMID ou caminho do executável), em passos de 2%. Devolve como
/// ficou, ou `None` se ele não está com o som aberto. Pode demorar: chamar fora da thread da interface.
pub fn run_program(names: &[String], steps: f32) -> Option<Volume> {
    com();
    sound::run_program(names, steps).ok().flatten()
}

/// Enquanto existir, `notice` é chamado (de outra thread) com o estado novo, só quando ele muda.
/// O estado inicial também vem por `notice`, em partes, conforme cada uma é lida.
/// Soltar espera o aviso em curso acabar, então `notice` não pode esperar pela thread que solta.
pub struct Watcher {
    pieces: Vec<(Arc<Signal>, JoinHandle<()>)>,
}

pub fn watch(notice: impl Fn(ControlState) + Send + 'static) -> Watcher {
    com();
    let quad = Arc::new(Quad(Mutex::new((ControlState::default(), Instant::now(), Box::new(notice)))));
    // Cada parte tem a sua thread: um monitor ou um tocador lento não segura o volume.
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

/// Como o `Watcher`, só da música: soltar espera o aviso em curso acabar.
pub struct MusicWatcher {
    _watcher: Watcher,
}

/// `notice` é chamado (de outra thread) uma vez no começo e quando muda a música, a capa ou se está tocando.
/// `None` se nada diz o que toca. A posição é a do instante do aviso: mudança só nela não avisa.
pub fn watch_music(notice: impl Fn(Option<Music>) + Send + 'static) -> MusicWatcher {
    com();
    let pieces = piece("doca-so-musica", |signal| music::watch(signal, false, music::only_on_change(notice)));
    MusicWatcher { _watcher: Watcher { pieces: pieces.into_iter().collect() } }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.pieces.iter().for_each(|(s, _)| s.warn(END));
        // Solto de dentro do aviso, as outras threads podem estar esperando por ele: acabam sozinhas.
        let here = std::thread::current().id();
        if self.pieces.iter().all(|(_, t)| t.thread().id() != here) {
            for (_, t) in self.pieces.drain(..) {
                let _ = t.join();
            }
        }
    }
}

/// O último estado avisado, quando a música dele foi medida, e quem recebe.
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
    /// O aviso sai com a trava presa: um de cada vez, e quem espera avisa só o estado mais novo.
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

/// Deixa o COM pronto para qualquer thread do processo, sem mudar o modo da thread de quem chama.
fn com() {
    static ONCE_ONLY: std::sync::Once = std::sync::Once::new();
    ONCE_ONLY.call_once(|| {
        // Se falhar, as chamadas seguintes devolvem erro e o campo fica vazio.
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
