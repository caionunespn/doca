//! Quem está com o microfone ou a câmera abertos, pelo registro que o Windows mostra em Privacidade.
use doca_tipos::{Microfone, Quem};
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCapture, DEVICE_STATE_ACTIVE};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_core::{w, Result, HSTRING, PCWSTR, PWSTR};

const RAIZ: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore");
/// Onde ficam os programas que não vieram da Loja, com `#` no lugar de cada `\` do caminho.
const DE_FORA: &str = "NonPackaged";

/// Só relê o registro depois que ele muda.
pub struct Uso {
    raiz: HKEY,
    mudou: HANDLE,
    microfone: Vec<Quem>,
    camera: Vec<Quem>,
}

impl Uso {
    pub fn novo() -> Option<Uso> {
        unsafe {
            let mut raiz = HKEY::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, RAIZ, None, KEY_READ, &mut raiz).ok().ok()?;
            let Ok(mudou) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(raiz);
                return None;
            };
            let mut u = Uso { raiz, mudou, microfone: vec![], camera: vec![] };
            u.reler();
            Some(u)
        }
    }

    pub fn ler(&mut self) -> (Option<Microfone>, Vec<Quem>) {
        if unsafe { WaitForSingleObject(self.mudou, 0) } == WAIT_OBJECT_0 {
            self.reler();
        }
        // Quem cai sem fechar o microfone fica marcado como se ainda o usasse.
        let rodando = if self.microfone.is_empty() && self.camera.is_empty() { vec![] } else { rodando() };
        let vivos = |v: &[Quem]| v.iter().filter(|q| vive(&q.id, &rodando)).cloned().collect::<Vec<_>>();
        let quem = vivos(&self.microfone);
        let microfone = (!quem.is_empty()).then(|| Microfone { quem, mudo: todos_mudos().unwrap_or(false) });
        (microfone, vivos(&self.camera))
    }

    fn reler(&mut self) {
        unsafe {
            // Antes de ler, para não perder o que mudar no meio.
            let _ = RegNotifyChangeKeyValue(self.raiz, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_THREAD_AGNOSTIC, Some(self.mudou), true);
            self.microfone = abertos(self.raiz, "microphone");
            self.camera = abertos(self.raiz, "webcam");
        }
    }
}

impl Drop for Uso {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.raiz);
            let _ = CloseHandle(self.mudou);
        }
    }
}

unsafe fn abertos(raiz: HKEY, recurso: &str) -> Vec<Quem> {
    let mut v = vec![];
    for dentro in [recurso.to_string(), format!(r"{recurso}\{DE_FORA}")] {
        let mut h = HKEY::default();
        if RegOpenKeyExW(raiz, &HSTRING::from(&dentro), None, KEY_READ, &mut h).is_err() {
            continue;
        }
        for i in 0.. {
            let mut b = [0u16; 512];
            let mut n = b.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let nome = HSTRING::from_wide(&b[..n as usize]);
            let tempo = |qual| {
                let (mut t, mut n) = (0u64, 8u32);
                RegGetValueW(h, &nome, qual, RRF_RT_REG_QWORD, None, Some(&raw mut t as _), Some(&mut n)).is_ok().then_some(t)
            };
            if tempo(w!("LastUsedTimeStart")).is_some_and(|t| t > 0) && tempo(w!("LastUsedTimeStop")) == Some(0) {
                v.push(quem(&nome.to_string_lossy()));
            }
        }
        let _ = RegCloseKey(h);
    }
    v
}

/// O caminho do executável ou, da Loja, a família do pacote.
fn quem(chave: &str) -> Quem {
    if !chave.contains('#') {
        return Quem { id: chave.into(), nome: chave.split(['_', '.']).filter(|p| !p.is_empty()).nth(1).unwrap_or(chave).into() };
    }
    let id = chave.replace('#', r"\");
    let nome = Path::new(&id).file_stem().map_or_else(|| id.clone(), |n| n.to_string_lossy().into_owned());
    Quem { id, nome }
}

/// shortcut: de um pacote da Loja só se tem a família, e ele conta como vivo.
fn vive(id: &str, rodando: &[String]) -> bool {
    let Some((_, exe)) = id.rsplit_once('\\') else { return true };
    rodando.iter().any(|r| r.eq_ignore_ascii_case(exe))
}

fn rodando() -> Vec<String> {
    let mut v = vec![];
    unsafe {
        let Ok(foto) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(foto, &mut p).is_ok();
        while tem {
            v.push(String::from_utf16_lossy(p.szExeFile.split(|c| *c == 0).next().unwrap_or_default()));
            tem = Process32NextW(foto, &mut p).is_ok();
        }
        let _ = CloseHandle(foto);
    }
    v
}

fn todos_mudos() -> Result<bool> {
    unsafe {
        let todos = super::enumerador()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let n = todos.GetCount()?;
        for i in 0..n {
            if !todos.Item(i)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?.GetMute()?.as_bool() {
                return Ok(false);
            }
        }
        Ok(n > 0)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn de_quem_e_a_chave() {
        let q = quem("C:#Programas#Zoom#Zoom.exe");
        assert_eq!((q.id.as_str(), q.nome.as_str()), (r"C:\Programas\Zoom\Zoom.exe", "Zoom"));
        assert_eq!(quem("Microsoft.GamingApp_8wekyb3d8bbwe").nome, "GamingApp");
    }

    #[test]
    fn quem_caiu_nao_conta() {
        let rodando = ["zoom.exe".to_string()];
        assert!(vive(r"C:\Zoom.exe", &rodando) && vive("Loja.App_123", &rodando));
        assert!(!vive(r"C:\Outro.exe", &rodando));
    }
}
