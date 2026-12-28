//! Wi-Fi e Bluetooth: ver, ligar, desligar e conectar ao que o Windows já conhece. Nenhuma senha passa por aqui: rede
//! nova é com a janela do próprio Windows.
use crate::sinal::{resultado, Sinal, FIM, SEM_FIO};
use crate::Quadro;
use doca_idioma::t;
use doca_tipos::{Aparelho, Bluetooth, RedeWifi, Wifi};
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

/// Quem reler logo depois de um pedido nosso.
static OUVINTES: Mutex<Vec<Weak<Sinal>>> = Mutex::new(vec![]);
/// Mais que isto não cabe olhar de uma vez.
const REDES: usize = 8;

fn mudou() {
    OUVINTES.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.upgrade().map(|s| s.avisar(SEM_FIO)).is_some());
}

/// Chama `ler` até o fim: a cada 4 s, e a cada segundo por um tempo depois de um pedido, que não avisa quando acaba.
fn repetir(sinal: &Arc<Sinal>, mut ler: impl FnMut()) {
    OUVINTES.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(sinal));
    let mut atento = 0u32;
    loop {
        ler();
        let bits = sinal.esperar(Some(Duration::from_secs(if atento > 0 { 1 } else { 4 })));
        if bits & FIM != 0 {
            return;
        }
        atento = if bits & SEM_FIO != 0 { 10 } else { atento.saturating_sub(1) };
    }
}

pub fn vigiar_wifi(sinal: &Arc<Sinal>, quadro: &Quadro) {
    let mut vez = 0u32;
    repetir(sinal, || {
        if vez.is_multiple_of(6) {
            Wlan::abrir().inspect(Wlan::procurar);
        }
        vez += 1;
        quadro.wifi(ler_wifi(sinal));
    });
}
pub fn vigiar_bluetooth(sinal: &Arc<Sinal>, quadro: &Quadro) {
    repetir(sinal, || quadro.bluetooth(ler_bluetooth(sinal)));
}

fn radio(sinal: &Arc<Sinal>, tipo: RadioKind) -> Option<Radio> {
    let todos = resultado!(sinal, Radio::GetRadiosAsync().ok()?)?;
    todos.into_iter().find(|r| r.Kind() == Ok(tipo))
}

fn ligar(tipo: RadioKind, sim: bool) {
    let sinal = Arc::default();
    let _ = (|| {
        let r = radio(&sinal, tipo)?;
        resultado!(&sinal, Radio::RequestAccessAsync().ok()?);
        resultado!(&sinal, r.SetStateAsync(if sim { RadioState::On } else { RadioState::Off }).ok()?)
    })();
    mudou();
}
pub fn ligar_wifi(sim: bool) {
    ligar(RadioKind::WiFi, sim);
}
pub fn ligar_bluetooth(sim: bool) {
    ligar(RadioKind::Bluetooth, sim);
}

/// A primeira placa de Wi-Fi.
struct Wlan {
    cliente: HANDLE,
    placa: GUID,
    estado: WLAN_INTERFACE_STATE,
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.cliente, None) };
    }
}

impl Wlan {
    fn abrir() -> Option<Wlan> {
        unsafe {
            let (mut versao, mut cliente) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut versao, &mut cliente) != 0 {
                return None;
            }
            let mut w = Wlan { cliente, placa: GUID::zeroed(), estado: wlan_interface_state_not_ready };
            let mut lista = std::ptr::null_mut();
            if WlanEnumInterfaces(cliente, None, &mut lista) != 0 || lista.is_null() {
                return None;
            }
            let primeira = ((*lista).dwNumberOfItems > 0).then(|| (*lista).InterfaceInfo[0]);
            WlanFreeMemory(lista.cast());
            let i = primeira?;
            (w.placa, w.estado) = (i.InterfaceGuid, i.isState);
            Some(w)
        }
    }
    fn procurar(&self) {
        unsafe { WlanScan(self.cliente, &self.placa, None, None, None) };
    }
    /// `None`: sem a permissão de local, o Windows não conta que redes há em volta.
    fn redes(&self) -> Option<Vec<RedeWifi>> {
        unsafe {
            let mut lista = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.cliente, &self.placa, 0, None, &mut lista);
            if r == ERROR_ACCESS_DENIED.0 {
                return None;
            }
            if r != 0 || lista.is_null() {
                return Some(vec![]);
            }
            let todas = std::slice::from_raw_parts((&raw const (*lista).Network).cast::<WLAN_AVAILABLE_NETWORK>(), (*lista).dwNumberOfItems as usize);
            let v = juntar(todas.iter().map(rede));
            WlanFreeMemory(lista.cast());
            Some(v)
        }
    }
}

fn rede(n: &WLAN_AVAILABLE_NETWORK) -> RedeWifi {
    let ssid = &n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)];
    let fim = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(n.strProfileName.len());
    let salva = n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
    RedeWifi {
        nome: String::from_utf8_lossy(ssid).into_owned(),
        perfil: salva.then(|| String::from_utf16_lossy(&n.strProfileName[..fim])),
        sinal: (n.wlanSignalQuality.min(100) + 12) as u8 / 25,
        conectada: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
        segura: n.bSecurityEnabled.as_bool(),
    }
}

/// Uma por nome, sem as escondidas: a conectada, as conhecidas, e o resto pelo sinal.
fn juntar(redes: impl Iterator<Item = RedeWifi>) -> Vec<RedeWifi> {
    let mut v: Vec<RedeWifi> = vec![];
    for r in redes.filter(|r| !r.nome.is_empty()) {
        match v.iter_mut().find(|o| o.nome == r.nome) {
            Some(o) => {
                o.perfil = o.perfil.take().or(r.perfil);
                (o.conectada, o.sinal) = (o.conectada || r.conectada, o.sinal.max(r.sinal));
            }
            None => v.push(r),
        }
    }
    v.sort_by(|a, b| (b.conectada, b.perfil.is_some(), b.sinal).cmp(&(a.conectada, a.perfil.is_some(), a.sinal)).then_with(|| a.nome.cmp(&b.nome)));
    v.truncate(REDES);
    v
}

/// O nome da rede em uso, que o Windows conta mesmo sem a permissão de local.
fn em_uso() -> Option<String> {
    NetworkInformation::GetConnectionProfiles().ok()?.into_iter().find_map(|p| {
        let serve = p.IsWlanConnectionProfile().ok()? && p.GetNetworkConnectivityLevel().ok()? != NetworkConnectivityLevel::None;
        serve.then(|| p.ProfileName().ok()).flatten().map(|n| n.to_string()).filter(|n| !n.is_empty())
    })
}

/// `None` sem placa de Wi-Fi.
pub fn ler_wifi(sinal: &Arc<Sinal>) -> Option<Wifi> {
    let w = Wlan::abrir()?;
    let ligado = radio(sinal, RadioKind::WiFi).is_none_or(|r| r.State() == Ok(RadioState::On));
    if !ligado {
        return Some(Wifi { ligado, conectando: false, rede: None, redes: Some(vec![]) });
    }
    let redes = w.redes();
    let rede =
        if w.estado == wlan_interface_state_connected { redes.iter().flatten().find(|r| r.conectada).map(|r| r.nome.clone()).or_else(em_uso).or_else(|| Some(t("Conectado").into())) } else { None };
    let conectando = [wlan_interface_state_associating, wlan_interface_state_authenticating, wlan_interface_state_discovering].contains(&w.estado);
    Some(Wifi { ligado, conectando, rede, redes })
}

pub fn conectar_wifi(perfil: &str) {
    if let Some(w) = Wlan::abrir() {
        let perfil = HSTRING::from(perfil);
        let como = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(perfil.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(w.cliente, &w.placa, &como, None) };
    }
    mudou();
}
pub fn desconectar_wifi() {
    if let Some(w) = Wlan::abrir() {
        unsafe { WlanDisconnect(w.cliente, &w.placa, None) };
    }
    mudou();
}

/// `None` sem rádio Bluetooth.
pub fn ler_bluetooth(sinal: &Arc<Sinal>) -> Option<Bluetooth> {
    let ligado = radio(sinal, RadioKind::Bluetooth)?.State() == Ok(RadioState::On);
    if !ligado {
        return Some(Bluetooth { ligado, aparelhos: vec![] });
    }
    let de_som = de_som();
    let mut v: Vec<Aparelho> = vec![];
    for filtro in [BluetoothDevice::GetDeviceSelectorFromPairingState(true), BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)] {
        for a in filtro.ok().and_then(|f| pareados(sinal, &f)).into_iter().flatten() {
            // Um aparelho pode falar dos dois jeitos.
            match v.iter_mut().find(|o| o.id == a.id) {
                Some(o) => o.conectado |= a.conectado,
                None => v.push(Aparelho { de_som: de_som.contains_key(&a.id), ..a }),
            }
        }
    }
    v.sort_by(|a, b| (b.conectado, b.de_som).cmp(&(a.conectado, a.de_som)).then_with(|| a.nome.cmp(&b.nome)));
    Some(Bluetooth { ligado, aparelhos: v })
}

fn pareados(sinal: &Arc<Sinal>, filtro: &HSTRING) -> Option<Vec<Aparelho>> {
    const CONECTADO: &str = "System.Devices.Aep.IsConnected";
    const CAIXA: &str = "System.Devices.Aep.ContainerId";
    let campos = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(CONECTADO), HSTRING::from(CAIXA)]);
    let achados = resultado!(sinal, DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(filtro, &campos, DeviceInformationKind::AssociationEndpoint).ok()?)?;
    let um = |d: DeviceInformation| {
        let p = d.Properties().ok()?;
        let conectado = p.Lookup(&CONECTADO.into()).ok().and_then(|v| v.cast::<windows::Foundation::IPropertyValue>().ok()?.GetBoolean().ok()).unwrap_or(false);
        let caixa = p.Lookup(&CAIXA.into()).ok()?.cast::<windows::Foundation::IPropertyValue>().ok()?.GetGuid().ok()?;
        let nome = d.Name().ok()?.to_string();
        (!nome.is_empty()).then(|| Aparelho { id: format!("{caixa:?}"), nome, conectado, de_som: false })
    };
    Some(achados.into_iter().filter_map(um).collect())
}

/// As pontas de som de cada aparelho Bluetooth, ligado ou não, pelo id dele.
fn de_som() -> HashMap<String, Vec<IKsControl>> {
    let mut m: HashMap<String, Vec<IKsControl>> = HashMap::new();
    let _ = (|| -> windows_core::Result<()> {
        unsafe {
            let todos: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let pontas = todos.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
            for i in 0..pontas.GetCount()? {
                let Ok(ponta) = pontas.Item(i) else { continue };
                if let Ok((caixa, controle)) = controle(&todos, &ponta) {
                    m.entry(format!("{caixa:?}")).or_default().push(controle);
                }
            }
        }
        Ok(())
    })();
    m
}

/// O controle do driver Bluetooth por trás de uma ponta de som; falha nas que não são Bluetooth.
unsafe fn controle(todos: &IMMDeviceEnumerator, ponta: &IMMDevice) -> windows_core::Result<(GUID, IKsControl)> {
    let caixa = PropVariantToGUID(&ponta.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Devices_ContainerId)?)?;
    let outro_lado = ponta.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetConnectedTo()?;
    let id = outro_lado.cast::<IPart>()?.GetTopologyObject()?.GetDeviceId()?;
    let nome = id.to_string();
    let aparelho = todos.GetDevice(id);
    CoTaskMemFree(Some(id.0.cast()));
    // Os drivers de som Bluetooth do Windows se chamam `bthenum`, `bthhfenum` e `bthleenum`.
    if !nome.is_ok_and(|n| n.to_ascii_lowercase().contains("bth")) {
        return Err(windows_core::Error::empty());
    }
    Ok((caixa, aparelho?.Activate::<IKsControl>(CLSCTX_ALL, None)?))
}

/// Pode levar alguns segundos: o aparelho precisa responder.
pub fn conectar_bluetooth(id: &str, sim: bool) {
    const SOM_BLUETOOTH: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
    const LER: u32 = 1;
    let pedido = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: SOM_BLUETOOTH, Id: u32::from(!sim), Flags: LER } } };
    for c in de_som().remove(id).into_iter().flatten() {
        let mut veio = 0;
        // Cada ponta (música, chamadas) se liga por si; a que recusa não impede as outras.
        let _ = unsafe { c.KsProperty(&pedido, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut::<c_void>(), 0, &mut veio) };
    }
    mudou();
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_linha_por_rede_e_as_conhecidas_primeiro() {
        let r = |nome: &str, perfil: Option<&str>, sinal, conectada| RedeWifi { nome: nome.into(), perfil: perfil.map(Into::into), sinal, conectada, segura: true };
        let v = juntar(
            [r("vizinho", None, 4, false), r("", None, 4, false), r("casa", None, 4, false), r("casa", Some("casa 2"), 2, true), r("bar", Some("bar"), 1, false), r("alto", None, 4, false)]
                .into_iter(),
        );
        assert_eq!(v, [r("casa", Some("casa 2"), 4, true), r("bar", Some("bar"), 1, false), r("alto", None, 4, false), r("vizinho", None, 4, false)]);
        assert_eq!(juntar((0..20).map(|i| r(&i.to_string(), None, 1, false))).len(), REDES);
    }
}
