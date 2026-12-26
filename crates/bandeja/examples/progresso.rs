//! ITaskbarList3 de verdade, chamado de outro processo, com `Shell_TrayWnd` de verdade no nome, mas numa área
//! de trabalho só nossa e nunca mostrada: lá não há Explorer, nem Doca, nem programas abertos. A barra é de
//! mentira e fica num terceiro processo, para a memória dividida ter de ser traduzida. Encerra sozinho.
use doca_bandeja::Bandeja;
use doca_tipos::{Janela, Marca, Progresso};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, WaitForSingleObject, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// A crate `windows` só tem esta com um recurso que o projeto não liga.
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateDesktopW(nome: *const u16, dispositivo: *const u16, modo: *const u8, marcas: u32, acesso: u32, seguranca: *const u8) -> isize;
}

fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(25));
        eprintln!("passou do tempo");
        std::process::exit(2);
    });
    match std::env::args().nth(1).as_deref() {
        Some("teste") => teste(),
        Some("barra") => barra(),
        Some("cliente") => cliente(),
        _ => std::process::exit(em_outra_area()),
    }
}

fn em_outra_area() -> i32 {
    let mut nome: Vec<u16> = format!("DocaTeste{}\0", std::process::id()).encode_utf16().collect();
    let exe = std::env::current_exe().expect("exe");
    let mut linha: Vec<u16> = format!("\"{}\" teste\0", exe.display()).encode_utf16().collect();
    unsafe {
        const GENERIC_ALL: u32 = 0x1000_0000;
        if CreateDesktopW(nome.as_ptr(), std::ptr::null(), std::ptr::null(), 0, GENERIC_ALL, std::ptr::null()) == 0 {
            println!("FALHOU em criar a área: {}", windows::core::Error::from_thread());
            return 1;
        }
        let inicio = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(nome.as_mut_ptr()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        if let Err(e) = CreateProcessW(None, Some(PWSTR(linha.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, None, &inicio, &mut p) {
            println!("FALHOU em abrir o teste: {e}");
            return 1;
        }
        let mut saiu = 1;
        WaitForSingleObject(p.hProcess, 24000);
        _ = GetExitCodeProcess(p.hProcess, &mut saiu);
        _ = CloseHandle(p.hProcess);
        _ = CloseHandle(p.hThread);
        saiu as i32
    }
}

// ---- a barra de mentira

unsafe extern "system" fn proc_barra(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg < WM_USER {
        return unsafe { DefWindowProcW(j, msg, w, l) };
    }
    let mut lido = String::new();
    unsafe {
        let n = msg - WM_USER;
        if matches!(n, 76..=78 | 80 | 81 | 85) && l.0 != 0 {
            let p = SHLockShared(HANDLE(l.0 as _), GetCurrentProcessId());
            if p.is_null() {
                lido = " memória ilegível".into();
            } else {
                lido = match n {
                    80 | 85 => format!(" {:?}", windows::core::PCWSTR(p as _).to_string().unwrap_or_default()),
                    81 => format!(" {:?}", *(p as *const RECT)),
                    _ => format!(" n={}", *(p as *const u32)),
                };
                _ = SHUnlockShared(p);
            }
        }
        // Um SetProgressState estranho é a ordem de parar de responder.
        if n == 65 && l.0 == 0x4000 {
            std::thread::sleep(Duration::from_secs(4));
        }
        println!("msg {n} {:?}{lido}", if n == 79 { (l.0 != 0) as isize } else { l.0 });
    }
    LRESULT(0)
}

fn barra() {
    unsafe {
        for classe in [w!("Shell_TrayWnd"), w!("MSTaskSwWClass")] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_barra), lpszClassName: classe, ..Default::default() });
        }
        let j = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Shell_TrayWnd"), w!(""), WS_POPUP, 0, 0, 9, 9, None, None, None, None).expect("barra");
        let t = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MSTaskSwWClass"), w!(""), WS_CHILD, 0, 0, 9, 9, Some(j), None, None, None).expect("tarefas");
        SetPropW(j, w!("TaskbandHWND"), Some(HANDLE(t.0))).expect("propriedade");
        println!("pronto");
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

// ---- o programa que mostra progresso

fn cliente() {
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let j = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 9, 9, None, None, None, None).expect("janela");
        let lista: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).expect("ITaskbarList3");
        let r = lista.HrInit();
        println!("{} {}", j.0 as isize, r.is_ok());
        let icone = LoadIconW(None, IDI_WARNING).expect("ícone");
        for ordem in std::io::stdin().lock().lines().map_while(Result::ok) {
            let inicio = Instant::now();
            let r = match ordem.as_str() {
                "metade" => lista.SetProgressValue(j, 1, 2),
                "fim" => lista.SetProgressValue(j, 2, 2),
                "pausa" => lista.SetProgressState(j, TBPF_PAUSED),
                "erro" => lista.SetProgressState(j, TBPF_ERROR),
                "sem" => lista.SetProgressState(j, TBPF_INDETERMINATE),
                "nada" => lista.SetProgressState(j, TBPF_NOPROGRESS),
                "travar" => lista.SetProgressState(j, TBPFLAG(0x4000)),
                "selo" => lista.SetOverlayIcon(j, icone, w!("três avisos")),
                "tirar" => lista.SetOverlayIcon(j, HICON::default(), None),
                "dica" => lista.SetThumbnailTooltip(j, w!("dica")),
                "recorte" => lista.SetThumbnailClip(j, &RECT { left: 1, top: 2, right: 3, bottom: 4 }),
                _ => lista.ThumbBarAddButtons(j, &[THUMBBUTTON { dwMask: THB_ICON, iId: 5, hIcon: icone, ..Default::default() }]),
            };
            println!("feito {} {}", r.is_ok(), inicio.elapsed().as_millis());
        }
    }
}

// ---- o teste

struct Filho(Child, Receiver<String>);
impl Filho {
    fn novo(papel: &str) -> Filho {
        let exe = std::env::current_exe().expect("exe");
        let mut c = Command::new(exe).arg(papel).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("filho");
        let saida = BufReader::new(c.stdout.take().expect("saída"));
        let (envia, recebe) = channel();
        std::thread::spawn(move || saida.lines().map_while(Result::ok).for_each(|l| _ = envia.send(l)));
        Filho(c, recebe)
    }
    fn linha(&self) -> String {
        self.1.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| "nada".into())
    }
    fn mandar(&mut self, o: &str) -> String {
        _ = writeln!(self.0.stdin.as_mut().expect("entrada"), "{o}");
        self.linha()
    }
}
impl Drop for Filho {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn teste() {
    let mut falhas = 0;
    let mut conferir = |nome: &str, certo: bool, detalhe: String| {
        falhas += !certo as i32;
        println!("{} {nome}: {detalhe}", if certo { "ok    " } else { "FALHOU" });
    };
    let barra = Filho::novo("barra");
    let r = barra.linha();
    conferir("barra de mentira", r == "pronto", r);
    let mapa = Arc::new(Mutex::new(HashMap::<Janela, Marca>::new()));
    let m = mapa.clone();
    let b = match Bandeja::nova(|_| {}, move |v| *m.lock().unwrap_or_else(|e| e.into_inner()) = v) {
        Ok(b) => b,
        Err(e) => return println!("FALHOU {e}"),
    };
    // A bandeja pede os registros à barra por mensagens que não interessam aqui.
    while barra.1.recv_timeout(Duration::from_millis(300)).is_ok() {}

    let mut c = Filho::novo("cliente");
    let r = c.linha();
    let id: Janela = r.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    conferir("HrInit em outro processo", r.ends_with("true"), r);
    let marca = || mapa.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
    let esperar = |f: &dyn Fn(Option<Marca>) -> bool| (0..100).any(|_| f(marca()) || (std::thread::sleep(Duration::from_millis(20)), false).1);

    for (ordem, na_barra, progresso) in [
        ("metade", "msg 64 32767", Some(Progresso::Normal(0.5))),
        ("pausa", "msg 65 8", Some(Progresso::Pausado(0.5))),
        ("erro", "msg 65 4", Some(Progresso::Erro(0.5))),
        ("sem", "msg 65 1", Some(Progresso::Sem)),
        ("fim", "msg 64 65534", Some(Progresso::Normal(1.0))),
        ("nada", "msg 65 0", None),
    ] {
        let (r, chegou) = (c.mandar(ordem), barra.linha());
        let igual = |m: Option<Marca>| match (m.and_then(|m| m.progresso), progresso) {
            (Some(Progresso::Normal(a)), Some(Progresso::Normal(b))) | (Some(Progresso::Pausado(a)), Some(Progresso::Pausado(b))) | (Some(Progresso::Erro(a)), Some(Progresso::Erro(b))) => {
                (a - b).abs() < 0.001
            }
            (a, b) => a == b,
        };
        conferir(ordem, r.contains("true") && chegou == na_barra && esperar(&igual), format!("{r} | {chegou} | {:?}", marca().and_then(|m| m.progresso)));
    }
    let (r, x, y) = (c.mandar("selo"), barra.linha(), barra.linha());
    let deu = esperar(&|m| m.is_some_and(|m| m.selo.is_some_and(|i| i.bgra.chunks(4).any(|p| p[3] > 0))));
    conferir("selo", r.contains("true") && x == "msg 79 1" && y.ends_with("\"três avisos\"") && deu, format!("{r} | {x} | {y} | {:?}", marca().and_then(|m| m.selo).map(|i| (i.largura, i.altura))));
    let (r, x, y) = (c.mandar("tirar"), barra.linha(), barra.linha());
    conferir("tirar o selo", r.contains("true") && x == "msg 79 0" && y == "msg 85 0" && esperar(&|m| m.is_none()), format!("{r} | {x} | {y}"));
    for (ordem, fim) in [("dica", "\"dica\""), ("recorte", "RECT { left: 1, top: 2, right: 3, bottom: 4 }"), ("botoes", "n=1")] {
        let (r, x) = (c.mandar(ordem), barra.linha());
        conferir(ordem, r.contains("true") && x.ends_with(fim), format!("{r} | {x}"));
    }

    // Barra parada por 4 s.
    let ms = |r: &str| r.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(9999);
    c.mandar("travar");
    let r = c.mandar("metade");
    conferir("progresso com a barra parada", ms(&r) < 100 && esperar(&|m| m.is_some_and(|m| m.progresso.is_some())), r);
    let r = c.mandar("selo");
    conferir("selo com a barra parada", ms(&r) < 3300 && esperar(&|m| m.is_some_and(|m| m.selo.is_some())), r);
    std::thread::sleep(Duration::from_millis(1500));
    while barra.1.recv_timeout(Duration::from_millis(300)).is_ok() {}
    let (r, x) = (c.mandar("fim"), barra.linha());
    conferir("depois que ela volta", x == "msg 64 65534", format!("{r} | {x}"));

    // Mesmo objeto, que tinha guardado a nossa janela.
    drop(b);
    let (r, x) = (c.mandar("metade"), barra.linha());
    conferir("sem a bandeja, direto na barra", r.contains("true") && x == "msg 64 32767", format!("{r} | {x}"));
    let (r, _, y) = (c.mandar("selo"), barra.linha(), barra.linha());
    conferir("selo direto na barra", r.contains("true") && y.ends_with("\"três avisos\""), format!("{r} | {y}"));
    // E o contrário: quem já tinha a do Explorer continua com ela.
    if let Ok(_b) = Bandeja::nova(|_| {}, |_| {}) {
        while barra.1.recv_timeout(Duration::from_millis(300)).is_ok() {}
        let (r, x) = (c.mandar("fim"), barra.linha());
        conferir("quem abriu antes da bandeja segue chegando à barra", x == "msg 64 65534", format!("{r} | {x}"));
    }
    drop((c, barra));
    std::process::exit(falhas);
}
