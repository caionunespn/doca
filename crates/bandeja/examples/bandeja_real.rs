//! Confere a bandeja com o Explorer de verdade, usando só ícones e processos criados aqui. Mostra quantos
//! ícones há, nunca de quem são. Encerra sozinho em poucos segundos.
use doca_bandeja::Bandeja;
use doca_tipos::{Botao, IconeBandeja};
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

const RETORNO: u32 = WM_APP + 9;
const FEITO: u32 = WM_APP + 10;

fn main() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(14));
        eprintln!("passou do tempo");
        std::process::exit(2);
    });
    match std::env::args().nth(1).as_deref() {
        Some("icone") => icone(),
        Some("hospedeiro") => {
            let b = Bandeja::nova(|_| {}, |_| {});
            println!("{}", if b.is_ok() { "pronto" } else { "falhou" });
            // Fica até ser morto.
            std::thread::sleep(Duration::from_secs(12));
        }
        // SHAppBarMessage troca dados de um jeito dentro do processo da barra e de outro fora dele.
        Some("barras") => println!("{:?}", barras_do_sistema()),
        _ => pai(),
    }
}

// ---- o programa que tem o ícone

unsafe extern "system" fn proc(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == RETORNO {
        println!("clique {:x} {:x}", w.0, l.0 as u32);
    }
    unsafe { DefWindowProcW(j, msg, w, l) }
}

fn nid(j: HWND, icone: PCWSTR) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: j, uID: 77, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: RETORNO, ..Default::default() };
    n.hIcon = unsafe { LoadIconW(None, icone) }.unwrap_or_default();
    for (a, b) in n.szTip.iter_mut().zip("Doca teste".encode_utf16()) {
        *a = b;
    }
    n
}

fn icone() {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("DocaTesteIcone"), ..Default::default() });
        let Ok(j) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("DocaTesteIcone"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return };
        let volta = j.0 as isize;
        // Uma ordem por linha, atendida na thread da janela.
        std::thread::spawn(move || {
            for l in std::io::stdin().lock().lines().map_while(Result::ok) {
                _ = PostMessageW(Some(HWND(volta as _)), FEITO, WPARAM(l.bytes().next().unwrap_or(0) as usize), LPARAM(0));
            }
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message != FEITO {
                DispatchMessageW(&m);
                continue;
            }
            let inicio = Instant::now();
            let certo = match m.wParam.0 as u8 {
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
            println!("feito {certo} {} ms", inicio.elapsed().as_millis());
        }
    }
}

// ---- o teste

struct Filho(Child, Receiver<String>);
impl Filho {
    fn novo(papel: &str) -> Filho {
        let exe = std::env::current_exe().expect("exe");
        let mut c = Command::new(exe).arg(papel).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("filho");
        let saida = BufReader::new(c.stdout.take().expect("saída"));
        let (envia, recebe) = channel();
        std::thread::spawn(move || saida.lines().map_while(Result::ok).for_each(|l| _ = envia.send(l)));
        Filho(c, recebe)
    }
    fn linha(&self) -> String {
        self.1.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| "nada".into())
    }
    fn mandar(&mut self, o: &str) -> String {
        _ = writeln!(self.0.stdin.as_mut().expect("entrada"), "{o}");
        let mut tudo = self.linha();
        while !tudo.contains("feito") && !tudo.contains("nada") {
            tudo = format!("{tudo} | {}", self.linha());
        }
        tudo
    }
}
impl Drop for Filho {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn primeira() -> HWND {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default()
}

fn barras_do_sistema() -> (usize, usize, RECT, u32, HWND, usize, [i32; 4]) {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    unsafe {
        let estado = SHAppBarMessage(ABM_GETSTATE, &mut d);
        let achou = SHAppBarMessage(ABM_GETTASKBARPOS, &mut d);
        let mut e = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: 3, ..Default::default() };
        let auto = SHAppBarMessage(ABM_GETAUTOHIDEBAR, &mut e);
        // Registrada e tirada sem ABM_SETPOS: não mexe na área de trabalho. O Explorer sobe o fundo pedido.
        let inst = GetModuleHandleW(None).map(Into::into).ok();
        let j = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None).unwrap_or_default();
        let mut q = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: j, uEdge: 3, rc: RECT { left: 0, top: 1000, right: 1920, bottom: 1080 }, ..Default::default() };
        SHAppBarMessage(ABM_NEW, &mut q);
        SHAppBarMessage(ABM_QUERYPOS, &mut q);
        SHAppBarMessage(ABM_REMOVE, &mut q);
        _ = DestroyWindow(j);
        (estado, achou, d.rc, d.uEdge, d.hWnd, auto, [q.rc.left, q.rc.top, q.rc.right, q.rc.bottom])
    }
}

fn conferir(nome: &str, certo: bool, detalhe: impl std::fmt::Debug) {
    println!("{} {nome}: {detalhe:?}", if certo { "ok    " } else { "FALHOU" });
}

fn pai() {
    let real = primeira();
    let antes = barras_do_sistema();
    let fora = Filho::novo("barras").linha();
    let lista = Arc::new(Mutex::new((0, Vec::<IconeBandeja>::new())));
    let l = lista.clone();
    let b = match Bandeja::nova(
        move |v| {
            let mut l = l.lock().unwrap_or_else(|e| e.into_inner());
            *l = (l.0 + 1, v);
        },
        |_| {},
    ) {
        Ok(b) => b,
        Err(e) => return println!("FALHOU {e}"),
    };
    let ver = || lista.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let meu = || ver().1.into_iter().find(|i| i.dica == "Doca teste");
    let esperar = |f: &dyn Fn() -> bool| (0..100).any(|_| f() || (std::thread::sleep(Duration::from_millis(20)), false).1);

    conferir("nossa janela à frente", primeira() != real, ());
    let durante = barras_do_sistema();
    conferir("SHAppBarMessage igual", antes == durante, if antes == durante { format!("{antes:?}") } else { format!("{antes:?} != {durante:?}") });

    let r = Filho::novo("barras").linha();
    conferir("SHAppBarMessage de outro processo igual", r == fora, format!("{fora} / {r}"));

    let mut icone = Filho::novo("icone");
    let r = icone.mandar("adicionar");
    conferir("NIM_ADD", r.contains("true"), r);
    conferir("na nossa lista", esperar(&|| meu().is_some()), meu().and_then(|i| i.icone).map(|i| (i.largura, i.altura, i.bgra.chunks(4).filter(|p| p[3] > 0).count())));
    let r = icone.mandar("rect");
    conferir("Shell_NotifyIconGetRect através de nós", r.contains("feito true"), &r);
    if let Some(i) = meu() {
        b.clicar(&i.id, Botao::Esquerdo, 300, 400);
        let c = [icone.linha(), icone.linha()];
        conferir("clique na versão 0", c == ["clique 4d 201", "clique 4d 202"], c);
        let r = icone.mandar("versão");
        conferir("NIM_SETVERSION", r.contains("true"), r);
        b.clicar(&i.id, Botao::Direito, 300, 400);
        let c = [icone.linha(), icone.linha(), icone.linha()];
        conferir("direito na versão 4", c == ["clique 190012c 4d0204", "clique 190012c 4d0205", "clique 190012c 4d007b"], c);
        b.clicar(&i.id, Botao::Duplo, 300, 400);
        let c = [icone.linha(), icone.linha(), icone.linha()];
        conferir("duplo na versão 4", c == ["clique 190012c 4d0203", "clique 190012c 4d0202", "clique 190012c 4d0400"], c);
        let r = icone.mandar("mudar");
        conferir("NIM_MODIFY", r.contains("true"), r);
        conferir("mudança de ícone", esperar(&|| meu().is_some_and(|n| n.icone.is_some() && n.icone != i.icone)), ());
    }
    std::thread::sleep(Duration::from_millis(500));
    let (avisos, todos) = ver();
    println!(
        "       {} ícones na lista, {} sem imagem, {} sem dica, {avisos} avisos",
        todos.len(),
        todos.iter().filter(|i| i.icone.is_none()).count(),
        todos.iter().filter(|i| i.dica.is_empty()).count()
    );

    let fecha = Instant::now();
    drop(b);
    conferir("solta: a do Explorer volta a ser a achada", primeira() == real, fecha.elapsed());
    let r = icone.mandar("rect");
    conferir("direto no Explorer, o ícone está lá", r.contains("feito true"), r);

    let mut hospedeiro = Filho::novo("hospedeiro");
    let r = hospedeiro.linha();
    conferir("outro processo com a bandeja", r == "pronto" && primeira() != real, r);
    let mut outro = Filho::novo("icone");
    let r = outro.mandar("adicionar");
    conferir("NIM_ADD através dele", r.contains("true"), r);
    _ = hospedeiro.0.kill();
    _ = hospedeiro.0.wait();
    conferir("morto: a do Explorer volta a ser a achada", primeira() == real, ());
    let r = [outro.mandar("mudar"), outro.mandar("rect"), outro.mandar("deletar"), outro.mandar("adicionar"), outro.mandar("deletar")];
    conferir("Shell_NotifyIcon depois da morte", r.iter().all(|r| r.contains("feito true")), r);
    let depois = barras_do_sistema();
    conferir("SHAppBarMessage depois", antes == depois, ());
    let r = [icone.mandar("mudar"), icone.mandar("deletar")];
    conferir("o primeiro ícone segue valendo", r.iter().all(|r| r.contains("feito true")), r);
}
