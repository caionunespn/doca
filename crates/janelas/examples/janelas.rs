//! Lista as janelas e exercita as ações só em janelas de um processo filho criado aqui.
use doca_janelas::*;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TRAVAR: u32 = WM_APP + 1;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("filho") {
        return filho();
    }
    let t = Instant::now();
    let todas = listar();
    println!("{} janelas em {:?}", todas.len(), t.elapsed());
    for j in &todas {
        println!("  {:>8x} {}{} {:.40} | {:?} | {:?}", j.id, if j.ativa { 'A' } else { '-' }, if j.minimizada { 'm' } else { '-' }, j.titulo, j.exe, j.aumid);
    }

    let avisos = Arc::new(AtomicUsize::new(0));
    let conta = avisos.clone();
    let vigia = vigiar(move || {
        conta.fetch_add(1, SeqCst);
    });
    let mut processo = std::process::Command::new(std::env::current_exe()?).arg("filho").stdout(std::process::Stdio::piped()).spawn()?;
    let saida = processo.stdout.take().ok_or("sem saída")?;
    let ids: Vec<isize> = BufReader::new(saida).lines().take(4).map(|l| Ok(l?.parse()?)).collect::<Result<_, Box<dyn std::error::Error>>>()?;
    let [a, b, cheia, travada] = ids[..] else { return Err("filho sem janelas".into()) };
    let h = |j: isize| HWND(j as *mut _);
    let frente = move |j| unsafe { GetForegroundWindow() } == h(j);
    let acha = |j| listar().into_iter().find(|i| i.id == j);
    let ordem = || listar().iter().map(|i| i.id).filter(|i| ids.contains(i)).collect::<Vec<_>>();

    let mut ultimo = 0;
    let mut diz = |nome: &str, ok: bool| {
        std::thread::sleep(Duration::from_millis(200));
        let n = avisos.load(SeqCst);
        println!("{} {nome} (+{} avisos)", if ok { "ok   " } else { "FALHA" }, n - ultimo);
        ultimo = n;
    };
    diz("as novas aparecem na lista", espera(|| acha(a).is_some() && acha(b).is_some()));
    // Primeiro a travada, enquanto o teclado ainda está com o usuário.
    unsafe { PostMessageW(Some(h(travada)), TRAVAR, WPARAM(0), LPARAM(0))? };
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    let achou = acha(travada).is_some();
    diz(&format!("lista com janela travada em {:?}", t.elapsed()), achou && t.elapsed() < Duration::from_millis(500));
    let t = Instant::now();
    minimizar(travada);
    ativar(travada);
    fechar(travada);
    diz(&format!("ações na travada voltam em {:?}", t.elapsed()), t.elapsed() < Duration::from_millis(500));
    std::thread::sleep(Duration::from_secs(6));
    println!("      travada há 6 s: hung={}", unsafe { IsHungAppWindow(h(travada)) }.as_bool());
    for i in listar().iter().filter(|i| i.titulo.contains("Doca teste")) {
        println!("      {:x} {:?} {:?}", i.id, i.titulo, i.exe.as_ref().and_then(|e| e.file_name()));
    }
    diz("a travada fecha quando destrava", espera(|| acha(travada).is_none()));
    let antes = ordem();
    minimizar(a);
    diz("minimizar", espera(|| acha(a).is_some_and(|i| i.minimizada)));
    faz_de_conta_que_clicou();
    ativar(a);
    diz("ativar restaura e traz para a frente", espera(|| frente(a) && acha(a).is_some_and(|i| i.ativa && !i.minimizada)));
    faz_de_conta_que_clicou();
    ativar(b);
    diz("ativar outra", espera(|| frente(b)));
    diz("a ordem não mudou", ordem() == antes);

    // Quase transparente e só por um instante, para não atrapalhar quem usa a máquina.
    faz_de_conta_que_clicou();
    ativar(cheia);
    diz("janela pequena não é tela cheia", espera(|| frente(cheia)) && !tela_cheia());
    let (l, al) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    unsafe { SetWindowPos(h(cheia), None, 0, 0, l, al, SWP_NOZORDER | SWP_ASYNCWINDOWPOS)? };
    diz("tela cheia", espera(tela_cheia));
    fechar(cheia);
    diz("fechar", espera(|| acha(cheia).is_none()));
    fechar(b);

    fechar(a);
    diz("fechar a última", espera(|| acha(a).is_none()));
    processo.wait()?;

    let (n, cpu, t) = (avisos.load(SeqCst), cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    println!("parado {:?}: {} avisos, {} ms de CPU no processo", t.elapsed(), avisos.load(SeqCst) - n, (self::cpu() - cpu) / 10_000);
    let t = Instant::now();
    drop(vigia);
    println!("vigia encerrado em {:?}", t.elapsed());
    Ok(())
}

fn espera(pronto: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if pronto() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Na dock, o clique dá o direito de trocar a janela da frente. Aqui, um atalho nosso faz esse papel.
fn faz_de_conta_que_clicou() {
    unsafe {
        if RegisterHotKey(None, 1, MOD_NOREPEAT, VK_F24.0 as u32).is_err() {
            return println!("      F24 já é atalho de alguém");
        }
        let tecla = |marca| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F24, dwFlags: marca, ..Default::default() } } };
        SendInput(&[tecla(KEYBD_EVENT_FLAGS(0)), tecla(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
        espera(|| PeekMessageW(&mut MSG::default(), None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE).as_bool());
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

fn filho() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let classe = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DocaTeste"), ..Default::default() };
        RegisterClassW(&classe);
        let cria = |titulo: PCWSTR, ex, estilo, x| CreateWindowExW(ex, w!("DocaTeste"), titulo, estilo, x, 60, 260, 120, None, None, None, None);
        let a = cria(w!("Doca teste A"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 60)?;
        let b = cria(w!("Doca teste B"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 340)?;
        let c = cria(w!("Doca teste cheia"), WS_EX_LAYERED | WS_EX_TRANSPARENT, WS_POPUP | WS_SYSMENU, 620)?;
        let d = cria(w!("Doca teste travada"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, 620)?;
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
    static VIVAS: AtomicUsize = AtomicUsize::new(4);
    unsafe {
        match m {
            TRAVAR => std::thread::sleep(Duration::from_secs(8)),
            WM_DESTROY if VIVAS.fetch_sub(1, SeqCst) == 1 => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
    }
    LRESULT(0)
}
