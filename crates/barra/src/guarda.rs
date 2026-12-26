//! O processo que fica de fora esperando este acabar, de qualquer jeito, para devolver a barra.
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FILETIME, HANDLE};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

static GUARDA: Mutex<Option<Child>> = Mutex::new(None);

pub fn iniciar() -> Result<(), String> {
    let mut atual = GUARDA.lock().unwrap_or_else(PoisonError::into_inner);
    // Um guarda que morreu não protege ninguém: aí começa outro.
    if atual.as_mut().is_some_and(|g| matches!(g.try_wait(), Ok(None))) {
        return Ok(());
    }
    let falha = |e: &dyn std::fmt::Display| format!("não deu para iniciar o guarda da barra: {e}");
    let exe = std::env::current_exe().map_err(|e| falha(&e))?;
    let criacao = criacao(unsafe { GetCurrentProcess() }).ok_or_else(|| falha(&"sem a hora de criação deste processo"))?;
    let lancar = |modo: u32| {
        Command::new(&exe)
            .args(["--guarda", &std::process::id().to_string(), &criacao.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0 | modo)
            .spawn()
    };
    let guarda = match lancar(CREATE_BREAKAWAY_FROM_JOB.0) {
        // O job deste processo não deixa sair dele: um guarda dentro do job é melhor que nenhum.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32) => lancar(0),
        r => r,
    };
    *atual = Some(guarda.map_err(|e| falha(&e))?);
    Ok(())
}

/// O argumento depois do pid em `--guarda <pid> <criação>`.
pub fn criacao_nos_argumentos(argumentos: impl Iterator<Item = String>) -> Option<u64> {
    argumentos.skip_while(|a| a != "--guarda").nth(2)?.parse().ok()
}

/// Espera o processo acabar e chama `devolver` até dar certo ou cansar. Se o pid não abre, ou já é de
/// outro processo (a hora de criação não bate), o original já acabou.
pub fn esperar_e_devolver(pid: u32, criada: Option<u64>, devolver: impl Fn() -> bool) {
    if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        if criada.is_none() || criacao(h) == criada {
            unsafe { WaitForSingleObject(h, INFINITE) };
        }
        let _ = unsafe { CloseHandle(h) };
    }
    for _ in 0..30 {
        if devolver() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn criacao(processo: HANDLE) -> Option<u64> {
    let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(processo, &mut c, &mut x, &mut k, &mut u) }.ok()?;
    Some(u64::from(c.dwHighDateTime) << 32 | u64::from(c.dwLowDateTime))
}
