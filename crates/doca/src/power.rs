//! Bloquear, suspender, reiniciar e desligar.
use doca_i18n::{t, tf};
use doca_types::PowerAction;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;

pub fn perform(e: PowerAction) -> Result<(), String> {
    match e {
        PowerAction::LockScreen => unsafe { LockWorkStation() }.map_err(|e| tf("não bloqueou: {}", &[&e.message()])),
        PowerAction::Suspend => unsafe { SetSuspendState(false, false, false) }.then_some(()).ok_or_else(|| t("o Windows não suspendeu").into()),
        PowerAction::Restart if crate::confirm(t("Reiniciar o computador agora?")) => turn_off(&["/r"]),
        PowerAction::TurnOff if crate::confirm(t("Desligar o computador agora?")) => turn_off(&["/s", "/hybrid"]),
        _ => Ok(()),
    }
}

/// Sem espera, o Windows ainda mostra os programas com algo por salvar em vez de encerrá-los à força.
fn turn_off(mode: &[&str]) -> Result<(), String> {
    let exe = std::env::var("windir").map_err(|e| e.to_string())? + r"\System32\shutdown.exe";
    std::process::Command::new(exe).args(mode).args(["/t", "0"]).spawn().map(drop).map_err(|e| tf("não desligou: {}", &[&e]))
}
