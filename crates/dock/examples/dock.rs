//! `dock [seconds] [scene] [light|dark] [background]`. The scenes send messages only to their own window; without
//! a scene, the dock responds to the real mouse. It sits just above the real bar;
//! with `background`, over its own colored strip that shows the glass and counts the clicks that go through it.
use doca_dock::{Dock, Floater};
use doca_types::*;
use smooth_compose::Gfx;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const COMMAND: u32 = WM_APP + 1;
const TALL: i32 = 560;

/// Any figure: a rounded gradient square with a ring, without depending on a file.
fn figure(color: [f32; 3], n: usize) -> Arc<Image> {
    let l = 128usize;
    let mut bgra = Vec::with_capacity(l * l * 4);
    for y in 0..l {
        for x in 0..l {
            let (px, py) = (x as f32 + 0.5 - 64.0, y as f32 + 0.5 - 64.0);
            let (qx, qy) = (px.abs() - 58.0 + 27.0, py.abs() - 58.0 + 27.0);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 27.0;
            let a = (0.5 - d).clamp(0.0, 1.0);
            let light = 0.25 - (y as f32 / l as f32) * 0.35;
            let r = px.hypot(py);
            let mark = match n % 3 {
                0 => (6.0 - (r - 26.0).abs()).clamp(0.0, 1.0),
                1 => (24.0 - px.abs().max(py.abs())).clamp(0.0, 1.0) * (1.0 - (12.0 - px.abs().max(py.abs())).clamp(0.0, 1.0)),
                _ => (30.0 - px.abs() - py.abs()).clamp(0.0, 1.0),
            };
            let c = |v: f32| (((v + light).clamp(0.0, 1.0) * (1.0 - mark) + mark) * a * 255.0) as u8;
            bgra.extend([c(color[2]), c(color[1]), c(color[0]), (a * 255.0) as u8]);
        }
    }
    Arc::new(Image { width: l as u32, height: l as u32, bgra })
}

/// A 1600x900 gradient "screen" with some windows.
fn landscape() -> Image {
    let (l, a) = (1600u32, 900u32);
    let bgra = (0..l * a)
        .flat_map(|i| {
            let (x, y) = (i % l, i / l);
            let inside = |x0, y0, w, h| x >= x0 && x < x0 + w && y >= y0 && y < y0 + h;
            match () {
                _ if inside(200, 140, 760, 60) => [0xd0, 0x8a, 0x3c, 255],
                _ if inside(200, 140, 760, 520) => [0xf8, 0xf6, 0xf4, 255],
                _ if inside(820, 320, 600, 420) => [0x40, 0x34, 0x2c, 255],
                _ => [(200 - y / 8) as u8, (90 + x / 20) as u8, (70 + y / 6) as u8, 255],
            }
        })
        .collect();
    Image { width: l, height: a, bgra }
}

/// Just a white ring, no background, like icons made for a dark taskbar.
fn white_figure() -> Arc<Image> {
    let bgra = (0..128 * 128)
        .flat_map(|i| {
            let r = ((i % 128) as f32 - 63.5).hypot((i / 128) as f32 - 63.5);
            [((10.0 - (r - 44.0).abs()).clamp(0.0, 1.0) * 255.0) as u8; 4]
        })
        .collect();
    Arc::new(Image { width: 128, height: 128, bgra })
}

/// Windows of this example, behind all others, so the preview has something to show. The last one stays minimized.
fn windows() -> Result<Vec<Window>> {
    unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(w, &mut r);
            let n = GetWindowLongPtrW(w, GWLP_USERDATA) as usize;
            let paints = |x, y, l, a, color: u32| {
                let b = CreateSolidBrush(COLORREF(color));
                FillRect(dc, &RECT { left: x, top: y, right: x + l, bottom: y + a }, b);
                let _ = DeleteObject(b.into());
            };
            let (background, text) = if n.is_multiple_of(2) { (0xffffff, 0xd8d4d0) } else { (0x2a2420, 0x5a504a) };
            paints(0, 0, r.right, r.bottom, background);
            paints(0, 0, r.right, 70, [0xd08a3c, 0x7a4ad0, 0x5aa83c, 0x3c6ff0][n % 4]);
            paints(40, 110, r.right / 3, r.bottom - 150, text);
            (0..(r.bottom - 150) / 50).for_each(|i| paints(r.right / 3 + 70, 110 + i * 50, (r.right * 2 / 3 - 110) * (10 - i % 4) / 10, 22, text));
            let _ = EndPaint(w, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(w, m, wp, lp)
    }
    unsafe {
        let class_name = windows::core::w!("DocaJanela");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class_name, ..Default::default() });
        [(1280, 760), (1000, 700), (460, 800), (1100, 700)]
            .into_iter()
            .enumerate()
            .map(|(i, (l, a))| {
                let w = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class_name, None, WS_POPUP, 40 + i as i32 * 60, 40, l, a, None, None, None, None)?;
                SetWindowLongPtrW(w, GWLP_USERDATA, i as isize);
                let _ = SetWindowPos(w, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let _ = ShowWindow(w, if i == 3 { SW_SHOWMINNOACTIVE } else { SW_SHOWNA });
                Ok(w.0 as Window)
            })
            .collect()
    }
}

fn who() -> Vec<Who> {
    vec![Who { id: "zoom".into(), name: "Zoom".into() }]
}

fn items(j: &[Window]) -> Vec<ItemDock> {
    let palette_colors = [[0.15, 0.5, 0.95], [0.98, 0.7, 0.2], [0.2, 0.75, 0.45], [0.6, 0.35, 0.9], [0.95, 0.35, 0.35], [0.2, 0.7, 0.8], [0.9, 0.4, 0.7]];
    ["Navegador", "Arquivos", "Mensagens", "Música", "Calendário", "Terminal", "Bloco de notas", "Fotos"]
        .iter()
        .enumerate()
        .map(|(i, n)| ItemDock {
            app: App { id: format!("app{i}"), name: n.to_string(), exe: None },
            pinned: i < 6,
            windows: match i {
                0 => j[..2].to_vec(),
                2 => vec![j[0]],
                6 => j.to_vec(),
                7 => vec![j[2]],
                _ => vec![],
            },
            is_active: i == 2,
            icon: if i == 7 { Some(white_figure()) } else { palette_colors.get(i).filter(|_| i != 4).map(|c| figure(*c, i)) },
            mark: Default::default(),
            buttons: vec![],
        })
        .collect()
}

/// A window of this example's own, right below the dock.
fn strip(area: RECT) -> Result<HWND> {
    unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(w, &mut ps);
                for i in 0..ps.rcPaint.right / 40 + 1 {
                    let color = [0x3c6ff0u32, 0xf0f0f0, 0x2ea36a, 0x202020, 0xe08a30, 0xb04bd0][i as usize % 6];
                    let b = CreateSolidBrush(COLORREF(color));
                    FillRect(dc, &RECT { left: i * 40, top: 0, right: i * 40 + 40, bottom: TALL }, b);
                    let _ = DeleteObject(b.into());
                }
                let _ = EndPaint(w, &ps);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(w, m, wp, lp)
    }
    unsafe {
        let class_name = windows::core::w!("DocaFaixa");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class_name, ..Default::default() });
        let w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class_name, None, WS_POPUP, area.left, area.bottom - TALL, area.right - area.left, TALL, None, None, None, None)?;
        let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
        Ok(w)
    }
}

fn main() -> Result<()> {
    let arg = |n| std::env::args().nth(n);
    let seconds: f32 = arg(1).and_then(|s| s.parse().ok()).unwrap_or(8.0);
    let scene = arg(2).unwrap_or_default();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Must live as long as the thread.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_i18n::for_example());
        let start = std::time::Instant::now();
        let new_one = Rc::new(std::cell::Cell::new(None));
        let guard = new_one.clone();
        let floating = Rc::new(std::cell::Cell::new(None));
        let wants = floating.clone();
        let action = Rc::new(move |a| {
            println!("{a:?}");
            if let DockAction::FloatWindow(j) = a {
                wants.set(Some(j));
            }
            if let DockAction::Options(o) = a {
                guard.set(Some(o));
            }
        });
        let dock = if scene == "monitor" { Dock::on_monitor(&gfx, doca_dock::monitors()[0], action)? } else { Dock::new_one(&gfx, action)? };
        println!("new one in {:?}", start.elapsed());
        if let Some(t) = arg(3).filter(|t| t != "auto") {
            dock.force_theme(t == "dark");
        }
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).ok()?;
        let strip = arg(4).map(|_| strip(m.rcWork)).transpose()?;
        // Repositioning puts the dock back on top of the strip.
        dock.gap(0, 0);
        dock.gap(m.rcMonitor.bottom - m.rcWork.bottom, 0);
        let fake_ones = windows()?;
        let mut list = items(&fake_ones);
        dock.status(&Status {
            hour: "14:32".into(),
            date: "sex., 25 de dez.".into(),
            network: Network::Wifi(3),
            battery: Some(Battery { charge: 0.72, charging: false }),
            volume: Some(Volume { level: 0.5, muted: false }),
            usage: Usage { processor: 0.27, memory: 0.62 },
            drives: if scene.starts_with("notice") { vec![Drive { letter: 'E', name: "KINGSTON".into() }] } else { vec![] },
            desktops: (scene == "desktops" || scene == "desktops-upright").then(|| Desktops { current: 1, names: vec!["".into(), "Trabalho".into(), "".into()] }),
            // `em-uso`: with someone on the microphone and camera.
            mic: (scene == "in-use").then(|| Mic { who: who(), muted: false }),
            camera: if scene == "in-use" { who() } else { vec![] },
            keyboard: Some(Keyboard { current: 0, everything: ["PT", "EN", "日"].map(|s| Script { id: 1, abbreviation: s.into(), name: s.into() }).into() }),
        });
        dock.items(&list);
        dock.titles(&["Notícias & mapas", "Um título comprido demais para caber na miniatura", "Conversa", "Minimizada"].iter().zip(&fake_ones).map(|(t, j)| (*j, t.to_string())).collect::<Vec<_>>());
        if let Some(w) = strip {
            let at_place = |x| WindowFromPoint(POINT { x, y: m.rcWork.bottom - 40 });
            println!("click in the gap passes through: {}; on the island it stays: {}", at_place(m.rcWork.left + 200) == w, at_place((m.rcWork.left + m.rcWork.right) / 2) == HWND(dock.window() as _));
        }
        println!("monitors {}; corner {:?} at {:?}", doca_dock::monitors().len(), dock.corner(), m.rcMonitor);
        if scene.starts_with("hide") || scene == "background" {
            dock.options(&Options { replace_taskbar: false, icons: Collapse::Hide, clock: Collapse::Hide, windows_key: true, start_with_windows: false, keep_clips: true, ..Default::default() });
        }
        // `separa-icones-relogio`, each 0, 1 or 2: in view, a single icon only, hidden.
        if let Some((a, b)) = scene.strip_prefix("split-").and_then(|n| n.split_once('-')) {
            let mode = |n: &str| [Collapse::Never, Collapse::One, Collapse::Hide][n.parse::<usize>().unwrap_or(0).min(2)];
            dock.options(&Options { icons: mode(a), clock: mode(b), row: 1, clock_row: 1, ..Default::default() });
            dock.rebuild();
        }
        // `junta-0` to `junta-3`: the clock stuck on each side, with the pointer on an icon.
        if let Some(n) = scene.strip_prefix("join-").and_then(|n| n.parse::<usize>().ok()) {
            dock.options(&Options { row: 1, joint: [Joint::Above, Joint::Below, Joint::Left, Joint::Right][n], ..Default::default() });
            dock.rebuild();
        }
        // Hidden together, one of each way.
        if let Some(n) = scene.strip_prefix("join-one-").and_then(|n| n.parse::<usize>().ok()) {
            dock.options(&Options { row: 1, icons: Collapse::One, joint: [Joint::Above, Joint::Below, Joint::Left, Joint::Right][n], ..Default::default() });
            dock.rebuild();
        }
        // `modos-LIR`: joined on side L, with the icons' mode and the clock's. `modos-LIR-hora` points at the time, and
        // `modos-LIR-som` opens the volume and drags it.
        if let Some(n) = scene.strip_prefix("modes-") {
            let d: Vec<usize> = n.chars().take(3).filter_map(|c| c.to_digit(10)).map(|d| d as usize).collect();
            let mode = |i: usize| [Collapse::Never, Collapse::One, Collapse::Hide][d[i]];
            let joint = [Joint::Above, Joint::Below, Joint::Left, Joint::Right][d[0]];
            dock.options(&Options { side: if n.ends_with("upright") { Side::Right } else { Side::Bottom }, row: 1, icons: mode(1), clock: mode(2), joint, ..Default::default() });
            dock.rebuild();
        }
        // `pe-0` to `pe-3`: upright on each side, separate and stuck together; `pe-um-0`, hidden.
        if let Some(n) = scene.strip_prefix("upright-") {
            let one = n.starts_with("one-");
            let n = n.trim_start_matches("one-").parse::<usize>().unwrap_or(0);
            let mode = if one { Collapse::One } else { Collapse::Never };
            dock.options(&Options { side: [Side::Left, Side::Right][n % 2], joint: [Joint::Absent, Joint::Right][n / 2 % 2], icons: mode, clock: mode, ..Default::default() });
            dock.rebuild();
        }
        if scene.starts_with("switch") {
            let names = ["Relatório de março", "Navegador com um título bem comprido", "Mensagens", "Minimizada"];
            let open_ones = (0..if scene == "switch-many" { 14 } else { 4 })
                .map(|i| Opened { window: fake_ones[i % 4], title: names[i % 4].into(), minimized: i % 4 == 3, app: list[i % 8].app.clone(), icon: list[i % 8].icon.clone() })
                .collect();
            dock.switch(open_ones, 1);
        }
        // `estica-0` to `estica-3`: stuck on each side, pulled by the left end until it lets go.
        if let Some(n) = scene.strip_prefix("stretch-").and_then(|n| n.parse::<usize>().ok()) {
            dock.options(&Options { row: 1, size: 80, joint: [Joint::Above, Joint::Below, Joint::Left, Joint::Right][n], ..Default::default() });
            dock.rebuild();
        }
        if scene.starts_with("grab-one") || scene == "path" {
            dock.options(&Options { row: 1, clock_row: 1, icons: Collapse::One, clock: Collapse::One, ..Default::default() });
            dock.rebuild();
        }
        // On each edge; `leva-borda` drags from left to right.
        if let Some(n) = scene.strip_prefix("edge-").and_then(|n| n.parse::<usize>().ok()) {
            dock.options(&Options { side: [Side::Top, Side::Right, Side::Left][n], clock_row: if n == 2 { 4 } else { 0 }, ..Default::default() });
            dock.rebuild();
        }
        if scene == "carry-edge" {
            dock.options(&Options { side: Side::Left, icons: Collapse::One, ..Default::default() });
            dock.rebuild();
        }
        // Many icons, upright and lying down: the requested size doesn't fit and gives way.
        if scene.starts_with("full") {
            let more: Vec<_> = (0..12)
                .map(|i| ItemDock {
                    app: App { id: format!("m{i}"), name: format!("M{i}"), exe: None },
                    pinned: false,
                    windows: vec![1],
                    is_active: false,
                    icon: None,
                    mark: Default::default(),
                    buttons: vec![],
                })
                .collect();
            list.extend(more);
            let side = if scene == "full-upright" { Side::Left } else { Side::Bottom };
            dock.options(&Options { side, size: 130, ..Default::default() });
            dock.items(&list);
        }
        if scene == "desktops-upright" {
            dock.options(&Options { side: Side::Left, ..Default::default() });
            dock.rebuild();
        }
        if scene == "separator" {
            dock.options(&Options { row: 1, clock_row: 1, ..Default::default() });
            dock.rebuild();
        }
        if scene == "unstick" {
            dock.options(&Options { row: 1, joint: Joint::Right, ..Default::default() });
            dock.rebuild();
        }
        if scene == "carry-clock" || scene == "stick" {
            dock.options(&Options { row: 1, clock_row: 1, ..Default::default() });
            dock.rebuild();
        }
        // Above the real dock, if it's open.
        if ["carry", "compact", "size", "pinned", "lens", "carry-compact", "marks", "loose", "peek"].contains(&scene.as_str()) {
            dock.options(&Options {
                icons: if scene.ends_with("compact") { Collapse::One } else { Collapse::Never },
                clock: if scene.ends_with("compact") { Collapse::One } else { Collapse::Never },
                column: -1,
                row: 1,
                clock_row: 1,
                ..Default::default()
            });
            dock.rebuild();
        }
        // The card with the buttons a player puts under its thumbnail; the last one is off.
        if scene == "preview-buttons" {
            let button = |id: u32| ThumbButton { id, icon: white_figure(), enabled: id != 3, clickable: id != 3, closes: false };
            list[0].buttons = vec![(fake_ones[0], (1..=3).map(button).collect())];
            dock.items(&list);
        }
        if scene == "marks" {
            for (i, m) in [
                (0, Mark { countdown: Some(3), progress: Some(Progress::Normal(0.45)), ..Default::default() }),
                (1, Mark { countdown: Some(120), ..Default::default() }),
                (2, Mark { badge: list[5].icon.clone(), progress: Some(Progress::Lacking), ..Default::default() }),
                (3, Mark { progress: Some(Progress::Paused(0.7)), ..Default::default() }),
                (4, Mark { progress: Some(Progress::Fault(0.3)), ..Default::default() }),
            ] {
                list[i].mark = m;
            }
            dock.items(&list);
            dock.music(Some(&Music {
                title: "Canção".into(),
                artist: "Alguém".into(),
                cover: list[0].icon.clone(),
                playing: true,
                position: 0.0,
                duration: 0.0,
                can_go_back: true,
                can_advance: true,
            }));
        }
        // `vidro-0` to `vidro-3`: different looks, with the timer showing and the pointer on an icon.
        if let Some(n) = scene.strip_prefix("glass-").and_then(|n| n.parse::<usize>().ok()) {
            let n0 = Appearance::default();
            let manner = [
                Appearance { theme: Theme::IsDark, pane: Pane::Transparent, corners: Corners::Rounded, magnifier: 90, ..n0 },
                Appearance { theme: Theme::IsDark, pane: Pane::Frosted, color: ColorChoice::Purple, corners: Corners::Square, magnifier: 0, ..n0 },
                Appearance { theme: Theme::Light, color: ColorChoice::Pink, magnifier: 30, ..n0 },
                Appearance { theme: Theme::Light, pane: Pane::Frosted, color: ColorChoice::Green, corners: Corners::Rounded, ..n0 },
            ][n];
            dock.timer(Some(
                [
                    Timer { left_over: 754, total: 1500, paused: false, ended: false, rest_time: false },
                    Timer { left_over: 61, total: 300, paused: false, ended: false, rest_time: true },
                    Timer { left_over: 1200, total: 3600, paused: true, ended: false, rest_time: false },
                    Timer { left_over: 0, total: 300, paused: false, ended: true, rest_time: false },
                ][n],
            ));
            dock.options(&Options { appearance: manner, column: -1, row: 1, clock_row: 1, ..Default::default() });
        }
        // Only the pointed icon grows: `so-60`, `so-90`.
        if let Some(n) = scene.strip_prefix("only-") {
            dock.options(&Options { row: 1, clock_row: 1, appearance: Appearance { zoom: Zoom::Icon, magnifier: n.parse().unwrap_or(60), ..Default::default() }, ..Default::default() });
            dock.rebuild();
        }
        // Applies what changes to the window, like Doca does. Send clicks to the `DocaAjustes` window.
        let adjusts = scene == "settings" || scene == "about";
        if adjusts {
            let one = if arg(4).is_some() { Collapse::One } else { Collapse::Never };
            dock.options(&Options { column: -1, row: 1, clock_row: 1, icons: one, clock: one, ..Default::default() });
            if scene == "about" {
                dock.update(&Update::HasSome("9.9.9".into()));
            }
            dock.show_settings(scene == "about");
        }
        if scene == "loose" {
            lets_go(&dock)?;
        }
        // `captura-0` to `captura-7`: on each edge (bottom, top, left, right); from 4 on, with the dock
        // hidden.
        if let Some(n) = scene.strip_prefix("capture-").and_then(|n| n.parse::<usize>().ok()) {
            let mode = if n > 3 { Collapse::Hide } else { Collapse::Never };
            dock.options(&Options { side: [Side::Bottom, Side::Top, Side::Left, Side::Right][n % 4], icons: mode, clock: mode, ..Default::default() });
            dock.rebuild();
            dock.capture(doca_clipboard::Capture::fictitious_one(landscape()).expect("the made-up image did not open"));
            println!("capture {:?}", dock.capture_windows());
        }
        // `cor`: the card of a copied color. `qr`: a real code, for a phone to read. `gotas`: the eyedropper.
        if scene == "color" {
            let buttons = vec![("Copiar RGB", TipAction::CopyText(String::new())), ("Copiar HSL", TipAction::CopyText(String::new()))];
            dock.tip(Tip { look: Look::Color(0x3a7bff), title: "Cor copiada".into(), text: "#3A7BFF".into(), buttons });
            dock.capture_windows();
        }
        if scene == "qr" {
            let link = "https://exemplo.com.br/receitas/bolo-de-cenoura-com-cobertura";
            let code = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Low).expect("the link did not fit");
            let n = code.size();
            let dark = (0..n * n).map(|i| code.get_module(i % n, i / n)).collect();
            dock.tip(Tip { look: Look::Qr(n as usize, dark), title: "Abrir no celular".into(), text: link.into(), buttons: vec![] });
            dock.capture_windows();
        }
        if scene == "drops" {
            dock.pick_color();
        }
        // `aviso-0` to `aviso-3`: a card on each edge; `aviso-4`, with the screenshot under it.
        if let Some(n) = scene.strip_prefix("notice-").and_then(|n| n.parse::<usize>().ok()) {
            dock.options(&Options { side: [Side::Bottom, Side::Top, Side::Left, Side::Right][n % 4], ..Default::default() });
            dock.rebuild();
            if n == 4 {
                dock.capture(doca_clipboard::Capture::fictitious_one(landscape()).expect("the made-up image did not open"));
            }
            dock.tip(if n % 2 == 0 {
                Tip { look: Look::Icon('\u{E8D7}'), title: "Código de Banco".into(), text: "482 913".into(), buttons: vec![("Copiar", TipAction::CopyCode("482913".into()))] }
            } else {
                let file = std::path::PathBuf::from("C:/a.pdf");
                Tip {
                    look: Look::Icon('\u{E896}'),
                    title: "Download concluído".into(),
                    text: "Relatório anual com um nome bem comprido.pdf".into(),
                    buttons: vec![("Abrir", TipAction::OpenFile(file.clone())), ("Mostrar na pasta", TipAction::ShowFile(file))],
                }
            });
            println!("notice {:?}", dock.capture_windows());
        }
        // `floating`: two live windows in the corner, and one minimized; or just the window with the number from argument 4.
        let mut floaters: Vec<Floater> = vec![];
        if scene == "float" {
            let which_ones = arg(4).and_then(|a| a.parse().ok()).map_or(vec![fake_ones[0], fake_ones[2], fake_ones[3]], |j| vec![j]);
            for j in which_ones {
                let taken: Vec<_> = floaters.iter().map(Floater::placement).collect();
                floaters.extend(dock.float_window(j, &taken));
            }
            floaters.iter().for_each(|f| println!("float {:?} {:?}", f.placement(), f.input_window()));
        }
        if scene == "weights" {
            dock.open_loads();
            let load = |i: usize, n: &str, processor, mb: u64| Load { id: n.into(), name: n.into(), icon: list[i].icon.clone(), processor, memory: mb << 20, is_calm: i == 1, of_windows_ui: i == 5 };
            dock.loads(&[
                load(0, "Navegador", 0.34, 2900),
                load(1, "Editor de vídeo com um nome comprido", 0.12, 4100),
                load(2, "Mensagens", 0.04, 610),
                load(3, "Música", 0.01, 280),
                load(5, "Explorador do Windows", 0.004, 190),
                load(4, "Calendário", 0.0, 45),
            ]);
        }
        println!("height {} gap {}", dock.height(), m.rcMonitor.bottom - m.rcWork.bottom);

        let (window, thread) = (dock.window(), GetCurrentThreadId());
        let middle = |id: &str| dock.middle(id).unwrap_or_default();
        let steps_script = steps_script(&scene, HWND(dock.window() as _), middle);
        let simulates = !steps_script.is_empty();
        std::thread::spawn(move || {
            for (ms, msg, wp, x, y) in steps_script {
                std::thread::sleep(Duration::from_millis(ms));
                let _ = if msg >= WM_APP {
                    PostThreadMessageW(thread, msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as isize) << 16))
                } else {
                    PostMessageW(Some(HWND(window as _)), msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as isize) << 16))
                };
            }
        });
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f32(seconds));
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            // The real pointer is far away, so Windows reports the leave right after each simulated move.
            if simulates && msg.message == WM_MOUSELEAVE && msg.wParam.0 == 0 {
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == COMMAND {
                match msg.wParam.0 {
                    // A spot on the preview card, in thousandths: hovers, clicks or middle-clicks.
                    n @ 20..=22 => {
                        let (a, b) = ((msg.lParam.0 & 0xffff) as f32 / 1000.0, (msg.lParam.0 >> 16) as f32 / 1000.0);
                        let (x, y) = dock.middle(&format!("%{a}x{b}")).unwrap_or_default();
                        for m in [&[WM_MOUSEMOVE][..], &[WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP], &[WM_MOUSEMOVE, WM_MBUTTONDOWN, WM_MBUTTONUP]][n - 20] {
                            let _ = PostMessageW(Some(HWND(window as _)), *m, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                        }
                    }
                    // Presses a thumbnail and drags it out.
                    23 => {
                        let (x, y) = dock.middle("%0.25x0.5").unwrap_or_default();
                        for (m, dy) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 0), (WM_MOUSEMOVE, 20), (WM_MOUSEMOVE, 40)] {
                            let _ = PostMessageW(Some(HWND(window as _)), m, WPARAM(0), LPARAM((x as u16 as isize) | ((y - dy) as isize) << 16));
                        }
                    }
                    // A window of the open preview was closed.
                    10 => {
                        list[6].windows.remove(1);
                        dock.items(&list);
                    }
                    11 => {
                        list[6].windows = fake_ones.repeat(4);
                        dock.items(&list);
                    }
                    0 => dock.opening("app3"),
                    1 => {
                        list[3].windows.push(9);
                        dock.items(&list);
                    }
                    2 => {
                        list.remove(7);
                        dock.items(&list);
                    }
                    3 => {
                        list.extend(items(&fake_ones).into_iter().skip(7).chain((0..3).map(|i| ItemDock {
                            app: App { id: format!("n{i}"), name: ["Zebra", "Xadrez", "Editor"][i].into(), exe: None },
                            pinned: false,
                            windows: vec![1],
                            is_active: false,
                            icon: None,
                            mark: Default::default(),
                            buttons: vec![],
                        })));
                        dock.items(&list);
                    }
                    // Points at the little dots of the icon bar (30) or the clock bar (31), wherever they are.
                    n @ 30..=31 => {
                        let (x, y) = if n == 30 { dock.middle("").map(|(x, y)| (x - 38, y)) } else { dock.middle("#pega") }.unwrap_or_default();
                        let _ = PostMessageW(Some(HWND(window as _)), WM_MOUSEMOVE, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                    }
                    // Whatever is in view of the clock bar (32) or the icon bar (33).
                    n @ 32..=33 => {
                        let (x, y) = dock.middle(if n == 32 { "#0" } else { "" }).unwrap_or_default();
                        let _ = PostMessageW(Some(HWND(window as _)), WM_MOUSEMOVE, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                    }
                    n @ 4..=5 => {
                        dock.show(n == 5);
                        println!("input visible: {}", IsWindowVisible(HWND(window as _)).as_bool());
                    }
                    40 => dock.app_volume("app0", Volume { level: 0.42, muted: false }),
                    6 => {
                        // The same list many times: nothing may change on screen.
                        (0..200).for_each(|_| dock.items(&list));
                    }
                    7 => dock.items(
                        &(0..40)
                            .map(|i| ItemDock {
                                app: App { id: format!("m{i}"), name: format!("{}", (b'A' + i % 26) as char), exe: None },
                                pinned: i < 20,
                                windows: vec![1],
                                is_active: false,
                                icon: None,
                                mark: Default::default(),
                                buttons: vec![],
                            })
                            .collect::<Vec<_>>(),
                    ),
                    8 => dock.status(&Status {
                        hour: "14:33".into(),
                        date: "sex., 25 de dez.".into(),
                        network: Network::Absent,
                        battery: Some(Battery { charge: 0.15, charging: false }),
                        volume: Some(Volume { level: 0.3, muted: true }),
                        usage: Usage { processor: 0.27, memory: 0.62 },
                        ..Default::default()
                    }),
                    9 => dock.status(&Status {
                        hour: "14:34".into(),
                        date: "sex., 25 de dez.".into(),
                        network: Network::Cable,
                        battery: Some(Battery { charge: 0.6, charging: true }),
                        volume: Some(Volume { level: 0.9, muted: false }),
                        usage: Usage { processor: 0.27, memory: 0.62 },
                        ..Default::default()
                    }),
                    _ => {}
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if let Some(j) = floating.take() {
                floaters.extend(dock.float_window(j, &[]));
            }
            if let Some(o) = new_one.take().filter(|_| adjusts) {
                dock.options(&o);
            }
        }
    }
    Ok(())
}

/// Delivers a file and a folder to the target Windows would call, without touching the mouse.
unsafe fn lets_go(dock: &Dock) -> Result<()> {
    use windows::core::{w, Interface, HSTRING};
    use windows::Win32::System::{Com::IDataObject, Ole::*, SystemServices::MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    let window = HWND(dock.window() as _);
    let raw = GetPropW(window, w!("OleDropTargetInterface")).0;
    let target = IDropTarget::from_raw_borrowed(&raw).expect("the dock did not register").clone();
    let exe = std::env::current_exe().unwrap();
    for (path, id) in [(exe.as_path(), "app0"), (exe.as_path(), ""), (exe.parent().unwrap(), "")] {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let info_data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let (x, y) = dock.middle(id).unwrap_or_default();
        let mut p = POINT { x, y };
        let _ = ClientToScreen(window, &mut p);
        let p = POINTL { x: p.x, y: p.y };
        let mut effect_fn = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target.DragEnter(&info_data, MODIFIERKEYS_FLAGS(0), p, &mut effect_fn)?;
        let came_in = effect_fn;
        effect_fn = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target.Drop(&info_data, MODIFIERKEYS_FLAGS(0), p, &mut effect_fn)?;
        println!("{id:?}: on hover {came_in:?}, on drop {effect_fn:?}");
    }
    Ok(())
}

type Step = (u64, u32, usize, i32, i32);

fn steps_script(scene: &str, window: HWND, middle: impl Fn(&str) -> (i32, i32)) -> Vec<Step> {
    let goes = |de: (i32, i32), until: (i32, i32), n: i32| (1..=n).map(move |i| (8, WM_MOUSEMOVE, 0, de.0 + (until.0 - de.0) * i / n, de.1 + (until.1 - de.1) * i / n)).collect::<Vec<Step>>();
    let on_click = |p: (i32, i32), low: u32| vec![(200, WM_MOUSEMOVE, 0, p.0, p.1), (150, low, 0, p.0, p.1), (120, low + 1, 0, p.0, p.1)];
    let command = |ms, n| (ms, COMMAND, n, 0, 0);
    let mut v: Vec<Step> = vec![(1000, WM_NULL, 0, 0, 0)];
    match scene {
        "pointer" => v.extend(goes(middle(""), middle("app3"), 60)),
        "end" => v.extend(goes(middle("app4"), middle("app7"), 40)),
        "press" => {
            v.extend(goes(middle(""), middle("app3"), 30));
            let p = middle("app3");
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
        }
        "leave" => {
            v.extend(goes(middle(""), middle("app3"), 60));
            v.push((500, WM_MOUSELEAVE, 1, 0, 0));
        }
        "drag" => {
            let (a, b) = (middle("app1"), middle("app4"));
            v.extend(goes(middle(""), a, 20));
            v.push((100, WM_LBUTTONDOWN, 0, a.0, a.1));
            v.extend(goes(a, b, 60));
            v.push((2000, WM_LBUTTONUP, 0, b.0, b.1));
            v.push((800, WM_MOUSELEAVE, 1, 0, 0));
        }
        "clicks" => {
            for id in ["", "app0"] {
                v.extend(on_click(middle(id), WM_LBUTTONDOWN));
            }
            v.extend(on_click(middle("app2"), WM_MBUTTONDOWN));
            for id in ["#0", "#1", "#2", "#3", "#4"] {
                v.extend(on_click(middle(id), WM_LBUTTONDOWN));
            }
            v.extend(on_click(middle("#2"), WM_MBUTTONDOWN));
        }
        "status" => v.extend(goes(middle("#4"), middle("#0"), 30)),
        "notices" => v.extend([command(0, 8)]),
        "load" => v.extend([command(0, 9)]),
        "change" => v.extend([command(0, 0), command(1500, 1), command(700, 2), command(120, 6), command(1000, 3)]),
        "many" => {
            v.push(command(0, 7));
            v.push((600, WM_NULL, 0, 0, 0));
            v.extend(goes((middle("app1").0, middle("").1 + 15), (middle("app3").0, middle("").1 + 15), 30));
        }
        // On a program icon with the preview open, the wheel closes the preview and the label shows its volume.
        "volume" | "volume-app" => {
            let target = middle(if scene == "volume" { "#2" } else { "app0" });
            let mut p = POINT { x: target.0, y: target.1 };
            v.push((0, WM_MOUSEMOVE, 0, p.x, p.y));
            // The wheel speaks in screen coordinates, not window ones.
            unsafe {
                let _ = ClientToScreen(window, &mut p);
            }
            v.extend([120i16, 120, -120, 60].map(|d| (100, WM_MOUSEWHEEL, (d as u16 as usize) << 16, p.x, p.y)));
            if scene == "volume-app" {
                v[2].0 = 900;
                v.push(command(100, 40));
            }
        }
        // Stops on an app, enters the first thumbnail and stays; then leaves the card.
        "peek" => {
            v.extend(goes(middle(""), middle("app0"), 20));
            v.push((700, COMMAND, 20, 250, 600));
            v.push((1500, WM_MOUSEMOVE, 0, 900, 0));
        }
        // Stops on a two-window app; goes to a four-window one; enters the card; points at the X.
        "preview" => v.extend(goes(middle(""), middle("app0"), 20)),
        "preview-buttons" => {
            v.extend(goes(middle(""), middle("app0"), 20));
            // The middle button of the first window, and the one that is off.
            v.extend([(1500, COMMAND, 21, 250, 890), (700, COMMAND, 21, 320, 890)]);
        }
        "previews" | "cross" | "close" => {
            v.extend(goes(middle(""), middle("app0"), 20));
            v.push((800, WM_NULL, 0, 0, 0));
            v.extend(goes(middle("app0"), middle("app6"), 30));
            let no = |ms, n, (x, y)| (ms, COMMAND, n, x, y);
            if scene == "cross" {
                v.push(no(700, 20, (200, 600)));
            }
            if scene == "close" {
                // Closes with the X and with the middle button, the list changes, and finally goes to the first.
                v.extend([no(700, 20, (307, 115)), no(700, 21, (307, 115)), no(300, 22, (400, 600)), command(300, 10), no(1200, 21, (150, 600))]);
            }
        }
        "preview-full" => {
            v.push(command(0, 11));
            v.extend(goes(middle("app4"), middle("app6"), 40));
        }
        "end-preview" => v.extend(goes(middle("app4"), middle("app7"), 40)),
        "preview-leave" => {
            v.extend(goes(middle(""), middle("app0"), 20));
            v.push((800, WM_MOUSELEAVE, 1, 0, 0));
        }
        // Goes away on its own, comes back from the edge, and goes away again when the pointer leaves.
        "hide" => v.extend([(1200, WM_MOUSEMOVE, 0, 300, middle("").1 * 2), (1200, WM_MOUSELEAVE, 1, 0, 0)]),
        "background" => {
            v.extend(on_click((middle("").0 - 38, middle("").1), WM_RBUTTONDOWN));
            // Goes down to "Aparência" and opens the submenu.
            v.extend([(700, WM_KEYDOWN, 0x28, 1, 0), (50, WM_KEYDOWN, 0x27, 1, 0)]);
        }
        // Hidden, with a full-screen program not even the strip remains; then it comes back.
        "hide-full" => v.extend([command(1200, 4), command(800, 5)]),
        // Takes the clock over the top to the icons, where it sticks.
        "stick" => {
            let p = (middle("#0").0 - 28, middle("#0").1);
            v.extend([(900, WM_MOUSEMOVE, 0, p.0, p.1), (100, WM_LBUTTONDOWN, 0, p.0, p.1)]);
            v.extend(goes(p, (p.0 - 700, p.1 - 200), 40));
            v.extend(goes((p.0 - 700, p.1 - 200), (p.0 - 700, p.1 - 40), 40));
            v.extend([(1200, WM_LBUTTONUP, 0, p.0 - 700, p.1 - 40), (100, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        "grab-one" => v.extend([command(1500, 30), (2000, WM_MOUSELEAVE, 1, 0, 0), command(0, 31)]),
        // Passes over the icon on the way to the little dots and stays on them; then goes back to the icon and stays.
        "path" => v.extend([command(1500, 33), command(150, 30), command(1500, 33)]),
        "carry-edge" => {
            let p = (middle("").0, middle("").1 - 38);
            v.push((900, WM_MOUSEMOVE, 0, p.0, p.1));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(goes(p, (p.0 + 1700, p.1), 60));
            v.push((1300, WM_LBUTTONUP, 0, p.0 + 1700, p.1));
        }
        c if c.starts_with("edge") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(goes(middle("app5"), middle("app6"), 10));
        }
        c if c.starts_with("modes-") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            if c.ends_with("som") {
                let p = middle("#2");
                v.extend(on_click(p, WM_LBUTTONDOWN));
                v.extend([(300, WM_LBUTTONDOWN, 0, p.0 + 50, p.1), (100, WM_MOUSEMOVE, 0, p.0 + 90, p.1), (600, WM_LBUTTONUP, 0, p.0 + 90, p.1)]);
            } else {
                v.push((0, COMMAND, if c.ends_with("hour") { 32 } else { 33 }, 0, 0));
            }
        }
        // The magnification stopped on top of the separator.
        "separator" => {
            let (a, b) = (middle("app5"), middle("app6"));
            v.extend(goes(a, ((a.0 + b.0) / 2, a.1), 20));
        }
        "unstick" => {
            let p = (middle("#0").0 - 28, middle("#0").1);
            v.extend([(900, WM_MOUSEMOVE, 0, p.0, p.1), (100, WM_LBUTTONDOWN, 0, p.0, p.1)]);
            v.extend(goes(p, (p.0 + 300, p.1 - 250), 60));
            v.extend([(900, WM_LBUTTONUP, 0, p.0 + 300, p.1 - 250), (100, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        "upright-preview" => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(goes(middle("app5"), middle("app6"), 10));
        }
        c if c.starts_with("join") || c.starts_with("upright-") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(goes((middle("app1").0, middle("app1").1), middle("app3"), 20));
        }
        // The same with the clock's: to the middle of the screen, and then to the left end of the icon row.
        "carry-clock" => {
            let p = (middle("#0").0 - 28, middle("#0").1);
            for (de, until) in [(p, (p.0 - 720, p.1 - 380)), ((p.0 - 750, p.1 - 453), (20, p.1))] {
                v.push((900, WM_MOUSEMOVE, 0, de.0, de.1));
                v.push((100, WM_LBUTTONDOWN, 0, de.0, de.1));
                v.extend(goes(de, until, 60));
                v.push((900, WM_LBUTTONUP, 0, until.0, until.1));
                v.push((800, WM_MOUSELEAVE, 1, 0, 0));
            }
        }
        // Grabs by the little dots: goes down to the left, up past the limit and lets go on the right.
        "carry" | "carry-compact" => {
            let p = (middle("").0 - 40, middle("").1);
            v.extend(goes(middle(""), p, 5));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(goes(p, (p.0 + 200, p.1 - 200), 60));
            v.push((300, WM_LBUTTONUP, 0, p.0 + 200, p.1 - 200));
        }
        c if c.starts_with("stretch") => {
            // The end of the set: the clock's, if it's on the left.
            let p = if c.ends_with('2') { (middle("#0").0 - 36, middle("").1) } else { (middle("").0 - 42, middle("").1) };
            v.push((900, WM_MOUSEMOVE, 0, p.0, p.1));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(goes(p, (p.0 - 170, p.1), 60));
            v.push((1500, WM_LBUTTONUP, 0, p.0 - 170, p.1));
            v.push((100, WM_MOUSELEAVE, 1, 0, 0));
        }
        // Pulls the left end out and lets go.
        "size" => {
            let p = (middle("").0 - 54, middle("").1);
            v.extend(goes(middle(""), p, 5));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(goes(p, (p.0 - 90, p.1), 80));
            v.push((300, WM_LBUTTONUP, 0, p.0 - 90, p.1));
        }
        // One that is only open goes into the middle of the pinned ones.
        "pinned" => {
            let (a, b) = (middle("app7"), middle("app1"));
            v.extend(goes(middle("app6"), a, 10));
            v.push((100, WM_LBUTTONDOWN, 0, a.0, a.1));
            v.extend(goes(a, b, 80));
            v.push((700, WM_LBUTTONUP, 0, b.0, b.1));
        }
        // Shrinks on its own, opens with the pointer and shrinks when it leaves.
        "compact" => v.extend([(1500, WM_MOUSEMOVE, 0, middle("").0, middle("").1), (1500, WM_MOUSELEAVE, 1, 0, 0)]),
        // They hide; the pointer calls the icon one, then the clock one, and leaves.
        c if c.starts_with("split") => {
            let (a, b) = (middle("app1"), middle("#0"));
            v.extend([(2500, WM_MOUSEMOVE, 0, a.0, a.1), (2000, WM_MOUSELEAVE, 1, 0, 0), (100, WM_MOUSEMOVE, 0, b.0 + 150, b.1), (3000, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        // The pointer crosses the island quickly.
        c if c.starts_with("glass") => v.extend(goes(middle(""), middle("app2"), 20)),
        "marks" => v.extend(goes(middle(""), middle("#0"), 1)),
        // From end to end, quickly: no preview and, with it open, `rapido-previa`.
        "fast" | "fast-preview" => {
            v.extend(goes(middle(""), middle("app0"), 10));
            v.push((if scene == "fast" { 0 } else { 900 }, WM_NULL, 0, 0, 0));
            for _ in 0..6 {
                v.extend(goes(middle("app0"), middle("app7"), 14));
                v.extend(goes(middle("app7"), middle("app0"), 14));
            }
        }
        c if c.starts_with("only-") => v.extend(goes(middle(""), middle("app3"), 30)),
        "lens" => v.extend(goes(middle(""), middle("app7"), 60)),
        "vanish" => v.extend([command(0, 4), command(1500, 5)]),
        // Keeps the thumbnail in hand: here it follows the real pointer.
        "carry-preview" => {
            v.extend(goes(middle(""), middle("app0"), 20));
            v.push((1200, COMMAND, 23, 0, 0));
        }
        "menu" => {
            v.extend(on_click(middle("app0"), WM_RBUTTONDOWN));
            v.push((1500, WM_CANCELMODE, 0, 0, 0));
        }
        _ => v.clear(),
    }
    v
}
