//! `painel [segundos] [cena] [claro|escuro]`, with fake data. Each scene sends messages only to its own
//! window and saves screenshots of the panel rectangle in `%TEMP%\doca-painel`. With no scene, or with `focused`, the panel takes
//! the keyboard and really responds.
use doca_panel::{Panel, Tab};
use doca_types::*;
use smooth_compose::Gfx;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Some picture: a rounded gradient square with a ring.
fn figure(color: [f32; 3], l: usize, corner: f32) -> Arc<Image> {
    let mut bgra = Vec::with_capacity(l * l * 4);
    let m = l as f32 / 2.0;
    for y in 0..l {
        for x in 0..l {
            let (px, py) = (x as f32 + 0.5 - m, y as f32 + 0.5 - m);
            let (qx, qy) = (px.abs() - m + corner, py.abs() - m + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            let a = (0.5 - d).clamp(0.0, 1.0);
            let light = 0.25 - (x + y) as f32 / l as f32 * 0.25;
            let ring_shape = (m * 0.12 - (px.hypot(py) - m * 0.45).abs()).clamp(0.0, 1.0);
            let c = |v: f32| (((v + light).clamp(0.0, 1.0) * (1.0 - ring_shape) + ring_shape) * a * 255.0) as u8;
            bgra.extend([c(color[2]), c(color[1]), c(color[0]), (a * 255.0) as u8]);
        }
    }
    Arc::new(Image { width: l as u32, height: l as u32, bgra })
}
const PALETTE_COLORS: [[f32; 3]; 6] = [[0.15, 0.5, 0.95], [0.98, 0.6, 0.2], [0.2, 0.75, 0.45], [0.6, 0.35, 0.9], [0.95, 0.35, 0.35], [0.2, 0.7, 0.8]];

fn controls(programs: usize, music: bool) -> ControlState {
    let names = ["Navegador", "Tocador de música", "Chamada de vídeo", "Jogo de corrida", "Mensagens", "Editor com um nome bem comprido que não cabe", "Sons do sistema", "Rádio"];
    ControlState {
        outputs: ["Alto-falantes (Realtek Audio)", "Fones sem fio", "Monitor HDMI"].iter().enumerate().map(|(i, n)| Output { id: format!("s{i}"), name: n.to_string(), active: i == 0 }).collect(),
        inputs: ["Microfone (Headset)", "Microfone da webcam"].iter().enumerate().map(|(i, n)| Output { id: format!("e{i}"), name: n.to_string(), active: i == 0 }).collect(),
        programs: (0..programs)
            .map(|i| ProgramSound {
                id: format!("p{i}"),
                name: names[i % 8].into(),
                icon: (i % 4 != 3).then(|| figure(PALETTE_COLORS[i % 6], 48, 11.0)),
                level: [1.0, 0.62, 0.35, 0.8][i % 4],
                muted: i == 2,
            })
            .collect(),
        volume: Some(Volume { level: 0.64, muted: false }),
        mic: Some(Volume { level: 0.78, muted: false }),
        brightness: Some(0.8),
        music: music.then(|| Music {
            title: "Uma canção com um título bem comprido".into(),
            artist: "Banda Inventada".into(),
            cover: Some(figure([0.75, 0.3, 0.55], 200, 0.0)),
            playing: true,
            position: 74.0,
            duration: 215.0,
            can_go_back: true,
            can_advance: true,
        }),
        wifi: Some(Wifi {
            enabled: true,
            connecting: false,
            network: Some("Casa 5G".into()),
            networks: Some(
                [("Casa 5G", true, 4, true), ("Escritório", true, 2, false), ("Café da esquina", false, 3, false)]
                    .map(|(n, saved, signal, is_connected)| WifiNetwork { name: n.into(), profile: saved.then(|| n.into()), signal, is_connected, holds_on: true })
                    .into(),
            ),
        }),
        bluetooth: Some(Bluetooth {
            enabled: true,
            devices: [("Fones sem fio", true, true), ("Caixa da sala", false, true), ("Mouse", true, false)]
                .map(|(n, connected, is_audio)| Device { id: n.into(), name: n.into(), connected, is_audio, battery: connected.then_some(80) })
                .into(),
        }),
    }
}
fn tray(n: usize) -> Vec<TrayIcon> {
    (0..n)
        .map(|i| TrayIcon {
            id: format!("b{i}"),
            hint: ["Nuvem\nTudo em dia", "Antivírus", "Teclado", "Mensagens: 3 novas"][i % 4].into(),
            icon: (i != 4).then(|| figure(PALETTE_COLORS[(i + 2) % 6], 32, [16.0, 7.0][i % 2])),
        })
        .collect()
}
fn notices(n: usize) -> Vec<Notice> {
    let long = "Um texto comprido para ver como ele quebra em linhas: a reunião mudou de sala, o café é no segundo andar e quem puder leve o caderno, porque o projetor está em manutenção até a semana que vem.";
    let v = [
        ("Correio", "Ana Exemplo", "O relatório ficou pronto. Pode olhar quando der?", "14:32"),
        ("Correio", "Equipe", long, "13:05"),
        ("Agenda", "Dentista em 30 minutos", "", "11:00"),
        ("Mensagens", "Grupo da família", "Quem leva a sobremesa?", "10:41"),
        ("Correio", "Loja Fictícia", "Seu pedido saiu para entrega.", "24 de dez."),
    ];
    (0..n).map(|i| (i, v[i % 5])).map(|(i, (app, title, text, hour))| Notice { id: i as u32, app: app.into(), name: app.into(), title: title.into(), text: text.into(), hour: hour.into() }).collect()
}

/// The screen rectangle into a PNG.
fn print(r: RECT, name: &str) -> Result<()> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, w, h);
        let was = SelectObject(dc, b.into());
        let did_copy = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY);
        SelectObject(dc, was);
        let mut i = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        did_copy?;
        // PNG doesn't take 32 bits without alpha.
        let px: Vec<u8> = px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let folder = std::env::temp_dir().join("doca-painel");
        let _ = std::fs::create_dir_all(&folder);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(folder.join(format!("{name}.png")).as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut q = None;
        e.CreateNewFrame(&mut q, std::ptr::null_mut())?;
        let Some(q) = q else { return Ok(()) };
        q.Initialize(None)?;
        q.SetSize(w as u32, h as u32)?;
        q.SetPixelFormat(&mut GUID_WICPixelFormat24bppBGR.clone())?;
        q.WritePixels(h as u32, w as u32 * 3, &px)?;
        q.Commit()?;
        e.Commit()
    }
}

enum Step {
    Delay(u64),
    /// Message with the point in the middle of a piece, shifted horizontally.
    AtPlace(u32, usize, &'static str, i32),
    /// Points and scrolls at a fixed spot on screen, in the middle of the notification list.
    Wheel(i16),
    Key(VIRTUAL_KEY),
    Print(&'static str),
    Does(fn(&Panel, (i32, i32))),
}
use Step::*;

fn on_click(chunk: &'static str) -> [Step; 4] {
    [AtPlace(WM_MOUSEMOVE, 0, chunk, 0), AtPlace(WM_LBUTTONDOWN, 0, chunk, 0), Delay(60), AtPlace(WM_LBUTTONUP, 0, chunk, 0)]
}
fn opens(p: &Panel, tab: Tab, c: (i32, i32)) {
    let t = Instant::now();
    p.open(tab, (c.0, c.1, false));
    println!("abriu em {:?}", t.elapsed());
}

fn steps_script(scene: &str) -> Vec<Step> {
    let controls_open = || Does(|p, c| opens(p, Tab::ControlState, c));
    let notices_open = || Does(|p, c| opens(p, Tab::Notices, c));
    let mut v = vec![Delay(200)];
    match scene {
        "controles" => {
            v.extend([controls_open(), Delay(900), Print("controles"), Does(|p, _| p.controls(&controls(3, false))), Delay(700), Print("sem-musica")]);
            v.extend(on_click("CurrentOutput"));
            v.extend([Delay(700), Print("saidas")]);
            v.extend(on_click("Output(\"s1\")"));
            v.push(Delay(300));
        }
        // Coming down from a bar at the top, already on Wi-Fi.
        "alto" => v.extend([
            Does(|p, c| {
                p.open(Tab::ControlState, (c.0, 90, true));
                println!("opened the list: {}, again: {}", p.show_wifi(), p.show_wifi());
            }),
            Delay(900),
            Does(|p, _| println!("{:?}", p.window().1)),
            Print("alto"),
        ]),
        "sem-fio" => {
            v.extend([controls_open(), Delay(900)]);
            v.extend(on_click("Open(Wifi)"));
            v.extend([Delay(700), Print("wifi")]);
            v.extend(on_click("Network(\"Escritório\")"));
            v.extend(on_click("Open(Bluetooth)"));
            v.extend([Delay(700), Print("bluetooth")]);
            v.extend(on_click("Device(\"BoxRect da sala\")"));
            v.extend(on_click("TurnOn(Bluetooth)"));
            v.extend([Delay(700), Print("desligado")]);
        }
        "programas" => v.extend([
            Does(|p, _| p.controls(&controls(8, true))),
            Does(|p, _| p.tray(&tray(14))),
            controls_open(),
            Delay(900),
            AtPlace(WM_MOUSEMOVE, 0, "Icone(\"b3\")", 0),
            Delay(400),
            Print("programas"),
            AtPlace(WM_MOUSEWHEEL, (-240i16 as u16 as usize) << 16, "Programa(\"p1\")", -115),
            Delay(700),
            Print("programas-rolado"),
        ]),
        "avisos" => {
            v.extend([notices_open(), Delay(900), Print("avisos")]);
            v.extend(on_click("Remove(1)"));
            v.extend(on_click("MonthAfter"));
            v.extend([AtPlace(WM_MOUSEWHEEL, (-360i16 as u16 as usize) << 16, "Grupo(\"Correio\")", 0), Delay(600), Print("avisos-rolado")]);
            v.extend(on_click("Month"));
            v.extend(on_click("Clear"));
            v.extend([Does(|p, _| p.notices(Some(&[]))), Delay(700), Print("avisos-vazio"), Does(|p, _| p.notices(None)), Delay(700), Print("avisos-negado")]);
            v.extend(on_click("Permit"));
            v.push(Delay(500));
        }
        // Two separate wheel notches, six in a row, and a touchpad swipe with inertia; the pointer doesn't move.
        "rola" => {
            v.extend([notices_open(), Delay(1000), Wheel(0), Delay(300)]);
            let wheel = Wheel;
            v.extend([wheel(-120), Delay(500), wheel(-120), Delay(500)]);
            (0..6).for_each(|_| v.extend([wheel(-120), Delay(60)]));
            v.push(Delay(600));
            (0..60).for_each(|i| v.extend([wheel(((40.0 * 0.94f32.powi(i)) as i16).max(1)), Delay(5)]));
            v.push(Delay(700));
        }
        "troca" => {
            v.extend([controls_open(), Delay(700)]);
            v.extend(on_click("Tab(Notices)"));
            v.extend([Delay(700), Print("troca")]);
            v.extend(on_click("Tab(ControlState)"));
            v.extend([Delay(600), Does(|p, _| p.rebuild()), Delay(700), Print("refeito")]);
        }
        "arraste" => {
            v.extend([controls_open(), Delay(700), AtPlace(WM_LBUTTONDOWN, 0, "Ctl(Volume)", 0)]);
            for i in 0..100 {
                v.extend([AtPlace(WM_MOUSEMOVE, 1, "Ctl(Volume)", i - 40), Delay(10)]);
                if i % 20 == 10 {
                    // The old state, with something else changed so it differs from the previous one.
                    v.push(Does(|p, _| {
                        let mut c = controls(3, true);
                        c.brightness = Some(0.1 + (Instant::now().elapsed().subsec_nanos() % 7) as f32 / 10.0);
                        p.controls(&c)
                    }));
                }
            }
            v.extend([Print("arraste"), AtPlace(WM_LBUTTONUP, 0, "Ctl(Volume)", 59), Delay(1100)]);
            v.extend([AtPlace(WM_LBUTTONDOWN, 0, "Ctl(Tempo)", 0), AtPlace(WM_MOUSEMOVE, 1, "Ctl(Tempo)", 40), Delay(50), AtPlace(WM_LBUTTONUP, 0, "Ctl(Tempo)", 40), Delay(300)]);
            v.extend([AtPlace(WM_MOUSEWHEEL, 120 << 16, "Ctl(Brilho)", 0), Delay(300)]);
        }
        "teclado" => {
            v.extend([controls_open(), Delay(500), Key(VK_TAB), Key(VK_TAB), Key(VK_DOWN), Key(VK_DOWN), Delay(300), Key(VK_DOWN), Delay(400), Print("teclado")]);
            v.extend([Key(VK_RIGHT), Key(VK_SPACE), Delay(300), Key(VK_ESCAPE), Delay(500)]);
        }
        "bandeja" => {
            v.extend([controls_open(), Delay(600)]);
            v.extend(on_click("Icon(\"b1\")"));
            v.extend([AtPlace(WM_LBUTTONDBLCLK, 0, "Icone(\"b1\")", 0), AtPlace(WM_LBUTTONUP, 0, "Icone(\"b1\")", 0), Delay(100)]);
            v.extend([AtPlace(WM_RBUTTONDOWN, 0, "Icone(\"b2\")", 0), AtPlace(WM_RBUTTONUP, 0, "Icone(\"b2\")", 0), Delay(300)]);
            v.extend(on_click("Shortcut(1)"));
            v.push(Delay(500));
        }
        "iguais" => v.extend([
            controls_open(),
            Delay(700),
            Does(|p, _| {
                p.controls(&ControlState { music: None, ..controls(3, true) });
                let before = p.paintings();
                for _ in 0..200 {
                    p.controls(&ControlState { music: None, ..controls(3, true) });
                    p.tray(&tray(6));
                    p.notices(Some(&notices(9)));
                }
                println!("paints in 600 identical calls: {}", p.paintings() - before);
                p.controls(&ControlState { music: None, brightness: Some(0.3), ..controls(3, true) });
                println!("paints when changing only the brightness: {}", p.paintings() - before);
            }),
            Delay(300),
            Does(|p, _| {
                p.close();
                p.close();
            }),
            Delay(500),
            Does(|p, _| println!("open after closing: {:?}", p.is_open())),
        ]),
        // A "program" that takes focus inside the action itself, like an icon's menu; then Esc.
        "foco" => v.extend([
            controls_open(),
            Delay(500),
            Does(|p, _| println!("really in front: {}", unsafe { GetForegroundWindow() }.0 as isize == p.window().0)),
            AtPlace(WM_RBUTTONDOWN, 0, "Icone(\"b1\")", 0),
            AtPlace(WM_RBUTTONUP, 0, "Icone(\"b1\")", 0),
            Delay(400),
            Does(|p, _| println!("open after losing focus: {:?}", p.is_open())),
            controls_open(),
            Delay(400),
            Key(VK_ESCAPE),
            Delay(400),
        ]),
        _ => v.push(controls_open()),
    }
    v
}

fn main() -> Result<()> {
    let arg = |n| std::env::args().nth(n);
    let seconds: f32 = arg(1).and_then(|s| s.parse().ok()).unwrap_or(6.0);
    let scene = arg(2).unwrap_or_default();
    let is_dark = arg(3).map(|t| t == "escuro");
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Must live as long as the thread.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_i18n::for_example());
        let start = Instant::now();
        let panel = Panel::fresh(
            &gfx,
            Rc::new({
                let takes = scene == "foco";
                move |a| {
                    println!("{:>5} {a:?}", start.elapsed().as_millis());
                    if takes && matches!(a, PanelAction::Tray(..)) {
                        if let Ok(w) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("Teste da Doca"), WS_POPUP | WS_VISIBLE, 0, 0, 1, 1, None, None, None, None) {
                            println!("another window in front: {}", SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w);
                        }
                    }
                }
            }),
        )?;
        println!("new one in {:?}", start.elapsed());
        let simulates = !matches!(scene.as_str(), "" | "foco");
        panel.force(is_dark, simulates);
        panel.controls(&controls(3, true));
        panel.tray(&tray(6));
        panel.notices(Some(&notices(9)));
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).ok()?;
        // Where the right island would be, with the real bar in its place.
        let corner = (m.rcWork.right - 14, m.rcWork.bottom - 10);

        let mut steps: VecDeque<Step> = steps_script(&scene).into();
        let mut free = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut msg = MSG::default();
        while start.elapsed().as_secs_f32() < seconds && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            // The real pointer is far away, so Windows reports the leave right after each simulated move.
            if !(simulates && msg.message == WM_MOUSELEAVE) {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while Instant::now() >= free {
                let Some(p) = steps.pop_front() else { break };
                let (w, r) = panel.window();
                let w = Some(HWND(w as _));
                match p {
                    Delay(ms) => free = Instant::now() + Duration::from_millis(ms),
                    AtPlace(msg, wp, chunk, dx) => {
                        let Some((x, y)) = panel.middle(chunk) else {
                            println!("sem {chunk}");
                            continue;
                        };
                        // The wheel speaks in screen coordinates, not window ones.
                        let (x, y) = if msg == WM_MOUSEWHEEL { (x + dx + r.left, y + r.top) } else { (x + dx, y) };
                        PostMessageW(w, msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as u16 as isize) << 16))?;
                        free = Instant::now() + Duration::from_millis(5);
                    }
                    Wheel(d) => {
                        let Some((x, y)) = panel.middle("Limpar") else { continue };
                        let point = |x: i32, y: i32| LPARAM((x as u16 as isize) | (y as u16 as isize) << 16);
                        let (x, y) = (x - 60, y + 160);
                        if d == 0 {
                            PostMessageW(w, WM_MOUSEMOVE, WPARAM(0), point(x, y))?;
                        } else {
                            PostMessageW(w, WM_MOUSEWHEEL, WPARAM((d as u16 as usize) << 16), point(x + r.left, y + r.top))?;
                        }
                    }
                    Key(k) => {
                        PostMessageW(w, WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(0))?;
                        free = Instant::now() + Duration::from_millis(30);
                    }
                    Print(name) => print(r, &format!("{name}{}", if is_dark == Some(false) { "-claro" } else { "" }))?,
                    Does(f) => f(&panel, corner),
                }
            }
            if steps.is_empty() && !scene.is_empty() && Instant::now() >= free {
                break;
            }
        }
        println!("done, paints {}", panel.paintings());
    }
    Ok(())
}
