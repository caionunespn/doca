//! Laptop screen through WMI; without it, external monitors through DDC/CI.
use crate::signal::{Signal, BRIGHTNESS, END};
use crate::Quad;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitor, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::Com::{CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE};
use windows::Win32::System::Power::{PowerSettingRegisterNotification, PowerSettingUnregisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY};
use windows::Win32::System::SystemServices::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE,
};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
use windows_core::{w, IUnknown, Param, Result, BOOL, BSTR, PCWSTR};

/// One conversation at a time with the screen, since DDC/CI gets lost with two, and the last request it accepted.
static SCREEN: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
/// With back-to-back requests, Windows still reverts to an old value for about 600 ms before settling.
const SETTLE: Duration = Duration::from_secs(1);
/// Who rereads when the brightness changes, from here or from the keys.
static LISTENERS: Mutex<Vec<Weak<Signal>>> = Mutex::new(vec![]);

pub fn read() -> Option<f32> {
    look_every().0
}

/// The brightness and, if it is still just the request, how soon to check what the screen actually did.
fn look_every() -> (Option<f32>, Option<Duration>) {
    let screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((level, missing)) = screen.and_then(|(level, when)| Some((level, SETTLE.checked_sub(when.elapsed())?))) {
        return (Some(level), Some(missing));
    }
    let level = read_laptop().ok().or_else(|| {
        let mut level = None;
        external_nodes(|_, current, maximum| {
            level = level.or(Some(fraction(current, maximum)));
        });
        level
    });
    (level, None)
}

pub fn set_value(level: f32) {
    if level.is_nan() {
        return;
    }
    let mut screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let dots = in_dots(level, 100);
    let mut did_accept = set_laptop(dots as u8).is_ok();
    if !did_accept {
        external_nodes(|monitor, _, maximum| {
            did_accept |= unsafe { SetVCPFeature(monitor, LUMINANCE, in_dots(level, maximum)) } != 0;
            // The standard asks for 50 ms before the next conversation with the monitor.
            std::thread::sleep(Duration::from_millis(50));
        });
    }
    if did_accept {
        *screen = Some((fraction(dots, 100), Instant::now()));
    }
    drop(screen);
    changed();
}

/// No idle work: the brightness keys notify through power events, and `set_value` notifies from here.
// shortcut: brightness changed with an external monitor's buttons only shows up in `read()`; DDC/CI doesn't notify.
pub fn watch(signal: &Arc<Signal>, quad: &Quad) {
    LISTENERS.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(signal));
    let _power = PowerAction::new_one();
    loop {
        let (level, verify) = look_every();
        quad.brightness(level);
        if signal.wait_until(verify) & END != 0 {
            return;
        }
    }
}

fn changed() {
    LISTENERS.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.upgrade().map(|s| s.warn(BRIGHTNESS)).is_some());
}

struct PowerAction(HPOWERNOTIFY);

impl PowerAction {
    fn new_one() -> Option<Self> {
        unsafe extern "system" fn on_change(_: *const c_void, _: u32, _: *const c_void) -> u32 {
            changed();
            0
        }
        let mut who = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_change), Context: std::ptr::null_mut() };
        let mut registry = std::ptr::null_mut();
        let r = unsafe { PowerSettingRegisterNotification(&GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS, DEVICE_NOTIFY_CALLBACK, HANDLE(&raw mut who as *mut c_void), &mut registry) };
        (r == ERROR_SUCCESS).then_some(Self(HPOWERNOTIFY(registry as _)))
    }
}

impl Drop for PowerAction {
    fn drop(&mut self) {
        let _ = unsafe { PowerSettingUnregisterNotification(self.0) };
    }
}

fn fraction(current: u32, maximum: u32) -> f32 {
    (current as f32 / maximum.max(1) as f32).min(1.0)
}

fn in_dots(level: f32, maximum: u32) -> u32 {
    (level.clamp(0.0, 1.0) * maximum as f32).round() as u32
}

fn wmi() -> Result<IWbemServices> {
    unsafe {
        let local: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let blank = BSTR::new();
        let s = local.ConnectServer(&BSTR::from(r"root\WMI"), &blank, &blank, &blank, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &blank, None)?;
        on_behalf_of_the_person(&s)?;
        Ok(s)
    }
}

/// WMI refuses the process default level, which only identifies the caller.
fn on_behalf_of_the_person(who: impl Param<IUnknown>) -> Result<()> {
    const WINNT: u32 = 10;
    unsafe { CoSetProxyBlanket(who, WINNT, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE) }
}

fn first_item(s: &IWbemServices, query: &str) -> Result<IWbemClassObject> {
    unsafe {
        let hits = s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        on_behalf_of_the_person(&hits)?;
        let (mut one, mut how_many_of) = ([None], 0);
        hits.Next(3000, &mut one, &mut how_many_of).ok()?;
        let [Some(o)] = one else { return Err(windows_core::Error::empty()) };
        Ok(o)
    }
}

fn field(o: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut v = VARIANT::default();
    unsafe { o.Get(name, 0, &mut v, None, None)? };
    Ok(v)
}

fn read_laptop() -> Result<f32> {
    let o = first_item(&wmi()?, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active = TRUE")?;
    Ok(fraction(u32::try_from(&field(&o, w!("CurrentBrightness"))?)?, 100))
}

fn set_laptop(percent: u8) -> Result<()> {
    let s = wmi()?;
    let screen = first_item(&s, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE")?;
    let path = BSTR::try_from(&field(&screen, w!("__PATH"))?)?;
    unsafe {
        let (mut class_name, mut input_window, mut output) = (None, None, None);
        let without_option = WBEM_GENERIC_FLAG_TYPE(0);
        s.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), without_option, None, Some(&mut class_name), None)?;
        let class_name = class_name.ok_or_else(windows_core::Error::empty)?;
        class_name.GetMethod(w!("WmiSetBrightness"), 0, &mut input_window, &mut output)?;
        let info_data = input_window.ok_or_else(windows_core::Error::empty)?.SpawnInstance(0)?;
        info_data.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        info_data.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
        s.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), without_option, None, &info_data, None, None)
    }
}

const LUMINANCE: u8 = 0x10;

/// Calls `f` with the brightness and maximum of each monitor that answers.
fn external_nodes(mut f: impl FnMut(HANDLE, u32, u32)) {
    unsafe extern "system" fn join_up(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        (*(list.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut screens: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(join_up), LPARAM(&raw mut screens as isize));
        for screen in screens {
            let mut how_many_of = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut how_many_of).is_err() {
                continue;
            }
            let mut physical_monitors = vec![PHYSICAL_MONITOR::default(); how_many_of as usize];
            if GetPhysicalMonitorsFromHMONITOR(screen, &mut physical_monitors).is_err() {
                continue;
            }
            for physical_monitor in physical_monitors {
                let monitor = physical_monitor.hPhysicalMonitor;
                let (mut current, mut maximum) = (0, 0);
                if GetVCPFeatureAndVCPFeatureReply(monitor, LUMINANCE, None, &mut current, Some(&mut maximum)) != 0 && maximum > 0 {
                    f(monitor, current, maximum);
                }
                let _ = DestroyPhysicalMonitor(monitor);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_limits() {
        assert_eq!([-1., 0., 0.505, 1., 9.].map(|n| in_dots(n, 100)), [0, 0, 51, 100, 100]);
        assert_eq!(in_dots(0.5, 255), 128);
        assert_eq!((fraction(50, 100), fraction(120, 100), fraction(0, 0)), (0.5, 1.0, 0.0));
    }
}
