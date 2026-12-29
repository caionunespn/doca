//! Opens the launchpad with 120 fake apps and closes by itself. launchpad [segundos=6] [roteiro]: space-separated
//! steps. A number waits that many ms; t=texto types; k=34 presses the key; m=300x200 moves the pointer; c=300x200
//! clicks; b=300x200 opens the menu; d=300x200 presses the button and s=300x200 releases it, for dragging with m; P
//! adds three ready-made folders, one with twenty apps and another with one that doesn't exist; r=-120 turns the
//! wheel; a opens again; f closes; i prints the memory. Everything goes only to its own window.
use doca_launchpad::Launchpad;
use doca_types::{App, Hit, HitKind, Image, ItemLaunchpad, LaunchpadAction, LaunchpadFolder};
use smooth_compose::Gfx;
use smooth_shapes::color::Color;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const NAMES: [&str; 24] = [
    "Agenda",
    "Bloco de Notas",
    "Calculadora",
    "Câmera",
    "Configurações",
    "Editor de Código",
    "Editor de Fotos Profissional 2026",
    "Explorador",
    "Fotos",
    "Gravador de Som",
    "Histórico",
    "Jogos",
    "Loja",
    "Mapas",
    "Música",
    "Navegador",
    "Órbita",
    "Pintura",
    "Planilhas",
    "Relógio",
    "Terminal",
    "Tradução",
    "Vídeos",
    "Álbum",
];

fn applications() -> Vec<ItemLaunchpad> {
    let mut v: Vec<_> = (0..120)
        .map(|i| {
            let name = if i < 24 { NAMES[i].to_string() } else { format!("{} {}", NAMES[i % 24], i / 24 + 1) };
            ItemLaunchpad { app: App { id: format!("app{i}"), name, exe: (i % 2 == 0).then(|| r"C:\nao\existe.exe".into()) }, pinned: i % 5 == 0, icon: None }
        })
        .collect();
    v.sort_by(|a, b| a.app.name.cmp(&b.app.name));
    v
}

/// What the real search would find, made up. "2+2" becomes a calculation, and "x" at the start finds nothing.
fn hits(text: &str) -> Vec<Hit> {
    let a = |id: String, title: String, detail: String, kind| Hit { id, title, detail, kind, icon: None };
    let mut v = vec![];
    if let Some((x, y)) = text.split_once('+').and_then(|(x, y)| Some((x.trim().parse::<u32>().ok()?, y.trim().parse::<u32>().ok()?))) {
        v.push(a("conta".into(), (x + y).to_string(), text.into(), HitKind::Calc));
        if text.len() < 6 {
            return v;
        }
    }
    if text.is_empty() || text.starts_with('x') || text.ends_with('+') {
        return v;
    }
    let pages = [("Som", "Sistema"), ("Mixer de volume", "Sistema > Som"), ("Dispositivos de som", "Sistema > Som"), ("Efeitos visuais", "Acessibilidade")];
    let files = ["Relatório.docx", "Gravação da reunião de planejamento com a equipe toda.mp4", "Orçamento 2026.xlsx", "Foto da praia.jpg", "Notas.txt", "Contrato.pdf"];
    // "arq" finds only files, with names that try to hide what they are.
    if text.starts_with("arq") {
        let names = [format!("fatura-2026.pdf{}.exe", " ".repeat(80)), "fatura\u{202e}fdp.exe".into(), "Contrato.pdf".into()];
        return names.map(|t| a(format!(r"C:\Users\Pessoa\Downloads\{t}"), t.clone(), format!(r"C:\Users\Pessoa\Downloads\{t}"), HitKind::File)).into();
    }
    // More letters, fewer results.
    let n = 5usize.saturating_sub(text.chars().count()).max(1);
    v.extend(pages.iter().take(n).map(|(t, d)| a(format!("ms-settings:{t}"), t.to_string(), format!("Configurações > {d}"), HitKind::SettingPage)));
    v.extend(files.iter().take(n + 2).map(|t| {
        let path = format!(r"C:\Users\Pessoa\Documents\Trabalho\{t}");
        a(path.clone(), t.to_string(), path, HitKind::File)
    }));
    v
}

/// Three out of four get a 256-pixel image, like the Windows ones.
fn icons(gfx: &Gfx, items: &mut [ItemLaunchpad]) -> Result<()> {
    const GLYPHS: [char; 12] = ['\u{e787}', '\u{e8ef}', '\u{e722}', '\u{e713}', '\u{e943}', '\u{e91b}', '\u{e8b7}', '\u{e7fc}', '\u{e719}', '\u{e707}', '\u{e8d6}', '\u{e774}'];
    for (i, item) in items.iter_mut().enumerate().filter(|(i, _)| i % 4 != 3) {
        let tone = (i * 47 % 360) as f32;
        let bgra = gfx.offscreen(256, 256, 1.0, |p| {
            let r = p.area().inset(12.0, 12.0);
            p.fill_gradient(r, 54.0, &[(0.0, Color::from_hsl(tone, 0.78, 0.66)), (1.0, Color::from_hsl(tone + 28.0, 0.80, 0.42))], false);
            p.icon(GLYPHS[i % 12], r, 132.0, Color::WHITE);
        })?;
        item.icon = Some(Arc::new(Image { width: 256, height: 256, bgra }));
    }
    Ok(())
}

fn folders() -> Vec<LaunchpadFolder> {
    let p = |name: &str, apps: &[usize]| LaunchpadFolder { name: name.into(), apps: apps.iter().map(|i| format!("app{i}")).collect() };
    vec![p("Criação", &(24..44).collect::<Vec<_>>()), p("Dia a dia", &[0, 2, 8, 9]), p("Bastidores", &[5, 999, 6])]
}

/// Only this thread's: the installed Doca may have a window with the same class.
fn my_window() -> Result<HWND> {
    let mut h = HWND::default();
    loop {
        h = unsafe { FindWindowExW(None, Some(h), w!("DocaLaunchpad"), None)? };
        if unsafe { GetWindowThreadProcessId(h, None) } == unsafe { GetCurrentThreadId() } {
            return Ok(h);
        }
    }
}

fn memory(when: &str) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
    m.cb = size_of_val(&m) as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb) }.is_ok();
    if ok {
        println!("memory {when}: {:.1} MB private, {:.1} MB resident", m.PrivateUsage as f32 / 1048576.0, m.WorkingSetSize as f32 / 1048576.0);
    }
}

fn step(p: &str, window: HWND, screen: &Launchpad) -> Result<Duration> {
    let send_to = |m: u32, w: usize, l: isize| unsafe { PostMessageW(Some(window), m, WPARAM(w), LPARAM(l)) };
    let (kind, value) = p.split_once('=').unwrap_or((p, ""));
    let point = || value.split_once('x').and_then(|(x, y)| Some(y.parse::<isize>().ok()? << 16 | x.parse::<isize>().ok()?)).unwrap_or(0);
    match kind {
        "t" => value.encode_utf16().try_for_each(|u| send_to(WM_CHAR, u as usize, 1))?,
        "k" => send_to(WM_KEYDOWN, value.parse().unwrap_or(0), 1)?,
        "m" => send_to(WM_MOUSEMOVE, 0, point())?,
        "c" => send_to(WM_LBUTTONDOWN, 1, point()).and_then(|_| send_to(WM_LBUTTONUP, 0, point()))?,
        "b" => send_to(WM_RBUTTONDOWN, 2, point()).and_then(|_| send_to(WM_RBUTTONUP, 0, point()))?,
        "d" => send_to(WM_LBUTTONDOWN, 1, point())?,
        "s" => send_to(WM_LBUTTONUP, 0, point())?,
        "P" => {
            screen.folders(&folders());
            screen.folders(&folders());
        }
        "r" => send_to(WM_MOUSEWHEEL, ((value.parse::<i16>().unwrap_or(0) as u16 as usize) << 16) as _, 0)?,
        "a" => {
            let t = Instant::now();
            screen.open((0, 0));
            println!("abrir: {:?}", t.elapsed());
        }
        "f" => screen.close(),
        "i" => memory(if screen.is_open() { "aberto" } else { "fechado" }),
        _ => return Ok(Duration::from_millis(p.parse().unwrap_or(0))),
    }
    Ok(Duration::ZERO)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let seconds: f32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(6.0);
    let steps_script = args.next().unwrap_or_default();
    let mut steps = steps_script.split_whitespace().peekable();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // Must live as long as the thread: without the queue the compositor stops.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_i18n::for_example());
        memory("antes");
        let t = Instant::now();
        // The answer takes 80 ms, like the real one; one per text, in order.
        let requests: Rc<RefCell<Vec<(Instant, String)>>> = Default::default();
        let p = requests.clone();
        let screen = Launchpad::fresh(
            &gfx,
            Rc::new(move |a| {
                println!("ação: {a:?}");
                if let LaunchpadAction::Search(t) = a {
                    p.borrow_mut().push((Instant::now() + Duration::from_millis(80), t));
                }
            }),
        )?;
        let mut items = applications();
        screen.items(&items);
        println!("create and fill: {:?}", t.elapsed());
        memory("cheio, ainda sem ícones");
        let t = Instant::now();
        screen.open((0, 0));
        println!("abrir: {:?}", t.elapsed());
        let window = my_window()?;
        // Icons arrive later, with it already open.
        icons(&gfx, &mut items)?;
        memory("com as imagens de teste, 22 MB");
        let t = Instant::now();
        screen.items(&items);
        println!("swap the icons: {:?}", t.elapsed());

        let end = Instant::now() + Duration::from_secs_f32(seconds);
        let mut next_item = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut m = MSG::default();
        while Instant::now() < end && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            let t = Instant::now();
            DispatchMessageW(&m);
            if m.message == WM_CHAR {
                println!("letter: {:?}", t.elapsed());
            }
            let (ready_ones, remaining) = requests.take().into_iter().partition(|(when, _)| Instant::now() >= *when);
            requests.replace(remaining);
            for (_, text) in Vec::from_iter::<Vec<_>>(ready_ones) {
                let t = Instant::now();
                screen.hits(&text, &hits(&text));
                println!("matches: {:?}", t.elapsed());
            }
            while Instant::now() >= next_item && steps.peek().is_some() {
                next_item = Instant::now() + step(steps.next().unwrap_or(""), window, &screen)?;
            }
        }
        memory("no fim");
    }
    Ok(())
}
