//! Checks the tray against the real Explorer, using only icons and processes created here. Shows how many icons there
//! are, never whose they are. Exits by itself in a few seconds.
use doca_tray::Tray;
use doca_types::{Button, TrayIcon};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CALLBACK: u32 = WM_APP + 9;
const MADE: u32 = WM_APP + 10;

fn main() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(14));
        eprintln!("timed out");
        std::process::exit(2);
    });
    match std::env::args().nth(1).as_deref() {
        Some("icone") => icon(),
        Some("hospedeiro") => {
            let b = Tray::new_one(|_| {}, |_| {});
            println!("{}", if b.is_ok() { "pronto" } else { "falhou" });
            // Stays until killed.
            std::thread::sleep(Duration::from_secs(12));
        }
        // SHAppBarMessage exchanges data one way inside the bar's process and another way outside it.
        Some("barras") => println!("{:?}", system_bars()),
        _ => parent(),
    }
}

// ---- the program that owns the icon

unsafe extern "system" fn proc(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == CALLBACK {
        println!("click {:x} {:x}", w.0, l.0 as u32);
    }
    unsafe { DefWindowProcW(j, msg, w, l) }
}

fn nid(j: HWND, icon: PCWSTR) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: j, uID: 77, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: CALLBACK, ..Default::default() };
    n.hIcon = unsafe { LoadIconW(None, icon) }.unwrap_or_default();
    for (a, b) in n.szTip.iter_mut().zip("Doca teste".encode_utf16()) {
        *a = b;
    }
    n
}

fn icon() {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("DocaTesteIcone"), ..Default::default() });
        let Ok(j) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("DocaTesteIcone"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return };
        let comes_back = j.0 as isize;
        // One command per line, handled on the window's thread.
        std::thread::spawn(move || {
            for l in std::io::stdin().lock().lines().map_while(Result::ok) {
                _ = PostMessageW(Some(HWND(comes_back as _)), MADE, WPARAM(l.bytes().next().unwrap_or(0) as usize), LPARAM(0));
            }
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message != MADE {
                DispatchMessageW(&m);
                continue;
            }
            let start = Instant::now();
            let correct = match m.wParam.0 as u8 {
                b'a' => Shell_NotifyIconW(NIM_ADD, &nid(j, IDI_APPLICATION)).as_bool(),
                b'v' => {
                    let mut n = nid(j, IDI_APPLICATION);
                    n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &n).as_bool()
                }
                b'm' => Shell_NotifyIconW(NIM_MODIFY, &nid(j, IDI_WARNING)).as_bool(),
                b'd' => Shell_NotifyIconW(NIM_DELETE, &nid(j, IDI_WARNING)).as_bool(),
                _ => {
                    Shell_NotifyIconGetRect(&NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: j, uID: 77, ..Default::default() }).map(|r| println!("rect {r:?}")).is_ok()
                }
            };
            println!("done {correct} {} ms", start.elapsed().as_millis());
        }
    }
}

// ---- the test

struct ChildProcess(Child, Receiver<String>);
impl ChildProcess {
    fn fresh(wallpaper: &str) -> ChildProcess {
        let exe = std::env::current_exe().expect("exe");
        let mut c = Command::new(exe).arg(wallpaper).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("child");
        let output = BufReader::new(c.stdout.take().expect("output"));
        let (sender, receives) = channel();
        std::thread::spawn(move || output.lines().map_while(Result::ok).for_each(|l| _ = sender.send(l)));
        ChildProcess(c, receives)
    }
    fn row(&self) -> String {
        self.1.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| "nada".into())
    }
    fn send_to(&mut self, o: &str) -> String {
        _ = writeln!(self.0.stdin.as_mut().expect("input"), "{o}");
        let mut all_things = self.row();
        while !all_things.contains("feito") && !all_things.contains("nada") {
            all_things = format!("{all_things} | {}", self.row());
        }
        all_things
    }
}
impl Drop for ChildProcess {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn first_one() -> HWND {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default()
}

fn system_bars() -> (usize, usize, RECT, u32, HWND, usize, [i32; 4]) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    unsafe {
        let state = SHAppBarMessage(ABM_GETSTATE, &mut d);
        let did_find = SHAppBarMessage(ABM_GETTASKBARPOS, &mut d);
        let mut e = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: 3, ..Default::default() };
        let auto = SHAppBarMessage(ABM_GETAUTOHIDEBAR, &mut e);
        // Registered and removed without ABM_SETPOS: it doesn't touch the work area. Explorer raises the bottom as
        // requested.
        let inst = GetModuleHandleW(None).map(Into::into).ok();
        let j = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None).unwrap_or_default();
        let mut q = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: j, uEdge: 3, rc: RECT { left: 0, top: 1000, right: 1920, bottom: 1080 }, ..Default::default() };
        SHAppBarMessage(ABM_NEW, &mut q);
        SHAppBarMessage(ABM_QUERYPOS, &mut q);
        SHAppBarMessage(ABM_REMOVE, &mut q);
        _ = DestroyWindow(j);
        (state, did_find, d.rc, d.uEdge, d.hWnd, auto, [q.rc.left, q.rc.top, q.rc.right, q.rc.bottom])
    }
}

fn verify(name: &str, correct: bool, detail: impl std::fmt::Debug) {
    println!("{} {name}: {detail:?}", if correct { "ok    " } else { "FALHOU" });
}

fn parent() {
    let real = first_one();
    let before = system_bars();
    let outside = ChildProcess::fresh("barras").row();
    let list = Arc::new(Mutex::new((0, Vec::<TrayIcon>::new())));
    let l = list.clone();
    let b = match Tray::new_one(
        move |v| {
            let mut l = l.lock().unwrap_or_else(|e| e.into_inner());
            *l = (l.0 + 1, v);
        },
        |_| {},
    ) {
        Ok(b) => b,
        Err(e) => return println!("FALHOU {e}"),
    };
    let see = || list.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mine = || see().1.into_iter().find(|i| i.hint == "Doca teste");
    let wait_until = |f: &dyn Fn() -> bool| (0..100).any(|_| f() || (std::thread::sleep(Duration::from_millis(20)), false).1);

    verify("nossa janela à frente", first_one() != real, ());
    let during = system_bars();
    verify("SHAppBarMessage igual", before == during, if before == during { format!("{before:?}") } else { format!("{before:?} != {during:?}") });

    let r = ChildProcess::fresh("barras").row();
    verify("SHAppBarMessage de outro processo igual", r == outside, format!("{outside} / {r}"));

    let mut icon = ChildProcess::fresh("icone");
    let r = icon.send_to("adicionar");
    verify("NIM_ADD", r.contains("true"), r);
    verify("na nossa lista", wait_until(&|| mine().is_some()), mine().and_then(|i| i.icon).map(|i| (i.width, i.height, i.bgra.chunks(4).filter(|p| p[3] > 0).count())));
    let r = icon.send_to("rect");
    verify("Shell_NotifyIconGetRect através de nós", r.contains("feito true"), &r);
    if let Some(i) = mine() {
        b.click(&i.id, Button::LeftButton, 300, 400);
        let c = [icon.row(), icon.row()];
        verify("clique na versão 0", c == ["clique 4d 201", "clique 4d 202"], c);
        let r = icon.send_to("versão");
        verify("NIM_SETVERSION", r.contains("true"), r);
        b.click(&i.id, Button::RightButton, 300, 400);
        let c = [icon.row(), icon.row(), icon.row()];
        verify("direito na versão 4", c == ["clique 190012c 4d0204", "clique 190012c 4d0205", "clique 190012c 4d007b"], c);
        b.click(&i.id, Button::Double, 300, 400);
        let c = [icon.row(), icon.row(), icon.row()];
        verify("duplo na versão 4", c == ["clique 190012c 4d0203", "clique 190012c 4d0202", "clique 190012c 4d0400"], c);
        let r = icon.send_to("mudar");
        verify("NIM_MODIFY", r.contains("true"), r);
        verify("mudança de ícone", wait_until(&|| mine().is_some_and(|n| n.icon.is_some() && n.icon != i.icon)), ());
    }
    std::thread::sleep(Duration::from_millis(500));
    let (notices, everything) = see();
    println!(
        "       {} icons in the list, {} without image, {} without tooltip, {notices} notices",
        everything.len(),
        everything.iter().filter(|i| i.icon.is_none()).count(),
        everything.iter().filter(|i| i.hint.is_empty()).count()
    );

    let closes = Instant::now();
    drop(b);
    verify("solta: a do Explorer volta a ser a achada", first_one() == real, closes.elapsed());
    let r = icon.send_to("rect");
    verify("direto no Explorer, o ícone está lá", r.contains("feito true"), r);

    let mut host = ChildProcess::fresh("hospedeiro");
    let r = host.row();
    verify("outro processo com a bandeja", r == "pronto" && first_one() != real, r);
    let mut other = ChildProcess::fresh("icone");
    let r = other.send_to("adicionar");
    verify("NIM_ADD através dele", r.contains("true"), r);
    _ = host.0.kill();
    _ = host.0.wait();
    verify("morto: a do Explorer volta a ser a achada", first_one() == real, ());
    let r = [other.send_to("mudar"), other.send_to("rect"), other.send_to("deletar"), other.send_to("adicionar"), other.send_to("deletar")];
    verify("Shell_NotifyIcon depois da morte", r.iter().all(|r| r.contains("feito true")), r);
    let after = system_bars();
    verify("SHAppBarMessage depois", before == after, ());
    let r = [icon.send_to("mudar"), icon.send_to("deletar")];
    verify("o primeiro ícone segue valendo", r.iter().all(|r| r.contains("feito true")), r);
}
