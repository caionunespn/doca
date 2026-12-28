//! `painel [segundos] [cena] [claro|escuro]`, com dados fictícios. Cada cena manda mensagens só para a própria
//! janela e guarda prints do retângulo do painel em `%TEMP%\doca-painel`. Sem cena, ou com `foco`, o painel toma
//! o teclado e responde de verdade.
use doca_painel::{Aba, Painel};
use doca_tipos::*;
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

/// Uma figura qualquer: um quadro arredondado em degradê com um anel.
fn figura(cor: [f32; 3], l: usize, canto: f32) -> Arc<Imagem> {
    let mut bgra = Vec::with_capacity(l * l * 4);
    let m = l as f32 / 2.0;
    for y in 0..l {
        for x in 0..l {
            let (px, py) = (x as f32 + 0.5 - m, y as f32 + 0.5 - m);
            let (qx, qy) = (px.abs() - m + canto, py.abs() - m + canto);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - canto;
            let a = (0.5 - d).clamp(0.0, 1.0);
            let claro = 0.25 - (x + y) as f32 / l as f32 * 0.25;
            let anel = (m * 0.12 - (px.hypot(py) - m * 0.45).abs()).clamp(0.0, 1.0);
            let c = |v: f32| (((v + claro).clamp(0.0, 1.0) * (1.0 - anel) + anel) * a * 255.0) as u8;
            bgra.extend([c(cor[2]), c(cor[1]), c(cor[0]), (a * 255.0) as u8]);
        }
    }
    Arc::new(Imagem { largura: l as u32, altura: l as u32, bgra })
}
const CORES: [[f32; 3]; 6] = [[0.15, 0.5, 0.95], [0.98, 0.6, 0.2], [0.2, 0.75, 0.45], [0.6, 0.35, 0.9], [0.95, 0.35, 0.35], [0.2, 0.7, 0.8]];

fn controles(programas: usize, musica: bool) -> Controles {
    let nomes = ["Navegador", "Tocador de música", "Chamada de vídeo", "Jogo de corrida", "Mensagens", "Editor com um nome bem comprido que não cabe", "Sons do sistema", "Rádio"];
    Controles {
        saidas: ["Alto-falantes (Realtek Audio)", "Fones sem fio", "Monitor HDMI"].iter().enumerate().map(|(i, n)| Saida { id: format!("s{i}"), nome: n.to_string(), ativa: i == 0 }).collect(),
        entradas: ["Microfone (Headset)", "Microfone da webcam"].iter().enumerate().map(|(i, n)| Saida { id: format!("e{i}"), nome: n.to_string(), ativa: i == 0 }).collect(),
        programas: (0..programas)
            .map(|i| SomPrograma { id: format!("p{i}"), nome: nomes[i % 8].into(), icone: (i % 4 != 3).then(|| figura(CORES[i % 6], 48, 11.0)), nivel: [1.0, 0.62, 0.35, 0.8][i % 4], mudo: i == 2 })
            .collect(),
        volume: Some(Volume { nivel: 0.64, mudo: false }),
        microfone: Some(Volume { nivel: 0.78, mudo: false }),
        brilho: Some(0.8),
        musica: musica.then(|| Musica {
            titulo: "Uma canção com um título bem comprido".into(),
            artista: "Banda Inventada".into(),
            capa: Some(figura([0.75, 0.3, 0.55], 200, 0.0)),
            tocando: true,
            posicao: 74.0,
            duracao: 215.0,
            pode_voltar: true,
            pode_avancar: true,
        }),
        wifi: Some(Wifi {
            ligado: true,
            conectando: false,
            rede: Some("Casa 5G".into()),
            redes: Some(
                [("Casa 5G", true, 4, true), ("Escritório", true, 2, false), ("Café da esquina", false, 3, false)]
                    .map(|(n, salva, sinal, conectada)| RedeWifi { nome: n.into(), perfil: salva.then(|| n.into()), sinal, conectada, segura: true })
                    .into(),
            ),
        }),
        bluetooth: Some(Bluetooth {
            ligado: true,
            aparelhos: [("Fones sem fio", true, true), ("Caixa da sala", false, true), ("Mouse", true, false)]
                .map(|(n, conectado, de_som)| Aparelho { id: n.into(), nome: n.into(), conectado, de_som })
                .into(),
        }),
    }
}
fn bandeja(n: usize) -> Vec<IconeBandeja> {
    (0..n)
        .map(|i| IconeBandeja {
            id: format!("b{i}"),
            dica: ["Nuvem\nTudo em dia", "Antivírus", "Teclado", "Mensagens: 3 novas"][i % 4].into(),
            icone: (i != 4).then(|| figura(CORES[(i + 2) % 6], 32, [16.0, 7.0][i % 2])),
        })
        .collect()
}
fn avisos(n: usize) -> Vec<Aviso> {
    let longo = "Um texto comprido para ver como ele quebra em linhas: a reunião mudou de sala, o café é no segundo andar e quem puder leve o caderno, porque o projetor está em manutenção até a semana que vem.";
    let v = [
        ("Correio", "Ana Exemplo", "O relatório ficou pronto. Pode olhar quando der?", "14:32"),
        ("Correio", "Equipe", longo, "13:05"),
        ("Agenda", "Dentista em 30 minutos", "", "11:00"),
        ("Mensagens", "Grupo da família", "Quem leva a sobremesa?", "10:41"),
        ("Correio", "Loja Fictícia", "Seu pedido saiu para entrega.", "24 de dez."),
    ];
    (0..n)
        .map(|i| (i, v[i % 5]))
        .map(|(i, (app, titulo, texto, hora))| Aviso { id: i as u32, app: app.into(), nome: app.into(), titulo: titulo.into(), texto: texto.into(), hora: hora.into() })
        .collect()
}

/// O retângulo da tela num PNG.
fn print(r: RECT, nome: &str) -> Result<()> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let tela = GetDC(None);
        let dc = CreateCompatibleDC(Some(tela));
        let b = CreateCompatibleBitmap(tela, w, h);
        let era = SelectObject(dc, b.into());
        let copiou = BitBlt(dc, 0, 0, w, h, Some(tela), r.left, r.top, SRCCOPY);
        SelectObject(dc, era);
        let mut i = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, tela);
        copiou?;
        // O PNG não aceita 32 bits sem alfa.
        let px: Vec<u8> = px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let pasta = std::env::temp_dir().join("doca-painel");
        let _ = std::fs::create_dir_all(&pasta);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(pasta.join(format!("{nome}.png")).as_os_str()), GENERIC_WRITE.0)?;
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

enum Passo {
    Espera(u64),
    /// Mensagem com o ponto no meio de uma peça, deslocado na horizontal.
    Em(u32, usize, &'static str, i32),
    /// Aponta e gira num lugar fixo da tela, no meio da lista de avisos.
    Roda(i16),
    Tecla(VIRTUAL_KEY),
    Print(&'static str),
    Faz(fn(&Painel, (i32, i32))),
}
use Passo::*;

fn clique(peca: &'static str) -> [Passo; 4] {
    [Em(WM_MOUSEMOVE, 0, peca, 0), Em(WM_LBUTTONDOWN, 0, peca, 0), Espera(60), Em(WM_LBUTTONUP, 0, peca, 0)]
}
fn abre(p: &Painel, aba: Aba, c: (i32, i32)) {
    let t = Instant::now();
    p.abrir(aba, (c.0, c.1, false));
    println!("abriu em {:?}", t.elapsed());
}

fn roteiro(cena: &str) -> Vec<Passo> {
    let controles_aberto = || Faz(|p, c| abre(p, Aba::Controles, c));
    let avisos_aberto = || Faz(|p, c| abre(p, Aba::Avisos, c));
    let mut v = vec![Espera(200)];
    match cena {
        "controles" => {
            v.extend([controles_aberto(), Espera(900), Print("controles"), Faz(|p, _| p.controles(&controles(3, false))), Espera(700), Print("sem-musica")]);
            v.extend(clique("SaidaAtual"));
            v.extend([Espera(700), Print("saidas")]);
            v.extend(clique("Saida(\"s1\")"));
            v.push(Espera(300));
        }
        // Descendo de uma barra no alto, já com o Wi-Fi.
        "alto" => v.extend([
            Faz(|p, c| {
                p.abrir(Aba::Controles, (c.0, 90, true));
                println!("abriu a lista: {}, de novo: {}", p.mostrar_wifi(), p.mostrar_wifi());
            }),
            Espera(900),
            Faz(|p, _| println!("{:?}", p.janela().1)),
            Print("alto"),
        ]),
        "sem-fio" => {
            v.extend([controles_aberto(), Espera(900)]);
            v.extend(clique("Abrir(Wifi)"));
            v.extend([Espera(700), Print("wifi")]);
            v.extend(clique("Rede(\"Escritório\")"));
            v.extend(clique("Abrir(Bluetooth)"));
            v.extend([Espera(700), Print("bluetooth")]);
            v.extend(clique("Aparelho(\"Caixa da sala\")"));
            v.extend(clique("Ligar(Bluetooth)"));
            v.extend([Espera(700), Print("desligado")]);
        }
        "programas" => v.extend([
            Faz(|p, _| p.controles(&controles(8, true))),
            Faz(|p, _| p.bandeja(&bandeja(14))),
            controles_aberto(),
            Espera(900),
            Em(WM_MOUSEMOVE, 0, "Icone(\"b3\")", 0),
            Espera(400),
            Print("programas"),
            Em(WM_MOUSEWHEEL, (-240i16 as u16 as usize) << 16, "Programa(\"p1\")", -115),
            Espera(700),
            Print("programas-rolado"),
        ]),
        "avisos" => {
            v.extend([avisos_aberto(), Espera(900), Print("avisos")]);
            v.extend(clique("Tirar(1)"));
            v.extend(clique("MesDepois"));
            v.extend([Em(WM_MOUSEWHEEL, (-360i16 as u16 as usize) << 16, "Grupo(\"Correio\")", 0), Espera(600), Print("avisos-rolado")]);
            v.extend(clique("Mes"));
            v.extend(clique("Limpar"));
            v.extend([Faz(|p, _| p.avisos(Some(&[]))), Espera(700), Print("avisos-vazio"), Faz(|p, _| p.avisos(None)), Espera(700), Print("avisos-negado")]);
            v.extend(clique("Permitir"));
            v.push(Espera(500));
        }
        // Dois dentes da roda separados, seis seguidos, e um deslize de touchpad com a inércia; o ponteiro não sai do lugar.
        "rola" => {
            v.extend([avisos_aberto(), Espera(1000), Roda(0), Espera(300)]);
            let roda = Roda;
            v.extend([roda(-120), Espera(500), roda(-120), Espera(500)]);
            (0..6).for_each(|_| v.extend([roda(-120), Espera(60)]));
            v.push(Espera(600));
            (0..60).for_each(|i| v.extend([roda(((40.0 * 0.94f32.powi(i)) as i16).max(1)), Espera(5)]));
            v.push(Espera(700));
        }
        "troca" => {
            v.extend([controles_aberto(), Espera(700)]);
            v.extend(clique("Aba(Avisos)"));
            v.extend([Espera(700), Print("troca")]);
            v.extend(clique("Aba(Controles)"));
            v.extend([Espera(600), Faz(|p, _| p.refazer()), Espera(700), Print("refeito")]);
        }
        "arraste" => {
            v.extend([controles_aberto(), Espera(700), Em(WM_LBUTTONDOWN, 0, "Ctl(Volume)", 0)]);
            for i in 0..100 {
                v.extend([Em(WM_MOUSEMOVE, 1, "Ctl(Volume)", i - 40), Espera(10)]);
                if i % 20 == 10 {
                    // O estado velho, com outra coisa mudada para não ser igual ao anterior.
                    v.push(Faz(|p, _| {
                        let mut c = controles(3, true);
                        c.brilho = Some(0.1 + (Instant::now().elapsed().subsec_nanos() % 7) as f32 / 10.0);
                        p.controles(&c)
                    }));
                }
            }
            v.extend([Print("arraste"), Em(WM_LBUTTONUP, 0, "Ctl(Volume)", 59), Espera(1100)]);
            v.extend([Em(WM_LBUTTONDOWN, 0, "Ctl(Tempo)", 0), Em(WM_MOUSEMOVE, 1, "Ctl(Tempo)", 40), Espera(50), Em(WM_LBUTTONUP, 0, "Ctl(Tempo)", 40), Espera(300)]);
            v.extend([Em(WM_MOUSEWHEEL, 120 << 16, "Ctl(Brilho)", 0), Espera(300)]);
        }
        "teclado" => {
            v.extend([controles_aberto(), Espera(500), Tecla(VK_TAB), Tecla(VK_TAB), Tecla(VK_DOWN), Tecla(VK_DOWN), Espera(300), Tecla(VK_DOWN), Espera(400), Print("teclado")]);
            v.extend([Tecla(VK_RIGHT), Tecla(VK_SPACE), Espera(300), Tecla(VK_ESCAPE), Espera(500)]);
        }
        "bandeja" => {
            v.extend([controles_aberto(), Espera(600)]);
            v.extend(clique("Icone(\"b1\")"));
            v.extend([Em(WM_LBUTTONDBLCLK, 0, "Icone(\"b1\")", 0), Em(WM_LBUTTONUP, 0, "Icone(\"b1\")", 0), Espera(100)]);
            v.extend([Em(WM_RBUTTONDOWN, 0, "Icone(\"b2\")", 0), Em(WM_RBUTTONUP, 0, "Icone(\"b2\")", 0), Espera(300)]);
            v.extend(clique("Atalho(1)"));
            v.push(Espera(500));
        }
        "iguais" => v.extend([
            controles_aberto(),
            Espera(700),
            Faz(|p, _| {
                p.controles(&Controles { musica: None, ..controles(3, true) });
                let antes = p.pinturas();
                for _ in 0..200 {
                    p.controles(&Controles { musica: None, ..controles(3, true) });
                    p.bandeja(&bandeja(6));
                    p.avisos(Some(&avisos(9)));
                }
                println!("pinturas em 600 chamadas iguais: {}", p.pinturas() - antes);
                p.controles(&Controles { musica: None, brilho: Some(0.3), ..controles(3, true) });
                println!("pinturas ao mudar so o brilho: {}", p.pinturas() - antes);
            }),
            Espera(300),
            Faz(|p, _| {
                p.fechar();
                p.fechar();
            }),
            Espera(500),
            Faz(|p, _| println!("aberto depois de fechar: {:?}", p.aberto())),
        ]),
        // Um "programa" que toma o foco dentro da própria ação, como o menu de um ícone; depois, Esc.
        "foco" => v.extend([
            controles_aberto(),
            Espera(500),
            Faz(|p, _| println!("na frente de verdade: {}", unsafe { GetForegroundWindow() }.0 as isize == p.janela().0)),
            Em(WM_RBUTTONDOWN, 0, "Icone(\"b1\")", 0),
            Em(WM_RBUTTONUP, 0, "Icone(\"b1\")", 0),
            Espera(400),
            Faz(|p, _| println!("aberto depois de perder o foco: {:?}", p.aberto())),
            controles_aberto(),
            Espera(400),
            Tecla(VK_ESCAPE),
            Espera(400),
        ]),
        _ => v.push(controles_aberto()),
    }
    v
}

fn main() -> Result<()> {
    let arg = |n| std::env::args().nth(n);
    let segundos: f32 = arg(1).and_then(|s| s.parse().ok()).unwrap_or(6.0);
    let cena = arg(2).unwrap_or_default();
    let escuro = arg(3).map(|t| t == "escuro");
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Tem de viver tanto quanto a thread.
        let _fila = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_idioma::do_exemplo());
        let inicio = Instant::now();
        let painel = Painel::novo(
            &gfx,
            Rc::new({
                let toma = cena == "foco";
                move |a| {
                    println!("{:>5} {a:?}", inicio.elapsed().as_millis());
                    if toma && matches!(a, AcaoPainel::Bandeja(..)) {
                        if let Ok(w) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("Teste da Doca"), WS_POPUP | WS_VISIBLE, 0, 0, 1, 1, None, None, None, None) {
                            println!("outra janela na frente: {}", SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w);
                        }
                    }
                }
            }),
        )?;
        println!("novo em {:?}", inicio.elapsed());
        let simula = !matches!(cena.as_str(), "" | "foco");
        painel.forcar(escuro, simula);
        painel.controles(&controles(3, true));
        painel.bandeja(&bandeja(6));
        painel.avisos(Some(&avisos(9)));
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m).ok()?;
        // Onde a ilha da direita ficaria, com a barra real no lugar dela.
        let canto = (m.rcWork.right - 14, m.rcWork.bottom - 10);

        let mut passos: VecDeque<Passo> = roteiro(&cena).into();
        let mut livre = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut msg = MSG::default();
        while inicio.elapsed().as_secs_f32() < segundos && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            // O ponteiro de verdade está longe, então o Windows avisa a saída logo depois de cada movimento simulado.
            if !(simula && msg.message == WM_MOUSELEAVE) {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while Instant::now() >= livre {
                let Some(p) = passos.pop_front() else { break };
                let (w, r) = painel.janela();
                let w = Some(HWND(w as _));
                match p {
                    Espera(ms) => livre = Instant::now() + Duration::from_millis(ms),
                    Em(msg, wp, peca, dx) => {
                        let Some((x, y)) = painel.meio(peca) else {
                            println!("sem {peca}");
                            continue;
                        };
                        // A roda fala em coordenadas da tela, não da janela.
                        let (x, y) = if msg == WM_MOUSEWHEEL { (x + dx + r.left, y + r.top) } else { (x + dx, y) };
                        PostMessageW(w, msg, WPARAM(wp), LPARAM((x as u16 as isize) | (y as u16 as isize) << 16))?;
                        livre = Instant::now() + Duration::from_millis(5);
                    }
                    Roda(d) => {
                        let Some((x, y)) = painel.meio("Limpar") else { continue };
                        let ponto = |x: i32, y: i32| LPARAM((x as u16 as isize) | (y as u16 as isize) << 16);
                        let (x, y) = (x - 60, y + 160);
                        if d == 0 {
                            PostMessageW(w, WM_MOUSEMOVE, WPARAM(0), ponto(x, y))?;
                        } else {
                            PostMessageW(w, WM_MOUSEWHEEL, WPARAM((d as u16 as usize) << 16), ponto(x + r.left, y + r.top))?;
                        }
                    }
                    Tecla(k) => {
                        PostMessageW(w, WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(0))?;
                        livre = Instant::now() + Duration::from_millis(30);
                    }
                    Print(nome) => print(r, &format!("{nome}{}", if escuro == Some(false) { "-claro" } else { "" }))?,
                    Faz(f) => f(&painel, canto),
                }
            }
            if passos.is_empty() && !cena.is_empty() && Instant::now() >= livre {
                break;
            }
        }
        println!("fim, pinturas {}", painel.pinturas());
    }
    Ok(())
}
