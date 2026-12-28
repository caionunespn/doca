//! Bloquear, suspender, reiniciar e desligar.
use doca_idioma::{t, tf};
use doca_tipos::Energia;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;

pub fn fazer(e: Energia) -> Result<(), String> {
    match e {
        Energia::Bloquear => unsafe { LockWorkStation() }.map_err(|e| tf("não bloqueou: {}", &[&e.message()])),
        Energia::Suspender => unsafe { SetSuspendState(false, false, false) }.then_some(()).ok_or_else(|| t("o Windows não suspendeu").into()),
        Energia::Reiniciar if crate::confirma(t("Reiniciar o computador agora?")) => desligar(&["/r"]),
        Energia::Desligar if crate::confirma(t("Desligar o computador agora?")) => desligar(&["/s", "/hybrid"]),
        _ => Ok(()),
    }
}

/// Sem espera, o Windows ainda mostra os programas com algo por salvar em vez de encerrá-los à força.
fn desligar(modo: &[&str]) -> Result<(), String> {
    let exe = std::env::var("windir").map_err(|e| e.to_string())? + r"\System32\shutdown.exe";
    std::process::Command::new(exe).args(modo).args(["/t", "0"]).spawn().map(drop).map_err(|e| tf("não desligou: {}", &[&e]))
}
