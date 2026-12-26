//! A área de transferência: o que se aceita dela, quem avisa que mudou e como se põe algo lá.
use crate::historico::{caminhos, Item, Novo, Tipo, MAX_ITEM, MAX_LISTA};
use crate::imagem;
use crate::segredo::Segredo;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// Os formatos que só têm nome. Zero se o Windows não deu um número.
#[derive(Clone, Copy)]
pub struct Nomes {
    /// Dois jeitos de dizer "isto não é para guardar".
    excluir: u32,
    ignorar: u32,
    /// Vale 0 para "não guarde".
    historico: u32,
    nuvem: u32,
    png: u32,
}

impl Nomes {
    pub fn novos() -> Nomes {
        let n = |s: PCWSTR| unsafe { RegisterClipboardFormatW(s) };
        Nomes {
            excluir: n(w!("ExcludeClipboardContentFromMonitorProcessing")),
            ignorar: n(w!("Clipboard Viewer Ignore")),
            historico: n(w!("CanIncludeInClipboardHistory")),
            nuvem: n(w!("CanUploadToCloudClipboard")),
            png: n(w!("PNG")),
        }
    }
}

/// O que se lê dela; nos testes, uma de mentira.
pub trait Area {
    fn formatos(&self) -> Result<Vec<u32>>;
    /// Com `folga` bytes zerados na frente. Erro também se passar de `limite`.
    fn ler(&self, formato: u32, folga: usize, limite: usize) -> Result<Segredo>;
}

/// `None` para o que não se guarda. Na dúvida, não guarda.
pub fn colher(a: &impl Area, n: &Nomes) -> Option<(Tipo, Segredo)> {
    if [n.excluir, n.ignorar, n.historico].contains(&0) {
        return None;
    }
    let formatos = a.formatos().ok()?;
    let tem = |f: u32| f != 0 && formatos.contains(&f);
    if tem(n.excluir) || tem(n.ignorar) {
        return None;
    }
    if tem(n.historico) && a.ler(n.historico, 0, 64).ok()?.first_chunk().is_none_or(|v: &[u8; 4]| *v == [0; 4]) {
        return None;
    }
    if tem(CF_HDROP) {
        let d = a.ler(CF_HDROP, 0, MAX_LISTA).ok()?;
        return (!caminhos(&d).is_empty()).then_some((Tipo::Arquivos, d));
    }
    if tem(CF_UNICODETEXT) {
        let d = a.ler(CF_UNICODETEXT, 0, MAX_ITEM + 2).ok()?;
        let letras = d.as_chunks::<2>().0;
        let fim = letras.iter().position(|c| *c == [0, 0]).unwrap_or(letras.len());
        let branco = |c: &[u8; 2]| char::from_u32(u16::from_le_bytes(*c) as u32).is_some_and(char::is_whitespace);
        if !letras[..fim].iter().all(branco) {
            return Some((Tipo::Texto, if fim * 2 == d.len() { d } else { Segredo::novo(d[..fim * 2].to_vec()) }));
        }
    }
    if tem(n.png) {
        return a.ler(n.png, 0, MAX_ITEM).ok().map(|d| (Tipo::Png, d));
    }
    if tem(CF_DIB) {
        let mut d = a.ler(CF_DIB, imagem::CABECALHO, MAX_ITEM - imagem::CABECALHO).ok()?;
        imagem::cabecalho(d.mexer())?;
        return Some((Tipo::Bmp, d));
    }
    None
}

/// Mede e faz a miniatura; `None` se a imagem não abre.
pub fn preparar(tipo: Tipo, dados: Segredo) -> Option<Novo> {
    let (medida, miniatura) = match tipo {
        Tipo::Png | Tipo::Bmp => {
            let (medida, m) = imagem::miniatura(&dados)?;
            (medida, Some(m))
        }
        _ => ((0, 0), None),
    };
    Some(Novo { tipo, dados, miniatura, medida })
}

/// A de verdade, aberta. Fecha ao sair do escopo.
struct Aberta;

impl Aberta {
    /// Outro programa pode estar com ela por uns instantes.
    fn abrir(dono: HWND) -> Option<Aberta> {
        (0..12).find_map(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            unsafe { OpenClipboard(Some(dono)) }.ok().map(|_| Aberta)
        })
    }
}
impl Drop for Aberta {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
impl Area for Aberta {
    fn formatos(&self) -> Result<Vec<u32>> {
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
    fn ler(&self, formato: u32, folga: usize, limite: usize) -> Result<Segredo> {
        unsafe {
            let h = HGLOBAL(GetClipboardData(formato)?.0);
            let n = GlobalSize(h);
            if n == 0 || n > limite {
                return Err(E_BOUNDS.into());
            }
            let p = GlobalLock(h) as *const u8;
            if p.is_null() {
                return Err(Error::from_thread());
            }
            let mut v = Vec::with_capacity(folga + n);
            v.resize(folga, 0);
            v.extend_from_slice(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(h);
            Ok(Segredo::novo(v))
        }
    }
}

fn por_formato(formato: u32, pedacos: &[&[u8]]) -> Result<()> {
    unsafe {
        let n: usize = pedacos.iter().map(|p| p.len()).sum();
        let h = GlobalAlloc(GMEM_MOVEABLE, n)?;
        let p = GlobalLock(h) as *mut u8;
        let posto = if p.is_null() {
            Err(Error::from_thread())
        } else {
            let mut em = 0;
            for b in pedacos {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(em), b.len());
                em += b.len();
            }
            let _ = GlobalUnlock(h);
            SetClipboardData(formato, Some(HANDLE(h.0)))
        };
        // Se deu certo, a memória passou a ser do Windows.
        posto.map(|_| ()).inspect_err(|_| {
            let _ = GlobalFree(Some(h));
        })
    }
}

/// Folga sobre uma tela 5K; são 80 MB descomprimidos, duas vezes.
const PIXELS_DO_DIB: u64 = 20_000_000;

/// Copia de novo. Quem vigia sabe que foi a Doca porque `dono` fica sendo o dono.
pub fn por(dono: HWND, n: &Nomes, item: &Item) -> bool {
    let d = &item.novo.dados;
    // Antes de abrir: decodificar demora, e os outros esperariam.
    // Isto é na thread da janela: acima do limite vai só o PNG.
    let cabe = item.novo.medida.0 as u64 * item.novo.medida.1 as u64 <= PIXELS_DO_DIB;
    let dib = if item.novo.tipo == Tipo::Png && cabe { imagem::para_dib(d) } else { None };
    let Some(_aberta) = Aberta::abrir(dono) else { return false };
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }
    // Já esteve lá uma vez: não vai de novo para o histórico do Windows nem para a nuvem. Primeiro que tudo,
    // para nunca haver conteúdo sem a marca.
    for f in [n.historico, n.nuvem] {
        if f == 0 || por_formato(f, &[&[0; 4]]).is_err() {
            return false;
        }
    }
    match item.novo.tipo {
        Tipo::Texto => por_formato(CF_UNICODETEXT, &[d, &[0, 0]]),
        Tipo::Arquivos => por_formato(CF_HDROP, &[d]),
        Tipo::Bmp => por_formato(CF_DIB, &[&d[imagem::CABECALHO..]]),
        Tipo::Png => {
            let png = por_formato(n.png, &[d]);
            dib.map_or(png, |b| por_formato(CF_DIB, &[&b]))
        }
    }
    .is_ok()
}

/// Enquanto existir, o que for copiado chega. Numa thread só dela: o programa que copiou pode demorar a
/// entregar, e isso não pode travar a barra.
pub struct Vigia {
    janela: isize,
    pub chegam: Receiver<Novo>,
}

struct Posto {
    nomes: Nomes,
    manda: Sender<Novo>,
    avisa: isize,
    mensagem: u32,
}

thread_local! {
    static POSTO: RefCell<Option<Posto>> = const { RefCell::new(None) };
}

impl Vigia {
    /// Cada item posto em `chegam` é seguido de `mensagem` para `avisa`.
    pub fn novo(avisa: HWND, mensagem: u32) -> Result<Vigia> {
        let (diz, ouve) = channel();
        let (manda, chegam) = channel();
        let avisa = avisa.0 as isize;
        std::thread::spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            POSTO.set(Some(Posto { nomes: Nomes::novos(), manda, avisa, mensagem }));
            let feita = criar();
            let deu = feita.is_ok();
            let _ = diz.send(feita.map(|h| h.0 as isize));
            let mut m = MSG::default();
            while deu && GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            POSTO.take();
            if com {
                CoUninitialize();
            }
        });
        let janela = ouve.recv().map_err(|_| Error::from(E_FAIL))??;
        Ok(Vigia { janela, chegam })
    }
}

impl Drop for Vigia {
    /// Não espera: se a thread estiver no meio de uma leitura, o que ela trouxer não tem mais para onde ir e é
    /// apagado lá mesmo.
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.janela as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn criar() -> Result<HWND> {
    let modulo = HINSTANCE::from(GetModuleHandleW(None)?);
    let classe = WNDCLASSW { lpfnWndProc: Some(processar), hInstance: modulo, lpszClassName: w!("DocaCopiadosVigia"), ..Default::default() };
    // Zero na segunda vez; se for outro erro, criar a janela falha.
    RegisterClassW(&classe);
    let h = CreateWindowExW(WINDOW_EX_STYLE(0), classe.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(modulo), None)?;
    AddClipboardFormatListener(h).inspect_err(|_| {
        let _ = DestroyWindow(h);
    })?;
    Ok(h)
}

unsafe extern "system" fn processar(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            POSTO.with_borrow(|p| {
                let Some(p) = p else { return };
                let colhido = {
                    let Some(a) = Aberta::abrir(h) else { return };
                    // O que a própria janela pôs para colar.
                    if GetClipboardOwner().is_ok_and(|d| d.0 as isize == p.avisa) {
                        return;
                    }
                    colher(&a, &p.nomes)
                };
                if let Some(novo) = colhido.and_then(|(t, d)| preparar(t, d)) {
                    if p.manda.send(novo).is_ok() {
                        let _ = PostMessageW(Some(HWND(p.avisa as _)), p.mensagem, WPARAM(0), LPARAM(0));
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
#[path = "area_testes.rs"]
mod testes;
