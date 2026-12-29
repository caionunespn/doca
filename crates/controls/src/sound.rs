mod wheel;

use crate::signal::{Signal, END, ENDPOINT, LEVEL};
use crate::Quad;
use doca_i18n::t;
use doca_types::{App, Image, Output, ProgramSound, Volume};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive, AudioSessionStateExpired, EDataFlow, ERole,
    IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows_core::{implement, interface, IUnknown, IUnknown_Vtbl, Interface, Ref, Result, BOOL, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};

pub use wheel::run_program;

/// The id of system sounds, which belong to no program.
const SYSTEM: &str = "sistema";
const ICON_SIDE: u32 = 48;

#[derive(Default)]
pub struct Reading {
    pub outputs: Vec<Output>,
    pub inputs: Vec<Output>,
    pub programs: Vec<ProgramSound>,
    pub volume: Option<Volume>,
    pub mic: Option<Volume>,
}

pub fn read() -> Reading {
    let mut chips = Chips::default();
    let Ok(sound) = Sound::open(&Arc::default()) else { return Reading::default() };
    sound.read(&mut chips);
    while chips.fetch_an_icon() {}
    sound.read(&mut chips)
}

pub fn watch(signal: &Arc<Signal>, quad: &Quad) {
    let mut chips = Chips::default();
    let mut sound = Sound::open(signal).ok();
    loop {
        let reading = sound.as_ref().map(|s| s.read(&mut chips)).unwrap_or_default();
        // No output, or the audio service restarted, which doesn't say when it's back.
        let failed = reading.volume.is_none();
        quad.sound(reading);
        let mut bits = signal.wait_until(Some(Duration::ZERO));
        // Icons come in one by one, after what can already be shown: the first shell lookup is slow.
        if bits == 0 && chips.fetch_an_icon() {
            continue;
        }
        if bits == 0 {
            bits = signal.wait_until(failed.then_some(Duration::from_secs(5)));
        }
        if bits & END != 0 {
            return;
        }
        if failed || bits & ENDPOINT != 0 {
            sound = Sound::open(signal).ok();
        }
    }
}

pub fn program_volume(id: &str, level: f32) -> Result<()> {
    if level.is_nan() {
        return Ok(());
    }
    let level = level.clamp(0.0, 1.0);
    for (_, s) in sessions_of(id)? {
        unsafe {
            s.SetMasterVolume(level, std::ptr::null())?;
            // Same as master volume: touching the control unmutes.
            if level > 0.0 {
                s.SetMute(false, std::ptr::null())?;
            }
        }
    }
    Ok(())
}

pub fn program_muted(id: &str) -> Result<()> {
    let sessions = sessions_of(id)?;
    // The opposite of what the person is seeing, the same for all.
    let Some(was_seen) = group_up(sessions.iter().map(|(l, _)| l.clone())).pop() else { return Ok(()) };
    sessions.iter().try_for_each(|(_, s)| unsafe { s.SetMute(!was_seen.muted, std::ptr::null()) })
}

fn sessions_of(id: &str) -> Result<Vec<(ReadOne, ISimpleAudioVolume)>> {
    let (_, _, sessions) = lift(&enumerator()?, |_| {})?;
    Ok(sessions.into_iter().filter(|s| s.id.eq_ignore_ascii_case(id)).filter_map(|s| Some((s.read()?, s.volume))).collect())
}

/// There is no public API to change the default output; this is the sound panel's one, the same EarTrumpet and
/// SoundSwitch use.
#[allow(non_snake_case, dead_code)]
mod policy {
    use super::*;
    /// The methods before `SetDefaultEndpoint` are here only to hold their slots in the table.
    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        unsafe fn GetMixFormat(&self) -> HRESULT;
        unsafe fn GetDeviceFormat(&self) -> HRESULT;
        unsafe fn ResetDeviceFormat(&self) -> HRESULT;
        unsafe fn SetDeviceFormat(&self) -> HRESULT;
        unsafe fn GetProcessingPeriod(&self) -> HRESULT;
        unsafe fn SetProcessingPeriod(&self) -> HRESULT;
        unsafe fn GetShareMode(&self) -> HRESULT;
        unsafe fn SetShareMode(&self) -> HRESULT;
        unsafe fn GetPropertyValue(&self) -> HRESULT;
        unsafe fn SetPropertyValue(&self) -> HRESULT;
        pub unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, wallpaper: ERole) -> HRESULT;
    }
}
const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn use_output(id: &str) -> Result<()> {
    use_endpoint(eRender, id)
}

pub fn use_input(id: &str) -> Result<()> {
    use_endpoint(eCapture, id)
}

fn use_endpoint(flow: EDataFlow, id: &str) -> Result<()> {
    // Only a connected device on this side reaches the undocumented interface.
    let (list, _) = endpoints(&enumerator()?, flow)?;
    let Some((d, _)) = list.iter().find(|(d, _)| d.id == id) else { return Ok(()) };
    let id = HSTRING::from(&d.id);
    unsafe {
        let policy: policy::IPolicyConfig = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        [eConsole, eMultimedia, eCommunications].into_iter().try_for_each(|wallpaper| policy.SetDefaultEndpoint(PCWSTR(id.as_ptr()), wallpaper).ok())
    }
}

pub fn set_mic(level: f32) {
    if level.is_nan() {
        return;
    }
    let level = level.clamp(0.0, 1.0);
    let Ok(m) = default_mic() else { return };
    unsafe {
        if m.SetMasterVolumeLevelScalar(level, std::ptr::null()).is_ok() && level > 0.0 {
            let _ = m.SetMute(false, std::ptr::null());
        }
    }
}

pub fn toggle_mic_mute() {
    let Ok(m) = default_mic() else { return };
    unsafe {
        if let Ok(muted) = m.GetMute() {
            let _ = m.SetMute(!muted.as_bool(), std::ptr::null());
        }
    }
}

/// On restore, only the ones this function muted, or the default if someone else muted it. A failure on one doesn't
/// stop the others.
pub fn silence_mics(sim: bool) -> Result<()> {
    static SILENCED: Mutex<Vec<String>> = Mutex::new(vec![]);
    let mut silenced = SILENCED.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut r, mut mine) = (Ok(()), false);
    unsafe {
        let everything = enumerator()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for i in 0..everything.GetCount()? {
            let mut one = || -> Result<()> {
                let d = everything.Item(i)?;
                let id = text(d.GetId()?);
                let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
                if sim && !v.GetMute()?.as_bool() {
                    v.SetMute(true, std::ptr::null())?;
                    silenced.push(id);
                } else if let Some(n) = silenced.iter().position(|c| !sim && *c == id) {
                    mine = true;
                    v.SetMute(false, std::ptr::null())?;
                    // One that is disconnected now stays in the list, for when it comes back.
                    silenced.remove(n);
                }
                Ok(())
            };
            r = r.and(one());
        }
        if !sim && !mine {
            default_mic()?.SetMute(false, std::ptr::null())?;
        }
    }
    r
}

fn default_mic() -> Result<IAudioEndpointVolume> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None) }
}

fn read_volume(g: &IAudioEndpointVolume) -> Option<Volume> {
    unsafe { Some(Volume { level: g.GetMasterVolumeLevelScalar().ok()?, muted: g.GetMute().ok()?.as_bool() }) }
}

/// What a session says now.
#[derive(Clone, Debug, PartialEq)]
struct ReadOne {
    id: String,
    playing: bool,
    /// It's on the default output.
    default_one: bool,
    level: f32,
    muted: bool,
}

/// One per program: the one that's playing speaks for the others, then the one on the default output.
fn group_up(sessions: impl IntoIterator<Item = ReadOne>) -> Vec<ReadOne> {
    let mut groups: Vec<ReadOne> = vec![];
    for s in sessions.into_iter().filter(|s| s.playing || s.id != SYSTEM) {
        match groups.iter_mut().find(|g| g.id.eq_ignore_ascii_case(&s.id)) {
            Some(g) if (s.playing, s.default_one) > (g.playing, g.default_one) => *g = ReadOne { id: std::mem::take(&mut g.id), ..s },
            Some(_) => {}
            None => groups.push(s),
        }
    }
    groups
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Copies and frees a text that Windows allocated.
fn text(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

/// The connected devices of one side (output or microphone), and the default among them.
fn endpoints(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<(Vec<(Output, IMMDevice)>, Option<IMMDevice>)> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    unsafe {
        let default_one = e.GetDefaultAudioEndpoint(flow, eConsole).ok();
        let default_id = default_one.as_ref().and_then(|d| d.GetId().ok()).map(text);
        let list = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let everything = (0..list.GetCount()?).filter_map(|i| {
            let d = list.Item(i).ok()?;
            let id = text(d.GetId().ok()?);
            let name = d.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&NAME)).map(|n| n.to_string()).unwrap_or_default();
            Some((Output { active: default_id.as_ref() == Some(&id), id, name }, d))
        });
        Ok((everything.collect(), default_one))
    }
}

type Lifted = (Vec<Output>, Option<IMMDevice>, Vec<Session>);

/// The outputs and the live sessions of all of them. `before` gets each output's manager before listing the sessions.
fn lift(e: &IMMDeviceEnumerator, mut before: impl FnMut(IAudioSessionManager2)) -> Result<Lifted> {
    let (with_device, default_one) = endpoints(e, eRender)?;
    let (mut outputs, mut sessions) = (vec![], vec![]);
    for (output, endpoint) in with_device {
        // An output that vanished midway doesn't bring down the others.
        let _ = (|| unsafe {
            let manager: IAudioSessionManager2 = endpoint.Activate(CLSCTX_ALL, None)?;
            before(manager.clone());
            let list = manager.GetSessionEnumerator()?;
            sessions.extend((0..list.GetCount()?).filter_map(|i| Session::new_one(list.GetSession(i).ok()?, output.active)));
            Result::Ok(())
        })();
        outputs.push(output);
    }
    Ok((outputs, default_one, sessions))
}

struct Session {
    id: String,
    default_one: bool,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
}

impl Session {
    /// `None` if it expired or if the process already ended.
    fn new_one(s: IAudioSessionControl, default_one: bool) -> Option<Self> {
        let control: IAudioSessionControl2 = s.cast().ok()?;
        let volume = s.cast().ok()?;
        unsafe {
            if s.GetState().ok()? == AudioSessionStateExpired {
                return None;
            }
            let id = if control.IsSystemSoundsSession() == S_OK { SYSTEM.into() } else { program(control.GetProcessId().ok()?)? };
            Some(Self { id, default_one, control, volume })
        }
    }
    fn read(&self) -> Option<ReadOne> {
        unsafe {
            let state = self.control.GetState().ok().filter(|e| *e != AudioSessionStateExpired)?;
            Some(ReadOne {
                id: self.id.clone(),
                playing: state == AudioSessionStateActive,
                default_one: self.default_one,
                level: self.volume.GetMasterVolume().ok()?,
                muted: self.volume.GetMute().ok()?.as_bool(),
            })
        }
    }
}

/// The AUMID of a packaged program, or the executable path.
fn program(process_of: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_of).ok()?;
        let mut b = vec![0u16; 32768];
        let mut n = b.len() as u32;
        let aumid = (GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))) == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]));
        let id = aumid.or_else(|| {
            n = b.len() as u32;
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()?;
            Some(String::from_utf16_lossy(&b[..n as usize]))
        });
        let _ = CloseHandle(p);
        id.filter(|i| !i.is_empty())
    }
}

/// Name and icon of each program already seen; the icon is `None` on the outside while it hasn't been fetched.
#[derive(Default)]
struct Chips(HashMap<String, (String, Option<Option<Arc<Image>>>)>);

impl Chips {
    fn de(&mut self, id: &str) -> (String, Option<Arc<Image>>) {
        let (name, icon) = self.0.entry(id.into()).or_insert_with(|| if id == SYSTEM { (t("Sons do sistema").into(), Some(None)) } else { (name(id), None) });
        (name.clone(), icon.clone().flatten())
    }
    /// False when none is missing.
    fn fetch_an_icon(&mut self) -> bool {
        let Some((id, (name, icon))) = self.0.iter_mut().find(|(_, f)| f.1.is_none()) else { return false };
        let app = App { id: id.clone(), name: name.clone(), exe: None };
        // On another thread because the shell changes the COM mode of the thread it runs on.
        *icon = Some(std::thread::spawn(move || doca_apps::icon(&app, ICON_SIDE)).join().ok().flatten().map(Arc::new));
        true
    }
}

/// The executable's description, or the Start menu name of a packaged program.
fn name(id: &str) -> String {
    let path = Path::new(id);
    let from_shell = || unsafe {
        if path.is_absolute() {
            SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(id), None)?.GetString(&PKEY_FileDescription)
        } else {
            SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(format!(r"shell:AppsFolder\{id}")), None)?.GetDisplayName(SIGDN_NORMALDISPLAY)
        }
    };
    let hit = from_shell().map(text).unwrap_or_default().trim().to_string();
    if !hit.is_empty() {
        return hit;
    }
    if path.is_absolute() {
        path.file_stem().map_or_else(|| id.into(), |n| n.to_string_lossy().into_owned())
    } else {
        id.into()
    }
}

/// Everything open and with events hooked up; dropping unhooks.
struct Sound {
    enumerator: IMMDeviceEnumerator,
    on_switch: IMMNotificationClient,
    outputs: Vec<Output>,
    inputs: Vec<Output>,
    master: Option<IAudioEndpointVolume>,
    mic: Option<IAudioEndpointVolume>,
    on_master_change: IAudioEndpointVolumeCallback,
    on_mic_change: IAudioEndpointVolumeCallback,
    managers: Vec<IAudioSessionManager2>,
    on_create: IAudioSessionNotification,
    sessions: Vec<Session>,
    on_session_change: IAudioSessionEvents,
}

impl Sound {
    fn open(signal: &Arc<Signal>) -> Result<Self> {
        // Built before registering: if something fails midway, Drop undoes what was already done.
        let mut sound = Sound {
            enumerator: enumerator()?,
            on_switch: OnDeviceSwitch(signal.clone()).into(),
            outputs: vec![],
            inputs: vec![],
            master: None,
            mic: None,
            on_master_change: OnMasterChange(signal.clone()).into(),
            on_mic_change: OnMasterChange(signal.clone()).into(),
            managers: vec![],
            on_create: OnNewSession(signal.clone()).into(),
            sessions: vec![],
            on_session_change: OnSessionChange(signal.clone()).into(),
        };
        unsafe {
            sound.enumerator.RegisterEndpointNotificationCallback(&sound.on_switch)?;
            let (outputs, default_one, sessions) = lift(&sound.enumerator, |g| {
                if g.RegisterSessionNotification(&sound.on_create).is_ok() {
                    sound.managers.push(g);
                }
            })?;
            sound.outputs = outputs;
            sound.sessions = sessions;
            for s in &sound.sessions {
                let _ = s.control.RegisterAudioSessionNotification(&sound.on_session_change);
            }
            sound.master = default_one.and_then(|d| d.Activate(CLSCTX_ALL, None).ok());
            if let Some(g) = &sound.master {
                g.RegisterControlChangeNotify(&sound.on_master_change)?;
            }
            // Having no microphone connected doesn't stop sound from working.
            if let Ok((inputs, default_mic_id)) = endpoints(&sound.enumerator, eCapture) {
                sound.inputs = inputs.into_iter().map(|(e, _)| e).collect();
                sound.mic = default_mic_id.and_then(|d| d.Activate(CLSCTX_ALL, None).ok());
                if let Some(m) = &sound.mic {
                    let _ = m.RegisterControlChangeNotify(&sound.on_mic_change);
                }
            }
        }
        Ok(sound)
    }

    fn read(&self, chips: &mut Chips) -> Reading {
        let volume = self.master.as_ref().and_then(read_volume);
        let mic = self.mic.as_ref().and_then(read_volume);
        let programs = group_up(self.sessions.iter().filter_map(Session::read)).into_iter().map(|l| {
            let (name, icon) = chips.de(&l.id);
            ProgramSound { id: l.id, name, icon, level: l.level, muted: l.muted }
        });
        let mut programs: Vec<_> = programs.collect();
        // The Windows order changes when a session is born; the on-screen one must not jump.
        programs.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
        Reading { outputs: self.outputs.clone(), inputs: self.inputs.clone(), programs, volume, mic }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        unsafe {
            let _ = self.enumerator.UnregisterEndpointNotificationCallback(&self.on_switch);
            if let Some(g) = &self.master {
                let _ = g.UnregisterControlChangeNotify(&self.on_master_change);
            }
            if let Some(m) = &self.mic {
                let _ = m.UnregisterControlChangeNotify(&self.on_mic_change);
            }
            for g in &self.managers {
                let _ = g.UnregisterSessionNotification(&self.on_create);
            }
            for s in &self.sessions {
                let _ = s.control.UnregisterAudioSessionNotification(&self.on_session_change);
            }
        }
    }
}

// The callbacks only set a bit: calling audio from inside them deadlocks.

#[implement(IAudioEndpointVolumeCallback)]
struct OnMasterChange(Arc<Signal>);

impl IAudioEndpointVolumeCallback_Impl for OnMasterChange_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.0.warn(LEVEL);
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct OnNewSession(Arc<Signal>);

impl IAudioSessionNotification_Impl for OnNewSession_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.0.warn(ENDPOINT);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct OnSessionChange(Arc<Signal>);

impl IAudioSessionEvents_Impl for OnSessionChange_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        self.0.warn(LEVEL);
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> {
        // Setting up again drops the session that ended.
        self.0.warn(if state == AudioSessionStateExpired { ENDPOINT } else { LEVEL });
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0.warn(ENDPOINT);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OnDeviceSwitch(Arc<Signal>);

impl IMMNotificationClient_Impl for OnDeviceSwitch_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0.warn(ENDPOINT);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.0.warn(ENDPOINT);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.0.warn(ENDPOINT);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, wallpaper: ERole, _: &PCWSTR) -> Result<()> {
        if (flow == eRender || flow == eCapture) && wallpaper == eConsole {
            self.0.warn(ENDPOINT);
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

    fn read_one(id: &str, playing: bool, default_one: bool, level: f32) -> ReadOne {
        ReadOne { id: id.into(), playing, default_one, level, muted: false }
    }

    #[test]
    fn one_per_program_and_who_plays_speaks() {
        let r = group_up([
            read_one(r"C:\a.exe", false, false, 0.1),
            read_one(SYSTEM, false, true, 1.0),
            read_one(r"C:\b.exe", false, false, 0.2),
            read_one(r"c:\A.EXE", false, true, 0.3),
            read_one(r"C:\b.exe", true, false, 0.4),
            read_one(r"C:\b.exe", false, true, 0.5),
        ]);
        assert_eq!(r, [read_one(r"C:\a.exe", false, true, 0.3), read_one(r"C:\b.exe", true, false, 0.4)]);
        assert_eq!(group_up([read_one(SYSTEM, true, true, 1.0)]).len(), 1);
    }

    #[test]
    fn without_a_description_the_name_is_the_file_one() {
        crate::com();
        assert_eq!(name(r"C:\nao-existe\Coisa Boa.exe"), "Coisa Boa");
        assert_eq!(name("Nada_x!App"), "Nada_x!App");
        // The test itself has no description.
        let myself = std::env::current_exe().unwrap();
        assert_eq!(name(&myself.to_string_lossy()), myself.file_stem().unwrap().to_string_lossy());
    }

    #[test]
    fn this_very_process_is_a_path() {
        let id = program(std::process::id()).unwrap();
        assert!(id.eq_ignore_ascii_case(&std::env::current_exe().unwrap().to_string_lossy()));
        assert_eq!(program(0), None);
    }
}
