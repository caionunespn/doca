//! Copia numa estação de janelas só deste processo, que tem a própria área de transferência: a da pessoa não muda.
use doca_tipos::{Achado, TipoAchado};
use std::ffi::c_void;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows_core::PCWSTR;

windows_core::link!("user32.dll" "system" fn CreateWindowStationW(nome: PCWSTR, opcoes: u32, acesso: u32, seguranca: *const c_void) -> *mut c_void);
windows_core::link!("user32.dll" "system" fn SetProcessWindowStation(estacao: *mut c_void) -> i32);

#[test]
fn conta_copia_o_resultado() {
    unsafe {
        const WINSTA_ALL_ACCESS: u32 = 0x37f;
        let estacao = CreateWindowStationW(PCWSTR::null(), 0, WINSTA_ALL_ACCESS, std::ptr::null());
        if estacao.is_null() || SetProcessWindowStation(estacao) == 0 {
            eprintln!("sem uma estação própria, o teste não copia nada");
            return;
        }
        doca_busca::abrir(&Achado { id: "conta".into(), titulo: "1.234,5".into(), detalhe: String::new(), tipo: TipoAchado::Conta, icone: None }).unwrap();
        OpenClipboard(None).unwrap();
        let m = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).unwrap().0);
        assert_eq!(PCWSTR(GlobalLock(m) as *const u16).to_string().unwrap(), "1.234,5");
        let _ = GlobalUnlock(m);
        CloseClipboard().unwrap();
        assert_eq!(doca_busca::copiado().as_deref(), Some("1.234,5"));
        println!("copiou");
    }
}
