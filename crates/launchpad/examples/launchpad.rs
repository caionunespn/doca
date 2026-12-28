//! Abre o launchpad com 120 aplicativos fictícios e encerra sozinho.
//! launchpad [segundos=6] [roteiro]: passos separados por espaço. Um número espera tantos ms;
//! t=texto digita; k=34 aperta a tecla; m=300x200 move o ponteiro; c=300x200 clica; b=300x200 abre o menu;
//! d=300x200 aperta o botão e s=300x200 solta, para arrastar com m; P põe três pastas prontas, uma com
//! vinte apps e outra com um que não existe; r=-120 gira a roda; a abre de novo; f fecha; i imprime a memória. Tudo vai só para a própria janela.
use doca_launchpad::Launchpad;
use doca_tipos::{AcaoLaunchpad, Achado, App, Imagem, ItemLaunchpad, PastaLaunchpad, TipoAchado};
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

const NOMES: [&str; 24] = [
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

fn aplicativos() -> Vec<ItemLaunchpad> {
    let mut v: Vec<_> = (0..120)
        .map(|i| {
            let nome = if i < 24 { NOMES[i].to_string() } else { format!("{} {}", NOMES[i % 24], i / 24 + 1) };
            ItemLaunchpad { app: App { id: format!("app{i}"), nome, exe: (i % 2 == 0).then(|| r"C:\nao\existe.exe".into()) }, fixado: i % 5 == 0, icone: None }
        })
        .collect();
    v.sort_by(|a, b| a.app.nome.cmp(&b.app.nome));
    v
}

/// O que a busca de verdade acharia, inventado. "2+2" vira conta, e "x" no começo não acha nada.
fn achados(texto: &str) -> Vec<Achado> {
    let a = |id: String, titulo: String, detalhe: String, tipo| Achado { id, titulo, detalhe, tipo, icone: None };
    let mut v = vec![];
    if let Some((x, y)) = texto.split_once('+').and_then(|(x, y)| Some((x.trim().parse::<u32>().ok()?, y.trim().parse::<u32>().ok()?))) {
        v.push(a("conta".into(), (x + y).to_string(), texto.into(), TipoAchado::Conta));
        if texto.len() < 6 {
            return v;
        }
    }
    if texto.is_empty() || texto.starts_with('x') || texto.ends_with('+') {
        return v;
    }
    let paginas = [("Som", "Sistema"), ("Mixer de volume", "Sistema > Som"), ("Dispositivos de som", "Sistema > Som"), ("Efeitos visuais", "Acessibilidade")];
    let arquivos = ["Relatório.docx", "Gravação da reunião de planejamento com a equipe toda.mp4", "Orçamento 2026.xlsx", "Foto da praia.jpg", "Notas.txt", "Contrato.pdf"];
    // "arq" acha só arquivos, com nomes que tentam esconder o que são.
    if texto.starts_with("arq") {
        let nomes = [format!("fatura-2026.pdf{}.exe", " ".repeat(80)), "fatura\u{202e}fdp.exe".into(), "Contrato.pdf".into()];
        return nomes.map(|t| a(format!(r"C:\Users\Pessoa\Downloads\{t}"), t.clone(), format!(r"C:\Users\Pessoa\Downloads\{t}"), TipoAchado::Arquivo)).into();
    }
    // Mais letras, menos achados.
    let n = 5usize.saturating_sub(texto.chars().count()).max(1);
    v.extend(paginas.iter().take(n).map(|(t, d)| a(format!("ms-settings:{t}"), t.to_string(), format!("Configurações > {d}"), TipoAchado::Configuracao)));
    v.extend(arquivos.iter().take(n + 2).map(|t| {
        let caminho = format!(r"C:\Users\Pessoa\Documents\Trabalho\{t}");
        a(caminho.clone(), t.to_string(), caminho, TipoAchado::Arquivo)
    }));
    v
}

/// Três de cada quatro ganham uma imagem de 256 pixels, como as do Windows.
fn icones(gfx: &Gfx, itens: &mut [ItemLaunchpad]) -> Result<()> {
    const GLIFOS: [char; 12] = ['\u{e787}', '\u{e8ef}', '\u{e722}', '\u{e713}', '\u{e943}', '\u{e91b}', '\u{e8b7}', '\u{e7fc}', '\u{e719}', '\u{e707}', '\u{e8d6}', '\u{e774}'];
    for (i, item) in itens.iter_mut().enumerate().filter(|(i, _)| i % 4 != 3) {
        let tom = (i * 47 % 360) as f32;
        let bgra = gfx.offscreen(256, 256, 1.0, |p| {
            let r = p.area().inset(12.0, 12.0);
            p.fill_gradient(r, 54.0, &[(0.0, Color::from_hsl(tom, 0.78, 0.66)), (1.0, Color::from_hsl(tom + 28.0, 0.80, 0.42))], false);
            p.icon(GLIFOS[i % 12], r, 132.0, Color::WHITE);
        })?;
        item.icone = Some(Arc::new(Imagem { largura: 256, altura: 256, bgra }));
    }
    Ok(())
}

fn pastas() -> Vec<PastaLaunchpad> {
    let p = |nome: &str, apps: &[usize]| PastaLaunchpad { nome: nome.into(), apps: apps.iter().map(|i| format!("app{i}")).collect() };
    vec![p("Criação", &(24..44).collect::<Vec<_>>()), p("Dia a dia", &[0, 2, 8, 9]), p("Bastidores", &[5, 999, 6])]
}

/// Só a desta thread: a Doca instalada pode ter uma janela com a mesma classe.
fn minha_janela() -> Result<HWND> {
    let mut h = HWND::default();
    loop {
        h = unsafe { FindWindowExW(None, Some(h), w!("DocaLaunchpad"), None)? };
        if unsafe { GetWindowThreadProcessId(h, None) } == unsafe { GetCurrentThreadId() } {
            return Ok(h);
        }
    }
}

fn memoria(quando: &str) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
    m.cb = size_of_val(&m) as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb) }.is_ok();
    if ok {
        println!("memória {quando}: {:.1} MB privados, {:.1} MB residentes", m.PrivateUsage as f32 / 1048576.0, m.WorkingSetSize as f32 / 1048576.0);
    }
}

fn passo(p: &str, janela: HWND, tela: &Launchpad) -> Result<Duration> {
    let mandar = |m: u32, w: usize, l: isize| unsafe { PostMessageW(Some(janela), m, WPARAM(w), LPARAM(l)) };
    let (tipo, valor) = p.split_once('=').unwrap_or((p, ""));
    let ponto = || valor.split_once('x').and_then(|(x, y)| Some(y.parse::<isize>().ok()? << 16 | x.parse::<isize>().ok()?)).unwrap_or(0);
    match tipo {
        "t" => valor.encode_utf16().try_for_each(|u| mandar(WM_CHAR, u as usize, 1))?,
        "k" => mandar(WM_KEYDOWN, valor.parse().unwrap_or(0), 1)?,
        "m" => mandar(WM_MOUSEMOVE, 0, ponto())?,
        "c" => mandar(WM_LBUTTONDOWN, 1, ponto()).and_then(|_| mandar(WM_LBUTTONUP, 0, ponto()))?,
        "b" => mandar(WM_RBUTTONDOWN, 2, ponto()).and_then(|_| mandar(WM_RBUTTONUP, 0, ponto()))?,
        "d" => mandar(WM_LBUTTONDOWN, 1, ponto())?,
        "s" => mandar(WM_LBUTTONUP, 0, ponto())?,
        "P" => {
            tela.pastas(&pastas());
            tela.pastas(&pastas());
        }
        "r" => mandar(WM_MOUSEWHEEL, ((valor.parse::<i16>().unwrap_or(0) as u16 as usize) << 16) as _, 0)?,
        "a" => {
            let t = Instant::now();
            tela.abrir((0, 0));
            println!("abrir: {:?}", t.elapsed());
        }
        "f" => tela.fechar(),
        "i" => memoria(if tela.aberto() { "aberto" } else { "fechado" }),
        _ => return Ok(Duration::from_millis(p.parse().unwrap_or(0))),
    }
    Ok(Duration::ZERO)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let segundos: f32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(6.0);
    let roteiro = args.next().unwrap_or_default();
    let mut passos = roteiro.split_whitespace().peekable();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // Precisa durar tanto quanto a thread: sem a fila o compositor para.
        let _fila = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_idioma::do_exemplo());
        memoria("antes");
        let t = Instant::now();
        // A resposta demora 80 ms, como a de verdade; uma de cada texto, na ordem.
        let pedidos: Rc<RefCell<Vec<(Instant, String)>>> = Default::default();
        let p = pedidos.clone();
        let tela = Launchpad::novo(
            &gfx,
            Rc::new(move |a| {
                println!("ação: {a:?}");
                if let AcaoLaunchpad::Buscar(t) = a {
                    p.borrow_mut().push((Instant::now() + Duration::from_millis(80), t));
                }
            }),
        )?;
        let mut itens = aplicativos();
        tela.itens(&itens);
        println!("criar e encher: {:?}", t.elapsed());
        memoria("cheio, ainda sem ícones");
        let t = Instant::now();
        tela.abrir((0, 0));
        println!("abrir: {:?}", t.elapsed());
        let janela = minha_janela()?;
        // Os ícones chegam depois, com ele já aberto.
        icones(&gfx, &mut itens)?;
        memoria("com as imagens de teste, 22 MB");
        let t = Instant::now();
        tela.itens(&itens);
        println!("trocar os ícones: {:?}", t.elapsed());

        let fim = Instant::now() + Duration::from_secs_f32(segundos);
        let mut proximo = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut m = MSG::default();
        while Instant::now() < fim && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            let t = Instant::now();
            DispatchMessageW(&m);
            if m.message == WM_CHAR {
                println!("letra: {:?}", t.elapsed());
            }
            let (prontos, faltam) = pedidos.take().into_iter().partition(|(quando, _)| Instant::now() >= *quando);
            pedidos.replace(faltam);
            for (_, texto) in Vec::from_iter::<Vec<_>>(prontos) {
                let t = Instant::now();
                tela.achados(&texto, &achados(&texto));
                println!("achados: {:?}", t.elapsed());
            }
            while Instant::now() >= proximo && passos.peek().is_some() {
                proximo = Instant::now() + passo(passos.next().unwrap_or(""), janela, &tela)?;
            }
        }
        memoria("no fim");
    }
    Ok(())
}
