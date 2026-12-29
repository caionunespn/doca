//! A área de transferência: o que se aceita dela, quem avisa que mudou e como se põe algo lá.
use crate::capture::{self, Capture};
use crate::history::{paths, Fresh, Item, Kind, MAX_ITEM, MAX_LISTING};
use crate::image;
use crate::secret::Secret;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// Os formatos que só têm nome. Zero se o Windows não deu um número.
#[derive(Clone, Copy)]
pub struct Names {
    /// Dois jeitos de dizer "isto não é para guardar".
    exclude: u32,
    ignore_it: u32,
    /// Vale 0 para "não guarde".
    history: u32,
    cloud: u32,
    png: u32,
}

impl Names {
    pub fn fresh_ones() -> Names {
        let n = |s: PCWSTR| unsafe { RegisterClipboardFormatW(s) };
        Names {
            exclude: n(w!("ExcludeClipboardContentFromMonitorProcessing")),
            ignore_it: n(w!("Clipboard Viewer Ignore")),
            history: n(w!("CanIncludeInClipboardHistory")),
            cloud: n(w!("CanUploadToCloudClipboard")),
            png: n(w!("PNG")),
        }
    }
}

/// O que se lê dela; nos testes, uma de mentira.
pub trait Area {
    fn formats(&self) -> Result<Vec<u32>>;
    /// Com `gap` bytes zerados na frente. Erro também se passar de `limit`.
    fn read(&self, format_id: u32, gap: usize, limit: usize) -> Result<Secret>;
}

/// Os formatos que há, ou `None` se quem copiou não quer que se guarde. Na dúvida, não guarda.
fn allowed(a: &impl Area, n: &Names) -> Option<Vec<u32>> {
    if [n.exclude, n.ignore_it, n.history].contains(&0) {
        return None;
    }
    let formats = a.formats().ok()?;
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(n.exclude) || has(n.ignore_it) {
        return None;
    }
    if has(n.history) && a.read(n.history, 0, 64).ok()?.first_chunk().is_none_or(|v: &[u8; 4]| *v == [0; 4]) {
        return None;
    }
    Some(formats)
}

/// `None` para o que não se guarda.
pub fn harvest(a: &impl Area, n: &Names) -> Option<(Kind, Secret)> {
    let formats = allowed(a, n)?;
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(CF_HDROP) {
        let d = a.read(CF_HDROP, 0, MAX_LISTING).ok()?;
        return (!paths(&d).is_empty()).then_some((Kind::Files, d));
    }
    if has(CF_UNICODETEXT) {
        let d = a.read(CF_UNICODETEXT, 0, MAX_ITEM + 2).ok()?;
        let letters = d.as_chunks::<2>().0;
        let end = letters.iter().position(|c| *c == [0, 0]).unwrap_or(letters.len());
        let white = |c: &[u8; 2]| char::from_u32(u16::from_le_bytes(*c) as u32).is_some_and(char::is_whitespace);
        if !letters[..end].iter().all(white) {
            return Some((Kind::Text, if end * 2 == d.len() { d } else { Secret::fresh(d[..end * 2].to_vec()) }));
        }
    }
    picture_of(a, n, &formats, MAX_ITEM)
}

/// Maior que no histórico, porque só há uma por vez: a tela inteira em 5K, sem compressão, tem 59 MB.
const MAX_CAPTURE: usize = 64 << 20;

/// Só a imagem, mesmo que com ela venha um arquivo ou um texto.
fn harvest_image(a: &impl Area, n: &Names) -> Option<(Kind, Secret)> {
    picture_of(a, n, &allowed(a, n)?, MAX_CAPTURE)
}

fn picture_of(a: &impl Area, n: &Names, formats: &[u32], larger: usize) -> Option<(Kind, Secret)> {
    let has = |f: u32| f != 0 && formats.contains(&f);
    if has(n.png) {
        return a.read(n.png, 0, larger).ok().map(|d| (Kind::Png, d));
    }
    if has(CF_DIB) {
        let mut d = a.read(CF_DIB, image::HEADER, larger - image::HEADER).ok()?;
        image::header(d.stir())?;
        return Some((Kind::Bmp, d));
    }
    None
}

/// Mede e faz a miniatura; `None` se a imagem não abre.
pub fn prepare(kind: Kind, info_data: Secret) -> Option<Fresh> {
    let (measurement, thumbnail) = match kind {
        Kind::Png | Kind::Bmp => {
            let (measurement, m) = image::thumbnail(&info_data)?;
            (measurement, Some(m))
        }
        _ => ((0, 0), None),
    };
    Some(Fresh { kind, info_data, thumbnail, measurement })
}

/// A de verdade, aberta. Fecha ao sair do escopo.
struct Opened;

impl Opened {
    /// Outro programa pode estar com ela por uns instantes.
    fn open(owner: HWND) -> Option<Opened> {
        (0..12).find_map(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            unsafe { OpenClipboard(Some(owner)) }.ok().map(|_| Opened)
        })
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
impl Area for Opened {
    fn formats(&self) -> Result<Vec<u32>> {
        let (mut v, mut f) = (vec![], 0);
        unsafe {
            loop {
                SetLastError(ERROR_SUCCESS);
                f = EnumClipboardFormats(f);
                if f == 0 {
                    return GetLastError().ok().map(|_| v);
                }
                v.push(f);
            }
        }
    }
    fn read(&self, format_id: u32, gap: usize, limit: usize) -> Result<Secret> {
        unsafe {
            let h = HGLOBAL(GetClipboardData(format_id)?.0);
            let n = GlobalSize(h);
            if n == 0 || n > limit {
                return Err(E_BOUNDS.into());
            }
            let p = GlobalLock(h) as *const u8;
            if p.is_null() {
                return Err(Error::from_thread());
            }
            let mut v = Vec::with_capacity(gap + n);
            v.resize(gap, 0);
            v.extend_from_slice(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(h);
            Ok(Secret::fresh(v))
        }
    }
}

/// Uma cópia na memória que o Windows passa de um programa a outro.
pub fn global(fragments: &[&[u8]]) -> Result<HGLOBAL> {
    unsafe {
        let n: usize = fragments.iter().map(|p| p.len()).sum();
        let h = GlobalAlloc(GMEM_MOVEABLE, n)?;
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            let e = Error::from_thread();
            let _ = GlobalFree(Some(h));
            return Err(e);
        }
        let mut at_place = 0;
        for b in fragments {
            std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(at_place), b.len());
            at_place += b.len();
        }
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

fn by_format(format_id: u32, fragments: &[&[u8]]) -> Result<()> {
    unsafe {
        let h = global(fragments)?;
        // Se deu certo, a memória passou a ser do Windows.
        SetClipboardData(format_id, Some(HANDLE(h.0))).map(|_| ()).inspect_err(|_| {
            let _ = GlobalFree(Some(h));
        })
    }
}

/// Folga sobre uma tela 5K; são 80 MB descomprimidos, duas vezes.
pub const DIB_PIXELS: u64 = 20_000_000;

/// Copia de novo. Quem vigia sabe que foi a Doca porque `owner` fica sendo o dono.
pub fn put(owner: HWND, n: &Names, item: &Item) -> bool {
    let d = &item.fresh.info_data;
    // Antes de abrir: decodificar demora, e os outros esperariam.
    // Isto é na thread da janela: acima do limite vai só o PNG.
    let fits = item.fresh.measurement.0 as u64 * item.fresh.measurement.1 as u64 <= DIB_PIXELS;
    let dib = if item.fresh.kind == Kind::Png && fits { image::to_dib(d) } else { None };
    let Some(_opened) = Opened::open(owner) else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    // Já esteve lá uma vez: não vai de novo para o histórico do Windows nem para a nuvem. Primeiro que tudo,
    // para nunca haver conteúdo sem a marca.
    for f in [n.history, n.cloud] {
        if f == 0 || by_format(f, &[&[0; 4]]).is_err() {
            return false;
        }
    }
    match item.fresh.kind {
        Kind::Text => by_format(CF_UNICODETEXT, &[d, &[0, 0]]),
        Kind::Files => by_format(CF_HDROP, &[d]),
        Kind::Bmp => by_format(CF_DIB, &[&d[image::HEADER..]]),
        Kind::Png => {
            let png = by_format(n.png, &[d]);
            dib.map_or(png, |b| by_format(CF_DIB, &[&b]))
        }
    }
    .is_ok()
}

/// Põe um texto, em UTF-16 e sem o zero do fim, como uma cópia comum.
pub fn by_text(owner: HWND, text: &[u8]) -> bool {
    let Some(_opened) = Opened::open(owner) else { return false };
    let cloud = Names::fresh_ones().cloud;
    if cloud == 0 {
        return false;
    }
    // O texto de uma tela não vai para a nuvem. No histórico ele fica, como tudo que a pessoa copia.
    unsafe { EmptyClipboard() }.and_then(|_| by_format(cloud, &[&[0; 4]])).and_then(|_| by_format(CF_UNICODETEXT, &[text, &[0, 0]])).is_ok()
}

/// O que interessa a quem vigia. Muda com a vigia no ar.
#[derive(Default)]
pub struct Wants {
    pub keep: AtomicBool,
    pub take_capture: AtomicBool,
}

/// Enquanto existir, o que for copiado chega. Numa thread só dela: o programa que copiou pode demorar a
/// entregar, e isso não pode travar a barra.
pub struct Watcher {
    window: isize,
    pub arrive: Receiver<Fresh>,
    pub captures: Receiver<Capture>,
}

struct Rank {
    names: Names,
    wants: Arc<Wants>,
    commands: Sender<Fresh>,
    capture: Sender<Capture>,
    /// A última, em resumo: o mesmo programa às vezes avisa duas vezes da mesma cópia.
    last_one: Cell<Option<(Instant, u64)>>,
    tell: isize,
    message: u32,
}

/// Duas capturas iguais em menos que isto são o mesmo aviso.
const REPEATS: Duration = Duration::from_secs(2);

thread_local! {
    static RANK: RefCell<Option<Rank>> = const { RefCell::new(None) };
}

impl Watcher {
    /// Cada item posto em `arrive` ou em `captures` é seguido de `message` para `tell`.
    pub fn fresh(tell: HWND, message: u32, wants: Arc<Wants>) -> Result<Watcher> {
        let (says, listens) = channel();
        let (capture, captures) = channel();
        let (commands, arrive) = channel();
        let tell = tell.0 as isize;
        std::thread::spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            RANK.set(Some(Rank { names: Names::fresh_ones(), wants, commands, capture, last_one: Cell::new(None), tell, message }));
            let made_one = create();
            let worked = made_one.is_ok();
            let _ = says.send(made_one.map(|h| h.0 as isize));
            let mut m = MSG::default();
            while worked && GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            RANK.take();
            if com {
                CoUninitialize();
            }
        });
        let window = listens.recv().map_err(|_| Error::from(E_FAIL))??;
        Ok(Watcher { window, arrive, captures })
    }
}

impl Drop for Watcher {
    /// Não espera: se a thread estiver no meio de uma leitura, o que ela trouxer não tem mais para onde ir e é
    /// apagado lá mesmo.
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.window as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn create() -> Result<HWND> {
    let module = HINSTANCE::from(GetModuleHandleW(None)?);
    let class_name = WNDCLASSW { lpfnWndProc: Some(process_it), hInstance: module, lpszClassName: w!("DocaCopiadosVigia"), ..Default::default() };
    // Zero na segunda vez; se for outro erro, criar a janela falha.
    RegisterClassW(&class_name);
    let h = CreateWindowExW(WINDOW_EX_STYLE(0), class_name.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module), None)?;
    AddClipboardFormatListener(h).inspect_err(|_| {
        let _ = DestroyWindow(h);
    })?;
    Ok(h)
}

unsafe extern "system" fn process_it(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            RANK.with_borrow(|p| {
                let Some(p) = p else { return };
                let (keep, take_capture) = (p.wants.keep.load(Ordering::Relaxed), p.wants.take_capture.load(Ordering::Relaxed));
                // Antes de abrir, e sempre: a resposta também vale por ter sido apertada desde a última pergunta.
                let did_press = take_capture && capture::did_press();
                let (harvested, print) = {
                    let Some(a) = Opened::open(h) else { return };
                    // O que a própria janela pôs para colar.
                    if GetClipboardOwner().is_ok_and(|d| d.0 as isize == p.tell) {
                        return;
                    }
                    let print = take_capture && a.formats().is_ok_and(|f| capture::is_screenshot(capture::owner().as_deref(), did_press, &f));
                    (if keep { harvest(&a, &p.names) } else { None }, if print { harvest_image(&a, &p.names) } else { None })
                };
                if let Some((t, d)) = print {
                    let now = (Instant::now(), capture::digest(&d));
                    let repeated = p.last_one.replace(Some(now)).is_some_and(|u| u.1 == now.1 && now.0 - u.0 < REPEATS);
                    if let Some(c) = (!repeated).then(|| Capture::new_one(t, d)).flatten() {
                        if p.capture.send(c).is_ok() {
                            let _ = PostMessageW(Some(HWND(p.tell as _)), p.message, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                if let Some(fresh) = harvested.and_then(|(t, d)| prepare(t, d)) {
                    if p.commands.send(fresh).is_ok() {
                        let _ = PostMessageW(Some(HWND(p.tell as _)), p.message, WPARAM(0), LPARAM(0));
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = RemoveClipboardFormatListener(h);
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
