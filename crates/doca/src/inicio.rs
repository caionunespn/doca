//! Instalar para a própria pessoa, e iniciar com o Windows pela lista dela no registro.
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

const CHAVE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn lugar() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\Doca\doca.exe"))
}

/// Este processo é o instalado, e não um de teste.
pub fn instalada() -> bool {
    std::env::current_exe().is_ok_and(|e| lugar().is_some_and(|l| e.as_os_str().eq_ignore_ascii_case(l.as_os_str())))
}

/// Fecha a que estiver aberta, copia este executável para o lugar dele e o abre.
pub fn instalar() -> std::result::Result<(), String> {
    let destino = lugar().ok_or("sem LOCALAPPDATA para instalar")?;
    unsafe {
        if let Ok(aberta) = FindWindowW(crate::CENTRAL, None) {
            _ = PostMessageW(Some(aberta), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let copiar = || {
        std::fs::create_dir_all(destino.parent().unwrap_or(&destino))?;
        std::fs::copy(std::env::current_exe()?, &destino)
    };
    // O arquivo só fica livre depois que a barra do Windows voltou e o guarda saiu.
    let mut r = copiar();
    for _ in 0..40 {
        if r.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        r = copiar();
    }
    r.and_then(|_| std::process::Command::new(&destino).spawn()).map(drop).map_err(|e| format!("não deu para instalar: {e}"))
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
    r.ok().map_err(|e| format!("não deu para mudar o início com o Windows: {e}"))
}
