//! Hora, rede, bateria, volume, o teclado e quem usa o microfone e a câmera.
mod em_uso;
mod teclado;

pub use teclado::usar as usar_teclado;

use doca_tipos::{Bateria, Rede, Status, Teclado, Uso, Volume};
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
const PASSO: Duration = Duration::from_secs(3);
/// Perguntar pela rede é quase todo o custo de uma leitura. O Windows avisa quando ela muda; só a força do sinal, não.
const PASSO_DA_REDE: Duration = Duration::from_secs(15);

pub fn ler() -> Status {
    ler_com(saida().ok().as_ref(), &mut Devagar::novo())
}

/// O que muda pouco e custa mais a ler, guardado entre uma leitura e outra.
struct Devagar {
    em_uso: Option<em_uso::Uso>,
    teclado: Option<Teclado>,
    rede: Option<(Instant, Rede)>,
    /// Quantas leituras faltam para conferir os teclados instalados.
    falta: u32,
}

impl Devagar {
    fn novo() -> Devagar {
        Devagar { em_uso: em_uso::Uso::novo(), teclado: None, rede: None, falta: 0 }
    }
    fn rede(&mut self) -> Rede {
        match self.rede {
            Some((quando, r)) if quando.elapsed() < PASSO_DA_REDE => r,
            _ => self.rede.insert((Instant::now(), rede())).1,
        }
    }
    fn teclado(&mut self) -> Option<Teclado> {
        self.falta = match self.falta.checked_sub(1) {
            Some(n) => n,
            None => {
                let novos = teclado::instalados();
                if novos.as_ref().map(|t| &t.todos) != self.teclado.as_ref().map(|t| &t.todos) {
                    self.teclado = novos;
                }
                20
            }
        };
        self.so_o_atual();
        self.teclado.clone()
    }
    /// Devolve se mudou.
    fn so_o_atual(&mut self) -> bool {
        let Some(t) = &mut self.teclado else { return false };
        let agora = teclado::da_frente().and_then(|h| t.todos.iter().position(|e| e.id == h)).unwrap_or(t.atual);
        std::mem::replace(&mut t.atual, agora) != agora
    }
}

/// De 0 a 1. Com o som parado há um tempo, o Windows acorda o dispositivo e isto pode segurar quem chama por até 1/3 s.
pub fn definir_volume(nivel: f32) {
    if nivel.is_nan() {
        return;
    }
    let nivel = nivel.clamp(0.0, 1.0);
    let Ok(s) = saida() else { return };
    unsafe {
        // Sem dispositivo ou com ele sumindo agora não há o que mudar: o vigia conta o estado real.
        if s.SetMasterVolumeLevelScalar(nivel, std::ptr::null()).is_ok() && nivel > 0.0 {
            let _ = s.SetMute(false, std::ptr::null());
        }
    }
}

pub fn alternar_mudo() {
    let Ok(s) = saida() else { return };
    unsafe {
        if let Ok(mudo) = s.GetMute() {
            let _ = s.SetMute(!mudo.as_bool(), std::ptr::null());
        }
    }
}

/// Enquanto existir, `aviso` é chamado (de outra thread) com o estado novo, só quando ele muda.
/// Soltar espera o aviso em curso acabar, então `aviso` não pode esperar pela thread que solta.
pub struct Vigia {
    envio: Sender<Evento>,
    thread: Option<JoinHandle<()>>,
}

pub fn vigiar(aviso: impl Fn(Status) + Send + 'static) -> Vigia {
    // Lido aqui, e não na thread, para que nada mude sem aviso depois que esta função volta.
    let inicial = ler();
    let (envio, recebe) = channel();
    let para_eventos = envio.clone();
    let thread = std::thread::Builder::new().name("doca-status".into()).spawn(move || {
        let mut atual = inicial;
        let mut devagar = Devagar::novo();
        let _dispositivos = Dispositivos::novo(para_eventos.clone());
        let _rede = AvisoDaRede::novo(para_eventos.clone());
        let mut ouvido = Ouvido::novo(para_eventos.clone());
        loop {
            let novo = ler_com(ouvido.as_ref().map(|o| &o.saida), &mut devagar);
            // O dispositivo sumiu ou o serviço de áudio reiniciou: tenta de novo no próximo passo.
            if novo.volume.is_none() {
                ouvido = None;
            }
            if trocar(novo, &mut atual) {
                aviso(atual.clone());
            }
            let agora = unsafe { GetLocalTime() };
            let proxima = Instant::now() + PASSO.min(ate_o_minuto(agora.wSecond, agora.wMilliseconds));
            let tem_teclado = devagar.teclado.is_some();
            let espera = || {
                let falta = proxima.saturating_duration_since(Instant::now());
                recebe.recv_timeout(if tem_teclado { falta.min(teclado::PASSO) } else { falta })
            };
            let mut evento = espera();
            // Arrastar o volume gera dezenas de eventos: só o volume é relido, sem tocar na rede nem adiar o relógio.
            // O teclado também é conferido sozinho, mais vezes que o resto.
            while matches!(evento, Ok(Evento::Volume) | Err(RecvTimeoutError::Timeout)) && Instant::now() < proxima {
                let mut novo = atual.clone();
                if evento.is_ok() {
                    novo.volume = ouvido.as_ref().and_then(|o| ler_volume(&o.saida));
                    if novo.volume.is_none() {
                        break;
                    }
                } else if devagar.so_o_atual() {
                    novo.teclado = devagar.teclado.clone();
                }
                if trocar(novo, &mut atual) {
                    aviso(atual.clone());
                }
                evento = espera();
            }
            match evento {
                Ok(Evento::Fim) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Evento::Rede) => devagar.rede = None,
                Ok(Evento::Dispositivo) => ouvido = Ouvido::novo(para_eventos.clone()),
                _ if ouvido.is_none() => ouvido = Ouvido::novo(para_eventos.clone()),
                _ => {}
            }
        }
    });
    Vigia { envio, thread: thread.ok() }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        let _ = self.envio.send(Evento::Fim);
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

enum Evento {
    Volume,
    Rede,
    Dispositivo,
    Fim,
}

fn trocar(novo: Status, atual: &mut Status) -> bool {
    let mudou = *atual != novo;
    *atual = novo;
    mudou
}

/// Os fusos são de minutos inteiros, então a virada local é a virada do relógio do sistema.
fn ate_o_minuto(segundo: u16, milissegundo: u16) -> Duration {
    let passou = u64::from(segundo) * 1000 + u64::from(milissegundo);
    Duration::from_millis(60_000u64.saturating_sub(passou).max(1))
}

fn ler_com(saida: Option<&IAudioEndpointVolume>, devagar: &mut Devagar) -> Status {
    let agora = unsafe { GetLocalTime() };
    let (microfone, camera) = devagar.em_uso.as_mut().map(em_uso::Uso::ler).unwrap_or_default();
    Status { hora: hora(&agora), data: data(&agora), rede: devagar.rede(), bateria: bateria(), volume: saida.and_then(ler_volume), uso: uso(), teclado: devagar.teclado(), microfone, camera }
}

/// O processador desde a leitura anterior, e a memória agora.
fn uso() -> Uso {
    // Ocupado e total na leitura anterior, e o resultado dela.
    static ANTES: Mutex<(u64, u64, f32)> = Mutex::new((0, 0, 0.0));
    let mut antes = ANTES.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut ocioso, mut nucleo, mut usuario) = Default::default();
    if unsafe { GetSystemTimes(Some(&mut ocioso), Some(&mut nucleo), Some(&mut usuario)) }.is_ok() {
        let n = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        // O tempo de núcleo já inclui o ocioso.
        let total = n(nucleo) + n(usuario);
        let ocupado = total.saturating_sub(n(ocioso));
        // Meio segundo por núcleo não dá uma média que preste.
        if total.saturating_sub(antes.1) > 5_000_000 {
            let parte = ocupado.saturating_sub(antes.0) as f32 / (total - antes.1) as f32;
            *antes = (ocupado, total, if antes.1 == 0 { 0.0 } else { parte });
        }
    }
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let memoria = unsafe { GlobalMemoryStatusEx(&mut m) }.map_or(0.0, |()| m.dwMemoryLoad as f32 / 100.0);
    Uso { processador: degrau(antes.2), memoria: degrau(memoria) }
}

/// De 2 em 2%, para o computador parado não ficar redesenhando a dock.
fn degrau(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 50.0).round() / 50.0
}

fn texto(preencher: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut b = [0u16; 128];
    let n = preencher(&mut b);
    // O total devolvido conta o zero final; 0 é erro.
    String::from_utf16_lossy(&b[..(n.max(1) as usize - 1).min(b.len())])
}

fn hora(t: &SYSTEMTIME) -> String {
    texto(|b| unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(b)) })
}

fn data(t: &SYSTEMTIME) -> String {
    let regiao = HSTRING::from(doca_idioma::regiao());
    let dia_e_mes = texto(|b| unsafe { GetLocaleInfoEx(&regiao, LOCALE_SMONTHDAY, Some(b)) });
    let formato = HSTRING::from(formato_da_data(&dia_e_mes));
    texto(|b| unsafe { GetDateFormatEx(&regiao, ENUM_DATE_FORMATS_FLAGS(0), Some(t), &formato, Some(b), PCWSTR::null()) })
}

/// O "dia e mês" do idioma ("d 'de' MMMM") com o mês curto e o dia da semana na frente.
fn formato_da_data(dia_e_mes: &str) -> String {
    let dia_e_mes = if dia_e_mes.is_empty() { "d MMM" } else { dia_e_mes };
    // Em japonês, chinês e coreano o dia da semana vem depois.
    if dia_e_mes.contains(['月', '월']) {
        return format!("{dia_e_mes} ddd");
    }
    format!("ddd, {}", dia_e_mes.replace("MMMM", "MMM"))
}

fn rede() -> Rede {
    com();
    let internet = NetworkInformation::GetInternetConnectionProfile().ok();
    if let Some(r) = internet.as_ref().and_then(tipo) {
        return r;
    }
    // Sem internet, ou por VPN: vale a ligação física que estiver de pé.
    let fisica = NetworkInformation::GetConnectionProfiles()
        .ok()
        .and_then(|perfis| perfis.into_iter().filter(|p| p.GetNetworkConnectivityLevel().is_ok_and(|n| n != NetworkConnectivityLevel::None)).find_map(|p| tipo(&p)));
    fisica.unwrap_or(if internet.is_some() { Rede::Cabo } else { Rede::Nenhuma })
}

fn tipo(p: &ConnectionProfile) -> Option<Rede> {
    const ETHERNET: u32 = 6;
    if p.IsWlanConnectionProfile().unwrap_or(false) {
        return Some(Rede::Wifi(barras(p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(0))));
    }
    (p.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).ok()? == ETHERNET).then_some(Rede::Cabo)
}

/// O Windows dá de 0 a 5; qualquer sinal mostra ao menos uma barra.
fn barras(windows: u8) -> u8 {
    (windows.min(5) * 4 + 2) / 5
}

fn bateria() -> Option<Bateria> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    bateria_de(s.BatteryFlag, s.BatteryLifePercent)
}

fn bateria_de(sinais: u8, porcento: u8) -> Option<Bateria> {
    const CARREGANDO: u8 = 8;
    const SEM_BATERIA: u8 = 128;
    // 255 é "não sei", nos dois campos.
    if sinais & SEM_BATERIA != 0 || porcento > 100 {
        return None;
    }
    Some(Bateria { carga: f32::from(porcento) / 100.0, carregando: sinais & CARREGANDO != 0 })
}

/// Deixa o COM pronto para qualquer thread do processo, sem mudar o modo da thread de quem chama.
fn com() {
    static UMA_VEZ: std::sync::Once = std::sync::Once::new();
    UMA_VEZ.call_once(|| {
        // Se falhar, as chamadas seguintes devolvem erro e o campo fica vazio.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn enumerador() -> Result<IMMDeviceEnumerator> {
    com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn saida() -> Result<IAudioEndpointVolume> {
    unsafe { enumerador()?.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None) }
}

fn ler_volume(s: &IAudioEndpointVolume) -> Option<Volume> {
    unsafe { Some(Volume { nivel: s.GetMasterVolumeLevelScalar().ok()?, mudo: s.GetMute().ok()?.as_bool() }) }
}

/// O registro nas mudanças de rede, desfeito ao soltar.
struct AvisoDaRede(i64);

impl AvisoDaRede {
    fn novo(envio: Sender<Evento>) -> Option<Self> {
        com();
        let avisa = NetworkStatusChangedEventHandler::new(move |_| {
            let _ = envio.send(Evento::Rede);
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&avisa).ok().map(AvisoDaRede)
    }
}

impl Drop for AvisoDaRede {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

/// O registro no volume do dispositivo padrão, desfeito ao soltar.
struct Ouvido {
    saida: IAudioEndpointVolume,
    retorno: IAudioEndpointVolumeCallback,
}

impl Ouvido {
    fn novo(envio: Sender<Evento>) -> Option<Self> {
        let saida = saida().ok()?;
        let retorno: IAudioEndpointVolumeCallback = AoMudarVolume(envio).into();
        unsafe { saida.RegisterControlChangeNotify(&retorno) }.ok()?;
        Some(Self { saida, retorno })
    }
}

impl Drop for Ouvido {
    fn drop(&mut self) {
        let _ = unsafe { self.saida.UnregisterControlChangeNotify(&self.retorno) };
    }
}

/// O registro na troca de dispositivo padrão, desfeito ao soltar.
struct Dispositivos {
    enumerador: IMMDeviceEnumerator,
    retorno: IMMNotificationClient,
}

impl Dispositivos {
    fn novo(envio: Sender<Evento>) -> Option<Self> {
        let enumerador = enumerador().ok()?;
        let retorno: IMMNotificationClient = AoTrocarDispositivo(envio).into();
        unsafe { enumerador.RegisterEndpointNotificationCallback(&retorno) }.ok()?;
        Some(Self { enumerador, retorno })
    }
}

impl Drop for Dispositivos {
    fn drop(&mut self) {
        let _ = unsafe { self.enumerador.UnregisterEndpointNotificationCallback(&self.retorno) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct AoMudarVolume(Sender<Evento>);

impl IAudioEndpointVolumeCallback_Impl for AoMudarVolume_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Evento::Volume);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct AoTrocarDispositivo(Sender<Evento>);

impl IMMNotificationClient_Impl for AoTrocarDispositivo_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, fluxo: EDataFlow, papel: ERole, _: &PCWSTR) -> Result<()> {
        if fluxo == eRender && papel == eConsole {
            let _ = self.0.send(Evento::Dispositivo);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn espera_ate_o_minuto() {
        assert_eq!(ate_o_minuto(0, 0), Duration::from_secs(60));
        assert_eq!(ate_o_minuto(59, 250), Duration::from_millis(750));
        // Nunca zero, nem no segundo bissexto: o laço não pode girar em falso.
        assert_eq!(ate_o_minuto(60, 5), Duration::from_millis(1));
    }

    #[test]
    fn barras_de_sinal() {
        assert_eq!([0, 1, 2, 3, 4, 5, 200].map(barras), [0, 1, 2, 2, 3, 4, 4]);
    }

    #[test]
    fn bateria_ausente_ou_desconhecida() {
        assert_eq!(bateria_de(128, 255), None);
        assert_eq!(bateria_de(255, 50), None);
        assert_eq!(bateria_de(1, 255), None);
        assert_eq!(bateria_de(9, 80), Some(Bateria { carga: 0.8, carregando: true }));
        assert_eq!(bateria_de(0, 50), Some(Bateria { carga: 0.5, carregando: false }));
    }

    #[test]
    fn data_curta_em_cada_idioma() {
        assert_eq!(formato_da_data("d 'de' MMMM"), "ddd, d 'de' MMM");
        assert_eq!(formato_da_data("MMMM d"), "ddd, MMM d");
        assert_eq!(formato_da_data(""), "ddd, d MMM");
    }

    #[test]
    fn so_troca_quando_muda() {
        let mut s = Status { hora: "14:32".into(), ..Default::default() };
        assert!(!trocar(s.clone(), &mut s));
        let novo = Status { volume: Some(Volume { nivel: 0.5, mudo: false }), ..s.clone() };
        assert!(trocar(novo.clone(), &mut s));
        assert_eq!(s, novo);
    }
}
