//! `copiados [segundos=6] [claro|escuro] [cheio|vazio|desligado] [roteiro]`. Mostra itens inventados e encerra
//! sozinho; não lê nem muda a área de transferência. Passos do roteiro, separados por espaço: um número espera
//! tantos ms; t=texto digita; k=40 aperta a tecla; h=16 manda o caractere (16 é Ctrl+P); m=200x200, c=200x200 e
//! d=200x200 movem, clicam e clicam com o direito; r=-120 gira a roda; a abre; f fecha; z refaz; x volta a proteger; p=nome fotografa só o
//! retângulo da janela em %TEMP%\doca-copiados. Tudo vai só para as janelas daqui.
use doca_copiados::{Copiados, Ficticio};
use doca_tipos::Imagem;
use smooth_compose::Gfx;
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::rect;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::*;

fn paisagem(gfx: &Gfx) -> Result<Ficticio> {
    let bgra = gfx.offscreen(1280, 720, 1.0, |p| {
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x2b3a7a)), (0.6, rgb(0xe88a6a)), (1.0, rgb(0xf6d08a))], false);
        p.circle(860.0, 430.0, 90.0, rgb(0xfff1c4));
        p.circle(300.0, 1050.0, 560.0, rgb(0x3b3560));
        p.circle(1050.0, 1180.0, 620.0, rgb(0x2a2748));
    })?;
    Ok(Ficticio::Imagem(Imagem { largura: 1280, altura: 720, bgra }))
}
fn icone(gfx: &Gfx) -> Result<Ficticio> {
    let bgra = gfx.offscreen(48, 48, 1.0, |p| {
        p.fill(p.area(), 0.0, Color::WHITE);
        p.fill(rect(8.0, 8.0, 32.0, 32.0), 9.0, rgb(0x2fa56a));
    })?;
    Ok(Ficticio::Imagem(Imagem { largura: 48, altura: 48, bgra }))
}

fn itens(gfx: &Gfx) -> Result<Vec<(Ficticio, u64, bool)>> {
    use Ficticio::*;
    let mut v = vec![
        (Texto("Oi, Marina! Consegue me mandar a versão final do cardápio até quinta? Aí eu já deixo a gráfica avisada e a gente fecha tudo na sexta."), 0, false),
        (paisagem(gfx)?, 5, false),
        (Texto("https://exemplo.com.br/receitas/bolo-de-cenoura-com-cobertura-de-chocolate?porcoes=12&forno=eletrico"), 12, false),
        (Arquivos(&[r"C:\Exemplo\Viagem\Roteiro de Salvador.docx"]), 31, false),
        (Texto("Rua das Laranjeiras, 120, apto. 42"), 64, true),
        (Texto("fn main() {\n    println!(\"olá\");\n}"), 95, false),
        (Arquivos(&[r"C:\Exemplo\praia.jpg", r"C:\Exemplo\farol.jpg", r"C:\Exemplo\feira de São Joaquim.jpg"]), 130, false),
        (icone(gfx)?, 180, false),
        (Texto("Leite, ovos, farinha, fermento"), 200, true),
    ];
    let mais = ["Reunião remarcada para as 15h", "42", "Obrigado, até amanhã!", "#2fa56a", "Capítulo 3: a travessia", "Sala 204, bloco B"];
    v.extend(mais.into_iter().zip(210..).map(|(s, m)| (Texto(s), m, false)));
    Ok(v)
}

/// O fundo colorido, que também é a janela onde se cola: só conta que o Ctrl+V chegou.
unsafe extern "system" fn quadro(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN if w.0 == 0x56 => println!("a outra janela recebeu V, com Ctrl: {}", GetKeyState(VK_CONTROL.0 as i32) < 0),
        WM_SETFOCUS => println!("a outra janela recebeu o foco"),
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            for (i, c) in [0x6A3FF2u32, 0xF0F0F0, 0x2E9E6A, 0x202020, 0xE08A30, 0xB04AD0].into_iter().cycle().take(18).enumerate() {
                let b = CreateSolidBrush(COLORREF(c));
                FillRect(dc, &RECT { left: i as i32 * 60, top: 0, right: i as i32 * 60 + 60, bottom: 2000 }, b);
                let _ = DeleteObject(b.into());
            }
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}

/// Um BMP com o que está no retângulo da janela.
unsafe fn fotografar(janela: HWND, nome: &str) -> Result<()> {
    let mut r = RECT::default();
    GetWindowRect(janela, &mut r)?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let tela = GetDC(None);
    let dc = CreateCompatibleDC(Some(tela));
    let cab = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let b = CreateDIBSection(Some(tela), &BITMAPINFO { bmiHeader: cab, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let antes = SelectObject(dc, b.into());
    BitBlt(dc, 0, 0, w, h, Some(tela), r.left, r.top, SRCCOPY)?;
    let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
    let mut v = b"BM".to_vec();
    for n in [54 + px.len() as u32, 0, 54, 40, w as u32, h as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        v.extend(n.to_le_bytes());
    }
    v.extend(px);
    SelectObject(dc, antes);
    let _ = (DeleteObject(b.into()), DeleteDC(dc), ReleaseDC(None, tela));
    let pasta = std::env::temp_dir().join("doca-copiados");
    if let Err(e) = std::fs::create_dir_all(&pasta).and_then(|_| std::fs::write(pasta.join(format!("{nome}.bmp")), v)) {
        println!("não gravou: {e}");
    }
    Ok(())
}

fn passo(p: &str, janela: HWND, tela: &Copiados, fundo: i32) -> Result<Duration> {
    let mandar = |m: u32, w: usize, l: isize| unsafe { PostMessageW(Some(janela), m, WPARAM(w), LPARAM(l)) };
    let (tipo, valor) = p.split_once('=').unwrap_or((p, ""));
    let ponto = || valor.split_once('x').and_then(|(x, y)| Some(y.parse::<isize>().ok()? << 16 | x.parse::<isize>().ok()?)).unwrap_or(0);
    match tipo {
        "t" => valor.encode_utf16().try_for_each(|u| mandar(WM_CHAR, u as usize, 1))?,
        "k" => mandar(WM_KEYDOWN, valor.parse().unwrap_or(0), 1)?,
        "h" => mandar(WM_CHAR, valor.parse().unwrap_or(0), 1)?,
        "m" => mandar(WM_MOUSEMOVE, 0, ponto())?,
        "c" => mandar(WM_LBUTTONDOWN, 1, ponto()).and_then(|_| mandar(WM_LBUTTONUP, 0, ponto()))?,
        "d" => mandar(WM_RBUTTONUP, 0, ponto())?,
        "r" => mandar(WM_MOUSEWHEEL, (valor.parse::<i16>().unwrap_or(0) as u16 as usize) << 16, 0)?,
        "a" => {
            let t = Instant::now();
            tela.abrir(fundo);
            println!("abrir: {:?}, com o foco: {}", t.elapsed(), unsafe { GetForegroundWindow() } == janela);
        }
        "f" => tela.fechar(),
        "z" => tela.refazer(),
        "x" => unsafe { SetWindowDisplayAffinity(janela, WDA_EXCLUDEFROMCAPTURE)? },
        "p" if tela.aberto() => unsafe { fotografar(janela, valor)? },
        "p" => println!("{valor}: a janela já estava fechada"),
        _ => return Ok(Duration::from_millis(p.parse().unwrap_or(0))),
    }
    Ok(Duration::ZERO)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let segundos: f32 = arg(0).parse().unwrap_or(6.0);
    let mut passos = arg(3).split_whitespace().peekable();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // Precisa durar tanto quanto a thread: sem a fila o compositor para.
        let _fila = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_idioma::do_exemplo());
        let tela = Copiados::novo(&gfx)?;
        let janela = FindWindowW(w!("DocaCopiados"), None)?;
        let mut protegida = 0;
        GetWindowDisplayAffinity(janela, &mut protegida)?;
        println!("fora de gravações: {}", protegida == WDA_EXCLUDEFROMCAPTURE.0);
        tela.demonstrar(arg(1) != "claro", arg(2) != "desligado", if matches!(arg(2), "" | "cheio") { itens(&gfx)? } else { vec![] })?;

        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let fundo = h - 140;
        let c = WNDCLASSW { lpfnWndProc: Some(quadro), lpszClassName: w!("DocaCopiadosQuadro"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&c);
        let atras = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.lpszClassName, w!("Fundo de teste"), WS_POPUP | WS_VISIBLE, w / 2 - 360, fundo - 720, 720, 800, None, None, None, None)?;
        let _ = SetForegroundWindow(atras);
        let _ = UpdateWindow(atras);
        // Para o fundo chegar à tela antes da foto.
        std::thread::sleep(Duration::from_millis(80));
        passo("a", janela, &tela, fundo)?;

        let fim = Instant::now() + Duration::from_secs_f32(segundos);
        let mut proximo = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut m = MSG::default();
        while Instant::now() < fim && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while Instant::now() >= proximo && passos.peek().is_some() {
                proximo = Instant::now() + passo(passos.next().unwrap_or(""), janela, &tela, fundo)?;
            }
        }
    }
    Ok(())
}
