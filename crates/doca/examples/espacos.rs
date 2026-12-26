//! `espacos` guarda, espalha, fecha e remonta três janelas só dele e diz o que deu certo. `espacos dock [segundos]`
//! mostra uma dock com um espaço dessas janelas, que responde ao mouse; nada é gravado.
#![allow(dead_code, clippy::zombie_processes)]
#[path = "../src/espacos.rs"]
mod espacos;
#[path = "../src/estado.rs"]
mod estado;

use doca_tipos::*;
use estado::Estado;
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
        Some("filho") => filho(arg(2).and_then(|s| s.parse().ok()).unwrap_or(30)),
        Some("dock") => dock(arg(2).and_then(|s| s.parse().ok()).unwrap_or(20)),
        _ => {
            confere();
            Ok(())
        }
    }
}

fn eu() -> App {
    let exe = std::env::current_exe().unwrap();
    App { id: exe.to_string_lossy().into_owned(), nome: "Exemplo".into(), exe: Some(exe) }
}

/// Outro processo deste mesmo programa, com uma janela que se fecha sozinha.
fn abrir(app: &App) -> std::result::Result<(), String> {
    Command::new(&app.id).args(["filho", "30"]).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn itens() -> Vec<ItemDock> {
    agrupar(&[eu()], &[], &doca_janelas::listar()).into_iter().take(1).collect()
}
fn minhas() -> Vec<Janela> {
    itens().remove(0).janelas
}
fn espera(quantas: usize) -> bool {
    let t = Instant::now();
    while minhas().len() != quantas && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    minhas().len() == quantas
}

fn arranjo() -> [LugarDaJanela; 3] {
    let monitor = minhas().first().and_then(|j| doca_janelas::lugar(*j)).map(|l| l.monitor).unwrap_or_default();
    let l = |x, y, largura, altura, modo| LugarDaJanela { monitor: monitor.clone(), x, y, largura, altura, modo };
    [l(0.1, 0.1, 0.3, 0.35, ModoDaJanela::Normal), l(0.45, 0.2, 0.4, 0.3, ModoDaJanela::Maximizada), l(0.2, 0.5, 0.25, 0.3, ModoDaJanela::Minimizada)]
}

fn iguais(a: &[JanelaSalva], b: &[JanelaSalva]) -> bool {
    let perto = |a: &LugarDaJanela, b: &LugarDaJanela| {
        a.modo == b.modo && a.monitor == b.monitor && [(a.x, b.x), (a.y, b.y), (a.largura, b.largura), (a.altura, b.altura)].iter().all(|(a, b)| (a - b).abs() < 0.002)
    };
    a.len() == b.len() && a.iter().all(|a| b.iter().any(|b| perto(&a.lugar, &b.lugar)))
}

fn confere() {
    let diz = |nome: &str, ok: bool| println!("{} {nome}", if ok { "ok   " } else { "FALHA" });
    let das_outras = || doca_janelas::listar().into_iter().filter(|j| !minhas().contains(&j.id)).map(|j| (j.id, doca_janelas::lugar(j.id))).collect::<Vec<_>>();
    let antes = das_outras();
    (0..3).for_each(|_| abrir(&eu()).unwrap());
    diz("três janelas de teste", espera(3));
    for (j, l) in minhas().into_iter().zip(arranjo()) {
        diz(&format!("pôr como {:?}", l.modo), doca_janelas::repor(j, &l));
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut e = Espaco { id: 1, nome: "Teste".into(), janelas: espacos::abertas(&itens()) };
    e.janelas.iter().for_each(|j| println!("      {:?}", j.lugar));
    diz("o que se guarda é o que se pediu", iguais(&e.janelas, &arranjo().map(|lugar| JanelaSalva { app: eu(), lugar })));

    let agora = || espacos::abertas(&itens());
    let remonta = |e: &Espaco, nome: &str| {
        let t = Instant::now();
        let faltaram = espacos::remontar(e, &[], &[], abrir);
        std::thread::sleep(Duration::from_millis(400));
        let certo = iguais(&e.janelas, &agora());
        diz(&format!("{nome} em {:?}; faltaram {faltaram:?}", t.elapsed()), certo);
        if !certo {
            agora().iter().for_each(|j| println!("      {:?}", j.lugar));
        }
        faltaram
    };
    let ids = minhas();
    remonta(&e, "remontar o que já está no lugar");
    for (i, j) in minhas().into_iter().enumerate() {
        doca_janelas::repor(j, &LugarDaJanela { x: 0.5, y: 0.1 * i as f32, largura: 0.2, altura: 0.2, modo: ModoDaJanela::Normal, ..arranjo()[0].clone() });
    }
    remonta(&e, "remontar depois de espalhar");
    diz("sem abrir outra", minhas() == ids);
    ids.iter().for_each(|j| doca_janelas::fechar(*j));
    diz("fechadas", espera(0));
    remonta(&e, "remontar abrindo os programas");
    diz("três, e não mais", minhas().len() == 3);
    let sumido = JanelaSalva { app: App { id: r"C:\nao-existe\sumido.exe".into(), nome: "Sumido".into(), exe: None }, lugar: arranjo()[0].clone() };
    e.janelas.push(sumido);
    diz("diz qual faltou", espacos::remontar(&e, &[], &[], abrir) == ["Sumido"]);
    minhas().into_iter().for_each(doca_janelas::fechar);
    espera(0);
    let depois = das_outras();
    diz("as outras janelas não mudaram", antes.iter().all(|a| depois.iter().any(|d| a == d)));
}

fn filho(segundos: u64) -> Result<()> {
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcW(h, m, w, l)
    }
    unsafe {
        let classe = w!("DocaEspacoTeste");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: classe, hbrBackground: GetSysColorBrush(COLOR_WINDOW), ..Default::default() });
        let titulo = HSTRING::from(format!("Exemplo dos espaços {}", std::process::id()));
        CreateWindowExW(WINDOW_EX_STYLE(0), classe, &titulo, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 200, 500, 300, None, None, None, None)?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(segundos));
            std::process::exit(0);
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

fn dock(segundos: u64) -> Result<()> {
    unsafe {
        // Tem de viver tanto quanto a thread.
        let _fila = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = smooth_compose::Gfx::new()?;
        let pedidos = Rc::new(RefCell::new(VecDeque::new()));
        let p = pedidos.clone();
        let dock = doca_dock::Dock::nova(&gfx, Rc::new(move |a| p.borrow_mut().push_back(a)))?;
        dock.opcoes(&Opcoes { linha: 1, relogio_linha: 1, ..Default::default() });
        let mut estado = Estado::default();
        // Só para os desenhos: o clique abre as janelas do exemplo.
        let nomes = ["Microsoft.Windows.Explorer", r"C:\Windows\System32\notepad.exe", r"C:\Windows\System32\cmd.exe"];
        let [a, _, _] = arranjo();
        let lugares = [(0.0, 0.0, 0.6, 1.0), (0.6, 0.0, 0.4, 0.5), (0.6, 0.5, 0.4, 0.5)];
        let janelas = lugares.map(|(x, y, largura, altura)| JanelaSalva { app: eu(), lugar: LugarDaJanela { x, y, largura, altura, ..a.clone() } });
        estado.salvar_espaco(janelas.to_vec()).unwrap();
        let mostra = |estado: &mut Estado| {
            let mut so_desenho = estado.espacos.clone();
            for (j, n) in so_desenho.iter_mut().flat_map(|e| e.janelas.iter_mut().zip(nomes.iter().cycle())) {
                j.app.id = n.to_string();
            }
            let de_verdade = std::mem::replace(&mut estado.espacos, so_desenho);
            for n in nomes {
                estado.icones.entry(n.into()).or_insert_with(|| doca_apps::icone(&App { id: n.into(), nome: n.into(), exe: None }, 128).map(Arc::new));
            }
            dock.espacos(estado.espacos.iter().map(Espaco::app).collect());
            dock.itens(estado.dock());
            estado.espacos = de_verdade;
        };
        mostra(&mut estado);
        dock.refazer();
        let mut canto = POINT { x: dock.meio("espaco:1").unwrap_or_default().0, y: dock.meio("espaco:1").unwrap_or_default().1 };
        _ = ClientToScreen(HWND(dock.janela() as _), &mut canto);
        println!("ícone em {},{}", canto.x, canto.y);
        // `espacos dock 10 nome`: já com a caixinha aberta.
        if std::env::args().nth(3).is_some() {
            dock.mostrar_nome(estado.espacos[0].app(), (canto.x, canto.y - 60));
        }
        let fim = Instant::now() + Duration::from_secs(segundos);
        SetTimer(None, 0, 100, None);
        let proximo = || pedidos.borrow_mut().pop_front();
        let mut m = MSG::default();
        while Instant::now() < fim && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while let Some(a) = proximo() {
                // O nome que a pessoa digitou não vai para a saída.
                if !matches!(a, AcaoDock::Espaco(PedidoEspaco::Renomear(..))) {
                    println!("{a:?}");
                }
                let abertas = || espacos::abertas(&itens());
                let r = match a {
                    AcaoDock::Clicou(id) => {
                        if let Some(e) = estado.espaco(&id).cloned() {
                            std::thread::spawn(move || println!("faltaram {:?}", espacos::remontar(&e, &[], &[], abrir)));
                        }
                        Ok(())
                    }
                    AcaoDock::Espaco(PedidoEspaco::Salvar) => estado.salvar_espaco(abertas()),
                    AcaoDock::Espaco(PedidoEspaco::Atualizar(id)) => estado.atualizar_espaco(&id, abertas()),
                    AcaoDock::Espaco(PedidoEspaco::Renomear(id, nome)) => {
                        estado.renomear_espaco(&id, &nome);
                        Ok(())
                    }
                    AcaoDock::Espaco(PedidoEspaco::Apagar(id)) => {
                        estado.apagar_espaco(&id);
                        Ok(())
                    }
                    AcaoDock::Desafixar(id) => {
                        estado.desafixar(&id);
                        Ok(())
                    }
                    AcaoDock::Fixar(id) => {
                        estado.fixar(&id);
                        Ok(())
                    }
                    AcaoDock::Sair => return Ok(()),
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    println!("{e}");
                }
                mostra(&mut estado);
            }
        }
    }
    Ok(())
}
