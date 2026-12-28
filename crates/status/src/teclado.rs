//! O idioma do teclado da janela da frente, e os outros que estão instalados.
use doca_tipos::{Escrita, Teclado};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES, LOCALE_SISO639LANGNAME, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW, GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST};
use windows_core::{w, HSTRING, PCWSTR, PWSTR};

/// shortcut: o Windows não avisa quem está de fora quando o teclado muda, então pergunta-se a esse passo, e só com
/// mais de um instalado.
pub const PASSO: Duration = Duration::from_millis(400);

/// Os instalados, na ordem do Windows; `None` com um só.
pub fn instalados() -> Option<Teclado> {
    let mut v = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut v)) }.max(0) as usize;
    let ids: Vec<isize> = v[..n.min(v.len())].iter().map(|h| h.0 as isize).collect();
    if ids.len() < 2 {
        return None;
    }
    let mesma_lingua = |a: isize| ids.iter().filter(|b| **b as u16 == a as u16).count() > 1;
    let todos = ids
        .iter()
        .map(|&id| {
            let (sigla, lingua) = da_lingua(id as u16);
            // Dois teclados da mesma língua só se distinguem pelo nome do teclado.
            let nome = match nome_do_teclado(id).filter(|_| mesma_lingua(id)) {
                Some(t) => format!("{lingua}: {t}"),
                None => lingua,
            };
            Escrita { id, sigla, nome }
        })
        .collect();
    Some(Teclado { atual: 0, todos })
}

/// O da janela da frente; `None` quando ela não diz, como num terminal antigo.
pub fn da_frente() -> Option<isize> {
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        (thread != 0).then(|| GetKeyboardLayout(thread).0 as isize).filter(|h| *h != 0)
    }
}

/// Pede à janela da frente que passe a usar este teclado.
pub fn usar(id: isize) {
    unsafe {
        let frente = GetForegroundWindow();
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(frente, None), &mut i);
        let quem = if i.hwndFocus.is_invalid() { frente } else { i.hwndFocus };
        // Uma janela de administrador recusa, e nada muda.
        let _ = PostMessageW(Some(quem), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
    }
}

fn da_lingua(id: u16) -> (String, String) {
    let mut nome = [0u16; 85];
    unsafe { LCIDToLocaleName(id.into(), Some(&mut nome), LOCALE_ALLOW_NEUTRAL_NAMES) };
    let le = |o: u32| super::texto(|b| unsafe { GetLocaleInfoEx(PCWSTR(nome.as_ptr()), o, Some(b)) });
    (sigla(&le(LOCALE_SISO639LANGNAME)), le(LOCALE_SLOCALIZEDDISPLAYNAME))
}

/// Como cada língua se escreve num canto pequeno.
fn sigla(iso: &str) -> String {
    match iso {
        "ja" => "日".into(),
        "zh" => "中".into(),
        "ko" => "한".into(),
        s => s.to_uppercase(),
    }
}

/// O nome que as Configurações mostram, como "Português (Brasil ABNT2)".
fn nome_do_teclado(hkl: isize) -> Option<String> {
    const TECLADOS: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts");
    unsafe {
        let mut raiz = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, TECLADOS, None, KEY_READ, &mut raiz).ok().ok()?;
        let alto = (hkl >> 16) as u16;
        let chave = if alto & 0xf000 == 0xf000 {
            // Um teclado com variante é achado pelo número dela.
            let numero = format!("{:04x}", alto & 0xfff);
            (0..).map_while(|i| nome_da_chave(raiz, i)).find(|c| valor(raiz, c, w!("Layout Id")).is_some_and(|v| v.eq_ignore_ascii_case(&numero)))
        } else {
            Some(format!("{alto:08x}"))
        };
        let nome = chave.and_then(|c| {
            let indireto = valor(raiz, &c, w!("Layout Display Name")).and_then(|v| {
                let mut b = [0u16; 128];
                SHLoadIndirectString(&HSTRING::from(v), &mut b, None).ok()?;
                Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?))
            });
            indireto.or_else(|| valor(raiz, &c, w!("Layout Text")))
        });
        let _ = RegCloseKey(raiz);
        nome
    }
}

unsafe fn nome_da_chave(raiz: HKEY, i: u32) -> Option<String> {
    let mut b = [0u16; 64];
    let mut n = b.len() as u32;
    RegEnumKeyExW(raiz, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).ok().ok()?;
    Some(String::from_utf16_lossy(&b[..n as usize]))
}

unsafe fn valor(raiz: HKEY, chave: &str, nome: PCWSTR) -> Option<String> {
    let mut b = [0u16; 256];
    let mut n = size_of_val(&b) as u32;
    RegGetValueW(raiz, &HSTRING::from(chave), nome, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
    Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn siglas_e_nomes() {
        assert_eq!(["pt", "ja", "zh"].map(sigla), ["PT", "日", "中"]);
        assert_eq!(da_lingua(0x409).0, "EN");
        // O ABNT2 é uma variante, e o americano, o padrão da língua.
        for hkl in [0xf0100416u32, 0x04090409] {
            assert!(nome_do_teclado(hkl as i32 as isize).is_some_and(|n| !n.is_empty()));
        }
    }
}
