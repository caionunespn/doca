//! O guarda de verdade, em outro processo. LOCALAPPDATA aponta para uma pasta de teste vazia, então
//! `restore` não acha anotação e não toca na barra real.
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(job: *mut c_void, class_name: i32, info_data: *const c_void, size: u32) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process_of: *mut c_void) -> i32;
    fn TerminateJobObject(job: *mut c_void, code_text: u32) -> i32;
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--guarda") => {
            let folder = test_folder();
            let mark = |name: &str| std::fs::write(folder.join(format!("{name}-{}", std::process::id())), "").unwrap();
            mark("vigia");
            doca_taskbar::keep(args[2].parse().unwrap());
            mark("fim");
        }
        Some("pai") => {
            let folder = test_folder();
            until(|| folder.join("vai").exists());
            doca_taskbar::start_guard().unwrap();
            doca_taskbar::start_guard().unwrap();
            std::thread::sleep(Duration::from_secs(20));
        }
        _ => {
            scenario("sem-job", None);
            scenario("job-que-deixa-sair", Some(true));
            scenario("job-que-nao-deixa", Some(false));
        }
    }
}

/// `let_leave`: o job do pai aceita CREATE_BREAKAWAY_FROM_JOB.
fn scenario(name: &str, let_leave: Option<bool>) {
    let folder = std::env::temp_dir().join(format!("doca-guarda-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut parent = Command::new(std::env::current_exe().unwrap()).arg("pai").env("LOCALAPPDATA", &folder).stdin(Stdio::null()).spawn().unwrap();
    let job = let_leave.map(|leaves_out| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION, com LimitFlags no byte 16.
        let mut limits = [0u64; 18];
        limits[2] = if leaves_out { 0x800 } else { 0 };
        assert_ne!(SetInformationJobObject(job, 9, limits.as_ptr().cast(), 144), 0);
        assert_ne!(AssignProcessToJobObject(job, parent.as_raw_handle()), 0);
        job
    });
    std::fs::write(folder.join("vai"), "").unwrap();
    until(|| count_up(&folder, "vigia") > 0);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((count_up(&folder, "vigia"), count_up(&folder, "fim")), (1, 0), "{name}: um guarda só, e esperando");
    match (job, let_leave) {
        // Derruba tudo o que está no job: o guarda só sobrevive se saiu dele.
        (Some(job), Some(true)) => assert_ne!(unsafe { TerminateJobObject(job, 1) }, 0),
        _ => parent.kill().unwrap(),
    }
    parent.wait().unwrap();
    until(|| count_up(&folder, "fim") == 1);
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::fs::remove_dir_all(&folder);
    println!("{name}: ok");
}

fn test_folder() -> PathBuf {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    // Trava de segurança: nunca com a pasta real do usuário.
    assert!(p.file_name().unwrap().to_string_lossy().starts_with("doca-guarda-"));
    p
}

fn count_up(folder: &Path, prefix: &str) -> usize {
    std::fs::read_dir(folder).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefix)).count()
}

fn until(ready: impl Fn() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(10), "demorou demais");
        std::thread::sleep(Duration::from_millis(20));
    }
}
