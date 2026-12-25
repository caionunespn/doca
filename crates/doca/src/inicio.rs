//! Instalar para a própria pessoa, e iniciar com o Windows pela lista dela no registro.
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

const CHAVE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn lugar() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\Doca\doca.exe"))
}

/// Este processo é o instalado, e não um de teste.
pub fn instalada() -> bool {
    std::env::current_exe().is_ok_and(|e| lugar().is_some_and(|l| e.as_os_str().eq_ignore_ascii_case(l.as_os_str())))
}

/// Copia este executável para o lugar dele e o abre.
pub fn instalar() -> std::result::Result<(), String> {
    let destino = lugar().ok_or("sem LOCALAPPDATA para instalar")?;
    let copiar = || {
        std::fs::create_dir_all(destino.parent().unwrap_or(&destino))?;
        std::fs::copy(std::env::current_exe()?, &destino)?;
        std::process::Command::new(&destino).spawn()
    };
    copiar().map(drop).map_err(|e| format!("não deu para instalar (a Doca está aberta?): {e}"))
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
