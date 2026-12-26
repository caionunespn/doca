//! As regras com uma área de mentira, e o caminho inteiro com uma de verdade que não é a da pessoa: cada estação
//! de janelas do Windows tem a sua, e o teste cria uma só para ele.
use super::*;
use crate::historico::{testes::lista_de_arquivos, Modelo};
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::System::Threading::*;

const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 96, 248, 95, 15, 0, 2, 135,
    1, 128, 235, 71, 186, 146, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
/// Um filtro que não achasse o teste também sairia com zero.
const CHEGOU_AO_FIM: i32 = 77;
const N: Nomes = Nomes { excluir: 101, ignorar: 102, historico: 103, nuvem: 104, png: 105 };

#[derive(Default)]
struct Falsa {
    /// `None` é um formato que está lá mas não se deixa ler.
    tem: HashMap<u32, Option<Vec<u8>>>,
    quebrada: bool,
}
impl Area for Falsa {
    fn formatos(&self) -> Result<Vec<u32>> {
        if self.quebrada {
            return Err(E_FAIL.into());
        }
        Ok(self.tem.keys().copied().collect())
    }
    fn ler(&self, formato: u32, folga: usize, limite: usize) -> Result<Segredo> {
        let v = self.tem.get(&formato).cloned().flatten().filter(|v| v.len() <= limite).ok_or(Error::from(E_FAIL))?;
        Ok(Segredo::novo([vec![0; folga], v].concat()))
    }
}
fn falsa(v: &[(u32, Option<&[u8]>)]) -> Falsa {
    Falsa { tem: v.iter().map(|(f, b)| (*f, b.map(<[u8]>::to_vec))).collect(), quebrada: false }
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn dib() -> Vec<u8> {
    let mut b = vec![];
    for n in [40u32, 3, 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend([200; 24]);
    b
}

#[test]
fn nao_guarda_o_que_veio_marcado_nem_na_duvida() {
    let t = utf16("senha inventada");
    let com = |f: u32, v: Option<&[u8]>| colher(&falsa(&[(CF_UNICODETEXT, Some(&t)), (f, v)]), &N).is_some();
    assert!(com(999, None));
    // A presença basta, tenha ou não conteúdo.
    assert!(!com(N.excluir, None) && !com(N.excluir, Some(&[1])));
    assert!(!com(N.ignorar, None) && !com(N.ignorar, Some(&[1])));
    assert!(!com(N.historico, Some(&[0; 4])) && !com(N.historico, Some(&[0; 8])));
    assert!(com(N.historico, Some(&[1, 0, 0, 0])));
    // Não deu para ler a marca, ou ela veio torta.
    assert!(!com(N.historico, None) && !com(N.historico, Some(&[1])) && !com(N.historico, Some(&[])));
    assert!(colher(&Falsa { quebrada: true, ..falsa(&[(CF_UNICODETEXT, Some(&t))]) }, &N).is_none());
    // O Windows não deu número a uma das marcas: não dá para saber se ela está lá.
    for n in [Nomes { excluir: 0, ..N }, Nomes { ignorar: 0, ..N }, Nomes { historico: 0, ..N }] {
        assert!(colher(&falsa(&[(CF_UNICODETEXT, Some(&t))]), &n).is_none());
    }
}

#[test]
fn escolhe_o_formato() {
    let tipo = |v: &[(u32, Option<&[u8]>)]| colher(&falsa(v), &N).map(|(t, d)| (t, d.len()));
    let (t, h, d) = (utf16("oi"), lista_de_arquivos(&[r"C:\a.txt"]), dib());
    assert_eq!(tipo(&[(CF_UNICODETEXT, Some(&t)), (CF_DIB, Some(&d))]), Some((Tipo::Texto, 4)));
    assert_eq!(tipo(&[(CF_UNICODETEXT, Some(&t)), (CF_HDROP, Some(&h))]), Some((Tipo::Arquivos, h.len())));
    assert_eq!(tipo(&[(CF_DIB, Some(&d)), (N.png, Some(&PNG))]), Some((Tipo::Png, 70)));
    assert_eq!(tipo(&[(CF_DIB, Some(&d))]), Some((Tipo::Bmp, 14 + d.len())));
    assert_eq!(tipo(&[(CF_UNICODETEXT, Some(&utf16(" \r\n ")))]), None);
    assert_eq!(tipo(&[(CF_UNICODETEXT, None)]), None);
    assert_eq!(tipo(&[(CF_DIB, Some(&d[..40]))]), None);
    assert_eq!(tipo(&[(CF_HDROP, Some(&[0; 30]))]), None);
    assert_eq!(tipo(&[(CF_UNICODETEXT, Some(&vec![65; MAX_ITEM + 4]))]), None);
    assert_eq!(tipo(&[]), None);
}

#[test]
fn imagens() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut b = [vec![0; imagem::CABECALHO], dib()].concat();
    imagem::cabecalho(&mut b).unwrap();
    let n = preparar(Tipo::Bmp, Segredo::novo(b.clone())).unwrap();
    assert_eq!(n.medida, (3, 2));
    assert_eq!(n.miniatura.unwrap().bgra[..4], [200, 200, 200, 255]);
    // Diz ter mais pixels do que trouxe, ou um tamanho absurdo.
    (b[18], b[22]) = (255, 255);
    assert!(preparar(Tipo::Bmp, Segredo::novo(b.clone())).is_none());
    b[18..26].fill(127);
    assert!(preparar(Tipo::Bmp, Segredo::novo(b)).is_none());
    assert!(preparar(Tipo::Png, Segredo::novo(b"nada disso".to_vec())).is_none());
    let d = imagem::para_dib(&PNG).unwrap();
    assert_eq!((d.len(), d[0], d[4], d[8], d[43]), (44, 40, 1, 1, 255));
}

// Pedir o recurso do crate `windows` que tem isto faria todas as outras partes recompilarem.
#[link(name = "user32.dll", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn CreateWindowStationW(nome: *const u16, flags: u32, acesso: u32, seg: *const core::ffi::c_void) -> isize;
    fn GetProcessWindowStation() -> isize;
    fn SetProcessWindowStation(h: isize) -> i32;
    fn CreateDesktopW(nome: *const u16, a: *const u16, b: *const core::ffi::c_void, flags: u32, acesso: u32, seg: *const core::ffi::c_void) -> isize;
    fn GetUserObjectInformationW(h: isize, qual: i32, para: *mut core::ffi::c_void, n: u32, precisa: *mut u32) -> i32;
}
fn nome_da_estacao(h: isize) -> String {
    let (mut b, mut n) = ([0u16; 128], 0);
    assert_ne!(unsafe { GetUserObjectInformationW(h, 2, b.as_mut_ptr() as _, 256, &mut n) }, 0);
    String::from_utf16_lossy(&b[..n as usize / 2 - 1])
}

/// Roda o teste abaixo num processo que já nasce na outra estação.
#[test]
fn caminho_inteiro_numa_area_isolada() {
    isolado(&std::env::current_exe().unwrap(), "dentro_da_area_isolada");
}

/// O mesmo teste com o nome do recorte do Windows: para a vigia, o que ele copia é captura.
#[test]
fn captura_numa_area_isolada() {
    let pasta = std::env::temp_dir().join(format!("doca-captura-{}", std::process::id()));
    std::fs::create_dir_all(&pasta).unwrap();
    let exe = pasta.join("SnippingTool.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let r = std::panic::catch_unwind(|| isolado(&exe, "captura_dentro_da_area_isolada"));
    let _ = std::fs::remove_dir_all(pasta);
    assert!(r.is_ok());
}

fn isolado(exe: &std::path::Path, teste: &str) {
    // Sem nome, a estação é a mesma para os dois testes: um por vez, ou disputam a área.
    static VEZ: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _vez = VEZ.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        const TUDO: u32 = 0x000F_037F;
        let nossa = GetProcessWindowStation();
        let outra = CreateWindowStationW(std::ptr::null(), 0, TUDO, std::ptr::null());
        assert_ne!(outra, 0, "{:?}", Error::from_thread());
        let nome = nome_da_estacao(outra);
        assert_ne!(nome, nome_da_estacao(nossa));
        assert_ne!(SetProcessWindowStation(outra), 0);
        let mesa = CreateDesktopW(w!("doca").0, std::ptr::null(), std::ptr::null(), 0, 0x000F_01FF, std::ptr::null());
        SetProcessWindowStation(nossa);
        assert_ne!(mesa, 0, "{:?}", Error::from_thread());
        let mut onde = HSTRING::from(format!("{nome}\\doca")).to_vec();
        onde.push(0);
        let mut linha: Vec<u16> = format!("\"{}\" --exact area::testes::{teste} --ignored --test-threads=1", exe.display()).encode_utf16().chain([0]).collect();
        let s = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(onde.as_mut_ptr()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(linha.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &s, &mut p).unwrap();
        let acabou = WaitForSingleObject(p.hProcess, 30_000);
        let mut codigo = 1;
        GetExitCodeProcess(p.hProcess, &mut codigo).unwrap();
        if acabou != WAIT_OBJECT_0 {
            let _ = TerminateProcess(p.hProcess, 1);
        }
        let _ = (CloseHandle(p.hProcess), CloseHandle(p.hThread));
        assert_eq!((acabou, codigo), (WAIT_OBJECT_0, CHEGOU_AO_FIM as u32));
    }
}

fn janela() -> HWND {
    unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap() }
}
fn copiar(dono: HWND, v: &[(u32, &[u8])]) {
    let _a = Aberta::abrir(dono).unwrap();
    unsafe { EmptyClipboard() }.unwrap();
    v.iter().for_each(|(f, b)| por_formato(*f, &[b]).unwrap());
}

#[test]
#[ignore = "só dentro de uma estação de janelas própria; quem chama é o teste acima"]
fn dentro_da_area_isolada() {
    // Antes de qualquer coisa: esta não é a área de transferência da pessoa.
    assert!(!nome_da_estacao(unsafe { GetProcessWindowStation() }).eq_ignore_ascii_case("WinSta0"));
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (nossa, outro, n) = (janela(), janela(), Nomes::novos());
    let quer = Arc::new(Quer::default());
    quer.guardar.store(true, Ordering::Relaxed);
    let vigia = Vigia::novo(nossa, WM_APP, quer).unwrap();
    let vem = || vigia.chegam.recv_timeout(Duration::from_secs(3)).expect("devia ter chegado");
    let nada = || assert!(vigia.chegam.recv_timeout(Duration::from_millis(250)).is_err());
    let (a, b) = (utf16("primeiro"), utf16("segundo"));

    copiar(outro, &[(CF_UNICODETEXT, &a)]);
    let texto = vem();
    assert!(texto.tipo == Tipo::Texto && *texto.dados == a[..a.len() - 2]);
    for (f, v) in [(n.excluir, 1), (n.ignorar, 1), (n.historico, 0)] {
        copiar(outro, &[(CF_UNICODETEXT, &b), (f, &[v, 0, 0, 0])]);
        nada();
    }
    copiar(outro, &[(CF_UNICODETEXT, &b), (n.historico, &[1, 0, 0, 0])]);
    assert_eq!(*vem().dados, b[..b.len() - 2]);
    copiar(outro, &[(CF_UNICODETEXT, &vec![65; MAX_ITEM + 4])]);
    nada();
    copiar(outro, &[(CF_DIB, &dib())]);
    let imagem = vem();
    assert_eq!((imagem.tipo, imagem.medida), (Tipo::Bmp, (3, 2)));
    copiar(outro, &[(n.png, &PNG)]);
    let png = vem();
    let h = lista_de_arquivos(&[r"C:\inventado\a.txt"]);
    copiar(outro, &[(CF_HDROP, &h)]);
    let arquivos = vem();

    // O que a própria janela põe sai igual ao que entrou, marcado, e não volta como item.
    let mut m = Modelo::default();
    for (novo, formato, igual) in [(texto, CF_UNICODETEXT, Some(&a)), (imagem, CF_DIB, Some(&dib())), (arquivos, CF_HDROP, Some(&h)), (png, CF_DIB, None)] {
        assert!(m.guardar(novo, Instant::now()));
        assert!(por(nossa, &n, &m.itens[0]));
        nada();
        let aberta = Aberta::abrir(outro).unwrap();
        let lido = aberta.ler(formato, 0, MAX_ITEM).unwrap();
        // O Windows pode arredondar o tamanho para cima.
        assert!(igual.is_none_or(|v| lido.starts_with(v)));
        assert_eq!(aberta.ler(n.historico, 0, 64).unwrap()[..4], [0; 4]);
        assert_eq!(aberta.ler(n.nuvem, 0, 64).unwrap()[..4], [0; 4]);
    }

    // Desligado, ninguém mais lê.
    let janela_dela = HWND(vigia.janela as _);
    drop(vigia);
    for _ in 0..100 {
        if !unsafe { IsWindow(Some(janela_dela)) }.as_bool() {
            std::process::exit(CHEGOU_AO_FIM);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("a vigia continuou depois de desligada");
}

#[test]
#[ignore = "só dentro de uma estação de janelas própria; quem chama é o teste acima"]
fn captura_dentro_da_area_isolada() {
    assert!(!nome_da_estacao(unsafe { GetProcessWindowStation() }).eq_ignore_ascii_case("WinSta0"));
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (nossa, outro, n) = (janela(), janela(), Nomes::novos());
    let quer = Arc::new(Quer::default());
    let vigia = Vigia::novo(nossa, WM_APP, quer.clone()).unwrap();
    let vem = || vigia.capturas.recv_timeout(Duration::from_secs(3)).expect("devia ter chegado").nome;
    let nada = || assert!(vigia.capturas.recv_timeout(Duration::from_millis(250)).is_err() && vigia.chegam.try_recv().is_err());
    let imagem = |cor: u8| [&dib()[..40], &[cor; 24]].concat();

    // Ninguém pediu.
    copiar(outro, &[(CF_DIB, &imagem(1))]);
    nada();
    // Só as capturas: um texto não é nem lido, e a imagem não vai para o histórico.
    quer.capturar.store(true, Ordering::Relaxed);
    copiar(outro, &[(CF_DIB, &imagem(2))]);
    assert!(vem().starts_with("Captura "));
    nada();
    copiar(outro, &[(CF_UNICODETEXT, &utf16("texto"))]);
    nada();
    copiar(outro, &[(n.png, &PNG), (CF_HDROP, &lista_de_arquivos(&[r"C:\inventado\a.png"]))]);
    vem();
    // Marcada, repetida em seguida, ou posta pela própria Doca.
    copiar(outro, &[(CF_DIB, &imagem(3)), (n.excluir, &[1])]);
    nada();
    copiar(outro, &[(CF_DIB, &imagem(4))]);
    vem();
    copiar(outro, &[(CF_DIB, &imagem(4))]);
    nada();
    copiar(nossa, &[(CF_DIB, &imagem(5))]);
    nada();
    // O texto lido de uma captura volta como texto comum, e não como outra captura.
    assert!(por_texto(outro, &utf16("lido")[..8]));
    nada();
    assert!(Aberta::abrir(outro).unwrap().ler(CF_UNICODETEXT, 0, 64).unwrap().starts_with(&utf16("lido")));
    assert_eq!(Aberta::abrir(outro).unwrap().ler(n.nuvem, 0, 64).unwrap()[..4], [0; 4], "não vai para a nuvem");
    assert!(permitidos(&Aberta::abrir(outro).unwrap(), &n).is_some(), "e fica no histórico");
    // As duas coisas ligadas: chega nos dois lados.
    quer.guardar.store(true, Ordering::Relaxed);
    copiar(outro, &[(CF_DIB, &imagem(6))]);
    vem();
    assert_eq!(vigia.chegam.recv_timeout(Duration::from_secs(3)).unwrap().tipo, Tipo::Bmp);
    std::process::exit(CHEGOU_AO_FIM);
}
