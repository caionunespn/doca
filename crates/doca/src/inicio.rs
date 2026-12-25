//! Iniciar com o Windows, pela lista da própria pessoa no registro.
use windows::core::*;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

const CHAVE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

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
