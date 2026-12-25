//! O guarda de verdade, em outro processo. LOCALAPPDATA aponta para uma pasta de teste vazia, então
//! `restaurar` não acha anotação e não toca na barra real.
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateJobObjectW(seguranca: *const c_void, nome: *const u16) -> *mut c_void;
    fn SetInformationJobObject(job: *mut c_void, classe: i32, dados: *const c_void, tamanho: u32) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, processo: *mut c_void) -> i32;
    fn TerminateJobObject(job: *mut c_void, codigo: u32) -> i32;
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--guarda") => {
            let pasta = pasta_de_teste();
            let marca = |nome: &str| std::fs::write(pasta.join(format!("{nome}-{}", std::process::id())), "").unwrap();
            marca("vigia");
            doca_barra::guardar(args[2].parse().unwrap());
            marca("fim");
        }
        Some("pai") => {
            let pasta = pasta_de_teste();
            ate(|| pasta.join("vai").exists());
            doca_barra::iniciar_guarda().unwrap();
            doca_barra::iniciar_guarda().unwrap();
            std::thread::sleep(Duration::from_secs(20));
        }
        _ => {
            cenario("sem-job", None);
            cenario("job-que-deixa-sair", Some(true));
            cenario("job-que-nao-deixa", Some(false));
        }
    }
}

/// `deixa_sair`: o job do pai aceita CREATE_BREAKAWAY_FROM_JOB.
fn cenario(nome: &str, deixa_sair: Option<bool>) {
    let pasta = std::env::temp_dir().join(format!("doca-guarda-{}-{nome}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let mut pai = Command::new(std::env::current_exe().unwrap()).arg("pai").env("LOCALAPPDATA", &pasta).stdin(Stdio::null()).spawn().unwrap();
    let job = deixa_sair.map(|sai| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION, com LimitFlags no byte 16.
        let mut limites = [0u64; 18];
        limites[2] = if sai { 0x800 } else { 0 };
        assert_ne!(SetInformationJobObject(job, 9, limites.as_ptr().cast(), 144), 0);
        assert_ne!(AssignProcessToJobObject(job, pai.as_raw_handle()), 0);
        job
    });
    std::fs::write(pasta.join("vai"), "").unwrap();
    ate(|| contar(&pasta, "vigia") > 0);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((contar(&pasta, "vigia"), contar(&pasta, "fim")), (1, 0), "{nome}: um guarda só, e esperando");
    match (job, deixa_sair) {
        // Derruba tudo o que está no job: o guarda só sobrevive se saiu dele.
        (Some(job), Some(true)) => assert_ne!(unsafe { TerminateJobObject(job, 1) }, 0),
        _ => pai.kill().unwrap(),
    }
    pai.wait().unwrap();
    ate(|| contar(&pasta, "fim") == 1);
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::fs::remove_dir_all(&pasta);
    println!("{nome}: ok");
}

fn pasta_de_teste() -> PathBuf {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    // Trava de segurança: nunca com a pasta real do usuário.
    assert!(p.file_name().unwrap().to_string_lossy().starts_with("doca-guarda-"));
    p
}

fn contar(pasta: &Path, prefixo: &str) -> usize {
    std::fs::read_dir(pasta).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(prefixo)).count()
}

fn ate(pronto: impl Fn() -> bool) {
    let inicio = Instant::now();
    while !pronto() {
        assert!(inicio.elapsed() < Duration::from_secs(10), "demorou demais");
        std::thread::sleep(Duration::from_millis(20));
    }
}
