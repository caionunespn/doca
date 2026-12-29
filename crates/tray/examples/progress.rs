//! ITaskbarList3 de verdade, chamado de outro processo, com `Shell_TrayWnd` de verdade no nome, mas numa área
//! de trabalho só nossa e nunca mostrada: lá não há Explorer, nem Doca, nem programas abertos. A barra é de
//! mentira e fica num terceiro processo, para a memória dividida ter de ser traduzida. Encerra sozinho.
use doca_tray::Tray;
use doca_types::{Mark, Progress, Window};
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
    fn CreateDesktopW(name: *const u16, endpoint: *const u16, mode: *const u8, marks: u32, access: u32, security: *const u8) -> isize;
}

fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(25));
        eprintln!("passou do tempo");
        std::process::exit(2);
    });
    match std::env::args().nth(1).as_deref() {
        Some("teste") => sample(),
        Some("barra") => bar(),
        Some("cliente") => client(),
        _ => std::process::exit(in_other_station()),
    }
}

fn in_other_station() -> i32 {
    let mut name: Vec<u16> = format!("DocaTeste{}\0", std::process::id()).encode_utf16().collect();
    let exe = std::env::current_exe().expect("exe");
    let mut row: Vec<u16> = format!("\"{}\" teste\0", exe.display()).encode_utf16().collect();
    unsafe {
        const GENERIC_ALL: u32 = 0x1000_0000;
        if CreateDesktopW(name.as_ptr(), std::ptr::null(), std::ptr::null(), 0, GENERIC_ALL, std::ptr::null()) == 0 {
            println!("FALHOU em criar a área: {}", windows::core::Error::from_thread());
            return 1;
        }
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        if let Err(e) = CreateProcessW(None, Some(PWSTR(row.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, None, &start, &mut p) {
            println!("FALHOU em abrir o teste: {e}");
            return 1;
        }
        let mut left_already = 1;
        WaitForSingleObject(p.hProcess, 24000);
        _ = GetExitCodeProcess(p.hProcess, &mut left_already);
        _ = CloseHandle(p.hProcess);
        _ = CloseHandle(p.hThread);
        left_already as i32
    }
}

// ---- a barra de mentira

unsafe extern "system" fn bar_proc(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg < WM_USER {
        return unsafe { DefWindowProcW(j, msg, w, l) };
    }
    let mut read_result = String::new();
    unsafe {
        let n = msg - WM_USER;
        if matches!(n, 76..=78 | 80 | 81 | 85) && l.0 != 0 {
            let p = SHLockShared(HANDLE(l.0 as _), GetCurrentProcessId());
            if p.is_null() {
                read_result = " memória ilegível".into();
            } else {
                read_result = match n {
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
        println!("msg {n} {:?}{read_result}", if n == 79 { (l.0 != 0) as isize } else { l.0 });
    }
    LRESULT(0)
}

fn bar() {
    unsafe {
        for class_name in [w!("Shell_TrayWnd"), w!("MSTaskSwWClass")] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(bar_proc), lpszClassName: class_name, ..Default::default() });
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

fn client() {
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let j = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 9, 9, None, None, None, None).expect("janela");
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).expect("ITaskbarList3");
        let r = list.HrInit();
        println!("{} {}", j.0 as isize, r.is_ok());
        let icon = LoadIconW(None, IDI_WARNING).expect("ícone");
        for order in std::io::stdin().lock().lines().map_while(Result::ok) {
            let start = Instant::now();
            let r = match order.as_str() {
                "metade" => list.SetProgressValue(j, 1, 2),
                "fim" => list.SetProgressValue(j, 2, 2),
                "pausa" => list.SetProgressState(j, TBPF_PAUSED),
                "erro" => list.SetProgressState(j, TBPF_ERROR),
                "sem" => list.SetProgressState(j, TBPF_INDETERMINATE),
                "nada" => list.SetProgressState(j, TBPF_NOPROGRESS),
                "travar" => list.SetProgressState(j, TBPFLAG(0x4000)),
                "selo" => list.SetOverlayIcon(j, icon, w!("três avisos")),
                "tirar" => list.SetOverlayIcon(j, HICON::default(), None),
                "dica" => list.SetThumbnailTooltip(j, w!("dica")),
                "recorte" => list.SetThumbnailClip(j, &RECT { left: 1, top: 2, right: 3, bottom: 4 }),
                _ => list.ThumbBarAddButtons(j, &[THUMBBUTTON { dwMask: THB_ICON, iId: 5, hIcon: icon, ..Default::default() }]),
            };
            println!("feito {} {}", r.is_ok(), start.elapsed().as_millis());
        }
    }
}

// ---- o teste

struct ChildProcess(Child, Receiver<String>);
impl ChildProcess {
    fn fresh(wallpaper: &str) -> ChildProcess {
        let exe = std::env::current_exe().expect("exe");
        let mut c = Command::new(exe).arg(wallpaper).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("filho");
        let output = BufReader::new(c.stdout.take().expect("saída"));
        let (sender, receives) = channel();
        std::thread::spawn(move || output.lines().map_while(Result::ok).for_each(|l| _ = sender.send(l)));
        ChildProcess(c, receives)
    }
    fn row(&self) -> String {
        self.1.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| "nada".into())
    }
    fn send_to(&mut self, o: &str) -> String {
        _ = writeln!(self.0.stdin.as_mut().expect("entrada"), "{o}");
        self.row()
    }
}
impl Drop for ChildProcess {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn sample() {
    let mut failures = 0;
    let mut verify = |name: &str, correct: bool, detail: String| {
        failures += !correct as i32;
        println!("{} {name}: {detail}", if correct { "ok    " } else { "FALHOU" });
    };
    let bar = ChildProcess::fresh("barra");
    let r = bar.row();
    verify("barra de mentira", r == "pronto", r);
    let map = Arc::new(Mutex::new(HashMap::<Window, Mark>::new()));
    let m = map.clone();
    let b = match Tray::new_one(|_| {}, move |v| *m.lock().unwrap_or_else(|e| e.into_inner()) = v) {
        Ok(b) => b,
        Err(e) => return println!("FALHOU {e}"),
    };
    // A bandeja pede os registros à barra por mensagens que não interessam aqui.
    while bar.1.recv_timeout(Duration::from_millis(300)).is_ok() {}

    let mut c = ChildProcess::fresh("cliente");
    let r = c.row();
    let id: Window = r.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    verify("HrInit em outro processo", r.ends_with("true"), r);
    let mark = || map.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
    let wait_until = |f: &dyn Fn(Option<Mark>) -> bool| (0..100).any(|_| f(mark()) || (std::thread::sleep(Duration::from_millis(20)), false).1);

    for (order, on_bar, progress) in [
        ("metade", "msg 64 32767", Some(Progress::Normal(0.5))),
        ("pausa", "msg 65 8", Some(Progress::Paused(0.5))),
        ("erro", "msg 65 4", Some(Progress::Fault(0.5))),
        ("sem", "msg 65 1", Some(Progress::Lacking)),
        ("fim", "msg 64 65534", Some(Progress::Normal(1.0))),
        ("nada", "msg 65 0", None),
    ] {
        let (r, arrived) = (c.send_to(order), bar.row());
        let same_as = |m: Option<Mark>| match (m.and_then(|m| m.progress), progress) {
            (Some(Progress::Normal(a)), Some(Progress::Normal(b))) | (Some(Progress::Paused(a)), Some(Progress::Paused(b))) | (Some(Progress::Fault(a)), Some(Progress::Fault(b))) => {
                (a - b).abs() < 0.001
            }
            (a, b) => a == b,
        };
        verify(order, r.contains("true") && arrived == on_bar && wait_until(&same_as), format!("{r} | {arrived} | {:?}", mark().and_then(|m| m.progress)));
    }
    let (r, x, y) = (c.send_to("selo"), bar.row(), bar.row());
    let worked = wait_until(&|m| m.is_some_and(|m| m.badge.is_some_and(|i| i.bgra.chunks(4).any(|p| p[3] > 0))));
    verify("selo", r.contains("true") && x == "msg 79 1" && y.ends_with("\"três avisos\"") && worked, format!("{r} | {x} | {y} | {:?}", mark().and_then(|m| m.badge).map(|i| (i.width, i.height))));
    let (r, x, y) = (c.send_to("tirar"), bar.row(), bar.row());
    verify("tirar o selo", r.contains("true") && x == "msg 79 0" && y == "msg 85 0" && wait_until(&|m| m.is_none()), format!("{r} | {x} | {y}"));
    for (order, end) in [("dica", "\"dica\""), ("recorte", "RECT { left: 1, top: 2, right: 3, bottom: 4 }"), ("botoes", "n=1")] {
        let (r, x) = (c.send_to(order), bar.row());
        verify(order, r.contains("true") && x.ends_with(end), format!("{r} | {x}"));
    }

    // Barra parada por 4 s.
    let ms = |r: &str| r.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(9999);
    c.send_to("travar");
    let r = c.send_to("metade");
    verify("progresso com a barra parada", ms(&r) < 100 && wait_until(&|m| m.is_some_and(|m| m.progress.is_some())), r);
    let r = c.send_to("selo");
    verify("selo com a barra parada", ms(&r) < 3300 && wait_until(&|m| m.is_some_and(|m| m.badge.is_some())), r);
    std::thread::sleep(Duration::from_millis(1500));
    while bar.1.recv_timeout(Duration::from_millis(300)).is_ok() {}
    let (r, x) = (c.send_to("fim"), bar.row());
    verify("depois que ela volta", x == "msg 64 65534", format!("{r} | {x}"));

    // Mesmo objeto, que tinha guardado a nossa janela.
    drop(b);
    let (r, x) = (c.send_to("metade"), bar.row());
    verify("sem a bandeja, direto na barra", r.contains("true") && x == "msg 64 32767", format!("{r} | {x}"));
    let (r, _, y) = (c.send_to("selo"), bar.row(), bar.row());
    verify("selo direto na barra", r.contains("true") && y.ends_with("\"três avisos\""), format!("{r} | {y}"));
    // E o contrário: quem já tinha a do Explorer continua com ela.
    if let Ok(_b) = Tray::new_one(|_| {}, |_| {}) {
        while bar.1.recv_timeout(Duration::from_millis(300)).is_ok() {}
        let (r, x) = (c.send_to("fim"), bar.row());
        verify("quem abriu antes da bandeja segue chegando à barra", x == "msg 64 65534", format!("{r} | {x}"));
    }
    drop((c, bar));
    std::process::exit(failures);
}
