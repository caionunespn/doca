//! O idioma do teclado da janela da frente, e os outros que estão instalados.
use doca_types::{Keyboard, Script};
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
pub const STEP: Duration = Duration::from_millis(400);

/// Os instalados, na ordem do Windows; `None` com um só.
pub fn installed() -> Option<Keyboard> {
    let mut v = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut v)) }.max(0) as usize;
    let ids: Vec<isize> = v[..n.min(v.len())].iter().map(|h| h.0 as isize).collect();
    if ids.len() < 2 {
        return None;
    }
    let same_language = |a: isize| ids.iter().filter(|b| **b as u16 == a as u16).count() > 1;
    let everything = ids
        .iter()
        .map(|&id| {
            let (abbreviation, tongue) = of_language(id as u16);
            // Dois teclados da mesma língua só se distinguem pelo nome do teclado.
            let name = match keyboard_name(id).filter(|_| same_language(id)) {
                Some(t) => format!("{tongue}: {t}"),
                None => tongue,
            };
            Script { id, abbreviation, name }
        })
        .collect();
    Some(Keyboard { current: 0, everything })
}

/// O da janela da frente; `None` quando ela não diz, como num terminal antigo.
pub fn in_front() -> Option<isize> {
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        (thread != 0).then(|| GetKeyboardLayout(thread).0 as isize).filter(|h| *h != 0)
    }
}

/// Pede à janela da frente que passe a usar este teclado.
pub fn use_it(id: isize) {
    unsafe {
        let front = GetForegroundWindow();
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut i);
        let who = if i.hwndFocus.is_invalid() { front } else { i.hwndFocus };
        // Uma janela de administrador recusa, e nada muda.
        let _ = PostMessageW(Some(who), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
    }
}

fn of_language(id: u16) -> (String, String) {
    let mut name = [0u16; 85];
    unsafe { LCIDToLocaleName(id.into(), Some(&mut name), LOCALE_ALLOW_NEUTRAL_NAMES) };
    let reads = |o: u32| super::text(|b| unsafe { GetLocaleInfoEx(PCWSTR(name.as_ptr()), o, Some(b)) });
    (abbreviation(&reads(LOCALE_SISO639LANGNAME)), reads(LOCALE_SLOCALIZEDDISPLAYNAME))
}

/// Como cada língua se escreve num canto pequeno.
fn abbreviation(iso: &str) -> String {
    match iso {
        "ja" => "日".into(),
        "zh" => "中".into(),
        "ko" => "한".into(),
        s => s.to_uppercase(),
    }
}

/// O nome que as Configurações mostram, como "Português (Brasil ABNT2)".
fn keyboard_name(hkl: isize) -> Option<String> {
    const KEYBOARDS: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts");
    unsafe {
        let mut root = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEYBOARDS, None, KEY_READ, &mut root).ok().ok()?;
        let high = (hkl >> 16) as u16;
        let key_id = if high & 0xf000 == 0xf000 {
            // Um teclado com variante é achado pelo número dela.
            let number = format!("{:04x}", high & 0xfff);
            (0..).map_while(|i| key_name(root, i)).find(|c| value(root, c, w!("Layout Id")).is_some_and(|v| v.eq_ignore_ascii_case(&number)))
        } else {
            Some(format!("{high:08x}"))
        };
        let name = key_id.and_then(|c| {
            let indirect = value(root, &c, w!("Layout Display Name")).and_then(|v| {
                let mut b = [0u16; 128];
                SHLoadIndirectString(&HSTRING::from(v), &mut b, None).ok()?;
                Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?))
            });
            indirect.or_else(|| value(root, &c, w!("Layout Text")))
        });
        let _ = RegCloseKey(root);
        name
    }
}

unsafe fn key_name(root: HKEY, i: u32) -> Option<String> {
    let mut b = [0u16; 64];
    let mut n = b.len() as u32;
    RegEnumKeyExW(root, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).ok().ok()?;
    Some(String::from_utf16_lossy(&b[..n as usize]))
}

unsafe fn value(root: HKEY, key_id: &str, name: PCWSTR) -> Option<String> {
    let mut b = [0u16; 256];
    let mut n = size_of_val(&b) as u32;
    RegGetValueW(root, &HSTRING::from(key_id), name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
    Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abbreviations_and_names() {
        assert_eq!(["pt", "ja", "zh"].map(abbreviation), ["PT", "日", "中"]);
        assert_eq!(of_language(0x409).0, "EN");
        // O ABNT2 é uma variante, e o americano, o padrão da língua.
        for hkl in [0xf0100416u32, 0x04090409] {
            assert!(keyboard_name(hkl as i32 as isize).is_some_and(|n| !n.is_empty()));
        }
    }
}
