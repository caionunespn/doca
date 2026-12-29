//! The process that stays outside waiting for this one to end, however it ends, to give the taskbar back.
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
    // A guard that died protects no one: then start another.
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
        // This process's job doesn't allow breaking away: a guard inside the job is better than none.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32) => launch(0),
        r => r,
    };
    *current = Some(guard.map_err(|e| failure(&e))?);
    Ok(())
}

/// The argument after the pid in `--guarda <pid> <criação>`.
pub fn creation_in_arguments(arguments: impl Iterator<Item = String>) -> Option<u64> {
    arguments.skip_while(|a| a != "--guarda").nth(2)?.parse().ok()
}

/// Waits for the process to end and calls `give_back` until it succeeds or gives up. If the pid won't open, or already
/// belongs to another process (the creation time doesn't match), the original has already ended.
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
