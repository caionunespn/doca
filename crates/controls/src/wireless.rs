//! Wi-Fi and Bluetooth: see, turn on, turn off and connect to what Windows already knows. No password goes through
//! here: a new network is handled by Windows' own window.
use crate::signal::{result_text, Signal, END, WIRELESS};
use crate::{battery, Quad};
use doca_i18n::t;
use doca_types::{Bluetooth, Device, Wifi, WifiNetwork};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Media::Audio::{eAll, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED};
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Devices_ContainerId;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, StructuredStorage::PropVariantToGUID, CLSCTX_ALL, STGM_READ};
use windows_core::{Interface, GUID, HSTRING, PCWSTR};

/// Who should reread right after a request of ours.
static LISTENERS: Mutex<Vec<Weak<Signal>>> = Mutex::new(vec![]);
/// More than this can't be looked at at once.
const NETWORKS: usize = 8;

fn changed() {
    LISTENERS.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.upgrade().map(|s| s.warn(WIRELESS)).is_some());
}

/// Calls `read` until the end: every 4 s, and every second for a while after a request, which doesn't say when it's
/// done.
fn repeat(signal: &Arc<Signal>, mut read: impl FnMut()) {
    LISTENERS.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(signal));
    let mut attentive = 0u32;
    loop {
        read();
        let bits = signal.wait_until(Some(Duration::from_secs(if attentive > 0 { 1 } else { 4 })));
        if bits & END != 0 {
            return;
        }
        attentive = if bits & WIRELESS != 0 { 10 } else { attentive.saturating_sub(1) };
    }
}

pub fn watch_wifi(signal: &Arc<Signal>, quad: &Quad) {
    let mut turn = 0u32;
    repeat(signal, || {
        if turn.is_multiple_of(6) {
            Wlan::open().inspect(Wlan::find_all);
        }
        turn += 1;
        quad.wifi(read_wifi(signal));
    });
}
pub fn watch_bluetooth(signal: &Arc<Signal>, quad: &Quad) {
    repeat(signal, || quad.bluetooth(read_bluetooth(signal)));
}

fn radio(signal: &Arc<Signal>, kind: RadioKind) -> Option<Radio> {
    let everything = result_text!(signal, Radio::GetRadiosAsync().ok()?)?;
    everything.into_iter().find(|r| r.Kind() == Ok(kind))
}

fn turn_on(kind: RadioKind, sim: bool) {
    let signal = Arc::default();
    let _ = (|| {
        let r = radio(&signal, kind)?;
        result_text!(&signal, Radio::RequestAccessAsync().ok()?);
        result_text!(&signal, r.SetStateAsync(if sim { RadioState::On } else { RadioState::Off }).ok()?)
    })();
    changed();
}
pub fn turn_on_wifi(sim: bool) {
    turn_on(RadioKind::WiFi, sim);
}
pub fn turn_on_bluetooth(sim: bool) {
    turn_on(RadioKind::Bluetooth, sim);
}

/// The first Wi-Fi adapter.
struct Wlan {
    client: HANDLE,
    plate: GUID,
    state: WLAN_INTERFACE_STATE,
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.client, None) };
    }
}

impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut version, mut client) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut version, &mut client) != 0 {
                return None;
            }
            let mut w = Wlan { client, plate: GUID::zeroed(), state: wlan_interface_state_not_ready };
            let mut list = std::ptr::null_mut();
            if WlanEnumInterfaces(client, None, &mut list) != 0 || list.is_null() {
                return None;
            }
            let first_one = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0]);
            WlanFreeMemory(list.cast());
            let i = first_one?;
            (w.plate, w.state) = (i.InterfaceGuid, i.isState);
            Some(w)
        }
    }
    fn find_all(&self) {
        unsafe { WlanScan(self.client, &self.plate, None, None, None) };
    }
    /// `None`: without location permission, Windows doesn't say which networks are around.
    fn networks(&self) -> Option<Vec<WifiNetwork>> {
        unsafe {
            let mut list = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.client, &self.plate, 0, None, &mut list);
            if r == ERROR_ACCESS_DENIED.0 {
                return None;
            }
            if r != 0 || list.is_null() {
                return Some(vec![]);
            }
            let all_of = std::slice::from_raw_parts((&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>(), (*list).dwNumberOfItems as usize);
            let v = join_up(all_of.iter().map(network));
            WlanFreeMemory(list.cast());
            Some(v)
        }
    }
}

fn network(n: &WLAN_AVAILABLE_NETWORK) -> WifiNetwork {
    let ssid = &n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)];
    let end = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(n.strProfileName.len());
    let saved = n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
    WifiNetwork {
        name: String::from_utf8_lossy(ssid).into_owned(),
        profile: saved.then(|| String::from_utf16_lossy(&n.strProfileName[..end])),
        signal: (n.wlanSignalQuality.min(100) + 12) as u8 / 25,
        is_connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
        holds_on: n.bSecurityEnabled.as_bool(),
    }
}

/// One per name, without the hidden ones: the connected one, the known ones, and the rest by signal.
fn join_up(networks: impl Iterator<Item = WifiNetwork>) -> Vec<WifiNetwork> {
    let mut v: Vec<WifiNetwork> = vec![];
    for r in networks.filter(|r| !r.name.is_empty()) {
        match v.iter_mut().find(|o| o.name == r.name) {
            Some(o) => {
                o.profile = o.profile.take().or(r.profile);
                (o.is_connected, o.signal) = (o.is_connected || r.is_connected, o.signal.max(r.signal));
            }
            None => v.push(r),
        }
    }
    v.sort_by(|a, b| (b.is_connected, b.profile.is_some(), b.signal).cmp(&(a.is_connected, a.profile.is_some(), a.signal)).then_with(|| a.name.cmp(&b.name)));
    v.truncate(NETWORKS);
    v
}

/// The name of the network in use, which Windows gives even without location permission.
fn in_use() -> Option<String> {
    NetworkInformation::GetConnectionProfiles().ok()?.into_iter().find_map(|p| {
        let suits = p.IsWlanConnectionProfile().ok()? && p.GetNetworkConnectivityLevel().ok()? != NetworkConnectivityLevel::None;
        suits.then(|| p.ProfileName().ok()).flatten().map(|n| n.to_string()).filter(|n| !n.is_empty())
    })
}

/// `None` without a Wi-Fi adapter.
pub fn read_wifi(signal: &Arc<Signal>) -> Option<Wifi> {
    let w = Wlan::open()?;
    let enabled = radio(signal, RadioKind::WiFi).is_none_or(|r| r.State() == Ok(RadioState::On));
    if !enabled {
        return Some(Wifi { enabled, connecting: false, network: None, networks: Some(vec![]) });
    }
    let networks = w.networks();
    let network = if w.state == wlan_interface_state_connected {
        networks.iter().flatten().find(|r| r.is_connected).map(|r| r.name.clone()).or_else(in_use).or_else(|| Some(t("Conectado").into()))
    } else {
        None
    };
    let connecting = [wlan_interface_state_associating, wlan_interface_state_authenticating, wlan_interface_state_discovering].contains(&w.state);
    Some(Wifi { enabled, connecting, network, networks })
}

pub fn connect_wifi(profile: &str) {
    if let Some(w) = Wlan::open() {
        let profile = HSTRING::from(profile);
        let how_to = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(profile.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(w.client, &w.plate, &how_to, None) };
    }
    changed();
}
pub fn disconnect_wifi() {
    if let Some(w) = Wlan::open() {
        unsafe { WlanDisconnect(w.client, &w.plate, None) };
    }
    changed();
}

/// `None` without a Bluetooth radio.
pub fn read_bluetooth(signal: &Arc<Signal>) -> Option<Bluetooth> {
    let enabled = radio(signal, RadioKind::Bluetooth)?.State() == Ok(RadioState::On);
    if !enabled {
        return Some(Bluetooth { enabled, devices: vec![] });
    }
    let is_audio = is_audio();
    let mut v: Vec<Device> = vec![];
    for filter_text in [BluetoothDevice::GetDeviceSelectorFromPairingState(true), BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)] {
        for a in filter_text.ok().and_then(|f| paired(signal, &f)).into_iter().flatten() {
            // A device may speak both ways.
            match v.iter_mut().find(|o| o.id == a.id) {
                Some(o) => o.connected |= a.connected,
                None => v.push(Device { is_audio: is_audio.contains_key(&a.id), ..a }),
            }
        }
    }
    if v.iter().any(|a| a.connected) {
        // Off, what's kept is from the last time.
        let charges = battery::charges();
        v.iter_mut().filter(|a| a.connected).for_each(|a| a.battery = charges.get(&a.id).copied());
    }
    v.sort_by(|a, b| (b.connected, b.is_audio).cmp(&(a.connected, a.is_audio)).then_with(|| a.name.cmp(&b.name)));
    Some(Bluetooth { enabled, devices: v })
}

fn paired(signal: &Arc<Signal>, filter_text: &HSTRING) -> Option<Vec<Device>> {
    const CONNECTED: &str = "System.Devices.Aep.IsConnected";
    const CONTAINER: &str = "System.Devices.Aep.ContainerId";
    let fields = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(CONNECTED), HSTRING::from(CONTAINER)]);
    let hits = result_text!(signal, DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(filter_text, &fields, DeviceInformationKind::AssociationEndpoint).ok()?)?;
    let one = |d: DeviceInformation| {
        let p = d.Properties().ok()?;
        let connected = p.Lookup(&CONNECTED.into()).ok().and_then(|v| v.cast::<windows::Foundation::IPropertyValue>().ok()?.GetBoolean().ok()).unwrap_or(false);
        let container = p.Lookup(&CONTAINER.into()).ok()?.cast::<windows::Foundation::IPropertyValue>().ok()?.GetGuid().ok()?;
        let name = d.Name().ok()?.to_string();
        (!name.is_empty()).then(|| Device { id: format!("{container:?}"), name, connected, is_audio: false, battery: None })
    };
    Some(hits.into_iter().filter_map(one).collect())
}

/// The audio endpoints of each Bluetooth device, connected or not, by its id.
fn is_audio() -> HashMap<String, Vec<IKsControl>> {
    let mut m: HashMap<String, Vec<IKsControl>> = HashMap::new();
    let _ = (|| -> windows_core::Result<()> {
        unsafe {
            let everything: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let tips = everything.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
            for i in 0..tips.GetCount()? {
                let Ok(tip) = tips.Item(i) else { continue };
                if let Ok((container, control)) = control(&everything, &tip) {
                    m.entry(format!("{container:?}")).or_default().push(control);
                }
            }
        }
        Ok(())
    })();
    m
}

/// The Bluetooth driver control behind an audio endpoint; fails on the ones that aren't Bluetooth.
unsafe fn control(everything: &IMMDeviceEnumerator, tip: &IMMDevice) -> windows_core::Result<(GUID, IKsControl)> {
    let container = PropVariantToGUID(&tip.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Devices_ContainerId)?)?;
    let other_side = tip.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetConnectedTo()?;
    let id = other_side.cast::<IPart>()?.GetTopologyObject()?.GetDeviceId()?;
    let name = id.to_string();
    let device = everything.GetDevice(id);
    CoTaskMemFree(Some(id.0.cast()));
    // Windows' Bluetooth audio drivers are called `bthenum`, `bthhfenum` and `bthleenum`.
    if !name.is_ok_and(|n| n.to_ascii_lowercase().contains("bth")) {
        return Err(windows_core::Error::empty());
    }
    Ok((container, device?.Activate::<IKsControl>(CLSCTX_ALL, None)?))
}

/// It may take a few seconds: the device needs to answer.
pub fn connect_bluetooth(id: &str, sim: bool) {
    const BLUETOOTH_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
    const READ: u32 = 1;
    let request = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: BLUETOOTH_AUDIO, Id: u32::from(!sim), Flags: READ } } };
    for c in is_audio().remove(id).into_iter().flatten() {
        let mut it_came = 0;
        // Each endpoint (music, calls) connects on its own; one that refuses doesn't stop the others.
        let _ = unsafe { c.KsProperty(&request, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut::<c_void>(), 0, &mut it_came) };
    }
    changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_row_per_network_and_the_known_first() {
        let r = |name: &str, profile: Option<&str>, signal, is_connected| WifiNetwork { name: name.into(), profile: profile.map(Into::into), signal, is_connected, holds_on: true };
        let v = join_up(
            [r("vizinho", None, 4, false), r("", None, 4, false), r("casa", None, 4, false), r("casa", Some("casa 2"), 2, true), r("bar", Some("bar"), 1, false), r("alto", None, 4, false)]
                .into_iter(),
        );
        assert_eq!(v, [r("casa", Some("casa 2"), 4, true), r("bar", Some("bar"), 1, false), r("alto", None, 4, false), r("vizinho", None, 4, false)]);
        assert_eq!(join_up((0..20).map(|i| r(&i.to_string(), None, 1, false))).len(), NETWORKS);
    }
}
