//! Checks everything on real Windows. Only prints counts: no names of programs, devices or songs. With `musica`, checks
//! only that, without asking anything of any player or touching sound and brightness. Changes master volume and
//! brightness by 2 points and restores them; the rest only touches the example's own sound and music.
#![allow(clippy::zombie_processes)]
use doca_controls::{act, read, watch, watch_music};
use doca_types::{ControlCommand, ControlState, ProgramSound};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsTimelineProperties};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Media::Audio::{waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_MAPPER};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows_core::{h, w, Result};

const MYSELF: &str = "Doca.ExemploControles";

type Notices = Receiver<(Instant, ControlState)>;

/// Waits for a notification that fits, and says how long it took since `since`.
fn wait_until(notices: &Notices, since: Instant, suits: impl Fn(&ControlState) -> bool) -> Option<f32> {
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        while let Ok((when, c)) = notices.recv_timeout(Duration::from_millis(5)) {
            if suits(&c) {
                return Some(when.saturating_duration_since(since).as_secs_f32() * 1000.);
            }
        }
    }
    None
}

fn processor() -> f32 {
    let (mut a, mut b, mut kernel_time, mut user_time) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel_time, &mut user_time) };
    (kernel_time.dwLowDateTime + user_time.dwLowDateTime) as f32 / 10_000.
}

fn main() -> Result<()> {
    // The tone plays in another process, like any program's, until its input closes.
    if std::env::args().nth(1).as_deref() == Some("tom") {
        let _sound = Sound::play_it();
        let _ = std::io::stdin().read_line(&mut String::new());
        return Ok(());
    }
    unsafe { SetCurrentProcessExplicitAppUserModelID(&windows_core::HSTRING::from(MYSELF))? };
    if std::env::args().nth(1).as_deref() == Some("musica") {
        return music_only();
    }
    let t = Instant::now();
    let c = read();
    println!("read: {:?}", t.elapsed());
    println!("outputs {} (active {}, named {})", c.outputs.len(), c.outputs.iter().filter(|s| s.active).count(), c.outputs.iter().filter(|s| !s.name.is_empty()).count());
    println!("inputs {} (active {}, named {})", c.inputs.len(), c.inputs.iter().filter(|s| s.active).count(), c.inputs.iter().filter(|s| !s.name.is_empty()).count());
    println!(
        "programs {} (with icon {}, with a name other than the id {})",
        c.programs.len(),
        c.programs.iter().filter(|p| p.icon.is_some()).count(),
        c.programs.iter().filter(|p| p.name != p.id).count()
    );
    println!(
        "volume {} | microphone {} | brightness {} | music {} (cover {})",
        c.volume.is_some(),
        c.mic.is_some(),
        c.brightness.is_some(),
        c.music.is_some(),
        c.music.as_ref().is_some_and(|m| m.cover.is_some())
    );

    let slow = Arc::new(AtomicBool::new(false));
    let how_many_of = Arc::new(AtomicU32::new(0));
    let (sender, notices) = channel();
    let (l, q) = (slow.clone(), how_many_of.clone());
    let t = Instant::now();
    let watcher = watch(move |c| {
        let when = Instant::now();
        q.fetch_add(1, SeqCst);
        if l.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = sender.send((when, c));
    });
    println!("watch returned in {:?}; volume in {:?} ms", t.elapsed(), wait_until(&notices, t, |c| c.volume.is_some()));
    println!("all icons in {:?} ms", wait_until(&notices, t, |n| n.programs.iter().filter(|p| p.icon.is_some()).count() >= c.programs.iter().filter(|p| p.icon.is_some()).count()));
    std::thread::sleep(Duration::from_secs(1));

    println!("-- som proprio");
    let born = Instant::now();
    let mut sound = std::process::Command::new(std::env::current_exe().unwrap_or_default()).arg("tom").stdin(std::process::Stdio::piped()).spawn().expect("the example itself opens");
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let myself = |c: &ControlState| -> Option<ProgramSound> { c.programs.iter().find(|p| p.id.eq_ignore_ascii_case(&exe)).cloned() };
    println!("showed up in {:?} ms", wait_until(&notices, born, |c| myself(c).is_some()));
    let Some(before) = myself(&read()) else { panic!("the example's sound did not show up") };
    for n in [0.3, 0.6] {
        let t = Instant::now();
        act(ControlCommand::ProgramVolume(exe.clone(), n));
        let call = t.elapsed();
        println!("volume {n}: notice {:?} ms, call {call:?}", wait_until(&notices, t, |c| myself(c).is_some_and(|p| (p.level - n).abs() < 0.001)));
    }
    act(ControlCommand::ProgramMuted(exe.clone()));
    println!("mudo {:?} ms", wait_until(&notices, Instant::now(), |c| myself(c).is_some_and(|p| p.muted)));
    act(ControlCommand::ProgramVolume(exe.clone(), 0.5));
    println!("changing unmutes {:?} ms", wait_until(&notices, Instant::now(), |c| myself(c).is_some_and(|p| !p.muted)));
    slow.store(true, SeqCst);
    let (n0, t) = (how_many_of.load(SeqCst), Instant::now());
    (1..=200).for_each(|i| act(ControlCommand::ProgramVolume(exe.clone(), i as f32 / 400. + 0.25)));
    let (lasted, end) = (t.elapsed(), Instant::now());
    let last_item = wait_until(&notices, end, |c| myself(c).is_some_and(|p| (p.level - 0.75).abs() < 0.001));
    println!("200 changes in {lasted:?} with a slow notice: {} notices, the last one {last_item:?} ms after the last change", how_many_of.load(SeqCst) - n0);
    slow.store(false, SeqCst);
    act(ControlCommand::ProgramVolume(exe.clone(), before.level));

    println!("-- restoring what belongs to the user");
    if let Some(v) = c.volume.filter(|v| !v.muted) {
        let other = if v.level > 0.5 { v.level - 0.02 } else { v.level + 0.02 };
        let t = Instant::now();
        act(ControlCommand::Volume(other));
        let went = wait_until(&notices, t, |c| c.volume.is_some_and(|x| (x.level - other).abs() < 0.005));
        act(ControlCommand::Volume(v.level));
        println!("master volume {went:?} ms, restored {}", read().volume.is_some_and(|x| (x.level - v.level).abs() < 0.005));
    } else {
        println!("master volume skipped: muted or no output");
    }
    // While muted, `act` would unmute: the level is changed from outside, just to see the notification.
    if let Some(v) = c.volume.filter(|v| v.muted) {
        let master: IAudioEndpointVolume = unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?
        };
        let other = if v.level > 0.5 { v.level - 0.02 } else { v.level + 0.02 };
        let t = Instant::now();
        unsafe { master.SetMasterVolumeLevelScalar(other, std::ptr::null())? };
        let went = wait_until(&notices, t, |c| c.volume.is_some_and(|x| (x.level - other).abs() < 0.005));
        unsafe { master.SetMasterVolumeLevelScalar(v.level, std::ptr::null())? };
        println!("master volume, while muted: {went:?} ms, restored {}", read().volume.is_some_and(|x| x.muted && (x.level - v.level).abs() < 0.005));
    }
    if let Some(b) = c.brightness {
        let other = if b > 0.5 { b - 0.02 } else { b + 0.02 };
        let t = Instant::now();
        act(ControlCommand::Brightness(other));
        let call = t.elapsed();
        let went = wait_until(&notices, t, |c| c.brightness.is_some_and(|x| (x - other).abs() < 0.006));
        act(ControlCommand::Brightness(b));
        std::thread::sleep(Duration::from_millis(300));
        std::thread::sleep(Duration::from_secs(1));
        println!("brightness {went:?} ms, call {call:?}, was {b}, went to {other}, ended at {:?}", read().brightness);
    }
    let default_ones = || unsafe {
        let e: Result<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        let id = |wallpaper| e.as_ref().ok().and_then(|e| e.GetDefaultAudioEndpoint(eRender, wallpaper).ok()?.GetId().ok()?.to_string().ok());
        [id(eConsole), id(eMultimedia), id(eCommunications)]
    };
    let defaults_before = default_ones();
    match c.outputs.iter().find(|s| s.active) {
        // If the calls one is different, even picking the already active one would change something of the user's.
        Some(s) if defaults_before.iter().all(|p| p.as_ref() == Some(&s.id)) => {
            act(ControlCommand::UseOutput(s.id.clone()));
            act(ControlCommand::UseOutput("nao existe".into()));
            println!("default output same after asking for the same one: {}", default_ones() == defaults_before);
        }
        _ => println!("output skipped: the defaults are different"),
    }

    println!("-- musica propria");
    if Manager::RequestAsync()?.join()?.GetCurrentSession().is_ok() {
        println!("skipped: the user has a music session open");
    } else {
        music(&notices, &how_many_of, true)?;
    }

    let (n0, p0) = (how_many_of.load(SeqCst), processor());
    std::thread::sleep(Duration::from_secs(3));
    println!("idle 3 s: {} notices, {} ms of CPU", how_many_of.load(SeqCst) - n0, processor() - p0);
    drop(sound.stdin.take());
    let _ = sound.wait();
    println!("gone from the list {:?} ms", wait_until(&notices, Instant::now(), |c| myself(c).is_none()));
    let t = Instant::now();
    drop(watcher);
    println!("drop {:?}; notices ended {}", t.elapsed(), std::iter::from_fn(|| notices.recv_timeout(Duration::from_millis(200)).ok()).count() < 1000 && notices.recv().is_err());
    Ok(())
}

fn music_only() -> Result<()> {
    let how_many_of = Arc::new(AtomicU32::new(0));
    let (sender, notices) = channel();
    let (q, t) = (how_many_of.clone(), Instant::now());
    let watcher = watch_music(move |m| {
        q.fetch_add(1, SeqCst);
        let _ = sender.send((Instant::now(), ControlState { music: m, ..Default::default() }));
    });
    println!("first notice {:?} ms", wait_until(&notices, t, |_| true));
    if Manager::RequestAsync()?.join()?.GetCurrentSession().is_ok() {
        println!("own session skipped: the user has one open");
    } else {
        music(&notices, &how_many_of, false)?;
    }
    let (n0, p0) = (how_many_of.load(SeqCst), processor());
    std::thread::sleep(Duration::from_secs(3));
    println!("idle 3 s: {} notices, {} ms of CPU", how_many_of.load(SeqCst) - n0, processor() - p0);
    let t = Instant::now();
    drop(watcher);
    println!("soltar {:?}", t.elapsed());
    let t = Instant::now();
    drop(watch_music(|_| ()));
    println!("create and drop right away {:?}", t.elapsed());
    Ok(())
}

/// A music session of this process, which only answers to itself. Without `complete` it doesn't check the position
/// jump, which `watch_music` doesn't report, or the requests.
fn music(notices: &Notices, how_many_of: &AtomicU32, complete: bool) -> Result<()> {
    let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None)? };
    let interop: ISystemMediaTransportControlsInterop = windows_core::factory::<SystemMediaTransportControls, _>()?;
    let s: SystemMediaTransportControls = unsafe { interop.GetForWindow(window)? };
    let (sender, requests) = channel();
    let other = sender.clone();
    s.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, _>::new(move |_, e: windows_core::Ref<windows::Media::SystemMediaTransportControlsButtonPressedEventArgs>| {
        let _ = sender.send(e.ok()?.Button()?.0 as f32);
        Ok(())
    }))?;
    s.PlaybackPositionChangeRequested(&TypedEventHandler::<SystemMediaTransportControls, _>::new(move |_, e: windows_core::Ref<windows::Media::PlaybackPositionChangeRequestedEventArgs>| {
        let _ = other.send(1000. + e.ok()?.RequestedPlaybackPosition()?.Duration as f32 / 1e7);
        Ok(())
    }))?;
    s.SetIsPlayEnabled(true)?;
    s.SetIsPauseEnabled(true)?;
    s.SetIsNextEnabled(true)?;
    let time = |position: i64| {
        let t = SystemMediaTransportControlsTimelineProperties::new()?;
        let seconds = |s: i64| TimeSpan { Duration: s * 10_000_000 };
        t.SetEndTime(seconds(200))?;
        t.SetMaxSeekTime(seconds(200))?;
        t.SetPosition(seconds(position))?;
        s.UpdateTimelineProperties(&t)
    };
    let t = Instant::now();
    s.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
    let screen = s.DisplayUpdater()?;
    screen.SetType(MediaPlaybackType::Music)?;
    screen.MusicProperties()?.SetTitle(h!("Titulo do exemplo"))?;
    screen.MusicProperties()?.SetArtist(h!("Artista do exemplo"))?;
    let flow = InMemoryRandomAccessStream::new()?;
    let writer_of = DataWriter::CreateDataWriter(&flow)?;
    writer_of.WriteBytes(&bmp(600, 300))?;
    writer_of.StoreAsync()?.join()?;
    screen.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&flow)?)?;
    screen.Update()?;
    time(10)?;
    let my_own = |c: &ControlState| c.music.clone().filter(|m| m.title == "Titulo do exemplo" && m.artist == "Artista do exemplo");
    println!("title {:?} ms", wait_until(notices, t, |c| my_own(c).is_some()));
    std::thread::sleep(Duration::from_millis(500));
    let m = read().music;
    println!("cover {:?}", m.as_ref().and_then(|m| m.cover.as_ref()).map(|i| (i.width, i.height, i.bgra[0], i.bgra[3])));
    println!(
        "position {:?} duration {:?} playing {:?} back {:?} forward {:?}",
        m.as_ref().map(|m| m.position),
        m.as_ref().map(|m| m.duration),
        m.as_ref().map(|m| m.playing),
        m.as_ref().map(|m| m.can_go_back),
        m.as_ref().map(|m| m.can_advance)
    );
    let (n0, base) = (how_many_of.load(SeqCst), Instant::now());
    for i in 1..=4 {
        std::thread::sleep(Duration::from_secs(1).saturating_sub(base.elapsed().saturating_sub(Duration::from_secs(i - 1))));
        time(10 + i as i64 + 1)?;
    }
    std::thread::sleep(Duration::from_millis(200));
    println!("4 position updates: {} notices", how_many_of.load(SeqCst) - n0);
    let t = Instant::now();
    time(100)?;
    if complete {
        println!("jump to 100: {:?} ms", wait_until(notices, t, |c| my_own(c).is_some_and(|m| (m.position - 100.).abs() < 0.5)));
    }
    for c in [ControlCommand::PlayPause, ControlCommand::NextOne, ControlCommand::SwitchTo(42.), ControlCommand::SwitchTo(900.)].into_iter().filter(|_| complete) {
        // If the user opened a player just now, the requests would go to it.
        if Manager::RequestAsync()?.join()?.GetCurrentSession()?.SourceAppUserModelId()? != MYSELF {
            println!("stopped: the current session is not the example's");
            break;
        }
        act(c.clone());
        println!("{c:?}: got {:?} (0 play, 1 pause, 6 next, 1000+s seek)", requests.recv_timeout(Duration::from_secs(1)).ok());
    }
    let t = Instant::now();
    s.SetPlaybackStatus(MediaPlaybackStatus::Paused)?;
    println!("paused {:?} ms", wait_until(notices, t, |c| my_own(c).is_some_and(|m| !m.playing)));
    let t = Instant::now();
    s.SetIsEnabled(false)?;
    println!("music gone {:?} ms", wait_until(notices, t, |c| c.music.is_none()));
    unsafe { DestroyWindow(window) }
}

fn bmp(l: i32, a: i32) -> Vec<u8> {
    let mut b = b"BM".to_vec();
    for v in [54 + l * a * 4, 0, 54, 40, l, a, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    b.extend([10, 20, 30, 255].repeat((l * a) as usize));
    b
}

/// A tone at -72 dB, which nobody hears.
struct Sound(HWAVEOUT, Box<WAVEHDR>, #[allow(dead_code)] Vec<i16>);

impl Sound {
    fn play_it() -> Sound {
        let format_id = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: 48000, nAvgBytesPerSec: 96000, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let mut wave: Vec<i16> = (0..48000).map(|i| ((i as f32 * 440. * std::f32::consts::TAU / 48000.).sin() * 8.) as i16).collect();
        // One second repeated for as long as the example runs.
        let mut piece = Box::new(WAVEHDR { lpData: windows_core::PSTR(wave.as_mut_ptr() as _), dwBufferLength: 96000, dwFlags: 0x4 | 0x8, dwLoops: 120, ..Default::default() });
        let mut output = HWAVEOUT::default();
        unsafe {
            let size = size_of::<WAVEHDR>() as u32;
            let r = [waveOutOpen(Some(&mut output), WAVE_MAPPER, &format_id, None, None, CALLBACK_NULL), waveOutPrepareHeader(output, &mut *piece, size), waveOutWrite(output, &mut *piece, size)];
            println!("tom aberto: {}", r == [0; 3]);
        }
        Sound(output, piece, wave)
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.0);
            waveOutUnprepareHeader(self.0, &mut *self.1, size_of::<WAVEHDR>() as u32);
            waveOutClose(self.0);
        }
    }
}
