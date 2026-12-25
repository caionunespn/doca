//! `dock [segundos] [cena] [claro|escuro] [fundo]`. As cenas mandam mensagens só para a própria janela; sem
//! cena, a dock responde ao mouse de verdade. Fica logo acima da barra real;
//! com `fundo`, sobre uma faixa colorida própria que mostra o vidro e conta os cliques que passam por ele.
use doca_dock::Dock;
use doca_tipos::*;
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

const COMANDO: u32 = WM_APP + 1;

/// Uma figura qualquer: um quadro arredondado em degradê com um anel, sem depender de arquivo.
fn figura(cor: [f32; 3], n: usize) -> Arc<Imagem> {
    let l = 128usize;
    let mut bgra = Vec::with_capacity(l * l * 4);
    for y in 0..l {
        for x in 0..l {
            let (px, py) = (x as f32 + 0.5 - 64.0, y as f32 + 0.5 - 64.0);
            let (qx, qy) = (px.abs() - 58.0 + 27.0, py.abs() - 58.0 + 27.0);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 27.0;
            let a = (0.5 - d).clamp(0.0, 1.0);
            let claro = 0.25 - (y as f32 / l as f32) * 0.35;
            let r = px.hypot(py);
            let marca = match n % 3 {
                0 => (6.0 - (r - 26.0).abs()).clamp(0.0, 1.0),
                1 => (24.0 - px.abs().max(py.abs())).clamp(0.0, 1.0) * (1.0 - (12.0 - px.abs().max(py.abs())).clamp(0.0, 1.0)),
                _ => (30.0 - px.abs() - py.abs()).clamp(0.0, 1.0),
            };
            let c = |v: f32| (((v + claro).clamp(0.0, 1.0) * (1.0 - marca) + marca) * a * 255.0) as u8;
            bgra.extend([c(cor[2]), c(cor[1]), c(cor[0]), (a * 255.0) as u8]);
        }
    }
    Arc::new(Imagem { largura: l as u32, altura: l as u32, bgra })
}

fn itens() -> Vec<ItemDock> {
    let cores = [[0.15, 0.5, 0.95], [0.98, 0.7, 0.2], [0.2, 0.75, 0.45], [0.6, 0.35, 0.9], [0.95, 0.35, 0.35], [0.2, 0.7, 0.8], [0.9, 0.4, 0.7]];
    ["Navegador", "Arquivos", "Mensagens", "Música", "Calendário", "Terminal", "Bloco de notas", "Fotos"]
        .iter()
        .enumerate()
        .map(|(i, n)| ItemDock {
            app: App { id: format!("app{i}"), nome: n.to_string(), exe: None },
            fixado: i < 6,
            janelas: if matches!(i, 0 | 2 | 6 | 7) { vec![100 + i as isize, 200 + i as isize] } else { vec![] },
            ativo: i == 2,
            icone: cores.get(i).filter(|_| i != 4).map(|c| figura(*c, i)),
        })
        .collect()
}

/// Uma janela só deste exemplo, logo abaixo da dock.
fn faixa(area: RECT) -> Result<HWND> {
    unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(w, &mut ps);
                for i in 0..ps.rcPaint.right / 40 + 1 {
                    let cor = [0x3c6ff0u32, 0xf0f0f0, 0x2ea36a, 0x202020, 0xe08a30, 0xb04bd0][i as usize % 6];
                    let b = CreateSolidBrush(COLORREF(cor));
                    FillRect(dc, &RECT { left: i * 40, top: 0, right: i * 40 + 40, bottom: 400 }, b);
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
        let classe = windows::core::w!("DocaFaixa");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: classe, ..Default::default() });
        let w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, classe, None, WS_POPUP, area.left, area.bottom - 200, area.right - area.left, 200, None, None, None, None)?;
        let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
        Ok(w)
    }
}

fn main() -> Result<()> {
    let arg = |n| std::env::args().nth(n);
    let segundos: f32 = arg(1).and_then(|s| s.parse().ok()).unwrap_or(8.0);
    let cena = arg(2).unwrap_or_default();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Tem de viver tanto quanto a thread.
        let _fila = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        let inicio = std::time::Instant::now();
        let dock = Dock::nova(&gfx, Rc::new(|a| println!("{a:?}")))?;
        println!("nova em {:?}", inicio.elapsed());
        if let Some(t) = arg(3) {
            dock.forcar_tema(t == "escuro");
        }
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).ok()?;
        let faixa = arg(4).map(|_| faixa(m.rcWork)).transpose()?;
        // Reposicionar põe a dock de volta por cima da faixa.
        dock.folga(0);
        dock.folga(m.rcMonitor.bottom - m.rcWork.bottom);
        let mut lista = itens();
        dock.status(&Status { hora: "14:32".into(), data: "sex., 25 de dez.".into(), rede: Rede::Wifi(3), bateria: Some(Bateria { carga: 0.72, carregando: false }), volume: Some(Volume { nivel: 0.5, mudo: false }), uso: Default::default() });
        dock.itens(&lista);
        dock.titulos(&[(100, "Notícias & mapas".into()), (200, "Outra guia".into())]);
        if let Some(w) = faixa {
            let em = |x| WindowFromPoint(POINT { x, y: m.rcWork.bottom - 40 });
            println!("clique no vao passa: {}; na ilha fica: {}", em(m.rcWork.left + 200) == w, em((m.rcWork.left + m.rcWork.right) / 2) == HWND(dock.janela() as _));
        }
        println!("altura {} folga {}", dock.altura(), m.rcMonitor.bottom - m.rcWork.bottom);

        let (janela, thread) = (dock.janela(), GetCurrentThreadId());
        let meio = |id: &str| dock.meio(id).unwrap_or_default();
        let roteiro = roteiro(&cena, HWND(dock.janela() as _), meio);
        let simula = !roteiro.is_empty();
        std::thread::spawn(move || {
            for (ms, msg, wp, x, y) in roteiro {
                std::thread::sleep(Duration::from_millis(ms));
                let _ = if msg >= WM_APP {
                    PostThreadMessageW(thread, msg, WPARAM(wp), LPARAM(0))
                } else {
                    PostMessageW(Some(HWND(janela as _)), msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as isize) << 16))
                };
            }
        });
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs_f32(segundos));
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            // O ponteiro de verdade está longe, então o Windows avisa a saída logo depois de cada movimento simulado.
            if simula && msg.message == WM_MOUSELEAVE && msg.wParam.0 == 0 {
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == COMANDO {
                match msg.wParam.0 {
                    0 => dock.abrindo("app3"),
                    1 => {
                        lista[3].janelas.push(9);
                        dock.itens(&lista);
                    }
                    2 => {
                        lista.remove(7);
                        dock.itens(&lista);
                    }
                    3 => {
                        lista.extend(itens().into_iter().skip(7).chain((0..3).map(|i| ItemDock { app: App { id: format!("n{i}"), nome: ["Zebra", "Xadrez", "Editor"][i].into(), exe: None }, fixado: false, janelas: vec![1], ativo: false, icone: None })));
                        dock.itens(&lista);
                    }
                    4 => dock.mostrar(false),
                    5 => dock.mostrar(true),
                    6 => {
                        // A mesma lista muitas vezes: nada pode mudar na tela.
                        (0..200).for_each(|_| dock.itens(&lista));
                    }
                    7 => dock.itens(&(0..40).map(|i| ItemDock { app: App { id: format!("m{i}"), nome: format!("{}", (b'A' + i % 26) as char), exe: None }, fixado: i < 20, janelas: vec![1], ativo: false, icone: None }).collect::<Vec<_>>()),
                    8 => dock.status(&Status { hora: "14:33".into(), data: "sex., 25 de dez.".into(), rede: Rede::Nenhuma, bateria: Some(Bateria { carga: 0.15, carregando: false }), volume: Some(Volume { nivel: 0.3, mudo: true }), uso: Default::default() }),
                    9 => dock.status(&Status { hora: "14:34".into(), data: "sex., 25 de dez.".into(), rede: Rede::Cabo, bateria: Some(Bateria { carga: 0.6, carregando: true }), volume: Some(Volume { nivel: 0.9, mudo: false }), uso: Default::default() }),
                    _ => {}
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

type Passo = (u64, u32, usize, i32, i32);

fn roteiro(cena: &str, janela: HWND, meio: impl Fn(&str) -> (i32, i32)) -> Vec<Passo> {
    let vai = |de: (i32, i32), ate: (i32, i32), n: i32| (1..=n).map(move |i| (8, WM_MOUSEMOVE, 0, de.0 + (ate.0 - de.0) * i / n, de.1 + (ate.1 - de.1) * i / n)).collect::<Vec<Passo>>();
    let clique = |p: (i32, i32), baixo: u32| vec![(200, WM_MOUSEMOVE, 0, p.0, p.1), (150, baixo, 0, p.0, p.1), (120, baixo + 1, 0, p.0, p.1)];
    let comando = |ms, n| (ms, COMANDO, n, 0, 0);
    let mut v: Vec<Passo> = vec![(1000, WM_NULL, 0, 0, 0)];
    match cena {
        "ponteiro" => v.extend(vai(meio(""), meio("app3"), 60)),
        "ponta" => v.extend(vai(meio("app4"), meio("app7"), 40)),
        "pressiona" => {
            v.extend(vai(meio(""), meio("app3"), 30));
            let p = meio("app3");
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
        }
        "sai" => {
            v.extend(vai(meio(""), meio("app3"), 60));
            v.push((500, WM_MOUSELEAVE, 1, 0, 0));
        }
        "arrasta" => {
            let (a, b) = (meio("app1"), meio("app4"));
            v.extend(vai(meio(""), a, 20));
            v.push((100, WM_LBUTTONDOWN, 0, a.0, a.1));
            v.extend(vai(a, b, 60));
            v.push((2000, WM_LBUTTONUP, 0, b.0, b.1));
            v.push((800, WM_MOUSELEAVE, 1, 0, 0));
        }
        "cliques" => {
            for id in ["", "app0"] {
                v.extend(clique(meio(id), WM_LBUTTONDOWN));
            }
            v.extend(clique(meio("app2"), WM_MBUTTONDOWN));
            for id in ["#0", "#1", "#2", "#3"] {
                v.extend(clique(meio(id), WM_LBUTTONDOWN));
            }
            v.extend(clique(meio("#1"), WM_MBUTTONDOWN));
        }
        "status" => v.extend(vai(meio("#3"), meio("#1"), 30)),
        "avisos" => v.extend([comando(0, 8)]),
        "carga" => v.extend([comando(0, 9)]),
        "muda" => v.extend([comando(0, 0), comando(1500, 1), comando(700, 2), comando(120, 6), comando(1000, 3)]),
        "muitos" => {
            v.push(comando(0, 7));
            v.push((600, WM_NULL, 0, 0, 0));
            v.extend(vai((meio("app1").0, meio("").1 + 15), (meio("app3").0, meio("").1 + 15), 30));
        }
        "volume" => {
            let mut p = POINT { x: meio("#1").0, y: meio("#1").1 };
            v.push((0, WM_MOUSEMOVE, 0, p.x, p.y));
            // A roda fala em coordenadas da tela, não da janela.
            unsafe {
                let _ = ClientToScreen(janela, &mut p);
            }
            v.extend([120i16, 120, -120, 60].map(|d| (100, WM_MOUSEWHEEL, (d as u16 as usize) << 16, p.x, p.y)));
        }
        "some" => v.extend([comando(0, 4), comando(1500, 5)]),
        "menu" => {
            v.extend(clique(meio("app0"), WM_RBUTTONDOWN));
            v.push((1500, WM_CANCELMODE, 0, 0, 0));
        }
        _ => v.clear(),
    }
    v
}
