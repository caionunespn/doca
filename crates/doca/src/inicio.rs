//! Instalar para a própria pessoa, e iniciar com o Windows pela lista dela no registro.
use doca_idioma::{t, tf};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

const CHAVE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn lugar() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\Doca\doca.exe"))
}

/// Este processo é o instalado, e não um de teste.
pub fn instalada() -> bool {
    std::env::current_exe().is_ok_and(|e| lugar().is_some_and(|l| e.as_os_str().eq_ignore_ascii_case(l.as_os_str())))
}

/// Fecha a que estiver aberta e só volta quando ela e o guarda saíram e a barra do Windows voltou.
pub fn sair() -> std::result::Result<(), String> {
    let eu = std::process::id();
    // A de outra pessoa neste computador não atrapalha: cada uma tem a sua cópia. É de outra a que está noutra
    // sessão e não abre para nós; a desta sessão conta mesmo sem abrir, porque pode ser a nossa como administrador.
    let sessao = |id| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(id, &mut s) }.ok().map(|_| s)
    };
    let abre = |id| unsafe { OpenProcess(PROCESS_TERMINATE, false, id).map(|p| _ = CloseHandle(p)).is_ok() };
    let minha = |id| sessao(id) == sessao(eu) || abre(id);
    let abertas = || crate::alivio::processos().iter().any(|p| p.id != eu && p.nome.eq_ignore_ascii_case("doca.exe") && minha(p.id));
    let mut dono = 0;
    unsafe {
        if let Ok(aberta) = FindWindowW(crate::CENTRAL, None) {
            GetWindowThreadProcessId(aberta, Some(&mut dono));
            _ = PostMessageW(Some(aberta), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    for volta in 0..60 {
        if !abertas() {
            doca_barra::restaurar();
            return if doca_barra::pendente() { Err(t("a barra do Windows não voltou").into()) } else { Ok(()) };
        }
        // Travada, não atende ao pedido; encerrada, o guarda dela devolve a barra.
        if volta == 32 && dono != 0 {
            unsafe {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, dono) {
                    _ = TerminateProcess(p, 1);
                    _ = CloseHandle(p);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(t("a Doca aberta não fechou").into())
}

/// Copia este executável para o lugar dele e o abre.
pub fn instalar() -> std::result::Result<(), String> {
    let destino = lugar().ok_or("sem LOCALAPPDATA para instalar")?;
    sair()?;
    let copiar = || {
        std::fs::create_dir_all(destino.parent().unwrap_or(&destino))?;
        std::fs::copy(std::env::current_exe()?, &destino)?;
        std::process::Command::new(&destino).spawn()
    };
    copiar().map(drop).map_err(|e| tf("não deu para instalar: {}", &[&e]))
}

/// Desfaz o que ela mudou no Windows; os arquivos ficam para o desinstalador.
pub fn desinstalar() -> std::result::Result<(), String> {
    sair().and(ligar(false))
}

pub fn ligar(sim: bool) -> std::result::Result<(), String> {
    let r = if sim {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let comando = HSTRING::from(format!("\"{}\"", exe.display()));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, CHAVE, w!("Doca"), REG_SZ.0, Some(comando.as_ptr() as _), (comando.len() as u32 + 1) * 2) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, CHAVE, w!("Doca")) } {
            ERROR_FILE_NOT_FOUND => return Ok(()),
            r => r,
        }
    };
    r.ok().map_err(|e| tf("não deu para mudar o início com o Windows: {}", &[&e]))
}
