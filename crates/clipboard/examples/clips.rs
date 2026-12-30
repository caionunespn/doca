//! `copiados [segundos=6] [claro|escuro] [cheio|vazio|desligado] [roteiro]`. Shows made-up items and exits
//! on its own; neither reads nor changes the clipboard. Script steps, separated by spaces: a number waits
//! that many ms; t=texto types; k=40 presses the key; h=16 sends the character (16 is Ctrl+P); m=200x200, c=200x200 and
//! d=200x200 move, click and right-click; r=-120 turns the wheel; a opens; f closes; z redoes; x turns protection back on; p=nome captures only the
//! window rectangle into %TEMP%\doca-copiados. Everything goes only to the windows here.
use doca_clipboard::{Clips, Fictitious};
use doca_types::Image;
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

fn landscape(gfx: &Gfx) -> Result<Fictitious> {
    let bgra = gfx.offscreen(1280, 720, 1.0, |p| {
        p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x2b3a7a)), (0.6, rgb(0xe88a6a)), (1.0, rgb(0xf6d08a))], false);
        p.circle(860.0, 430.0, 90.0, rgb(0xfff1c4));
        p.circle(300.0, 1050.0, 560.0, rgb(0x3b3560));
        p.circle(1050.0, 1180.0, 620.0, rgb(0x2a2748));
    })?;
    Ok(Fictitious::Image(Image { width: 1280, height: 720, bgra }))
}
fn icon(gfx: &Gfx) -> Result<Fictitious> {
    let bgra = gfx.offscreen(48, 48, 1.0, |p| {
        p.fill(p.area(), 0.0, Color::WHITE);
        p.fill(rect(8.0, 8.0, 32.0, 32.0), 9.0, rgb(0x2fa56a));
    })?;
    Ok(Fictitious::Image(Image { width: 48, height: 48, bgra }))
}

fn items(gfx: &Gfx) -> Result<Vec<(Fictitious, u64, bool)>> {
    use Fictitious::*;
    let mut v = vec![
        (Text("Oi, Marina! Consegue me mandar a versão final do cardápio até quinta? Aí eu já deixo a gráfica avisada e a gente fecha tudo na sexta."), 0, false),
        (landscape(gfx)?, 5, false),
        (Text("https://exemplo.com.br/receitas/bolo-de-cenoura-com-cobertura-de-chocolate?porcoes=12&forno=eletrico"), 12, false),
        (Files(&[r"C:\Exemplo\Viagem\Roteiro de Salvador.docx"]), 31, false),
        (Text("Rua das Laranjeiras, 120, apto. 42"), 64, true),
        (Text("fn main() {\n    println!(\"olá\");\n}"), 95, false),
        (Files(&[r"C:\Exemplo\praia.jpg", r"C:\Exemplo\farol.jpg", r"C:\Exemplo\feira de São Joaquim.jpg"]), 130, false),
        (icon(gfx)?, 180, false),
        (Text("Leite, ovos, farinha, fermento"), 200, true),
    ];
    let more = ["Reunião remarcada para as 15h", "hsl(220, 100%, 61%)", "Obrigado, até amanhã!", "#2fa56a", "Capítulo 3: a travessia", "Sala 204, bloco B"];
    v.extend(more.into_iter().zip(210..).map(|(s, m)| (Text(s), m, false)));
    Ok(v)
}

/// The colorful background, which is also the window pasted into: it only reports that Ctrl+V arrived.
unsafe extern "system" fn quad(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN if w.0 == 0x56 => println!("the other window got V, with Ctrl: {}", GetKeyState(VK_CONTROL.0 as i32) < 0),
        WM_SETFOCUS => println!("the other window got the focus"),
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

/// A BMP with what is in the window rectangle.
unsafe fn take_photo(window: HWND, name: &str) -> Result<()> {
    let mut r = RECT::default();
    GetWindowRect(window, &mut r)?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    let head = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let b = CreateDIBSection(Some(screen), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let before = SelectObject(dc, b.into());
    BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY)?;
    let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
    let mut v = b"BM".to_vec();
    for n in [54 + px.len() as u32, 0, 54, 40, w as u32, h as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        v.extend(n.to_le_bytes());
    }
    v.extend(px);
    SelectObject(dc, before);
    let _ = (DeleteObject(b.into()), DeleteDC(dc), ReleaseDC(None, screen));
    let folder = std::env::temp_dir().join("doca-copiados");
    if let Err(e) = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(folder.join(format!("{name}.bmp")), v)) {
        println!("didn't save: {e}");
    }
    Ok(())
}

fn step(p: &str, window: HWND, screen: &Clips, background: i32) -> Result<Duration> {
    let send_to = |m: u32, w: usize, l: isize| unsafe { PostMessageW(Some(window), m, WPARAM(w), LPARAM(l)) };
    let (kind, value) = p.split_once('=').unwrap_or((p, ""));
    let point = || value.split_once('x').and_then(|(x, y)| Some(y.parse::<isize>().ok()? << 16 | x.parse::<isize>().ok()?)).unwrap_or(0);
    match kind {
        "t" => value.encode_utf16().try_for_each(|u| send_to(WM_CHAR, u as usize, 1))?,
        "k" => send_to(WM_KEYDOWN, value.parse().unwrap_or(0), 1)?,
        "h" => send_to(WM_CHAR, value.parse().unwrap_or(0), 1)?,
        "m" => send_to(WM_MOUSEMOVE, 0, point())?,
        "c" => send_to(WM_LBUTTONDOWN, 1, point()).and_then(|_| send_to(WM_LBUTTONUP, 0, point()))?,
        "d" => send_to(WM_RBUTTONUP, 0, point())?,
        "r" => send_to(WM_MOUSEWHEEL, (value.parse::<i16>().unwrap_or(0) as u16 as usize) << 16, 0)?,
        "a" => {
            let t = Instant::now();
            screen.open(background);
            println!("open: {:?}, with focus: {}", t.elapsed(), unsafe { GetForegroundWindow() } == window);
        }
        "f" => screen.close(),
        "z" => screen.rebuild(),
        "x" => unsafe { SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)? },
        "p" if screen.is_open() => unsafe { take_photo(window, value)? },
        "p" => println!("{value}: the window was already closed"),
        _ => return Ok(Duration::from_millis(p.parse().unwrap_or(0))),
    }
    Ok(Duration::ZERO)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let seconds: f32 = arg(0).parse().unwrap_or(6.0);
    let mut steps = arg(3).split_whitespace().peekable();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // Must live as long as the thread: without the queue the compositor stops.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(doca_i18n::for_example());
        let screen = Clips::fresh(&gfx)?;
        let window = FindWindowW(w!("DocaCopiados"), None)?;
        let mut protected = 0;
        GetWindowDisplayAffinity(window, &mut protected)?;
        println!("left out of recordings: {}", protected == WDA_EXCLUDEFROMCAPTURE.0);
        screen.demonstrate(arg(1) != "claro", arg(2) != "desligado", if matches!(arg(2), "" | "cheio") { items(&gfx)? } else { vec![] })?;

        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let background = h - 140;
        let c = WNDCLASSW { lpfnWndProc: Some(quad), lpszClassName: w!("DocaCopiadosQuadro"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&c);
        let behind = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, c.lpszClassName, w!("Fundo de teste"), WS_POPUP | WS_VISIBLE, w / 2 - 360, background - 720, 720, 800, None, None, None, None)?;
        let _ = SetForegroundWindow(behind);
        let _ = UpdateWindow(behind);
        // So the background reaches the screen before the shot.
        std::thread::sleep(Duration::from_millis(80));
        step("a", window, &screen, background)?;

        let end = Instant::now() + Duration::from_secs_f32(seconds);
        let mut next_item = Instant::now();
        SetTimer(None, 0, 10, None);
        let mut m = MSG::default();
        while Instant::now() < end && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while Instant::now() >= next_item && steps.peek().is_some() {
                next_item = Instant::now() + step(steps.next().unwrap_or(""), window, &screen, background)?;
            }
        }
    }
    Ok(())
}
