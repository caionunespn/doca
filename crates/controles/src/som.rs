mod roda;

use crate::sinal::{Sinal, DISPOSITIVO, FIM, NIVEL};
use crate::Quadro;
use doca_idioma::t;
use doca_tipos::{App, Imagem, Saida, SomPrograma, Volume};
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

pub use roda::rodar_programa;

/// O id dos sons do sistema, que não são de programa nenhum.
const SISTEMA: &str = "sistema";
const LADO_DO_ICONE: u32 = 48;

#[derive(Default)]
pub struct Leitura {
    pub saidas: Vec<Saida>,
    pub entradas: Vec<Saida>,
    pub programas: Vec<SomPrograma>,
    pub volume: Option<Volume>,
    pub microfone: Option<Volume>,
}

pub fn ler() -> Leitura {
    let mut fichas = Fichas::default();
    let Ok(som) = Som::abrir(&Arc::default()) else { return Leitura::default() };
    som.ler(&mut fichas);
    while fichas.buscar_um_icone() {}
    som.ler(&mut fichas)
}

pub fn vigiar(sinal: &Arc<Sinal>, quadro: &Quadro) {
    let mut fichas = Fichas::default();
    let mut som = Som::abrir(sinal).ok();
    loop {
        let leitura = som.as_ref().map(|s| s.ler(&mut fichas)).unwrap_or_default();
        // Sem saída, ou com o serviço de som reiniciado, que não avisa quando volta.
        let falhou = leitura.volume.is_none();
        quadro.som(leitura);
        let mut bits = sinal.esperar(Some(Duration::ZERO));
        // Os ícones entram um a um, depois do que já dá para mostrar: a primeira busca no shell é lenta.
        if bits == 0 && fichas.buscar_um_icone() {
            continue;
        }
        if bits == 0 {
            bits = sinal.esperar(falhou.then_some(Duration::from_secs(5)));
        }
        if bits & FIM != 0 {
            return;
        }
        if falhou || bits & DISPOSITIVO != 0 {
            som = Som::abrir(sinal).ok();
        }
    }
}

pub fn volume_programa(id: &str, nivel: f32) -> Result<()> {
    if nivel.is_nan() {
        return Ok(());
    }
    let nivel = nivel.clamp(0.0, 1.0);
    for (_, s) in sessoes_de(id)? {
        unsafe {
            s.SetMasterVolume(nivel, std::ptr::null())?;
            // Como no volume geral: mexer no controle tira do mudo.
            if nivel > 0.0 {
                s.SetMute(false, std::ptr::null())?;
            }
        }
    }
    Ok(())
}

pub fn mudo_programa(id: &str) -> Result<()> {
    let sessoes = sessoes_de(id)?;
    // O contrário do que a pessoa está vendo, igual em todas.
    let Some(visto) = agrupar(sessoes.iter().map(|(l, _)| l.clone())).pop() else { return Ok(()) };
    sessoes.iter().try_for_each(|(_, s)| unsafe { s.SetMute(!visto.mudo, std::ptr::null()) })
}

fn sessoes_de(id: &str) -> Result<Vec<(Lida, ISimpleAudioVolume)>> {
    let (_, _, sessoes) = levantar(&enumerador()?, |_| {})?;
    Ok(sessoes.into_iter().filter(|s| s.id.eq_ignore_ascii_case(id)).filter_map(|s| Some((s.ler()?, s.volume))).collect())
}

/// Não há API pública para trocar a saída padrão; esta é a do painel de som, a mesma do EarTrumpet e do SoundSwitch.
#[allow(non_snake_case, dead_code)]
mod politica {
    use super::*;
    /// Os métodos antes de `SetDefaultEndpoint` estão aqui só para guardar o lugar na tabela.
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
        pub unsafe fn SetDefaultEndpoint(&self, id: PCWSTR, papel: ERole) -> HRESULT;
    }
}
const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn usar_saida(id: &str) -> Result<()> {
    usar_dispositivo(eRender, id)
}

pub fn usar_entrada(id: &str) -> Result<()> {
    usar_dispositivo(eCapture, id)
}

fn usar_dispositivo(fluxo: EDataFlow, id: &str) -> Result<()> {
    // Só um dispositivo ligado deste lado chega à interface sem documentação.
    let (lista, _) = dispositivos(&enumerador()?, fluxo)?;
    let Some((d, _)) = lista.iter().find(|(d, _)| d.id == id) else { return Ok(()) };
    let id = HSTRING::from(&d.id);
    unsafe {
        let politica: politica::IPolicyConfig = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        [eConsole, eMultimedia, eCommunications].into_iter().try_for_each(|papel| politica.SetDefaultEndpoint(PCWSTR(id.as_ptr()), papel).ok())
    }
}

pub fn definir_microfone(nivel: f32) {
    if nivel.is_nan() {
        return;
    }
    let nivel = nivel.clamp(0.0, 1.0);
    let Ok(m) = microfone_padrao() else { return };
    unsafe {
        if m.SetMasterVolumeLevelScalar(nivel, std::ptr::null()).is_ok() && nivel > 0.0 {
            let _ = m.SetMute(false, std::ptr::null());
        }
    }
}

pub fn alternar_mudo_microfone() {
    let Ok(m) = microfone_padrao() else { return };
    unsafe {
        if let Ok(mudo) = m.GetMute() {
            let _ = m.SetMute(!mudo.as_bool(), std::ptr::null());
        }
    }
}

/// Ao devolver, só os que esta função calou, ou o padrão se foi outro quem calou. O que falha num não impede os outros.
pub fn calar_microfones(sim: bool) -> Result<()> {
    static CALADOS: Mutex<Vec<String>> = Mutex::new(vec![]);
    let mut calados = CALADOS.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut r, mut meu) = (Ok(()), false);
    unsafe {
        let todos = enumerador()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for i in 0..todos.GetCount()? {
            let mut um = || -> Result<()> {
                let d = todos.Item(i)?;
                let id = texto(d.GetId()?);
                let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
                if sim && !v.GetMute()?.as_bool() {
                    v.SetMute(true, std::ptr::null())?;
                    calados.push(id);
                } else if let Some(n) = calados.iter().position(|c| !sim && *c == id) {
                    meu = true;
                    v.SetMute(false, std::ptr::null())?;
                    // Um que está desligado agora continua na lista, para quando voltar.
                    calados.remove(n);
                }
                Ok(())
            };
            r = r.and(um());
        }
        if !sim && !meu {
            microfone_padrao()?.SetMute(false, std::ptr::null())?;
        }
    }
    r
}

fn microfone_padrao() -> Result<IAudioEndpointVolume> {
    unsafe { enumerador()?.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None) }
}

fn ler_volume(g: &IAudioEndpointVolume) -> Option<Volume> {
    unsafe { Some(Volume { nivel: g.GetMasterVolumeLevelScalar().ok()?, mudo: g.GetMute().ok()?.as_bool() }) }
}

/// O que uma sessão diz agora.
#[derive(Clone, Debug, PartialEq)]
struct Lida {
    id: String,
    tocando: bool,
    /// Está na saída padrão.
    padrao: bool,
    nivel: f32,
    mudo: bool,
}

/// Uma por programa: a que está tocando fala pelas outras, depois a que está na saída padrão.
fn agrupar(sessoes: impl IntoIterator<Item = Lida>) -> Vec<Lida> {
    let mut grupos: Vec<Lida> = vec![];
    for s in sessoes.into_iter().filter(|s| s.tocando || s.id != SISTEMA) {
        match grupos.iter_mut().find(|g| g.id.eq_ignore_ascii_case(&s.id)) {
            Some(g) if (s.tocando, s.padrao) > (g.tocando, g.padrao) => *g = Lida { id: std::mem::take(&mut g.id), ..s },
            Some(_) => {}
            None => grupos.push(s),
        }
    }
    grupos
}

fn enumerador() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Copia e libera um texto que o Windows alocou.
fn texto(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

/// Os dispositivos ligados de um lado (saída ou microfone), e o padrão entre eles.
fn dispositivos(e: &IMMDeviceEnumerator, fluxo: EDataFlow) -> Result<(Vec<(Saida, IMMDevice)>, Option<IMMDevice>)> {
    const NOME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    unsafe {
        let padrao = e.GetDefaultAudioEndpoint(fluxo, eConsole).ok();
        let id_padrao = padrao.as_ref().and_then(|d| d.GetId().ok()).map(texto);
        let lista = e.EnumAudioEndpoints(fluxo, DEVICE_STATE_ACTIVE)?;
        let todos = (0..lista.GetCount()?).filter_map(|i| {
            let d = lista.Item(i).ok()?;
            let id = texto(d.GetId().ok()?);
            let nome = d.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&NOME)).map(|n| n.to_string()).unwrap_or_default();
            Some((Saida { ativa: id_padrao.as_ref() == Some(&id), id, nome }, d))
        });
        Ok((todos.collect(), padrao))
    }
}

type Levantado = (Vec<Saida>, Option<IMMDevice>, Vec<Sessao>);

/// As saídas e as sessões vivas de todas elas. `antes` recebe o gerente de cada saída antes de listar as sessões.
fn levantar(e: &IMMDeviceEnumerator, mut antes: impl FnMut(IAudioSessionManager2)) -> Result<Levantado> {
    let (com_dispositivo, padrao) = dispositivos(e, eRender)?;
    let (mut saidas, mut sessoes) = (vec![], vec![]);
    for (saida, dispositivo) in com_dispositivo {
        // Uma saída que sumiu no meio não derruba as outras.
        let _ = (|| unsafe {
            let gerente: IAudioSessionManager2 = dispositivo.Activate(CLSCTX_ALL, None)?;
            antes(gerente.clone());
            let lista = gerente.GetSessionEnumerator()?;
            sessoes.extend((0..lista.GetCount()?).filter_map(|i| Sessao::nova(lista.GetSession(i).ok()?, saida.ativa)));
            Result::Ok(())
        })();
        saidas.push(saida);
    }
    Ok((saidas, padrao, sessoes))
}

struct Sessao {
    id: String,
    padrao: bool,
    controle: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
}

impl Sessao {
    /// `None` se expirou ou se o processo já acabou.
    fn nova(s: IAudioSessionControl, padrao: bool) -> Option<Self> {
        let controle: IAudioSessionControl2 = s.cast().ok()?;
        let volume = s.cast().ok()?;
        unsafe {
            if s.GetState().ok()? == AudioSessionStateExpired {
                return None;
            }
            let id = if controle.IsSystemSoundsSession() == S_OK { SISTEMA.into() } else { programa(controle.GetProcessId().ok()?)? };
            Some(Self { id, padrao, controle, volume })
        }
    }
    fn ler(&self) -> Option<Lida> {
        unsafe {
            let estado = self.controle.GetState().ok().filter(|e| *e != AudioSessionStateExpired)?;
            Some(Lida { id: self.id.clone(), tocando: estado == AudioSessionStateActive, padrao: self.padrao, nivel: self.volume.GetMasterVolume().ok()?, mudo: self.volume.GetMute().ok()?.as_bool() })
        }
    }
}

/// O AUMID de um programa empacotado, ou o caminho do executável.
fn programa(processo: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, processo).ok()?;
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

/// Nome e ícone de cada programa já visto; o ícone é `None` por fora enquanto não foi buscado.
#[derive(Default)]
struct Fichas(HashMap<String, (String, Option<Option<Arc<Imagem>>>)>);

impl Fichas {
    fn de(&mut self, id: &str) -> (String, Option<Arc<Imagem>>) {
        let (nome, icone) = self.0.entry(id.into()).or_insert_with(|| if id == SISTEMA { (t("Sons do sistema").into(), Some(None)) } else { (nome(id), None) });
        (nome.clone(), icone.clone().flatten())
    }
    /// Falso quando não falta nenhum.
    fn buscar_um_icone(&mut self) -> bool {
        let Some((id, (nome, icone))) = self.0.iter_mut().find(|(_, f)| f.1.is_none()) else { return false };
        let app = App { id: id.clone(), nome: nome.clone(), exe: None };
        // Em outra thread porque o shell muda o modo do COM da thread em que roda.
        *icone = Some(std::thread::spawn(move || doca_apps::icone(&app, LADO_DO_ICONE)).join().ok().flatten().map(Arc::new));
        true
    }
}

/// A descrição do executável, ou o nome no menu Iniciar de um programa empacotado.
fn nome(id: &str) -> String {
    let caminho = Path::new(id);
    let do_shell = || unsafe {
        if caminho.is_absolute() {
            SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(id), None)?.GetString(&PKEY_FileDescription)
        } else {
            SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(format!(r"shell:AppsFolder\{id}")), None)?.GetDisplayName(SIGDN_NORMALDISPLAY)
        }
    };
    let achado = do_shell().map(texto).unwrap_or_default().trim().to_string();
    if !achado.is_empty() {
        return achado;
    }
    if caminho.is_absolute() {
        caminho.file_stem().map_or_else(|| id.into(), |n| n.to_string_lossy().into_owned())
    } else {
        id.into()
    }
}

/// Tudo aberto e com os eventos ligados; soltar desliga.
struct Som {
    enumerador: IMMDeviceEnumerator,
    ao_trocar: IMMNotificationClient,
    saidas: Vec<Saida>,
    entradas: Vec<Saida>,
    geral: Option<IAudioEndpointVolume>,
    microfone: Option<IAudioEndpointVolume>,
    ao_mudar_geral: IAudioEndpointVolumeCallback,
    ao_mudar_mic: IAudioEndpointVolumeCallback,
    gerentes: Vec<IAudioSessionManager2>,
    ao_criar: IAudioSessionNotification,
    sessoes: Vec<Sessao>,
    ao_mudar_sessao: IAudioSessionEvents,
}

impl Som {
    fn abrir(sinal: &Arc<Sinal>) -> Result<Self> {
        // Montado antes de registrar: se algo falha no meio, o Drop desfaz o que já foi feito.
        let mut som = Som {
            enumerador: enumerador()?,
            ao_trocar: AoTrocarDispositivo(sinal.clone()).into(),
            saidas: vec![],
            entradas: vec![],
            geral: None,
            microfone: None,
            ao_mudar_geral: AoMudarGeral(sinal.clone()).into(),
            ao_mudar_mic: AoMudarGeral(sinal.clone()).into(),
            gerentes: vec![],
            ao_criar: AoCriarSessao(sinal.clone()).into(),
            sessoes: vec![],
            ao_mudar_sessao: AoMudarSessao(sinal.clone()).into(),
        };
        unsafe {
            som.enumerador.RegisterEndpointNotificationCallback(&som.ao_trocar)?;
            let (saidas, padrao, sessoes) = levantar(&som.enumerador, |g| {
                if g.RegisterSessionNotification(&som.ao_criar).is_ok() {
                    som.gerentes.push(g);
                }
            })?;
            som.saidas = saidas;
            som.sessoes = sessoes;
            for s in &som.sessoes {
                let _ = s.controle.RegisterAudioSessionNotification(&som.ao_mudar_sessao);
            }
            som.geral = padrao.and_then(|d| d.Activate(CLSCTX_ALL, None).ok());
            if let Some(g) = &som.geral {
                g.RegisterControlChangeNotify(&som.ao_mudar_geral)?;
            }
            // Sem microfone conectado não impede o som de funcionar.
            if let Ok((entradas, padrao_mic)) = dispositivos(&som.enumerador, eCapture) {
                som.entradas = entradas.into_iter().map(|(e, _)| e).collect();
                som.microfone = padrao_mic.and_then(|d| d.Activate(CLSCTX_ALL, None).ok());
                if let Some(m) = &som.microfone {
                    let _ = m.RegisterControlChangeNotify(&som.ao_mudar_mic);
                }
            }
        }
        Ok(som)
    }

    fn ler(&self, fichas: &mut Fichas) -> Leitura {
        let volume = self.geral.as_ref().and_then(ler_volume);
        let microfone = self.microfone.as_ref().and_then(ler_volume);
        let programas = agrupar(self.sessoes.iter().filter_map(Sessao::ler)).into_iter().map(|l| {
            let (nome, icone) = fichas.de(&l.id);
            SomPrograma { id: l.id, nome, icone, nivel: l.nivel, mudo: l.mudo }
        });
        let mut programas: Vec<_> = programas.collect();
        // A ordem do Windows muda quando uma sessão nasce; a da tela não deve pular.
        programas.sort_by_cached_key(|p| (p.nome.to_lowercase(), p.id.clone()));
        Leitura { saidas: self.saidas.clone(), entradas: self.entradas.clone(), programas, volume, microfone }
    }
}

impl Drop for Som {
    fn drop(&mut self) {
        unsafe {
            let _ = self.enumerador.UnregisterEndpointNotificationCallback(&self.ao_trocar);
            if let Some(g) = &self.geral {
                let _ = g.UnregisterControlChangeNotify(&self.ao_mudar_geral);
            }
            if let Some(m) = &self.microfone {
                let _ = m.UnregisterControlChangeNotify(&self.ao_mudar_mic);
            }
            for g in &self.gerentes {
                let _ = g.UnregisterSessionNotification(&self.ao_criar);
            }
            for s in &self.sessoes {
                let _ = s.controle.UnregisterAudioSessionNotification(&self.ao_mudar_sessao);
            }
        }
    }
}

// Os retornos só acendem um bit: chamar o som de dentro deles trava.

#[implement(IAudioEndpointVolumeCallback)]
struct AoMudarGeral(Arc<Sinal>);

impl IAudioEndpointVolumeCallback_Impl for AoMudarGeral_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.0.avisar(NIVEL);
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct AoCriarSessao(Arc<Sinal>);

impl IAudioSessionNotification_Impl for AoCriarSessao_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.0.avisar(DISPOSITIVO);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct AoMudarSessao(Arc<Sinal>);

impl IAudioSessionEvents_Impl for AoMudarSessao_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        self.0.avisar(NIVEL);
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, estado: AudioSessionState) -> Result<()> {
        // Levantar de novo larga a sessão que acabou.
        self.0.avisar(if estado == AudioSessionStateExpired { DISPOSITIVO } else { NIVEL });
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0.avisar(DISPOSITIVO);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct AoTrocarDispositivo(Arc<Sinal>);

impl IMMNotificationClient_Impl for AoTrocarDispositivo_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0.avisar(DISPOSITIVO);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.0.avisar(DISPOSITIVO);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.0.avisar(DISPOSITIVO);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, fluxo: EDataFlow, papel: ERole, _: &PCWSTR) -> Result<()> {
        if (fluxo == eRender || fluxo == eCapture) && papel == eConsole {
            self.0.avisar(DISPOSITIVO);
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

    fn lida(id: &str, tocando: bool, padrao: bool, nivel: f32) -> Lida {
        Lida { id: id.into(), tocando, padrao, nivel, mudo: false }
    }

    #[test]
    fn um_por_programa_e_quem_toca_fala() {
        let r = agrupar([
            lida(r"C:\a.exe", false, false, 0.1),
            lida(SISTEMA, false, true, 1.0),
            lida(r"C:\b.exe", false, false, 0.2),
            lida(r"c:\A.EXE", false, true, 0.3),
            lida(r"C:\b.exe", true, false, 0.4),
            lida(r"C:\b.exe", false, true, 0.5),
        ]);
        assert_eq!(r, [lida(r"C:\a.exe", false, true, 0.3), lida(r"C:\b.exe", true, false, 0.4)]);
        assert_eq!(agrupar([lida(SISTEMA, true, true, 1.0)]).len(), 1);
    }

    #[test]
    fn nome_sem_descricao_e_o_do_arquivo() {
        crate::com();
        assert_eq!(nome(r"C:\nao-existe\Coisa Boa.exe"), "Coisa Boa");
        assert_eq!(nome("Nada_x!App"), "Nada_x!App");
        // O próprio teste não tem descrição.
        let eu = std::env::current_exe().unwrap();
        assert_eq!(nome(&eu.to_string_lossy()), eu.file_stem().unwrap().to_string_lossy());
    }

    #[test]
    fn o_proprio_processo_e_um_caminho() {
        let id = programa(std::process::id()).unwrap();
        assert!(id.eq_ignore_ascii_case(&std::env::current_exe().unwrap().to_string_lossy()));
        assert_eq!(programa(0), None);
    }
}
