//! As chamadas de verdade ao Windows.
use crate::Sistema;
use doca_tipos::Janela;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_BOTTOM, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible, SendMessageTimeoutW, ShowWindowAsync, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOWNA, WM_NULL};

pub struct Windows;

impl Sistema for Windows {
    fn barras(&self) -> Vec<Janela> {
        let Some(principal) = proxima(w!("Shell_TrayWnd"), None) else { return vec![] };
        let mut barras = vec![principal.0 as Janela];
        let mut anterior = None;
        while let Some(b) = proxima(w!("Shell_SecondaryTrayWnd"), anterior) {
            // As janelas podem trocar de ordem durante a busca; sem isto ela poderia não acabar.
            if barras.contains(&(b.0 as Janela)) {
                break;
            }
            barras.push(b.0 as Janela);
            anterior = Some(b);
        }
        barras
    }
    fn estado(&self) -> Option<u32> {
        let antes = responde()?;
        let estado = appbar(ABM_GETSTATE, &mut dados(antes)) as u32;
        // Sem Explorer a resposta também é 0; só vale se ele continuou lá.
        (responde()? == antes).then_some(estado)
    }
    fn definir_estado(&self, estado: u32) {
        if let Some(barra) = responde() {
            appbar(ABM_SETSTATE, &mut APPBARDATA { lParam: LPARAM(estado as isize), ..dados(barra) });
        }
    }
    fn mostrar(&self, barra: Janela, sim: bool) -> bool {
        unsafe { ShowWindowAsync(HWND(barra as _), if sim { SW_SHOWNA } else { SW_HIDE }).as_bool() }
    }
    fn visivel(&self, barra: Janela) -> bool {
        unsafe { IsWindowVisible(HWND(barra as _)).as_bool() }
    }
    fn esperar(&self) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn proxima(classe: PCWSTR, anterior: Option<HWND>) -> Option<HWND> {
    unsafe { FindWindowExW(None, anterior, classe, PCWSTR::null()) }.ok().filter(|b| !b.is_invalid())
}

/// A barra principal, se o Explorer está atendendo: `SHAppBarMessage` travaria junto com ele.
fn responde() -> Option<HWND> {
    let barra = proxima(w!("Shell_TrayWnd"), None)?;
    let r = unsafe { SendMessageTimeoutW(barra, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
    (r.0 != 0).then_some(barra)
}

fn dados(janela: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: janela, ..Default::default() }
}

fn appbar(mensagem: u32, dados: &mut APPBARDATA) -> usize {
    unsafe { SHAppBarMessage(mensagem, dados) }
}

pub fn reservar(janela: Janela, altura: i32) {
    if altura <= 0 {
        return liberar(janela);
    }
    if responde().is_none() {
        return;
    }
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut monitor) }.as_bool() {
        return;
    }
    let mut d = dados(HWND(janela as _));
    // Já registrada, o Explorer só recusa; depois de ele reiniciar, é preciso registrar de novo.
    appbar(ABM_NEW, &mut d);
    d.uEdge = ABE_BOTTOM;
    d.rc = monitor.rcMonitor;
    d.rc.top = d.rc.bottom - altura;
    appbar(ABM_QUERYPOS, &mut d);
    // O Explorer pode subir o fundo, se já houver outra barra ali.
    d.rc.top = d.rc.bottom - altura;
    appbar(ABM_SETPOS, &mut d);
}

pub fn liberar(janela: Janela) {
    if responde().is_some() {
        appbar(ABM_REMOVE, &mut dados(HWND(janela as _)));
    }
}

/// Um processo por vez mexe na barra: sem isto, o guarda de uma execução que caiu poderia apagar a
/// anotação entre o "já está anotado" e o "esconder" da execução seguinte.
pub struct Trava(Option<HANDLE>);

impl Trava {
    /// `None` se outro processo não a soltou a tempo.
    pub fn pegar() -> Option<Trava> {
        // Sem o mutex, seguir é melhor que deixar a pessoa sem barra.
        let Ok(h) = (unsafe { CreateMutexW(None, false, w!(r"Local\Doca-barra")) }) else { return Some(Trava(None)) };
        let r = unsafe { WaitForSingleObject(h, 15_000) };
        if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
            return Some(Trava(Some(h)));
        }
        let _ = unsafe { CloseHandle(h) };
        None
    }
}

impl Drop for Trava {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            unsafe {
                let _ = ReleaseMutex(h);
                let _ = CloseHandle(h);
            }
        }
    }
}
