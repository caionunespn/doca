//! Lista as janelas e exercita as ações só em janelas de um processo filho criado aqui.
use doca_windows::*;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LOCK_UP: u32 = WM_APP + 1;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("filho") {
        return child();
    }
    let t = Instant::now();
    let all_of = enumerate_all();
    println!("{} janelas em {:?}", all_of.len(), t.elapsed());
    for j in &all_of {
        println!("  {:>8x} {}{} {:.40} | {:?} | {:?}", j.id, if j.active { 'A' } else { '-' }, if j.minimized { 'm' } else { '-' }, j.title, j.exe, j.aumid);
    }

    let notices = Arc::new(AtomicUsize::new(0));
    let calc = notices.clone();
    let watcher = watch(move || {
        calc.fetch_add(1, SeqCst);
    });
    let mut process_of = std::process::Command::new(std::env::current_exe()?).arg("filho").stdout(std::process::Stdio::piped()).spawn()?;
    let output = process_of.stdout.take().ok_or("sem saída")?;
    let ids: Vec<isize> = BufReader::new(output).lines().take(4).map(|l| Ok(l?.parse()?)).collect::<Result<_, Box<dyn std::error::Error>>>()?;
    let [a, b, fullscreen, latched] = ids[..] else { return Err("filho sem janelas".into()) };
    let h = |j: isize| HWND(j as *mut _);
    let front = move |j| unsafe { GetForegroundWindow() } == h(j);
    let finds = |j| enumerate_all().into_iter().find(|i| i.id == j);
    let order = || enumerate_all().iter().map(|i| i.id).filter(|i| ids.contains(i)).collect::<Vec<_>>();

    let mut last_item = 0;
    let mut says = |name: &str, ok: bool| {
        std::thread::sleep(Duration::from_millis(200));
        let n = notices.load(SeqCst);
        println!("{} {name} (+{} avisos)", if ok { "ok   " } else { "FALHA" }, n - last_item);
        last_item = n;
    };
    says("as novas aparecem na lista", delay(|| finds(a).is_some() && finds(b).is_some()));
    // Primeiro a travada, enquanto o teclado ainda está com o usuário.
    unsafe { PostMessageW(Some(h(latched)), LOCK_UP, WPARAM(0), LPARAM(0))? };
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    let did_find = finds(latched).is_some();
    says(&format!("lista com janela travada em {:?}", t.elapsed()), did_find && t.elapsed() < Duration::from_millis(500));
    let t = Instant::now();
    minimize(latched);
    activate(latched);
    close(latched);
    says(&format!("ações na travada voltam em {:?}", t.elapsed()), t.elapsed() < Duration::from_millis(500));
    std::thread::sleep(Duration::from_secs(6));
    println!("      travada há 6 s: hung={}", unsafe { IsHungAppWindow(h(latched)) }.as_bool());
    for i in enumerate_all().iter().filter(|i| i.title.contains("Doca teste")) {
        println!("      {:x} {:?} {:?}", i.id, i.title, i.exe.as_ref().and_then(|e| e.file_name()));
    }
    says("a travada fecha quando destrava", delay(|| finds(latched).is_none()));
    let before = order();
    minimize(a);
    says("minimizar", delay(|| finds(a).is_some_and(|i| i.minimized)));
    pretend_it_was_clicked();
    activate(a);
    says("ativar restaura e traz para a frente", delay(|| front(a) && finds(a).is_some_and(|i| i.active && !i.minimized)));
    pretend_it_was_clicked();
    activate(b);
    says("ativar outra", delay(|| front(b)));
    says("a ordem não mudou", order() == before);

    // Quase transparente e só por um instante, para não atrapalhar quem usa a máquina.
    pretend_it_was_clicked();
    activate(fullscreen);
    says("janela pequena não é tela cheia", delay(|| front(fullscreen)) && !is_fullscreen());
    let (l, al) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    unsafe { SetWindowPos(h(fullscreen), None, 0, 0, l, al, SWP_NOZORDER | SWP_ASYNCWINDOWPOS)? };
    says("tela cheia", delay(is_fullscreen));
    close(fullscreen);
    says("fechar", delay(|| finds(fullscreen).is_none()));
    close(b);

    close(a);
    says("fechar a última", delay(|| finds(a).is_none()));
    process_of.wait()?;

    let (n, cpu, t) = (notices.load(SeqCst), cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    println!("parado {:?}: {} avisos, {} ms de CPU no processo", t.elapsed(), notices.load(SeqCst) - n, (self::cpu() - cpu) / 10_000);
    let t = Instant::now();
    drop(watcher);
    println!("vigia encerrado em {:?}", t.elapsed());
    Ok(())
}

fn delay(ready: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if ready() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Na dock, o clique dá o direito de trocar a janela da frente. Aqui, um atalho nosso faz esse papel.
fn pretend_it_was_clicked() {
    unsafe {
        if RegisterHotKey(None, 1, MOD_NOREPEAT, VK_F24.0 as u32).is_err() {
            return println!("      F24 já é atalho de alguém");
        }
        let key = |mark| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F24, dwFlags: mark, ..Default::default() } } };
        SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
        delay(|| PeekMessageW(&mut MSG::default(), None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE).as_bool());
        let _ = UnregisterHotKey(None, 1);
    }
}

/// CPU gasta por este processo, em unidades de 100 ns.
fn cpu() -> u64 {
    let [mut c, mut s, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut s, &mut k, &mut u) };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    n(k) + n(u)
}

fn child() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let class_name = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DocaTeste"), ..Default::default() };
        RegisterClassW(&class_name);
        let makes = |title: PCWSTR, ex, style_of, x| CreateWindowExW(ex, w!("DocaTeste"), title, style_of, x, 60, 260, 120, None, None, None, None);
        let a = makes(w!("Doca teste A"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 60)?;
        let b = makes(w!("Doca teste B"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 340)?;
        let c = makes(w!("Doca teste cheia"), WS_EX_LAYERED | WS_EX_TRANSPARENT, WS_POPUP | WS_SYSMENU, 620)?;
        let d = makes(w!("Doca teste travada"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 620)?;
        SetLayeredWindowAttributes(c, COLORREF(0), 1, LWA_ALPHA)?;
        for h in [a, b, c, d] {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            println!("{}", h.0 as isize);
        }
        // Se o pai falhar no meio, o filho não fica para trás.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(40));
            std::process::exit(1);
        });
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static ALIVE_ONES: AtomicUsize = AtomicUsize::new(4);
    unsafe {
        match m {
            LOCK_UP => std::thread::sleep(Duration::from_secs(8)),
            WM_DESTROY if ALIVE_ONES.fetch_sub(1, SeqCst) == 1 => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}
