//! Hora, rede, bateria, volume, o teclado e quem usa o microfone e a câmera.
mod in_use;
mod keyboard;

pub use keyboard::use_it as use_keyboard;

use doca_types::{Battery, Keyboard, Network, Status, Usage, Volume};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Networking::Connectivity::{ConnectionProfile, NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Foundation::{PROPERTYKEY, SYSTEMTIME};
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, LOCALE_SMONTHDAY, TIME_NOSECONDS};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    eConsole, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoIncrementMTAUsage, CLSCTX_ALL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows_core::{implement, Result, HSTRING, PCWSTR};

/// Bateria e uso são conferidos nesse passo; também é o máximo que o relógio fica errado se a hora mudar.
const STEP: Duration = Duration::from_secs(3);
/// Perguntar pela rede é quase todo o custo de uma leitura. O Windows avisa quando ela muda; só a força do sinal, não.
const PASSO_DA_REDE: Duration = Duration::from_secs(15);

pub fn read() -> Status {
    read_with(output().ok().as_ref(), &mut SlowReads::fresh())
}

/// O que muda pouco e custa mais a ler, guardado entre uma leitura e outra.
struct SlowReads {
    in_use: Option<in_use::Usage>,
    keyboard: Option<Keyboard>,
    network: Option<(Instant, Network)>,
    /// Quantas leituras faltam para conferir os teclados instalados.
    missing: u32,
}

impl SlowReads {
    fn fresh() -> SlowReads {
        SlowReads { in_use: in_use::Usage::fresh(), keyboard: None, network: None, missing: 0 }
    }
    fn network(&mut self) -> Network {
        match self.network {
            Some((when, r)) if when.elapsed() < PASSO_DA_REDE => r,
            _ => self.network.insert((Instant::now(), network())).1,
        }
    }
    fn keyboard(&mut self) -> Option<Keyboard> {
        self.missing = match self.missing.checked_sub(1) {
            Some(n) => n,
            None => {
                let fresh_ones = keyboard::installed();
                if fresh_ones.as_ref().map(|t| &t.everything) != self.keyboard.as_ref().map(|t| &t.everything) {
                    self.keyboard = fresh_ones;
                }
                20
            }
        };
        self.current_only();
        self.keyboard.clone()
    }
    /// Devolve se mudou.
    fn current_only(&mut self) -> bool {
        let Some(t) = &mut self.keyboard else { return false };
        let now = keyboard::in_front().and_then(|h| t.everything.iter().position(|e| e.id == h)).unwrap_or(t.current);
        std::mem::replace(&mut t.current, now) != now
    }
}

/// De 0 a 1. Com o som parado há um tempo, o Windows acorda o dispositivo e isto pode segurar quem chama por até 1/3 s.
pub fn set_volume(level: f32) {
    if level.is_nan() {
        return;
    }
    let level = level.clamp(0.0, 1.0);
    let Ok(s) = output() else { return };
    unsafe {
        // Sem dispositivo ou com ele sumindo agora não há o que mudar: o vigia conta o estado real.
        if s.SetMasterVolumeLevelScalar(level, std::ptr::null()).is_ok() && level > 0.0 {
            let _ = s.SetMute(false, std::ptr::null());
        }
    }
}

pub fn toggle_mute() {
    let Ok(s) = output() else { return };
    unsafe {
        if let Ok(muted) = s.GetMute() {
            let _ = s.SetMute(!muted.as_bool(), std::ptr::null());
        }
    }
}

/// Enquanto existir, `notice` é chamado (de outra thread) com o estado novo, só quando ele muda.
/// Soltar espera o aviso em curso acabar, então `notice` não pode esperar pela thread que solta.
pub struct Watcher {
    outbox: Sender<Event>,
    thread: Option<JoinHandle<()>>,
}

pub fn watch(notice: impl Fn(Status) + Send + 'static) -> Watcher {
    // Lido aqui, e não na thread, para que nada mude sem aviso depois que esta função volta.
    let initial = read();
    let (outbox, receives) = channel();
    let for_events = outbox.clone();
    let thread = std::thread::Builder::new().name("doca-status".into()).spawn(move || {
        let mut current = initial;
        let mut slow_reads = SlowReads::fresh();
        let _endpoints = EndpointWatch::fresh(for_events.clone());
        let _network = AvisoDaRede::fresh(for_events.clone());
        let mut listener = Listener::fresh(for_events.clone());
        loop {
            let fresh = read_with(listener.as_ref().map(|o| &o.output), &mut slow_reads);
            // O dispositivo sumiu ou o serviço de áudio reiniciou: tenta de novo no próximo passo.
            if fresh.volume.is_none() {
                listener = None;
            }
            if switch(fresh, &mut current) {
                notice(current.clone());
            }
            let now = unsafe { GetLocalTime() };
            let next_one = Instant::now() + STEP.min(until_the_minute(now.wSecond, now.wMilliseconds));
            let has_keyboard = slow_reads.keyboard.is_some();
            let delay = || {
                let missing = next_one.saturating_duration_since(Instant::now());
                receives.recv_timeout(if has_keyboard { missing.min(keyboard::STEP) } else { missing })
            };
            let mut event = delay();
            // Arrastar o volume gera dezenas de eventos: só o volume é relido, sem tocar na rede nem adiar o relógio.
            // O teclado também é conferido sozinho, mais vezes que o resto.
            while matches!(event, Ok(Event::Volume) | Err(RecvTimeoutError::Timeout)) && Instant::now() < next_one {
                let mut fresh = current.clone();
                if event.is_ok() {
                    fresh.volume = listener.as_ref().and_then(|o| read_volume(&o.output));
                    if fresh.volume.is_none() {
                        break;
                    }
                } else if slow_reads.current_only() {
                    fresh.keyboard = slow_reads.keyboard.clone();
                }
                if switch(fresh, &mut current) {
                    notice(current.clone());
                }
                event = delay();
            }
            match event {
                Ok(Event::End) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Event::Network) => slow_reads.network = None,
                Ok(Event::Endpoint) => listener = Listener::fresh(for_events.clone()),
                _ if listener.is_none() => listener = Listener::fresh(for_events.clone()),
                _ => {}
            }
        }
    });
    Watcher { outbox, thread: thread.ok() }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.outbox.send(Event::End);
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

enum Event {
    Volume,
    Network,
    Endpoint,
    End,
}

fn switch(fresh: Status, current: &mut Status) -> bool {
    let changed = *current != fresh;
    *current = fresh;
    changed
}

/// Os fusos são de minutos inteiros, então a virada local é a virada do relógio do sistema.
fn until_the_minute(second: u16, millisecond: u16) -> Duration {
    let passed = u64::from(second) * 1000 + u64::from(millisecond);
    Duration::from_millis(60_000u64.saturating_sub(passed).max(1))
}

fn read_with(output: Option<&IAudioEndpointVolume>, slow_reads: &mut SlowReads) -> Status {
    let now = unsafe { GetLocalTime() };
    let (mic, camera) = slow_reads.in_use.as_mut().map(in_use::Usage::read).unwrap_or_default();
    Status { hour: hour(&now), date: date(&now), network: slow_reads.network(), battery: battery(), volume: output.and_then(read_volume), usage: usage(), keyboard: slow_reads.keyboard(), mic, camera }
}

/// O processador desde a leitura anterior, e a memória agora.
fn usage() -> Usage {
    // Ocupado e total na leitura anterior, e o resultado dela.
    static BEFORE: Mutex<(u64, u64, f32)> = Mutex::new((0, 0, 0.0));
    let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut idle, mut kernel_time, mut user_time) = Default::default();
    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel_time), Some(&mut user_time)) }.is_ok() {
        let n = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        // O tempo de núcleo já inclui o ocioso.
        let total = n(kernel_time) + n(user_time);
        let busy = total.saturating_sub(n(idle));
        // Meio segundo por núcleo não dá uma média que preste.
        if total.saturating_sub(before.1) > 5_000_000 {
            let piece = busy.saturating_sub(before.0) as f32 / (total - before.1) as f32;
            *before = (busy, total, if before.1 == 0 { 0.0 } else { piece });
        }
    }
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let memory = unsafe { GlobalMemoryStatusEx(&mut m) }.map_or(0.0, |()| m.dwMemoryLoad as f32 / 100.0);
    Usage { processor: stair(before.2), memory: stair(memory) }
}

/// De 2 em 2%, para o computador parado não ficar redesenhando a dock.
fn stair(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 50.0).round() / 50.0
}

fn text(fill_in: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut b = [0u16; 128];
    let n = fill_in(&mut b);
    // O total devolvido conta o zero final; 0 é erro.
    String::from_utf16_lossy(&b[..(n.max(1) as usize - 1).min(b.len())])
}

fn hour(t: &SYSTEMTIME) -> String {
    text(|b| unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(b)) })
}

fn date(t: &SYSTEMTIME) -> String {
    let region = HSTRING::from(doca_i18n::region());
    let day_and_month = text(|b| unsafe { GetLocaleInfoEx(&region, LOCALE_SMONTHDAY, Some(b)) });
    let format_id = HSTRING::from(date_format(&day_and_month));
    text(|b| unsafe { GetDateFormatEx(&region, ENUM_DATE_FORMATS_FLAGS(0), Some(t), &format_id, Some(b), PCWSTR::null()) })
}

/// O "dia e mês" do idioma ("d 'de' MMMM") com o mês curto e o dia da semana na frente.
fn date_format(day_and_month: &str) -> String {
    let day_and_month = if day_and_month.is_empty() { "d MMM" } else { day_and_month };
    // Em japonês, chinês e coreano o dia da semana vem depois.
    if day_and_month.contains(['月', '월']) {
        return format!("{day_and_month} ddd");
    }
    format!("ddd, {}", day_and_month.replace("MMMM", "MMM"))
}

fn network() -> Network {
    com();
    let internet = NetworkInformation::GetInternetConnectionProfile().ok();
    if let Some(r) = internet.as_ref().and_then(kind) {
        return r;
    }
    // Sem internet, ou por VPN: vale a ligação física que estiver de pé.
    let physical_link = NetworkInformation::GetConnectionProfiles()
        .ok()
        .and_then(|profiles| profiles.into_iter().filter(|p| p.GetNetworkConnectivityLevel().is_ok_and(|n| n != NetworkConnectivityLevel::None)).find_map(|p| kind(&p)));
    physical_link.unwrap_or(if internet.is_some() { Network::Cable } else { Network::Absent })
}

fn kind(p: &ConnectionProfile) -> Option<Network> {
    const ETHERNET: u32 = 6;
    if p.IsWlanConnectionProfile().unwrap_or(false) {
        return Some(Network::Wifi(bars(p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(0))));
    }
    (p.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).ok()? == ETHERNET).then_some(Network::Cable)
}

/// O Windows dá de 0 a 5; qualquer sinal mostra ao menos uma barra.
fn bars(windows: u8) -> u8 {
    (windows.min(5) * 4 + 2) / 5
}

fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    battery_from(s.BatteryFlag, s.BatteryLifePercent)
}

fn battery_from(signs: u8, percent: u8) -> Option<Battery> {
    const CHARGING: u8 = 8;
    const NO_BATTERY: u8 = 128;
    // 255 é "não sei", nos dois campos.
    if signs & NO_BATTERY != 0 || percent > 100 {
        return None;
    }
    Some(Battery { charge: f32::from(percent) / 100.0, charging: signs & CHARGING != 0 })
}

/// Deixa o COM pronto para qualquer thread do processo, sem mudar o modo da thread de quem chama.
fn com() {
    static ONCE_ONLY: std::sync::Once = std::sync::Once::new();
    ONCE_ONLY.call_once(|| {
        // Se falhar, as chamadas seguintes devolvem erro e o campo fica vazio.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn output() -> Result<IAudioEndpointVolume> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None) }
}

fn read_volume(s: &IAudioEndpointVolume) -> Option<Volume> {
    unsafe { Some(Volume { level: s.GetMasterVolumeLevelScalar().ok()?, muted: s.GetMute().ok()?.as_bool() }) }
}

/// O registro nas mudanças de rede, desfeito ao soltar.
struct AvisoDaRede(i64);

impl AvisoDaRede {
    fn fresh(outbox: Sender<Event>) -> Option<Self> {
        com();
        let tell = NetworkStatusChangedEventHandler::new(move |_| {
            let _ = outbox.send(Event::Network);
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&tell).ok().map(AvisoDaRede)
    }
}

impl Drop for AvisoDaRede {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

/// O registro no volume do dispositivo padrão, desfeito ao soltar.
struct Listener {
    output: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Listener {
    fn fresh(outbox: Sender<Event>) -> Option<Self> {
        let output = output().ok()?;
        let callback: IAudioEndpointVolumeCallback = OnVolumeChange(outbox).into();
        unsafe { output.RegisterControlChangeNotify(&callback) }.ok()?;
        Some(Self { output, callback })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = unsafe { self.output.UnregisterControlChangeNotify(&self.callback) };
    }
}

/// O registro na troca de dispositivo padrão, desfeito ao soltar.
struct EndpointWatch {
    enumerator: IMMDeviceEnumerator,
    callback: IMMNotificationClient,
}

impl EndpointWatch {
    fn fresh(outbox: Sender<Event>) -> Option<Self> {
        let enumerator = enumerator().ok()?;
        let callback: IMMNotificationClient = OnDeviceSwitch(outbox).into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&callback) }.ok()?;
        Some(Self { enumerator, callback })
    }
}

impl Drop for EndpointWatch {
    fn drop(&mut self) {
        let _ = unsafe { self.enumerator.UnregisterEndpointNotificationCallback(&self.callback) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct OnVolumeChange(Sender<Event>);

impl IAudioEndpointVolumeCallback_Impl for OnVolumeChange_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Event::Volume);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OnDeviceSwitch(Sender<Event>);

impl IMMNotificationClient_Impl for OnDeviceSwitch_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, wallpaper: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && wallpaper == eConsole {
            let _ = self.0.send(Event::Endpoint);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_until_the_minute() {
        assert_eq!(until_the_minute(0, 0), Duration::from_secs(60));
        assert_eq!(until_the_minute(59, 250), Duration::from_millis(750));
        // Nunca zero, nem no segundo bissexto: o laço não pode girar em falso.
        assert_eq!(until_the_minute(60, 5), Duration::from_millis(1));
    }

    #[test]
    fn signal_bars() {
        assert_eq!([0, 1, 2, 3, 4, 5, 200].map(bars), [0, 1, 2, 2, 3, 4, 4]);
    }

    #[test]
    fn missing_or_unknown_battery() {
        assert_eq!(battery_from(128, 255), None);
        assert_eq!(battery_from(255, 50), None);
        assert_eq!(battery_from(1, 255), None);
        assert_eq!(battery_from(9, 80), Some(Battery { charge: 0.8, charging: true }));
        assert_eq!(battery_from(0, 50), Some(Battery { charge: 0.5, charging: false }));
    }

    #[test]
    fn short_date_in_each_language() {
        assert_eq!(date_format("d 'de' MMMM"), "ddd, d 'de' MMM");
        assert_eq!(date_format("MMMM d"), "ddd, MMM d");
        assert_eq!(date_format(""), "ddd, d MMM");
    }

    #[test]
    fn replaces_only_on_change() {
        let mut s = Status { hour: "14:32".into(), ..Default::default() };
        assert!(!switch(s.clone(), &mut s));
        let fresh = Status { volume: Some(Volume { level: 0.5, muted: false }), ..s.clone() };
        assert!(switch(fresh.clone(), &mut s));
        assert_eq!(s, fresh);
    }
}
