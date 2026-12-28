//! A captura de tela que acabou de ser feita: como reconhecer uma, a miniatura e o texto dela. Tudo só na memória.
use crate::area::{self, CF_DIB, PIXELS_DO_DIB};
use crate::historico::{Miniatura, Tipo};
use crate::imagem;
use crate::segredo::{zerar_texto, Segredo};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use windows::core::*;
use windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::DataExchange::GetClipboardOwner;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::WinRT::IMemoryBufferByteAccess;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SNAPSHOT};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW};

const CF_BITMAP: u32 = 2;
const CF_PALETTE: u32 = 9;
const CF_DIBV5: u32 = 17;
/// Os recortes do Windows 11 e do 10.
const DE_CAPTURA: [&str; 2] = ["SnippingTool.exe", "ScreenClippingHost.exe"];
/// O dobro do que aparece na dock, para escalas até 200%.
const MAIOR: (f32, f32) = (472.0, 264.0);

/// `dono` é o programa que pôs a imagem lá. Na dúvida, não é uma captura.
pub fn e_print(dono: Option<&str>, apertou: bool, formatos: &[u32]) -> bool {
    match dono {
        Some(nome) => DE_CAPTURA.iter().any(|c| c.eq_ignore_ascii_case(nome)),
        // A tecla PrintScreen é do próprio Windows, que só põe a imagem crua e não fica como dono.
        None => apertou && formatos.contains(&CF_DIB) && formatos.iter().all(|f| [CF_BITMAP, CF_DIB, CF_PALETTE, CF_DIBV5].contains(f)),
    }
}

/// PrintScreen está apertada, ou foi desde a última pergunta. Só esta tecla, e só quando a área de transferência muda.
pub fn apertou() -> bool {
    unsafe { GetAsyncKeyState(VK_SNAPSHOT.0 as i32) != 0 }
}

/// O executável de quem pôs o que está na área de transferência: vazio se não dá para saber, `None` se não há dono.
pub fn dono() -> Option<String> {
    unsafe {
        let janela = GetClipboardOwner().ok()?;
        let mut processo = 0;
        GetWindowThreadProcessId(janela, Some(&mut processo));
        let nome = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, processo).and_then(|p| {
            let mut b = vec![0u16; 32768];
            let mut n = b.len() as u32;
            let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
            let _ = CloseHandle(p);
            r.map(|_| Path::new(&String::from_utf16_lossy(&b[..n as usize])).file_name().unwrap_or_default().to_string_lossy().into_owned())
        });
        Some(nome.unwrap_or_default())
    }
}

/// Para reconhecer a mesma imagem sem guardá-la.
pub fn resumo(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

pub struct Captura {
    pub(crate) png: Segredo,
    /// `None` acima do limite: aí vai só o PNG.
    pub(crate) dib: Option<Segredo>,
    miniatura: Miniatura,
    pub(crate) nome: String,
}

/// O texto achado numa captura, em UTF-16; apagado ao soltar.
pub struct Texto(Segredo);

pub enum Lido {
    Texto(Texto),
    Nada,
    /// O Windows não tem o leitor de nenhum idioma da pessoa.
    SemIdioma,
    Falhou,
}

impl Captura {
    /// Já com tudo o que um arraste pode pedir: na hora dele, quem espera é a interface.
    pub(crate) fn nova(tipo: Tipo, dados: Segredo) -> Option<Captura> {
        let (medida, largura, altura, bgra) = imagem::abrir(&dados, Some(MAIOR)).ok()?;
        let cabe = medida.0 as u64 * medida.1 as u64 <= PIXELS_DO_DIB;
        let (png, dib) = match tipo {
            Tipo::Png => {
                let dib = if cabe { imagem::para_dib(&dados) } else { None };
                (dados, dib)
            }
            Tipo::Bmp => (imagem::para_png(&dados).ok()?, cabe.then(|| Segredo::novo(dados[imagem::CABECALHO..].to_vec()))),
            _ => return None,
        };
        let t = unsafe { GetLocalTime() };
        let nome = format!("{} {}-{:02}-{:02} {:02}.{:02}.png", doca_idioma::t("Captura"), t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
        Some(Captura { png, dib, miniatura: Miniatura { largura, altura, bgra }, nome })
    }

    /// Uma inventada, para o exemplo.
    #[doc(hidden)]
    pub fn ficticia(i: doca_tipos::Imagem) -> Option<Captura> {
        let n = crate::ficticio(crate::Ficticio::Imagem(i))?;
        Captura::nova(n.tipo, n.dados)
    }

    /// Largura, altura e pixels BGRA pré-multiplicados. Quem os copia apaga a cópia.
    pub fn miniatura(&self) -> (u32, u32, &[u8]) {
        (self.miniatura.largura, self.miniatura.altura, &self.miniatura.bgra)
    }

    /// Lê o texto em outra thread; quando acabar, `mensagem` chega a `avisa`.
    pub fn ler_texto(self: &Arc<Self>, avisa: HWND, mensagem: u32) -> Receiver<Lido> {
        let (envia, recebe) = channel();
        let (c, avisa) = (self.clone(), avisa.0 as isize);
        std::thread::spawn(move || {
            com();
            let lido = ler(&c.png).unwrap_or(Lido::Falhou);
            drop(c);
            if envia.send(lido).is_ok() {
                let _ = unsafe { PostMessageW(Some(HWND(avisa as _)), mensagem, WPARAM(0), LPARAM(0)) };
            }
        });
        recebe
    }
}

/// Põe o texto na área de transferência como uma cópia comum. `false` se outro programa a está segurando.
pub fn copiar_texto(dono: HWND, t: &Texto) -> bool {
    area::por_texto(dono, &t.0)
}

/// Deixa o COM pronto para qualquer thread do processo, sem mudar o modo da thread de quem chama.
fn com() {
    static UMA_VEZ: std::sync::Once = std::sync::Once::new();
    UMA_VEZ.call_once(|| {
        // Se falhar, as chamadas seguintes devolvem erro.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn ler(png: &[u8]) -> Result<Lido> {
    let maior = OcrEngine::MaxImageDimension()? as f32;
    let Ok(leitor) = OcrEngine::TryCreateFromUserProfileLanguages() else { return Ok(Lido::SemIdioma) };
    let (_, w, h, px) = imagem::abrir(png, Some((maior, maior)))?;
    let b = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    nos_pixels(&b, |para, passo| {
        for (de, para) in px.chunks_exact(w as usize * 4).zip(para.chunks_mut(passo)) {
            para[..de.len()].copy_from_slice(de);
        }
    })?;
    drop(px);
    let lido = leitor.RecognizeAsync(&b).and_then(|r| r.join());
    let _ = nos_pixels(&b, |p, _| crate::zerar(p));
    let _ = b.Close();
    let linhas: Vec<String> = lido?.Lines()?.into_iter().filter_map(|l| Some(l.Text().ok()?.to_string())).collect();
    // Do tamanho certo desde o começo, para não deixar cópias pelo caminho.
    let mut v = Vec::with_capacity(linhas.iter().map(|l| (l.len() + 2) * 2).sum());
    for l in &linhas {
        if !v.is_empty() {
            v.extend([b'\r', 0, b'\n', 0]);
        }
        v.extend(l.encode_utf16().flat_map(u16::to_le_bytes));
    }
    linhas.into_iter().for_each(zerar_texto);
    Ok(if v.is_empty() { Lido::Nada } else { Lido::Texto(Texto(Segredo::novo(v))) })
}

/// `f` recebe a memória da imagem e quantos bytes cada linha ocupa nela.
fn nos_pixels(b: &SoftwareBitmap, f: impl FnOnce(&mut [u8], usize)) -> Result<()> {
    let trava = b.LockBuffer(BitmapBufferAccessMode::ReadWrite)?;
    let plano = trava.GetPlaneDescription(0)?;
    let memoria = trava.CreateReference()?;
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    // SAFETY: a memória é da imagem e só vale enquanto a trava existe, até o fim desta função.
    unsafe {
        memoria.cast::<IMemoryBufferByteAccess>()?.GetBuffer(&mut p, &mut n)?;
        let tudo = std::slice::from_raw_parts_mut(p, n as usize);
        f(tudo.get_mut(plano.StartIndex as usize..).unwrap_or_default(), plano.Stride.max(1) as usize);
    }
    memoria.Close()?;
    trava.Close()
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use windows::Win32::Graphics::Gdi::*;

    /// Um DIB branco com este texto preto, como o Windows poria.
    pub fn dib_com(texto: &str, w: i32, h: i32) -> Vec<u8> {
        unsafe {
            let info = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(None, &BITMAPINFO { bmiHeader: info, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let letra = CreateFontW(-48, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let (b0, l0) = (SelectObject(dc, b.into()), SelectObject(dc, letra.into()));
            let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(dc, &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            DrawTextW(dc, &mut texto.encode_utf16().collect::<Vec<_>>(), &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, b0);
            SelectObject(dc, l0);
            let _ = (DeleteObject(b.into()), DeleteObject(letra.into()), DeleteDC(dc));
            [40, w as u32, h as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).chain(px).collect()
        }
    }
    pub fn com_texto(texto: &str) -> Captura {
        let mut b = [vec![0; imagem::CABECALHO], dib_com(texto, 640, 160)].concat();
        imagem::cabecalho(&mut b).unwrap();
        Captura::nova(Tipo::Bmp, Segredo::novo(b)).unwrap()
    }

    #[test]
    fn o_que_conta_como_captura() {
        let crua = [CF_BITMAP, CF_DIB, CF_DIBV5];
        assert!(e_print(Some("SnippingTool.exe"), false, &crua) && e_print(Some("snippingtool.EXE"), false, &[50001]) && e_print(Some("ScreenClippingHost.exe"), false, &crua));
        assert!(e_print(None, true, &crua));
        // Outro programa, mesmo com a tecla; um que não se deixou ver; ninguém, sem a tecla; ou mais que a imagem crua.
        assert!(!e_print(Some("chrome.exe"), true, &crua) && !e_print(Some(""), true, &crua));
        assert!(!e_print(None, false, &crua) && !e_print(None, true, &[CF_BITMAP, CF_DIB, 50001]) && !e_print(None, true, &[]));
    }

    #[test]
    fn miniatura_png_e_dib_da_mesma_imagem() {
        com();
        let c = com_texto("Doca");
        let (w, h, px) = c.miniatura();
        assert_eq!((w, h, px.len()), (472, 118, 472 * 118 * 4));
        assert!(c.png.starts_with(b"\x89PNG") && c.nome.starts_with("Captura 20") && c.nome.ends_with(".png"));
        // De um PNG para o DIB e de volta, os pixels são os mesmos.
        assert!(imagem::para_dib(&c.png).unwrap()[40..] == c.dib.as_ref().unwrap()[40..].iter().enumerate().map(|(i, b)| if i % 4 == 3 { 255 } else { *b }).collect::<Vec<_>>());
    }

    #[test]
    fn le_o_texto_ou_diz_que_nao_ha() {
        com();
        match ler(&com_texto("Bom dia 2026").png).unwrap() {
            Lido::Texto(t) => assert_eq!(String::from_utf16(&t.0.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()).unwrap(), "Bom dia 2026"),
            Lido::SemIdioma => return eprintln!("sem idioma de OCR nesta máquina: nada a testar"),
            _ => panic!("não leu"),
        }
        assert!(matches!(ler(&com_texto(" ").png).unwrap(), Lido::Nada));
        assert!(ler(b"nada disso").is_err());
    }
}
