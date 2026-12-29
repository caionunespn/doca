//! A GET to GitHub, over HTTPS, without cookies and with nothing that identifies the user or the computer.
use doca_i18n::{t, tf};
use std::ffi::c_void;
use std::io::Write;
use windows::Win32::Networking::WinHttp::*;
use windows_core::{w, HSTRING, PCWSTR};

struct Handle(*mut c_void);
impl Handle {
    fn new_one(h: *mut c_void) -> windows_core::Result<Handle> {
        if h.is_null() {
            return Err(windows_core::Error::from_thread());
        }
        Ok(Handle(h))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Writes to `dest` what is at `path`, and fails if it goes over `maximum` bytes.
pub fn download(path: &str, maximum: u64, dest: &mut impl Write) -> Result<(), String> {
    let failure = |e: windows_core::Error| {
        eprintln!("doca: {}", e.message());
        t("Não consegui falar com o GitHub").to_string()
    };
    unsafe {
        let session = Handle::new_one(WinHttpOpen(w!("Doca"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)).map_err(failure)?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000).map_err(failure)?;
        let connection = Handle::new_one(WinHttpConnect(session.0, w!("github.com"), 443, 0)).map_err(failure)?;
        // From HTTPS, Windows doesn't follow a redirect to HTTP.
        let request = Handle::new_one(WinHttpOpenRequest(connection.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)).map_err(failure)?;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&(WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes())).map_err(failure)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failure)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(failure)?;
        let (mut code_text, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code_text as *mut u32 as _), &mut n, std::ptr::null_mut()).map_err(failure)?;
        if code_text != 200 {
            return Err(tf("O GitHub respondeu {}", &[&code_text]));
        }
        let (mut b, mut total) = (vec![0u8; 64 << 10], 0u64);
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, b.as_mut_ptr() as _, b.len() as u32, &mut n).map_err(failure)?;
            if n == 0 {
                return Ok(());
            }
            total += u64::from(n);
            if total > maximum {
                return Err(t("O GitHub mandou mais do que devia").into());
            }
            dest.write_all(&b[..n as usize]).map_err(|e| tf("Não deu para guardar o que veio: {}", &[&e]))?;
        }
    }
}
