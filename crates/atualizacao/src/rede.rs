//! Um GET ao GitHub, por HTTPS, sem cookies e sem nada que identifique a pessoa ou o computador.
use doca_idioma::{t, tf};
use std::ffi::c_void;
use std::io::Write;
use windows::Win32::Networking::WinHttp::*;
use windows_core::{w, HSTRING, PCWSTR};

struct Alca(*mut c_void);
impl Alca {
    fn nova(h: *mut c_void) -> windows_core::Result<Alca> {
        if h.is_null() {
            return Err(windows_core::Error::from_thread());
        }
        Ok(Alca(h))
    }
}
impl Drop for Alca {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Escreve em `para` o que há em `caminho`, e falha se passar de `maximo` bytes.
pub fn baixar(caminho: &str, maximo: u64, para: &mut impl Write) -> Result<(), String> {
    let falha = |e: windows_core::Error| {
        eprintln!("doca: {}", e.message());
        t("Não consegui falar com o GitHub").to_string()
    };
    unsafe {
        let sessao = Alca::nova(WinHttpOpen(w!("Doca"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)).map_err(falha)?;
        WinHttpSetTimeouts(sessao.0, 15_000, 15_000, 15_000, 30_000).map_err(falha)?;
        let conexao = Alca::nova(WinHttpConnect(sessao.0, w!("github.com"), 443, 0)).map_err(falha)?;
        // De um HTTPS o Windows não segue um desvio para HTTP.
        let pedido = Alca::nova(WinHttpOpenRequest(conexao.0, w!("GET"), &HSTRING::from(caminho), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)).map_err(falha)?;
        WinHttpSetOption(Some(pedido.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&(WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes())).map_err(falha)?;
        WinHttpSendRequest(pedido.0, None, None, 0, 0, 0).map_err(falha)?;
        WinHttpReceiveResponse(pedido.0, std::ptr::null_mut()).map_err(falha)?;
        let (mut codigo, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(pedido.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut codigo as *mut u32 as _), &mut n, std::ptr::null_mut()).map_err(falha)?;
        if codigo != 200 {
            return Err(tf("O GitHub respondeu {}", &[&codigo]));
        }
        let (mut b, mut total) = (vec![0u8; 64 << 10], 0u64);
        loop {
            let mut n = 0;
            WinHttpReadData(pedido.0, b.as_mut_ptr() as _, b.len() as u32, &mut n).map_err(falha)?;
            if n == 0 {
                return Ok(());
            }
            total += u64::from(n);
            if total > maximo {
                return Err(t("O GitHub mandou mais do que devia").into());
            }
            para.write_all(&b[..n as usize]).map_err(|e| tf("Não deu para guardar o que veio: {}", &[&e]))?;
        }
    }
}
