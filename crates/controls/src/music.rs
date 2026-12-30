use crate::signal::{result_text, Signal, END, LEVEL, MEDIA_KIND, SESSION, TIME};
use doca_types::{ControlCommand, Image, Music};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Situation,
};
use windows::Storage::Streams::{Buffer, DataReader, IRandomAccessStreamReference, InputStreamOptions};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapInterpolationModeFant, WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_core::Result;

const COVER_SIDE: u32 = 256;
const SECOND: f64 = 1e7;

pub fn read() -> Option<Music> {
    let signal = Arc::default();
    let session = manager(&signal)?.GetCurrentSession().ok()?;
    let chip = chip(&signal, &session)?;
    playing(&session, chip).ok()
}

/// Fails if there is no music or if the player doesn't accept the request; nothing to do in either case.
pub fn act(c: &ControlCommand) -> Option<()> {
    let signal = Arc::default();
    let s = manager(&signal)?.GetCurrentSession().ok()?;
    let request = match c {
        ControlCommand::PlayPause => s.TryTogglePlayPauseAsync(),
        ControlCommand::Previous => s.TrySkipPreviousAsync(),
        ControlCommand::NextOne => s.TrySkipNextAsync(),
        ControlCommand::SwitchTo(seconds) if seconds.is_finite() => {
            let t = s.GetTimelineProperties().ok()?;
            let (start, min, max) = (t.StartTime().ok()?.Duration, t.MinSeekTime().ok()?.Duration, t.MaxSeekTime().ok()?.Duration);
            s.TryChangePlaybackPositionAsync(destination(*seconds, start, min, max))
        }
        _ => return None,
    }
    .ok()?;
    result_text!(&signal, request).map(drop)
}

fn destination(seconds: f32, start: i64, min: i64, max: i64) -> i64 {
    let target = start.saturating_add((f64::from(seconds.max(0.0)) * SECOND) as i64);
    // Those that don't say how far you can seek send zero for both.
    if max > min {
        target.clamp(min, max)
    } else {
        target
    }
}

/// Calls `on_read` at the start and on every event, whether the music changed or not. Without `position`, its events
/// aren't even requested.
pub fn watch(signal: &Arc<Signal>, position: bool, mut on_read: impl FnMut(Option<Music>)) {
    let manager = loop {
        if let Some(g) = ListenerIface::from_manager(signal) {
            break g;
        }
        if signal.ended() {
            return;
        }
        on_read(None);
        if signal.wait_until(Some(Duration::from_secs(30))) & END != 0 {
            return;
        }
    };
    let (mut current, mut turn_of) = (None, None);
    let mut bits = SESSION;
    while bits & END == 0 {
        if bits & SESSION != 0 {
            current = manager.0.GetCurrentSession().ok().map(|s| ListenerIface::of_session(signal, s, position));
        }
        if bits & (SESSION | MEDIA_KIND) != 0 {
            turn_of = current.as_ref().and_then(|s| chip(signal, &s.0));
        }
        // Dropped in the middle of a read, it comes back empty without the music having stopped.
        if signal.ended() {
            return;
        }
        on_read(current.as_ref().zip(turn_of.clone()).and_then(|(s, f)| playing(&s.0, f).ok()));
        bits = signal.wait_until(None);
    }
}

/// The registrations on the events of the manager or of a session, undone on drop.
struct ListenerIface<T>(T, Vec<Undo<T>>);
type Undo<T> = (fn(&T, i64) -> Result<()>, i64);

impl<T> Drop for ListenerIface<T> {
    fn drop(&mut self) {
        for (remove, registry) in &self.1 {
            let _ = remove(&self.0, *registry);
        }
    }
}

impl ListenerIface<Manager> {
    fn from_manager(signal: &Arc<Signal>) -> Option<Self> {
        let g = manager(signal)?;
        let r = g.CurrentSessionChanged(&on_change(signal, SESSION)).ok()?;
        Some(Self(g, vec![(Manager::RemoveCurrentSessionChanged, r)]))
    }
}

impl ListenerIface<Session> {
    fn of_session(signal: &Arc<Signal>, s: Session, position: bool) -> Self {
        let mut registrations: Vec<(Result<i64>, fn(&Session, i64) -> Result<()>)> = vec![
            (s.MediaPropertiesChanged(&on_change(signal, MEDIA_KIND)), Session::RemoveMediaPropertiesChanged),
            (s.PlaybackInfoChanged(&on_change(signal, LEVEL)), Session::RemovePlaybackInfoChanged),
        ];
        if position {
            registrations.push((s.TimelinePropertiesChanged(&on_change(signal, TIME)), Session::RemoveTimelinePropertiesChanged));
        }
        let registrations = registrations.into_iter().filter_map(|(r, remove)| Some((remove, r.ok()?))).collect();
        Self(s, registrations)
    }
}

fn on_change<A, B>(signal: &Arc<Signal>, bit: u32) -> TypedEventHandler<A, B>
where
    A: windows_core::RuntimeType + 'static,
    B: windows_core::RuntimeType + 'static,
{
    let signal = signal.clone();
    TypedEventHandler::new(move |_, _| {
        signal.warn(bit);
        Ok(())
    })
}

fn manager(signal: &Arc<Signal>) -> Option<Manager> {
    let request = Manager::RequestAsync().ok()?;
    result_text!(signal, request)
}

/// Title, artist and cover. `None` if the program doesn't say what is playing.
type Chip = (String, String, Option<Arc<Image>>);

fn chip(signal: &Arc<Signal>, s: &Session) -> Option<Chip> {
    let request = s.TryGetMediaPropertiesAsync().ok()?;
    let m = result_text!(signal, request)?;
    let title = m.Title().unwrap_or_default().to_string();
    let artist = m.Artist().unwrap_or_default().to_string();
    if title.is_empty() && artist.is_empty() {
        return None;
    }
    let cover = m.Thumbnail().ok().and_then(|c| download(signal, &c)).and_then(|b| shrink_to(&b).ok());
    Some((title, artist, cover.map(Arc::new)))
}

/// All into memory before decoding: if the other program hangs, we can give up.
fn download(signal: &Arc<Signal>, cover: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    const MAXIMUM: u64 = 32 << 20;
    let open = cover.OpenReadAsync().ok()?;
    let flow = result_text!(signal, open)?;
    let size = flow.Size().ok().filter(|t| (1..=MAXIMUM).contains(t))? as u32;
    let read = flow.ReadAsync(&Buffer::Create(size).ok()?, size, InputStreamOptions::None).ok()?;
    let read_result = result_text!(signal, read)?;
    let mut bytes = vec![0; read_result.Length().ok()? as usize];
    DataReader::FromBuffer(&read_result).ok()?.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn shrink_to(bytes: &[u8]) -> Result<Image> {
    unsafe {
        let maker: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let flow = maker.CreateStream()?;
        flow.InitializeFromMemory(bytes)?;
        let quad = maker.CreateDecoderFromStream(&flow, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        // Convert before downscaling: the average only comes out right with alpha already multiplied.
        let mut image: IWICBitmapSource = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &quad)?;
        let (mut l, mut a) = (0, 0);
        image.GetSize(&mut l, &mut a)?;
        if u64::from(l) * u64::from(a) > 40_000_000 {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        let (width, height) = to_fit(l, a, COVER_SIDE);
        if (width, height) != (l, a) {
            let smaller = maker.CreateBitmapScaler()?;
            smaller.Initialize(&image, width, height, WICBitmapInterpolationModeFant)?;
            image = smaller.into();
        }
        let mut bgra = vec![0; width as usize * height as usize * 4];
        image.CopyPixels(std::ptr::null(), width * 4, &mut bgra)?;
        Ok(Image { width, height, bgra })
    }
}

/// The size with the longer side at most `side`, in the same proportion.
fn to_fit(l: u32, a: u32, side: u32) -> (u32, u32) {
    let larger = l.max(a);
    if larger <= side {
        return (l, a);
    }
    let smaller = |v: u32| ((u64::from(v) * u64::from(side) / u64::from(larger)) as u32).max(1);
    (smaller(l), smaller(a))
}

fn playing(s: &Session, (title, artist, cover): Chip) -> Result<Music> {
    let info = s.GetPlaybackInfo()?;
    let can = info.Controls()?;
    let playing = info.PlaybackStatus()? == Situation::Playing;
    let speed = info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.0);
    let t = s.GetTimelineProperties()?;
    let start = t.StartTime()?.Duration;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let (position, duration) = time(t.Position()?.Duration - start, t.EndTime()?.Duration - start, t.LastUpdatedTime()?.UniversalTime, now, if playing { speed } else { 0.0 });
    Ok(Music { title, artist, cover, playing, position, duration, can_go_back: can.IsPreviousEnabled()?, can_advance: can.IsNextEnabled()? })
}

/// Position and duration in seconds. Windows keeps the position from when the program spoke, not the current one.
fn time(position: i64, duration: i64, measurement: i64, unix_now: f64, speed: f64) -> (f32, f32) {
    const FROM_1601_TO_1970: f64 = 11_644_473_600.0;
    let duration = (duration as f64 / SECOND).max(0.0);
    // Without a measurement time, or with the clock adjusted in between, the raw position is used.
    let passed = if measurement > 0 { (unix_now + FROM_1601_TO_1970 - measurement as f64 / SECOND).max(0.0) } else { 0.0 };
    let position = (position as f64 / SECOND + passed * speed).max(0.0);
    // Without a duration (radio, live stream) there is nowhere to stop.
    (if duration > 0.0 { position.min(duration) } else { position } as f32, duration as f32)
}

/// Where the music is `passed` seconds after being measured: the same math as whoever displays it.
pub fn early(m: &Music, passed: f32) -> f32 {
    let position = if m.playing { m.position + passed } else { m.position };
    if m.duration > 0.0 {
        position.min(m.duration)
    } else {
        position
    }
}

/// The position only counts when it strays from what the display already computes on its own.
pub fn changed(before: Option<&Music>, now: Option<&Music>, passed: f32) -> bool {
    const GAP: f32 = 1.0;
    match (before, now) {
        (Some(a), Some(b)) => (early(a, passed) - b.position).abs() > GAP || *a != Music { position: a.position, ..b.clone() },
        _ => before.is_some() != now.is_some(),
    }
}

/// Lets through the first read and the ones that change the music, the cover or the playing state.
pub fn only_on_change(notice: impl Fn(Option<Music>)) -> impl FnMut(Option<Music>) {
    let mut before: Option<Option<Music>> = None;
    move |now| {
        let same_as = match (&before, &now) {
            (Some(Some(a)), Some(b)) => (&a.title, &a.artist, &a.cover, a.playing) == (&b.title, &b.artist, &b.cover, b.playing),
            (Some(a), b) => a.is_none() && b.is_none(),
            (None, _) => false,
        };
        if !same_as {
            before = Some(now.clone());
            notice(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn music(position: f32, playing: bool) -> Music {
        Music { title: "a".into(), artist: "b".into(), cover: None, playing, position, duration: 100., can_go_back: true, can_advance: true }
    }

    #[test]
    fn second_by_second_says_nothing_and_a_jump_does() {
        let a = music(10., true);
        assert!(!changed(Some(&a), Some(&music(15.3, true)), 5.));
        assert!(changed(Some(&a), Some(&music(40., true)), 5.));
        assert!(changed(Some(&a), Some(&music(10., true)), 5.));
        assert!(changed(Some(&a), Some(&music(15., false)), 5.));
        assert!(!changed(Some(&music(10., false)), Some(&music(10., false)), 500.));
        assert!(changed(None, Some(&a), 0.) && changed(Some(&a), None, 0.) && !changed(None, None, 9.));
        assert_eq!(early(&music(99., true), 30.), 100.);
    }

    #[test]
    fn tells_the_first_and_only_what_matters() {
        let seen_ones = std::cell::RefCell::new(Vec::new());
        let mut read = only_on_change(|m| seen_ones.borrow_mut().push(m));
        let cover = |color| Some(Arc::new(Image { width: 1, height: 1, bgra: vec![color; 4] }));
        let a = music(10., true);
        let with_cover = Music { cover: cover(1), ..a.clone() };
        let another_cover = Music { cover: cover(2), ..a.clone() };
        let paused_one = Music { playing: false, ..another_cover.clone() };
        let another = Music { title: "c".into(), ..paused_one.clone() };
        read(None);
        read(None);
        read(Some(a.clone()));
        read(Some(music(90., true)));
        read(Some(Music { duration: 5., can_go_back: false, ..a.clone() }));
        read(Some(with_cover.clone()));
        read(Some(Music { cover: cover(1), ..a.clone() }));
        for m in [&another_cover, &paused_one, &another] {
            read(Some(m.clone()));
        }
        read(None);
        drop(read);
        assert_eq!(seen_ones.into_inner(), [None, Some(a), Some(with_cover), Some(another_cover), Some(paused_one), Some(another), None]);
    }

    #[test]
    fn position_now() {
        let (s, unix) = (10_000_000, 11_644_473_600i64);
        assert_eq!(time(10 * s, 100 * s, (unix + 50) * s, 55., 1.), (15., 100.));
        assert_eq!(time(10 * s, 100 * s, (unix + 50) * s, 55., 0.), (10., 100.));
        assert_eq!(time(10 * s, 100 * s, (unix + 50) * s, 55., 2.), (20., 100.));
        assert_eq!(time(10 * s, 100 * s, (unix + 50) * s, 900., 1.), (100., 100.));
        assert_eq!(time(10 * s, 100 * s, 0, 55., 1.), (10., 100.));
        assert_eq!(time(10 * s, 0, (unix + 50) * s, 55., 1.), (15., 0.));
        assert_eq!(time(-5, -5, (unix + 90) * s, 55., 1.), (0., 0.));
    }

    #[test]
    fn destination_within_what_is_possible() {
        let s = 10_000_000;
        assert_eq!(destination(30., 0, 0, 100 * s), 30 * s);
        assert_eq!(destination(300., 0, 0, 100 * s), 100 * s);
        assert_eq!(destination(-3., 5 * s, 5 * s, 100 * s), 5 * s);
        assert_eq!(destination(30., 0, 0, 0), 30 * s);
    }

    #[test]
    fn the_cover_fits_without_distortion() {
        assert_eq!(to_fit(1000, 500, 256), (256, 128));
        assert_eq!(to_fit(100, 60, 256), (100, 60));
        assert_eq!(to_fit(100_000, 1, 256), (256, 1));
    }

    #[test]
    fn cover_decoded_and_garbage_refused() {
        crate::com();
        let mut bmp = b"BM".to_vec();
        let (l, a) = (600i32, 300i32);
        for v in [54 + l * a * 4, 0, 54, 40, l, a, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            bmp.extend(v.to_le_bytes());
        }
        bmp.extend([10, 20, 30, 255].repeat((l * a) as usize));
        let i = shrink_to(&bmp).unwrap();
        assert_eq!((i.width, i.height, i.bgra.len(), &i.bgra[..4]), (256, 128, 256 * 128 * 4, &[10, 20, 30, 255][..]));
        assert!(shrink_to(b"nada").is_err());
    }
}
