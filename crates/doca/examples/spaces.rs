//! `spaces` saves, scatters, closes and rebuilds three windows of its own and says what worked. `espacos dock [segundos]`
//! shows a dock with a space of these windows, which responds to the mouse; nothing is saved.
#![allow(dead_code, clippy::zombie_processes)]
#[path = "../src/spaces.rs"]
mod spaces;
#[path = "../src/state.rs"]
mod state;

use doca_types::*;
use state::State;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() -> Result<()> {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
    let arg = |n| std::env::args().nth(n);
    match arg(1).as_deref() {
        Some("filho") => child(arg(2).and_then(|s| s.parse().ok()).unwrap_or(30)),
        Some("dock") => dock(arg(2).and_then(|s| s.parse().ok()).unwrap_or(20)),
        _ => {
            check();
            Ok(())
        }
    }
}

fn myself() -> App {
    let exe = std::env::current_exe().unwrap();
    App { id: exe.to_string_lossy().into_owned(), name: "Exemplo".into(), exe: Some(exe) }
}

/// Another process of this same program, with a window that closes itself.
fn open(app: &App) -> std::result::Result<(), String> {
    Command::new(&app.id).args(["filho", "30"]).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn items() -> Vec<ItemDock> {
    group_up(&[myself()], &[], &doca_windows::enumerate_all()).into_iter().take(1).collect()
}
fn my_ones() -> Vec<Window> {
    items().remove(0).windows
}
fn delay(how_many: usize) -> bool {
    let t = Instant::now();
    while my_ones().len() != how_many && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    my_ones().len() == how_many
}

fn arrangement() -> [WindowPlacement; 3] {
    let monitor = my_ones().first().and_then(|j| doca_windows::placement(*j)).map(|l| l.monitor).unwrap_or_default();
    let l = |x, y, width, height, mode| WindowPlacement { monitor: monitor.clone(), x, y, width, height, mode };
    [l(0.1, 0.1, 0.3, 0.35, WindowMode::Normal), l(0.45, 0.2, 0.4, 0.3, WindowMode::Maximized), l(0.2, 0.5, 0.25, 0.3, WindowMode::Minimized)]
}

fn equal(a: &[SavedWindow], b: &[SavedWindow]) -> bool {
    let near = |a: &WindowPlacement, b: &WindowPlacement| {
        a.mode == b.mode && a.monitor == b.monitor && [(a.x, b.x), (a.y, b.y), (a.width, b.width), (a.height, b.height)].iter().all(|(a, b)| (a - b).abs() < 0.002)
    };
    a.len() == b.len() && a.iter().all(|a| b.iter().any(|b| near(&a.placement, &b.placement)))
}

fn check() {
    let says = |name: &str, ok: bool| println!("{} {name}", if ok { "ok   " } else { "FALHA" });
    let of_others = || doca_windows::enumerate_all().into_iter().filter(|j| !my_ones().contains(&j.id)).map(|j| (j.id, doca_windows::placement(j.id))).collect::<Vec<_>>();
    let before = of_others();
    (0..3).for_each(|_| open(&myself()).unwrap());
    says("três janelas de teste", delay(3));
    for (j, l) in my_ones().into_iter().zip(arrangement()) {
        says(&format!("pôr como {:?}", l.mode), doca_windows::put_back(j, &l));
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut e = Space { id: 1, name: "Teste".into(), windows: spaces::open_ones(&items()) };
    e.windows.iter().for_each(|j| println!("      {:?}", j.placement));
    says("o que se guarda é o que se pediu", equal(&e.windows, &arrangement().map(|placement| SavedWindow { app: myself(), placement })));

    let now = || spaces::open_ones(&items());
    let reassembles = |e: &Space, name: &str| {
        let t = Instant::now();
        let were_missing = spaces::reassemble(e, &[], &[], open);
        std::thread::sleep(Duration::from_millis(400));
        let correct = equal(&e.windows, &now());
        says(&format!("{name} em {:?}; faltaram {were_missing:?}", t.elapsed()), correct);
        if !correct {
            now().iter().for_each(|j| println!("      {:?}", j.placement));
        }
        were_missing
    };
    let ids = my_ones();
    reassembles(&e, "remontar o que já está no lugar");
    for (i, j) in my_ones().into_iter().enumerate() {
        doca_windows::put_back(j, &WindowPlacement { x: 0.5, y: 0.1 * i as f32, width: 0.2, height: 0.2, mode: WindowMode::Normal, ..arrangement()[0].clone() });
    }
    reassembles(&e, "remontar depois de espalhar");
    says("sem abrir outra", my_ones() == ids);
    ids.iter().for_each(|j| doca_windows::close(*j));
    says("fechadas", delay(0));
    reassembles(&e, "remontar abrindo os programas");
    says("três, e não mais", my_ones().len() == 3);
    let vanished = SavedWindow { app: App { id: r"C:\nao-existe\sumido.exe".into(), name: "Sumido".into(), exe: None }, placement: arrangement()[0].clone() };
    e.windows.push(vanished);
    says("diz qual faltou", spaces::reassemble(&e, &[], &[], open) == ["Sumido"]);
    my_ones().into_iter().for_each(doca_windows::close);
    delay(0);
    let after = of_others();
    says("as outras janelas não mudaram", before.iter().all(|a| after.iter().any(|d| a == d)));
}

fn child(seconds: u64) -> Result<()> {
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcW(h, m, w, l)
    }
    unsafe {
        let class_name = w!("DocaEspacoTeste");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class_name, hbrBackground: GetSysColorBrush(COLOR_WINDOW), ..Default::default() });
        let title = HSTRING::from(format!("Exemplo dos espaços {}", std::process::id()));
        CreateWindowExW(WINDOW_EX_STYLE(0), class_name, &title, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 200, 500, 300, None, None, None, None)?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(seconds));
            std::process::exit(0);
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

fn dock(seconds: u64) -> Result<()> {
    unsafe {
        // Must live as long as the thread.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = smooth_compose::Gfx::new()?;
        let requests = Rc::new(RefCell::new(VecDeque::new()));
        let p = requests.clone();
        let dock = doca_dock::Dock::new_one(&gfx, Rc::new(move |a| p.borrow_mut().push_back(a)))?;
        dock.options(&Options { row: 1, clock_row: 1, ..Default::default() });
        let mut state = State::default();
        // Only for the drawings: the click opens the example's windows.
        let names = ["Microsoft.Windows.Explorer", r"C:\Windows\System32\notepad.exe", r"C:\Windows\System32\cmd.exe"];
        let [a, _, _] = arrangement();
        let placements = [(0.0, 0.0, 0.6, 1.0), (0.6, 0.0, 0.4, 0.5), (0.6, 0.5, 0.4, 0.5)];
        let windows = placements.map(|(x, y, width, height)| SavedWindow { app: myself(), placement: WindowPlacement { x, y, width, height, ..a.clone() } });
        state.save_space(windows.to_vec()).unwrap();
        let shows = |state: &mut State| {
            let mut drawing_only = state.spaces.clone();
            for (j, n) in drawing_only.iter_mut().flat_map(|e| e.windows.iter_mut().zip(names.iter().cycle())) {
                j.app.id = n.to_string();
            }
            let for_real = std::mem::replace(&mut state.spaces, drawing_only);
            for n in names {
                state.icons.entry(n.into()).or_insert_with(|| doca_apps::icon(&App { id: n.into(), name: n.into(), exe: None }, 128).map(Arc::new));
            }
            dock.spaces(state.spaces.iter().map(Space::app).collect());
            dock.items(state.dock());
            state.spaces = for_real;
        };
        shows(&mut state);
        dock.rebuild();
        let mut corner = POINT { x: dock.middle("espaco:1").unwrap_or_default().0, y: dock.middle("espaco:1").unwrap_or_default().1 };
        _ = ClientToScreen(HWND(dock.window() as _), &mut corner);
        println!("icon at {},{}", corner.x, corner.y);
        // `espacos dock 10 nome`: with the little box already open.
        if std::env::args().nth(3).is_some() {
            dock.show_name(state.spaces[0].app(), (corner.x, corner.y - 60));
        }
        let end = Instant::now() + Duration::from_secs(seconds);
        SetTimer(None, 0, 100, None);
        let next_item = || requests.borrow_mut().pop_front();
        let mut m = MSG::default();
        while Instant::now() < end && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while let Some(a) = next_item() {
                // The name the person typed doesn't go to the output.
                if !matches!(a, DockAction::Space(SpaceRequest::Rename(..))) {
                    println!("{a:?}");
                }
                let open_ones = || spaces::open_ones(&items());
                let r = match a {
                    DockAction::Clicked(id) => {
                        if let Some(e) = state.space(&id).cloned() {
                            std::thread::spawn(move || println!("faltaram {:?}", spaces::reassemble(&e, &[], &[], open)));
                        }
                        Ok(())
                    }
                    DockAction::Space(SpaceRequest::Save) => state.save_space(open_ones()),
                    DockAction::Space(SpaceRequest::Refresh(id)) => state.update_space(&id, open_ones()),
                    DockAction::Space(SpaceRequest::Rename(id, name)) => {
                        state.rename_space(&id, &name);
                        Ok(())
                    }
                    DockAction::Space(SpaceRequest::Erase(id)) => {
                        state.delete_space(&id);
                        Ok(())
                    }
                    DockAction::Unpin(id) => {
                        state.unpin(&id);
                        Ok(())
                    }
                    DockAction::PinApp(id) => {
                        state.pin_app(&id);
                        Ok(())
                    }
                    DockAction::Quit => return Ok(()),
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    println!("{e}");
                }
                shows(&mut state);
            }
        }
    }
    Ok(())
}
