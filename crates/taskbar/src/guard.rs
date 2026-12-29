//! O processo que fica de fora esperando este acabar, de qualquer jeito, para devolver a barra.
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FILETIME, HANDLE};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

static GUARD: Mutex<Option<Child>> = Mutex::new(None);

pub fn start_up() -> Result<(), String> {
    let mut current = GUARD.lock().unwrap_or_else(PoisonError::into_inner);
    // Um guarda que morreu não protege ninguém: aí começa outro.
    if current.as_mut().is_some_and(|g| matches!(g.try_wait(), Ok(None))) {
        return Ok(());
    }
    let failure = |e: &dyn std::fmt::Display| format!("não deu para iniciar o guarda da barra: {e}");
    let exe = std::env::current_exe().map_err(|e| failure(&e))?;
    let creation = creation(unsafe { GetCurrentProcess() }).ok_or_else(|| failure(&"sem a hora de criação deste processo"))?;
    let launch = |mode: u32| {
        Command::new(&exe)
            .args(["--guarda", &std::process::id().to_string(), &creation.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0 | mode)
            .spawn()
    };
    let guard = match launch(CREATE_BREAKAWAY_FROM_JOB.0) {
        // O job deste processo não deixa sair dele: um guarda dentro do job é melhor que nenhum.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32) => launch(0),
        r => r,
    };
    *current = Some(guard.map_err(|e| failure(&e))?);
    Ok(())
}

/// O argumento depois do pid em `--guarda <pid> <criação>`.
pub fn creation_in_arguments(arguments: impl Iterator<Item = String>) -> Option<u64> {
    arguments.skip_while(|a| a != "--guarda").nth(2)?.parse().ok()
}

/// Espera o processo acabar e chama `give_back` até dar certo ou cansar. Se o pid não abre, ou já é de
/// outro processo (a hora de criação não bate), o original já acabou.
pub fn wait_and_restore(pid: u32, created_at: Option<u64>, give_back: impl Fn() -> bool) {
    if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        if created_at.is_none() || creation(h) == created_at {
            unsafe { WaitForSingleObject(h, INFINITE) };
        }
        let _ = unsafe { CloseHandle(h) };
    }
    for _ in 0..30 {
        if give_back() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn creation(process_of: HANDLE) -> Option<u64> {
    let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(process_of, &mut c, &mut x, &mut k, &mut u) }.ok()?;
    Some(u64::from(c.dwHighDateTime) << 32 | u64::from(c.dwLowDateTime))
}
