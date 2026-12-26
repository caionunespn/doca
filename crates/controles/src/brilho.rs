//! Tela do notebook por WMI; sem ela, monitores externos por DDC/CI.
use crate::sinal::{Sinal, BRILHO, FIM};
use crate::Quadro;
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

/// Uma conversa por vez com a tela, que o DDC/CI se perde com duas, e o último pedido que ela aceitou.
static TELA: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
/// Com pedidos seguidos, o Windows ainda volta a um valor antigo por uns 600 ms antes de se acertar.
const ASSENTAR: Duration = Duration::from_secs(1);
/// Quem reler quando o brilho mudar, por aqui ou pelas teclas.
static OUVINTES: Mutex<Vec<Weak<Sinal>>> = Mutex::new(vec![]);

pub fn ler() -> Option<f32> {
    olhar().0
}

/// O brilho e, se ainda é só o pedido, em quanto tempo conferir o que a tela fez de verdade.
fn olhar() -> (Option<f32>, Option<Duration>) {
    let tela = TELA.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((nivel, falta)) = tela.and_then(|(nivel, quando)| Some((nivel, ASSENTAR.checked_sub(quando.elapsed())?))) {
        return (Some(nivel), Some(falta));
    }
    let nivel = ler_notebook().ok().or_else(|| {
        let mut nivel = None;
        nos_externos(|_, atual, maximo| {
            nivel = nivel.or(Some(fracao(atual, maximo)));
        });
        nivel
    });
    (nivel, None)
}

pub fn definir(nivel: f32) {
    if nivel.is_nan() {
        return;
    }
    let mut tela = TELA.lock().unwrap_or_else(PoisonError::into_inner);
    let pontos = em_pontos(nivel, 100);
    let mut aceitou = definir_notebook(pontos as u8).is_ok();
    if !aceitou {
        nos_externos(|monitor, _, maximo| {
            aceitou |= unsafe { SetVCPFeature(monitor, LUMINANCIA, em_pontos(nivel, maximo)) } != 0;
            // O padrão pede 50 ms antes da próxima conversa com o monitor.
            std::thread::sleep(Duration::from_millis(50));
        });
    }
    if aceitou {
        *tela = Some((fracao(pontos, 100), Instant::now()));
    }
    drop(tela);
    mudou();
}

/// Sem trabalho parado: as teclas de brilho avisam pela energia, e `definir` avisa daqui.
// shortcut: o brilho mudado nos botões de um monitor externo só aparece em `ler()`; o DDC/CI não avisa.
pub fn vigiar(sinal: &Arc<Sinal>, quadro: &Quadro) {
    OUVINTES.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(sinal));
    let _energia = Energia::nova();
    loop {
        let (nivel, conferir) = olhar();
        quadro.brilho(nivel);
        if sinal.esperar(conferir) & FIM != 0 {
            return;
        }
    }
}

fn mudou() {
    OUVINTES.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.upgrade().map(|s| s.avisar(BRILHO)).is_some());
}

struct Energia(HPOWERNOTIFY);

impl Energia {
    fn nova() -> Option<Self> {
        unsafe extern "system" fn ao_mudar(_: *const c_void, _: u32, _: *const c_void) -> u32 {
            mudou();
            0
        }
        let mut quem = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(ao_mudar), Context: std::ptr::null_mut() };
        let mut registro = std::ptr::null_mut();
        let r = unsafe { PowerSettingRegisterNotification(&GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS, DEVICE_NOTIFY_CALLBACK, HANDLE(&raw mut quem as *mut c_void), &mut registro) };
        (r == ERROR_SUCCESS).then_some(Self(HPOWERNOTIFY(registro as _)))
    }
}

impl Drop for Energia {
    fn drop(&mut self) {
        let _ = unsafe { PowerSettingUnregisterNotification(self.0) };
    }
}

fn fracao(atual: u32, maximo: u32) -> f32 {
    (atual as f32 / maximo.max(1) as f32).min(1.0)
}

fn em_pontos(nivel: f32, maximo: u32) -> u32 {
    (nivel.clamp(0.0, 1.0) * maximo as f32).round() as u32
}

fn wmi() -> Result<IWbemServices> {
    unsafe {
        let local: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let vazio = BSTR::new();
        let s = local.ConnectServer(&BSTR::from(r"root\WMI"), &vazio, &vazio, &vazio, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &vazio, None)?;
        em_nome_da_pessoa(&s)?;
        Ok(s)
    }
}

/// O WMI recusa o nível padrão do processo, que só identifica quem chama.
fn em_nome_da_pessoa(quem: impl Param<IUnknown>) -> Result<()> {
    const WINNT: u32 = 10;
    unsafe { CoSetProxyBlanket(quem, WINNT, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE) }
}

fn primeiro(s: &IWbemServices, consulta: &str) -> Result<IWbemClassObject> {
    unsafe {
        let achados = s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(consulta), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        em_nome_da_pessoa(&achados)?;
        let (mut um, mut quantos) = ([None], 0);
        achados.Next(3000, &mut um, &mut quantos).ok()?;
        let [Some(o)] = um else { return Err(windows_core::Error::empty()) };
        Ok(o)
    }
}

fn campo(o: &IWbemClassObject, nome: PCWSTR) -> Result<VARIANT> {
    let mut v = VARIANT::default();
    unsafe { o.Get(nome, 0, &mut v, None, None)? };
    Ok(v)
}

fn ler_notebook() -> Result<f32> {
    let o = primeiro(&wmi()?, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active = TRUE")?;
    Ok(fracao(u32::try_from(&campo(&o, w!("CurrentBrightness"))?)?, 100))
}

fn definir_notebook(porcento: u8) -> Result<()> {
    let s = wmi()?;
    let tela = primeiro(&s, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE")?;
    let caminho = BSTR::try_from(&campo(&tela, w!("__PATH"))?)?;
    unsafe {
        let (mut classe, mut entrada, mut saida) = (None, None, None);
        let sem_opcao = WBEM_GENERIC_FLAG_TYPE(0);
        s.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), sem_opcao, None, Some(&mut classe), None)?;
        let classe = classe.ok_or_else(windows_core::Error::empty)?;
        classe.GetMethod(w!("WmiSetBrightness"), 0, &mut entrada, &mut saida)?;
        let dados = entrada.ok_or_else(windows_core::Error::empty)?.SpawnInstance(0)?;
        dados.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        dados.Put(w!("Brightness"), 0, &VARIANT::from(porcento), 0)?;
        s.ExecMethod(&caminho, &BSTR::from("WmiSetBrightness"), sem_opcao, None, &dados, None, None)
    }
}

const LUMINANCIA: u8 = 0x10;

/// Chama `f` com o brilho e o máximo de cada monitor que responde.
fn nos_externos(mut f: impl FnMut(HANDLE, u32, u32)) {
    unsafe extern "system" fn juntar(m: HMONITOR, _: HDC, _: *mut RECT, lista: LPARAM) -> BOOL {
        (*(lista.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut telas: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(juntar), LPARAM(&raw mut telas as isize));
        for tela in telas {
            let mut quantos = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(tela, &mut quantos).is_err() {
                continue;
            }
            let mut fisicos = vec![PHYSICAL_MONITOR::default(); quantos as usize];
            if GetPhysicalMonitorsFromHMONITOR(tela, &mut fisicos).is_err() {
                continue;
            }
            for fisico in fisicos {
                let monitor = fisico.hPhysicalMonitor;
                let (mut atual, mut maximo) = (0, 0);
                if GetVCPFeatureAndVCPFeatureReply(monitor, LUMINANCIA, None, &mut atual, Some(&mut maximo)) != 0 && maximo > 0 {
                    f(monitor, atual, maximo);
                }
                let _ = DestroyPhysicalMonitor(monitor);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limites_do_brilho() {
        assert_eq!([-1., 0., 0.505, 1., 9.].map(|n| em_pontos(n, 100)), [0, 0, 51, 100, 100]);
        assert_eq!(em_pontos(0.5, 255), 128);
        assert_eq!((fracao(50, 100), fracao(120, 100), fracao(0, 0)), (0.5, 1.0, 0.0));
    }
}
