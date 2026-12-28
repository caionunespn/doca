//! `dock [segundos] [cena] [claro|escuro] [fundo]`. As cenas mandam mensagens só para a própria janela; sem
//! cena, a dock responde ao mouse de verdade. Fica logo acima da barra real;
//! com `fundo`, sobre uma faixa colorida própria que mostra o vidro e conta os cliques que passam por ele.
use doca_dock::{Dock, Flutuante};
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
const ALTA: i32 = 560;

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

/// Uma "tela" de 1600x900 em degradê com umas janelas.
fn paisagem() -> Imagem {
    let (l, a) = (1600u32, 900u32);
    let bgra = (0..l * a)
        .flat_map(|i| {
            let (x, y) = (i % l, i / l);
            let dentro = |x0, y0, w, h| x >= x0 && x < x0 + w && y >= y0 && y < y0 + h;
            match () {
                _ if dentro(200, 140, 760, 60) => [0xd0, 0x8a, 0x3c, 255],
                _ if dentro(200, 140, 760, 520) => [0xf8, 0xf6, 0xf4, 255],
                _ if dentro(820, 320, 600, 420) => [0x40, 0x34, 0x2c, 255],
                _ => [(200 - y / 8) as u8, (90 + x / 20) as u8, (70 + y / 6) as u8, 255],
            }
        })
        .collect();
    Imagem { largura: l, altura: a, bgra }
}

/// Só um anel branco, sem fundo, como os ícones feitos para a barra escura.
fn figura_branca() -> Arc<Imagem> {
    let bgra = (0..128 * 128)
        .flat_map(|i| {
            let r = ((i % 128) as f32 - 63.5).hypot((i / 128) as f32 - 63.5);
            [((10.0 - (r - 44.0).abs()).clamp(0.0, 1.0) * 255.0) as u8; 4]
        })
        .collect();
    Arc::new(Imagem { largura: 128, altura: 128, bgra })
}

/// Janelas deste exemplo, atrás de todas as outras, para a prévia ter o que mostrar. A última fica minimizada.
fn janelas() -> Result<Vec<Janela>> {
    unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(w, &mut r);
            let n = GetWindowLongPtrW(w, GWLP_USERDATA) as usize;
            let pinta = |x, y, l, a, cor: u32| {
                let b = CreateSolidBrush(COLORREF(cor));
                FillRect(dc, &RECT { left: x, top: y, right: x + l, bottom: y + a }, b);
                let _ = DeleteObject(b.into());
            };
            let (fundo, texto) = if n.is_multiple_of(2) { (0xffffff, 0xd8d4d0) } else { (0x2a2420, 0x5a504a) };
            pinta(0, 0, r.right, r.bottom, fundo);
            pinta(0, 0, r.right, 70, [0xd08a3c, 0x7a4ad0, 0x5aa83c, 0x3c6ff0][n % 4]);
            pinta(40, 110, r.right / 3, r.bottom - 150, texto);
            (0..(r.bottom - 150) / 50).for_each(|i| pinta(r.right / 3 + 70, 110 + i * 50, (r.right * 2 / 3 - 110) * (10 - i % 4) / 10, 22, texto));
            let _ = EndPaint(w, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(w, m, wp, lp)
    }
    unsafe {
        let classe = windows::core::w!("DocaJanela");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: classe, ..Default::default() });
        [(1280, 760), (1000, 700), (460, 800), (1100, 700)]
            .into_iter()
            .enumerate()
            .map(|(i, (l, a))| {
                let w = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, classe, None, WS_POPUP, 40 + i as i32 * 60, 40, l, a, None, None, None, None)?;
                SetWindowLongPtrW(w, GWLP_USERDATA, i as isize);
                let _ = SetWindowPos(w, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let _ = ShowWindow(w, if i == 3 { SW_SHOWMINNOACTIVE } else { SW_SHOWNA });
                Ok(w.0 as Janela)
            })
            .collect()
    }
}

fn quem() -> Vec<Quem> {
    vec![Quem { id: "zoom".into(), nome: "Zoom".into() }]
}

fn itens(j: &[Janela]) -> Vec<ItemDock> {
    let cores = [[0.15, 0.5, 0.95], [0.98, 0.7, 0.2], [0.2, 0.75, 0.45], [0.6, 0.35, 0.9], [0.95, 0.35, 0.35], [0.2, 0.7, 0.8], [0.9, 0.4, 0.7]];
    ["Navegador", "Arquivos", "Mensagens", "Música", "Calendário", "Terminal", "Bloco de notas", "Fotos"]
        .iter()
        .enumerate()
        .map(|(i, n)| ItemDock {
            app: App { id: format!("app{i}"), nome: n.to_string(), exe: None },
            fixado: i < 6,
            janelas: match i {
                0 => j[..2].to_vec(),
                2 => vec![j[0]],
                6 => j.to_vec(),
                7 => vec![j[2]],
                _ => vec![],
            },
            ativo: i == 2,
            icone: if i == 7 { Some(figura_branca()) } else { cores.get(i).filter(|_| i != 4).map(|c| figura(*c, i)) },
            marca: Default::default(),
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
                    FillRect(dc, &RECT { left: i * 40, top: 0, right: i * 40 + 40, bottom: ALTA }, b);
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
        let w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, classe, None, WS_POPUP, area.left, area.bottom - ALTA, area.right - area.left, ALTA, None, None, None, None)?;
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
        gfx.shared.set_locale(doca_idioma::do_exemplo());
        let inicio = std::time::Instant::now();
        let nova = Rc::new(std::cell::Cell::new(None));
        let guarda = nova.clone();
        let flutua = Rc::new(std::cell::Cell::new(None));
        let quer = flutua.clone();
        let acao = Rc::new(move |a| {
            println!("{a:?}");
            if let AcaoDock::Flutuar(j) = a {
                quer.set(Some(j));
            }
            if let AcaoDock::Opcoes(o) = a {
                guarda.set(Some(o));
            }
        });
        let dock = if cena == "monitor" { Dock::no_monitor(&gfx, doca_dock::monitores()[0], acao)? } else { Dock::nova(&gfx, acao)? };
        println!("nova em {:?}", inicio.elapsed());
        if let Some(t) = arg(3).filter(|t| t != "auto") {
            dock.forcar_tema(t == "escuro");
        }
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).ok()?;
        let faixa = arg(4).map(|_| faixa(m.rcWork)).transpose()?;
        // Reposicionar põe a dock de volta por cima da faixa.
        dock.folga(0);
        dock.folga(m.rcMonitor.bottom - m.rcWork.bottom);
        let falsas = janelas()?;
        let mut lista = itens(&falsas);
        dock.status(&Status {
            hora: "14:32".into(),
            data: "sex., 25 de dez.".into(),
            rede: Rede::Wifi(3),
            bateria: Some(Bateria { carga: 0.72, carregando: false }),
            volume: Some(Volume { nivel: 0.5, mudo: false }),
            uso: Uso { processador: 0.27, memoria: 0.62 },
            // `em-uso`: com alguém no microfone e na câmera.
            microfone: (cena == "em-uso").then(|| Microfone { quem: quem(), mudo: false }),
            camera: if cena == "em-uso" { quem() } else { vec![] },
            teclado: Some(Teclado { atual: 0, todos: ["PT", "EN", "日"].map(|s| Escrita { id: 1, sigla: s.into(), nome: s.into() }).into() }),
        });
        dock.itens(&lista);
        dock.titulos(&["Notícias & mapas", "Um título comprido demais para caber na miniatura", "Conversa", "Minimizada"].iter().zip(&falsas).map(|(t, j)| (*j, t.to_string())).collect::<Vec<_>>());
        if let Some(w) = faixa {
            let em = |x| WindowFromPoint(POINT { x, y: m.rcWork.bottom - 40 });
            println!("clique no vao passa: {}; na ilha fica: {}", em(m.rcWork.left + 200) == w, em((m.rcWork.left + m.rcWork.right) / 2) == HWND(dock.janela() as _));
        }
        println!("monitores {}; canto {:?} em {:?}", doca_dock::monitores().len(), dock.canto(), m.rcMonitor);
        if cena.starts_with("esconde") || cena == "fundo" {
            dock.opcoes(&Opcoes {
                no_lugar_da_barra: false,
                icones: Recolher::Esconder,
                relogio: Recolher::Esconder,
                tecla_windows: true,
                iniciar_com_windows: false,
                guardar_copiados: true,
                ..Default::default()
            });
        }
        // `separa-icones-relogio`, cada um 0, 1 ou 2: à vista, só um ícone, escondida.
        if let Some((a, b)) = cena.strip_prefix("separa-").and_then(|n| n.split_once('-')) {
            let modo = |n: &str| [Recolher::Nunca, Recolher::Um, Recolher::Esconder][n.parse::<usize>().unwrap_or(0).min(2)];
            dock.opcoes(&Opcoes { icones: modo(a), relogio: modo(b), linha: 1, relogio_linha: 1, ..Default::default() });
            dock.refazer();
        }
        // `junta-0` a `junta-3`: o relógio grudado de cada lado, com o ponteiro num ícone.
        if let Some(n) = cena.strip_prefix("junta-").and_then(|n| n.parse::<usize>().ok()) {
            dock.opcoes(&Opcoes { linha: 1, juncao: [Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita][n], ..Default::default() });
            dock.refazer();
        }
        // Recolhidas juntas, uma de cada jeito.
        if let Some(n) = cena.strip_prefix("junta-um-").and_then(|n| n.parse::<usize>().ok()) {
            dock.opcoes(&Opcoes { linha: 1, icones: Recolher::Um, juncao: [Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita][n], ..Default::default() });
            dock.refazer();
        }
        // `modos-LIR`: juntas do lado L, com o modo dos ícones e o do relógio. `modos-LIR-hora` aponta a hora, e
        // `modos-LIR-som` abre o volume e o arrasta.
        if let Some(n) = cena.strip_prefix("modos-") {
            let d: Vec<usize> = n.chars().take(3).filter_map(|c| c.to_digit(10)).map(|d| d as usize).collect();
            let modo = |i: usize| [Recolher::Nunca, Recolher::Um, Recolher::Esconder][d[i]];
            let juncao = [Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita][d[0]];
            dock.opcoes(&Opcoes { lado: if n.ends_with("pe") { Lado::Direita } else { Lado::Embaixo }, linha: 1, icones: modo(1), relogio: modo(2), juncao, ..Default::default() });
            dock.refazer();
        }
        // `pe-0` a `pe-3`: em pé de cada lado, separadas e grudadas; `pe-um-0`, recolhidas.
        if let Some(n) = cena.strip_prefix("pe-") {
            let um = n.starts_with("um-");
            let n = n.trim_start_matches("um-").parse::<usize>().unwrap_or(0);
            let modo = if um { Recolher::Um } else { Recolher::Nunca };
            dock.opcoes(&Opcoes { lado: [Lado::Esquerda, Lado::Direita][n % 2], juncao: [Juncao::Nenhuma, Juncao::Direita][n / 2 % 2], icones: modo, relogio: modo, ..Default::default() });
            dock.refazer();
        }
        if cena.starts_with("troca") {
            let nomes = ["Relatório de março", "Navegador com um título bem comprido", "Mensagens", "Minimizada"];
            let abertas = (0..if cena == "troca-muitas" { 14 } else { 4 })
                .map(|i| Aberta { janela: falsas[i % 4], titulo: nomes[i % 4].into(), minimizada: i % 4 == 3, app: lista[i % 8].app.clone(), icone: lista[i % 8].icone.clone() })
                .collect();
            dock.trocar(abertas, 1);
        }
        // `estica-0` a `estica-3`: grudadas de cada lado, puxadas pela ponta esquerda até soltar.
        if let Some(n) = cena.strip_prefix("estica-").and_then(|n| n.parse::<usize>().ok()) {
            dock.opcoes(&Opcoes { linha: 1, tamanho: 80, juncao: [Juncao::Acima, Juncao::Abaixo, Juncao::Esquerda, Juncao::Direita][n], ..Default::default() });
            dock.refazer();
        }
        if cena.starts_with("pega-um") || cena == "caminho" {
            dock.opcoes(&Opcoes { linha: 1, relogio_linha: 1, icones: Recolher::Um, relogio: Recolher::Um, ..Default::default() });
            dock.refazer();
        }
        // Em cada borda; `leva-borda` arrasta da esquerda para a direita.
        if let Some(n) = cena.strip_prefix("borda-").and_then(|n| n.parse::<usize>().ok()) {
            dock.opcoes(&Opcoes { lado: [Lado::Cima, Lado::Direita, Lado::Esquerda][n], relogio_linha: if n == 2 { 4 } else { 0 }, ..Default::default() });
            dock.refazer();
        }
        if cena == "leva-borda" {
            dock.opcoes(&Opcoes { lado: Lado::Esquerda, icones: Recolher::Um, ..Default::default() });
            dock.refazer();
        }
        // Muitos ícones, em pé e deitada: o tamanho pedido não cabe e cede.
        if cena.starts_with("cheia") {
            let mais: Vec<_> = (0..12)
                .map(|i| ItemDock { app: App { id: format!("m{i}"), nome: format!("M{i}"), exe: None }, fixado: false, janelas: vec![1], ativo: false, icone: None, marca: Default::default() })
                .collect();
            lista.extend(mais);
            let lado = if cena == "cheia-pe" { Lado::Esquerda } else { Lado::Embaixo };
            dock.opcoes(&Opcoes { lado, tamanho: 130, ..Default::default() });
            dock.itens(&lista);
        }
        if cena == "separador" {
            dock.opcoes(&Opcoes { linha: 1, relogio_linha: 1, ..Default::default() });
            dock.refazer();
        }
        if cena == "desgruda" {
            dock.opcoes(&Opcoes { linha: 1, juncao: Juncao::Direita, ..Default::default() });
            dock.refazer();
        }
        if cena == "leva-relogio" || cena == "gruda" {
            dock.opcoes(&Opcoes { linha: 1, relogio_linha: 1, ..Default::default() });
            dock.refazer();
        }
        // Acima da dock de verdade, se ela estiver aberta.
        if ["leva", "compacta", "tamanho", "fixa", "lente", "leva-compacta", "marcas", "solta", "espia"].contains(&cena.as_str()) {
            dock.opcoes(&Opcoes {
                icones: if cena.ends_with("compacta") { Recolher::Um } else { Recolher::Nunca },
                relogio: if cena.ends_with("compacta") { Recolher::Um } else { Recolher::Nunca },
                coluna: -1,
                linha: 1,
                relogio_linha: 1,
                ..Default::default()
            });
            dock.refazer();
        }
        if cena == "marcas" {
            for (i, m) in [
                (0, Marca { contagem: Some(3), progresso: Some(Progresso::Normal(0.45)), ..Default::default() }),
                (1, Marca { contagem: Some(120), ..Default::default() }),
                (2, Marca { selo: lista[5].icone.clone(), progresso: Some(Progresso::Sem), ..Default::default() }),
                (3, Marca { progresso: Some(Progresso::Pausado(0.7)), ..Default::default() }),
                (4, Marca { progresso: Some(Progresso::Erro(0.3)), ..Default::default() }),
            ] {
                lista[i].marca = m;
            }
            dock.itens(&lista);
            dock.musica(Some(&Musica {
                titulo: "Canção".into(),
                artista: "Alguém".into(),
                capa: lista[0].icone.clone(),
                tocando: true,
                posicao: 0.0,
                duracao: 0.0,
                pode_voltar: true,
                pode_avancar: true,
            }));
        }
        // `vidro-0` a `vidro-3`: jeitos diferentes, com o timer à mostra e o ponteiro num ícone.
        if let Some(n) = cena.strip_prefix("vidro-").and_then(|n| n.parse::<usize>().ok()) {
            let n0 = Aparencia::default();
            let jeito = [
                Aparencia { tema: Tema::Escuro, vidro: Vidro::Transparente, cantos: Cantos::Redondos, lupa: 90, ..n0 },
                Aparencia { tema: Tema::Escuro, vidro: Vidro::Fosco, cor: Cor::Roxo, cantos: Cantos::Retos, lupa: 0, ..n0 },
                Aparencia { tema: Tema::Claro, cor: Cor::Rosa, lupa: 30, ..n0 },
                Aparencia { tema: Tema::Claro, vidro: Vidro::Fosco, cor: Cor::Verde, cantos: Cantos::Redondos, ..n0 },
            ][n];
            dock.timer(Some(
                [
                    Timer { resta: 754, total: 1500, pausado: false, acabou: false, descanso: false },
                    Timer { resta: 61, total: 300, pausado: false, acabou: false, descanso: true },
                    Timer { resta: 1200, total: 3600, pausado: true, acabou: false, descanso: false },
                    Timer { resta: 0, total: 300, pausado: false, acabou: true, descanso: false },
                ][n],
            ));
            dock.opcoes(&Opcoes { aparencia: jeito, coluna: -1, linha: 1, relogio_linha: 1, ..Default::default() });
        }
        // Só o ícone apontado cresce: `so-60`, `so-90`.
        if let Some(n) = cena.strip_prefix("so-") {
            dock.opcoes(&Opcoes { linha: 1, relogio_linha: 1, aparencia: Aparencia { zoom: Zoom::Icone, lupa: n.parse().unwrap_or(60), ..Default::default() }, ..Default::default() });
            dock.refazer();
        }
        // Aplica o que muda na janela, como a Doca faz. Mande cliques para a janela `DocaAjustes`.
        let ajusta = cena == "ajustes" || cena == "sobre";
        if ajusta {
            let um = if arg(4).is_some() { Recolher::Um } else { Recolher::Nunca };
            dock.opcoes(&Opcoes { coluna: -1, linha: 1, relogio_linha: 1, icones: um, relogio: um, ..Default::default() });
            if cena == "sobre" {
                dock.atualizacao(&Atualizacao::Ha("9.9.9".into()));
            }
            dock.mostrar_ajustes(cena == "sobre");
        }
        if cena == "solta" {
            solta(&dock)?;
        }
        // `captura-0` a `captura-7`: em cada borda (embaixo, em cima, à esquerda, à direita); de 4 em diante, com a dock
        // escondida.
        if let Some(n) = cena.strip_prefix("captura-").and_then(|n| n.parse::<usize>().ok()) {
            let modo = if n > 3 { Recolher::Esconder } else { Recolher::Nunca };
            dock.opcoes(&Opcoes { lado: [Lado::Embaixo, Lado::Cima, Lado::Esquerda, Lado::Direita][n % 4], icones: modo, relogio: modo, ..Default::default() });
            dock.refazer();
            dock.captura(doca_copiados::Captura::ficticia(paisagem()).expect("a imagem inventada não abriu"));
            println!("captura {:?}", dock.janelas_da_captura());
        }
        // `flutua`: duas janelas ao vivo no canto, e uma minimizada; ou só a janela com o número do argumento 4.
        let mut flutuantes: Vec<Flutuante> = vec![];
        if cena == "flutua" {
            let quais = arg(4).and_then(|a| a.parse().ok()).map_or(vec![falsas[0], falsas[2], falsas[3]], |j| vec![j]);
            for j in quais {
                let ocupados: Vec<_> = flutuantes.iter().map(Flutuante::lugar).collect();
                flutuantes.extend(dock.flutuar(j, &ocupados));
            }
            flutuantes.iter().for_each(|f| println!("flutua {:?} {:?}", f.lugar(), f.entrada()));
        }
        if cena == "pesos" {
            dock.abrir_pesos();
            let peso =
                |i: usize, n: &str, processador, mb: u64| Peso { id: n.into(), nome: n.into(), icone: lista[i].icone.clone(), processador, memoria: mb << 20, calmo: i == 1, do_windows: i == 5 };
            dock.pesos(&[
                peso(0, "Navegador", 0.34, 2900),
                peso(1, "Editor de vídeo com um nome comprido", 0.12, 4100),
                peso(2, "Mensagens", 0.04, 610),
                peso(3, "Música", 0.01, 280),
                peso(5, "Explorador do Windows", 0.004, 190),
                peso(4, "Calendário", 0.0, 45),
            ]);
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
                    PostThreadMessageW(thread, msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as isize) << 16))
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
                    // Um lugar do cartão da prévia, em milésimos: passa, clica ou clica com o do meio.
                    n @ 20..=22 => {
                        let (a, b) = ((msg.lParam.0 & 0xffff) as f32 / 1000.0, (msg.lParam.0 >> 16) as f32 / 1000.0);
                        let (x, y) = dock.meio(&format!("%{a}x{b}")).unwrap_or_default();
                        for m in [&[WM_MOUSEMOVE][..], &[WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP], &[WM_MOUSEMOVE, WM_MBUTTONDOWN, WM_MBUTTONUP]][n - 20] {
                            let _ = PostMessageW(Some(HWND(janela as _)), *m, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                        }
                    }
                    // Aperta uma miniatura e a puxa para fora.
                    23 => {
                        let (x, y) = dock.meio("%0.25x0.5").unwrap_or_default();
                        for (m, dy) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 0), (WM_MOUSEMOVE, 20), (WM_MOUSEMOVE, 40)] {
                            let _ = PostMessageW(Some(HWND(janela as _)), m, WPARAM(0), LPARAM((x as u16 as isize) | ((y - dy) as isize) << 16));
                        }
                    }
                    // Uma janela da prévia aberta foi fechada.
                    10 => {
                        lista[6].janelas.remove(1);
                        dock.itens(&lista);
                    }
                    11 => {
                        lista[6].janelas = falsas.repeat(4);
                        dock.itens(&lista);
                    }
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
                        lista.extend(itens(&falsas).into_iter().skip(7).chain((0..3).map(|i| ItemDock {
                            app: App { id: format!("n{i}"), nome: ["Zebra", "Xadrez", "Editor"][i].into(), exe: None },
                            fixado: false,
                            janelas: vec![1],
                            ativo: false,
                            icone: None,
                            marca: Default::default(),
                        })));
                        dock.itens(&lista);
                    }
                    // Aponta para os pontinhos da barra dos ícones (30) ou da do relógio (31), onde quer que estejam.
                    n @ 30..=31 => {
                        let (x, y) = if n == 30 { dock.meio("").map(|(x, y)| (x - 38, y)) } else { dock.meio("#pega") }.unwrap_or_default();
                        let _ = PostMessageW(Some(HWND(janela as _)), WM_MOUSEMOVE, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                    }
                    // O que estiver à vista da barra do relógio (32) ou dos ícones (33).
                    n @ 32..=33 => {
                        let (x, y) = dock.meio(if n == 32 { "#0" } else { "" }).unwrap_or_default();
                        let _ = PostMessageW(Some(HWND(janela as _)), WM_MOUSEMOVE, WPARAM(0), LPARAM((x as u16 as isize) | (y as isize) << 16));
                    }
                    n @ 4..=5 => {
                        dock.mostrar(n == 5);
                        println!("entrada visivel: {}", IsWindowVisible(HWND(janela as _)).as_bool());
                    }
                    40 => dock.volume_do_app("app0", Volume { nivel: 0.42, mudo: false }),
                    6 => {
                        // A mesma lista muitas vezes: nada pode mudar na tela.
                        (0..200).for_each(|_| dock.itens(&lista));
                    }
                    7 => dock.itens(
                        &(0..40)
                            .map(|i| ItemDock {
                                app: App { id: format!("m{i}"), nome: format!("{}", (b'A' + i % 26) as char), exe: None },
                                fixado: i < 20,
                                janelas: vec![1],
                                ativo: false,
                                icone: None,
                                marca: Default::default(),
                            })
                            .collect::<Vec<_>>(),
                    ),
                    8 => dock.status(&Status {
                        hora: "14:33".into(),
                        data: "sex., 25 de dez.".into(),
                        rede: Rede::Nenhuma,
                        bateria: Some(Bateria { carga: 0.15, carregando: false }),
                        volume: Some(Volume { nivel: 0.3, mudo: true }),
                        uso: Uso { processador: 0.27, memoria: 0.62 },
                        ..Default::default()
                    }),
                    9 => dock.status(&Status {
                        hora: "14:34".into(),
                        data: "sex., 25 de dez.".into(),
                        rede: Rede::Cabo,
                        bateria: Some(Bateria { carga: 0.6, carregando: true }),
                        volume: Some(Volume { nivel: 0.9, mudo: false }),
                        uso: Uso { processador: 0.27, memoria: 0.62 },
                        ..Default::default()
                    }),
                    _ => {}
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if let Some(j) = flutua.take() {
                flutuantes.extend(dock.flutuar(j, &[]));
            }
            if let Some(o) = nova.take().filter(|_| ajusta) {
                dock.opcoes(&o);
            }
        }
    }
    Ok(())
}

/// Entrega um arquivo e uma pasta ao alvo que o Windows chamaria, sem tocar no mouse.
unsafe fn solta(dock: &Dock) -> Result<()> {
    use windows::core::{w, Interface, HSTRING};
    use windows::Win32::System::{Com::IDataObject, Ole::*, SystemServices::MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    let janela = HWND(dock.janela() as _);
    let bruto = GetPropW(janela, w!("OleDropTargetInterface")).0;
    let alvo = IDropTarget::from_raw_borrowed(&bruto).expect("a dock não se registrou").clone();
    let exe = std::env::current_exe().unwrap();
    for (caminho, id) in [(exe.as_path(), "app0"), (exe.as_path(), ""), (exe.parent().unwrap(), "")] {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(caminho), None)?;
        let dados: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let (x, y) = dock.meio(id).unwrap_or_default();
        let mut p = POINT { x, y };
        let _ = ClientToScreen(janela, &mut p);
        let p = POINTL { x: p.x, y: p.y };
        let mut efeito = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        alvo.DragEnter(&dados, MODIFIERKEYS_FLAGS(0), p, &mut efeito)?;
        let entrou = efeito;
        efeito = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        alvo.Drop(&dados, MODIFIERKEYS_FLAGS(0), p, &mut efeito)?;
        println!("{id:?}: ao passar {entrou:?}, ao soltar {efeito:?}");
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
            for id in ["#0", "#1", "#2", "#3", "#4"] {
                v.extend(clique(meio(id), WM_LBUTTONDOWN));
            }
            v.extend(clique(meio("#2"), WM_MBUTTONDOWN));
        }
        "status" => v.extend(vai(meio("#4"), meio("#0"), 30)),
        "avisos" => v.extend([comando(0, 8)]),
        "carga" => v.extend([comando(0, 9)]),
        "muda" => v.extend([comando(0, 0), comando(1500, 1), comando(700, 2), comando(120, 6), comando(1000, 3)]),
        "muitos" => {
            v.push(comando(0, 7));
            v.push((600, WM_NULL, 0, 0, 0));
            v.extend(vai((meio("app1").0, meio("").1 + 15), (meio("app3").0, meio("").1 + 15), 30));
        }
        // No ícone de um programa com a prévia aberta, a roda fecha a prévia e a etiqueta mostra o volume dele.
        "volume" | "volume-app" => {
            let alvo = meio(if cena == "volume" { "#2" } else { "app0" });
            let mut p = POINT { x: alvo.0, y: alvo.1 };
            v.push((0, WM_MOUSEMOVE, 0, p.x, p.y));
            // A roda fala em coordenadas da tela, não da janela.
            unsafe {
                let _ = ClientToScreen(janela, &mut p);
            }
            v.extend([120i16, 120, -120, 60].map(|d| (100, WM_MOUSEWHEEL, (d as u16 as usize) << 16, p.x, p.y)));
            if cena == "volume-app" {
                v[2].0 = 900;
                v.push(comando(100, 40));
            }
        }
        // Pára num app, entra na primeira miniatura e fica; depois sai do cartão.
        "espia" => {
            v.extend(vai(meio(""), meio("app0"), 20));
            v.push((700, COMANDO, 20, 250, 600));
            v.push((1500, WM_MOUSEMOVE, 0, 900, 0));
        }
        // Pára num app de duas janelas; vai a um de quatro; entra no cartão; aponta o X.
        "previa" => v.extend(vai(meio(""), meio("app0"), 20)),
        "previas" | "xis" | "fecha" => {
            v.extend(vai(meio(""), meio("app0"), 20));
            v.push((800, WM_NULL, 0, 0, 0));
            v.extend(vai(meio("app0"), meio("app6"), 30));
            let no = |ms, n, (x, y)| (ms, COMANDO, n, x, y);
            if cena == "xis" {
                v.push(no(700, 20, (200, 600)));
            }
            if cena == "fecha" {
                // Fecha pelo X e pelo meio, a lista muda, e por fim vai à primeira.
                v.extend([no(700, 20, (307, 115)), no(700, 21, (307, 115)), no(300, 22, (400, 600)), comando(300, 10), no(1200, 21, (150, 600))]);
            }
        }
        "previa-cheia" => {
            v.push(comando(0, 11));
            v.extend(vai(meio("app4"), meio("app6"), 40));
        }
        "ponta-previa" => v.extend(vai(meio("app4"), meio("app7"), 40)),
        "previa-sai" => {
            v.extend(vai(meio(""), meio("app0"), 20));
            v.push((800, WM_MOUSELEAVE, 1, 0, 0));
        }
        // Some sozinha, volta pela borda, e some de novo quando o ponteiro sai.
        "esconde" => v.extend([(1200, WM_MOUSEMOVE, 0, 300, meio("").1 * 2), (1200, WM_MOUSELEAVE, 1, 0, 0)]),
        "fundo" => {
            v.extend(clique((meio("").0 - 38, meio("").1), WM_RBUTTONDOWN));
            // Desce até "Aparência" e abre o submenu.
            v.extend([(700, WM_KEYDOWN, 0x28, 1, 0), (50, WM_KEYDOWN, 0x27, 1, 0)]);
        }
        // Recolhida, com um programa em tela cheia nem a faixa fica; depois ela volta.
        "esconde-cheia" => v.extend([comando(1200, 4), comando(800, 5)]),
        // Leva o relógio por cima até os ícones, onde ele gruda.
        "gruda" => {
            let p = (meio("#0").0 - 28, meio("#0").1);
            v.extend([(900, WM_MOUSEMOVE, 0, p.0, p.1), (100, WM_LBUTTONDOWN, 0, p.0, p.1)]);
            v.extend(vai(p, (p.0 - 700, p.1 - 200), 40));
            v.extend(vai((p.0 - 700, p.1 - 200), (p.0 - 700, p.1 - 40), 40));
            v.extend([(1200, WM_LBUTTONUP, 0, p.0 - 700, p.1 - 40), (100, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        "pega-um" => v.extend([comando(1500, 30), (2000, WM_MOUSELEAVE, 1, 0, 0), comando(0, 31)]),
        // Passa pelo ícone a caminho dos pontinhos e fica neles; depois volta ao ícone e fica.
        "caminho" => v.extend([comando(1500, 33), comando(150, 30), comando(1500, 33)]),
        "leva-borda" => {
            let p = (meio("").0, meio("").1 - 38);
            v.push((900, WM_MOUSEMOVE, 0, p.0, p.1));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(vai(p, (p.0 + 1700, p.1), 60));
            v.push((1300, WM_LBUTTONUP, 0, p.0 + 1700, p.1));
        }
        c if c.starts_with("borda") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(vai(meio("app5"), meio("app6"), 10));
        }
        c if c.starts_with("modos-") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            if c.ends_with("som") {
                let p = meio("#2");
                v.extend(clique(p, WM_LBUTTONDOWN));
                v.extend([(300, WM_LBUTTONDOWN, 0, p.0 + 50, p.1), (100, WM_MOUSEMOVE, 0, p.0 + 90, p.1), (600, WM_LBUTTONUP, 0, p.0 + 90, p.1)]);
            } else {
                v.push((0, COMANDO, if c.ends_with("hora") { 32 } else { 33 }, 0, 0));
            }
        }
        // A lupa parada em cima do separador.
        "separador" => {
            let (a, b) = (meio("app5"), meio("app6"));
            v.extend(vai(a, ((a.0 + b.0) / 2, a.1), 20));
        }
        "desgruda" => {
            let p = (meio("#0").0 - 28, meio("#0").1);
            v.extend([(900, WM_MOUSEMOVE, 0, p.0, p.1), (100, WM_LBUTTONDOWN, 0, p.0, p.1)]);
            v.extend(vai(p, (p.0 + 300, p.1 - 250), 60));
            v.extend([(900, WM_LBUTTONUP, 0, p.0 + 300, p.1 - 250), (100, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        "pe-previa" => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(vai(meio("app5"), meio("app6"), 10));
        }
        c if c.starts_with("junta") || c.starts_with("pe-") => {
            v.push((1500, WM_NULL, 0, 0, 0));
            v.extend(vai((meio("app1").0, meio("app1").1), meio("app3"), 20));
        }
        // O mesmo com a do relógio: para o meio da tela, e depois para a ponta esquerda da linha dos ícones.
        "leva-relogio" => {
            let p = (meio("#0").0 - 28, meio("#0").1);
            for (de, ate) in [(p, (p.0 - 720, p.1 - 380)), ((p.0 - 750, p.1 - 453), (20, p.1))] {
                v.push((900, WM_MOUSEMOVE, 0, de.0, de.1));
                v.push((100, WM_LBUTTONDOWN, 0, de.0, de.1));
                v.extend(vai(de, ate, 60));
                v.push((900, WM_LBUTTONUP, 0, ate.0, ate.1));
                v.push((800, WM_MOUSELEAVE, 1, 0, 0));
            }
        }
        // Pega pelos pontinhos: desce para a esquerda, sobe até passar do limite e solta à direita.
        "leva" | "leva-compacta" => {
            let p = (meio("").0 - 40, meio("").1);
            v.extend(vai(meio(""), p, 5));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(vai(p, (p.0 + 200, p.1 - 200), 60));
            v.push((300, WM_LBUTTONUP, 0, p.0 + 200, p.1 - 200));
        }
        c if c.starts_with("estica") => {
            // A ponta do conjunto: a do relógio, se ele está à esquerda.
            let p = if c.ends_with('2') { (meio("#0").0 - 36, meio("").1) } else { (meio("").0 - 42, meio("").1) };
            v.push((900, WM_MOUSEMOVE, 0, p.0, p.1));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(vai(p, (p.0 - 170, p.1), 60));
            v.push((1500, WM_LBUTTONUP, 0, p.0 - 170, p.1));
            v.push((100, WM_MOUSELEAVE, 1, 0, 0));
        }
        // Puxa a ponta esquerda para fora e solta.
        "tamanho" => {
            let p = (meio("").0 - 54, meio("").1);
            v.extend(vai(meio(""), p, 5));
            v.push((100, WM_LBUTTONDOWN, 0, p.0, p.1));
            v.extend(vai(p, (p.0 - 90, p.1), 80));
            v.push((300, WM_LBUTTONUP, 0, p.0 - 90, p.1));
        }
        // Um que só está aberto vai para o meio dos fixados.
        "fixa" => {
            let (a, b) = (meio("app7"), meio("app1"));
            v.extend(vai(meio("app6"), a, 10));
            v.push((100, WM_LBUTTONDOWN, 0, a.0, a.1));
            v.extend(vai(a, b, 80));
            v.push((700, WM_LBUTTONUP, 0, b.0, b.1));
        }
        // Encolhe sozinha, abre com o ponteiro e encolhe quando ele sai.
        "compacta" => v.extend([(1500, WM_MOUSEMOVE, 0, meio("").0, meio("").1), (1500, WM_MOUSELEAVE, 1, 0, 0)]),
        // Recolhem; o ponteiro chama a dos ícones, depois a do relógio, e sai.
        c if c.starts_with("separa") => {
            let (a, b) = (meio("app1"), meio("#0"));
            v.extend([(2500, WM_MOUSEMOVE, 0, a.0, a.1), (2000, WM_MOUSELEAVE, 1, 0, 0), (100, WM_MOUSEMOVE, 0, b.0 + 150, b.1), (3000, WM_MOUSELEAVE, 1, 0, 0)]);
        }
        // O ponteiro atravessa a ilha depressa.
        c if c.starts_with("vidro") => v.extend(vai(meio(""), meio("app2"), 20)),
        "marcas" => v.extend(vai(meio(""), meio("#0"), 1)),
        // De ponta a ponta, depressa: sem prévia e, com ela aberta, `rapido-previa`.
        "rapido" | "rapido-previa" => {
            v.extend(vai(meio(""), meio("app0"), 10));
            v.push((if cena == "rapido" { 0 } else { 900 }, WM_NULL, 0, 0, 0));
            for _ in 0..6 {
                v.extend(vai(meio("app0"), meio("app7"), 14));
                v.extend(vai(meio("app7"), meio("app0"), 14));
            }
        }
        c if c.starts_with("so-") => v.extend(vai(meio(""), meio("app3"), 30)),
        "lente" => v.extend(vai(meio(""), meio("app7"), 60)),
        "some" => v.extend([comando(0, 4), comando(1500, 5)]),
        // Fica com a miniatura na mão: aqui ela segue o ponteiro de verdade.
        "leva-previa" => {
            v.extend(vai(meio(""), meio("app0"), 20));
            v.push((1200, COMANDO, 23, 0, 0));
        }
        "menu" => {
            v.extend(clique(meio("app0"), WM_RBUTTONDOWN));
            v.push((1500, WM_CANCELMODE, 0, 0, 0));
        }
        _ => v.clear(),
    }
    v
}
