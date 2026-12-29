//! O que a busca acha além dos aplicativos: contas, Configurações e arquivos. Nada de internet.
mod calc;
mod conversion;
mod dates;
mod files;
mod system_settings;

use doca_i18n::t;
use doca_types::{App, Hit, HitKind};
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Globalization::{NormalizationD, NormalizeString};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Pode demorar: chamar fora da thread da interface. `still` diz se o texto continua valendo.
pub fn search(text: &str, still: &dyn Fn() -> bool) -> Vec<Hit> {
    let text = text.trim();
    let timer = timer(text);
    let calc = dates::calculate(text).or_else(|| conversion::convert(text)).or_else(|| calc::calculate(text)).map(|r| Hit {
        id: "conta".into(),
        title: r,
        detail: text.into(),
        kind: HitKind::Calc,
        icon: None,
    });
    let mut v: Vec<Hit> = timer.into_iter().chain(calc).chain(system_settings::find_all(text)).collect();
    v.extend(files::find_all(text, still));
    if still() {
        v
    } else {
        vec![]
    }
}

fn timer(text: &str) -> Option<Hit> {
    let cleaned_one = text.trim().to_lowercase();
    if cleaned_one == "pomodoro" {
        return Some(Hit { id: "timer:pomodoro".into(), title: "25:00 · 5:00".into(), detail: t("Pomodoro").into(), kind: HitKind::Timer, icon: None });
    }
    // As línguas sem espaços escrevem o número grudado na palavra.
    let rest =
        std::iter::once("timer").chain(t("temporizador cronometro cronômetro").split(' ')).find_map(|p| cleaned_one.strip_prefix(p).filter(|r| r.starts_with(char::is_whitespace) || !p.is_ascii()))?;
    let seg = doca_types::read_time(rest)?;
    Some(Hit { id: format!("timer:{seg}"), title: doca_types::format_time(seg), detail: t("Timer").into(), kind: HitKind::Timer, icon: None })
}

/// Abre o arquivo ou a configuração; numa conta, copia o resultado.
pub fn open(a: &Hit) -> Result<(), String> {
    match a.kind {
        HitKind::Calc => copy_out(&a.title),
        HitKind::Timer => Ok(()),
        HitKind::SettingPage if system_settings::does_exist(&a.id) => doca_apps::open_address(&a.id),
        HitKind::SettingPage => Err(format!("configuração desconhecida: {}", a.id)),
        // Sem isto, um id qualquer abriria um programa do menu Iniciar.
        HitKind::File if !Path::new(&a.id).is_absolute() => Err(format!("não é um arquivo: {}", a.title)),
        HitKind::File => doca_apps::open(&App { id: a.id.clone(), name: a.title.clone(), exe: None }),
    }
}

/// Outro programa pode estar com ela aberta por um instante. Quem abre fecha.
unsafe fn open_clipboard() -> windows_core::Result<()> {
    let mut opened = OpenClipboard(None);
    for _ in 0..10 {
        if opened.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
        opened = OpenClipboard(None);
    }
    opened
}

/// O começo do texto que está na área de transferência.
pub fn clip_item() -> Option<String> {
    const MAXIMUM: usize = 4096;
    unsafe {
        open_clipboard().ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let m = HGLOBAL(h.0);
            let p = GlobalLock(m) as *const u16;
            if p.is_null() {
                return None;
            }
            // O tamanho é o do bloco: quem copiou pode não ter posto o zero do fim.
            let v = std::slice::from_raw_parts(p, (GlobalSize(m) / 2).min(MAXIMUM));
            let s = String::from_utf16_lossy(v.split(|&u| u == 0).next().unwrap_or_default());
            let _ = GlobalUnlock(m);
            Some(s)
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn copy_out(text: &str) -> Result<(), String> {
    let failure = |e: windows_core::Error| doca_i18n::tf("não copiou: {}", &[&e.message()]);
    let utf: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        open_clipboard().map_err(failure)?;
        let r = (|| {
            let m = GlobalAlloc(GMEM_MOVEABLE, utf.len() * 2)?;
            let p = GlobalLock(m) as *mut u16;
            if p.is_null() {
                let e = windows_core::Error::from_thread();
                let _ = GlobalFree(Some(m));
                return Err(e);
            }
            p.copy_from_nonoverlapping(utf.as_ptr(), utf.len());
            let _ = GlobalUnlock(m);
            // Se der certo, a memória passa a ser do Windows.
            EmptyClipboard().and_then(|_| SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0)))).inspect_err(|_| {
                let _ = GlobalFree(Some(m));
            })
        })();
        let _ = CloseClipboard();
        r.map(|_| ()).map_err(failure)
    }
}

/// Em minúsculas, sem acentos, com um espaço no lugar de cada pontuação.
fn simplify(s: &str) -> String {
    let de: Vec<u16> = s.encode_utf16().collect();
    let mut dest = vec![0u16; de.len() * 4 + 8];
    let n = unsafe { NormalizeString(NormalizationD, &de, Some(&mut dest)) };
    let is_open = if n > 0 { String::from_utf16_lossy(&dest[..n as usize]) } else { s.to_string() };
    let cleaned: String =
        is_open.chars().filter(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}')).flat_map(char::to_lowercase).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sum_comes_first_and_nothing_if_the_text_changed() {
        let v = search("15% de 300", &|| true);
        assert_eq!((v[0].title.as_str(), v[0].detail.as_str(), v[0].kind), ("45", "15% de 300", HitKind::Calc));
        let t = search("timer 1h30", &|| true);
        assert_eq!((t[0].id.as_str(), t[0].title.as_str(), t[0].kind), ("timer:5400", "1:30:00", HitKind::Timer));
        assert_eq!(search("pomodoro", &|| true)[0].id, "timer:pomodoro");
        assert!(search("timer", &|| true).iter().all(|a| a.kind != HitKind::Timer));
        let order = |t| [HitKind::Timer, HitKind::Calc, HitKind::SettingPage, HitKind::File].iter().position(|x| *x == t).unwrap();
        for text in ["15% de 300", "som", "rede"] {
            let v = search(text, &|| true);
            assert!(v.is_sorted_by_key(|a| order(a.kind)));
            for (t, n) in [(HitKind::Calc, 1), (HitKind::SettingPage, 4), (HitKind::File, 6)] {
                assert!(v.iter().filter(|a| a.kind == t).count() <= n);
            }
        }
        assert!(search("som", &|| false).is_empty());
        assert!(search("", &|| true).is_empty());
    }

    #[test]
    fn open_refuses_what_did_not_come_from_here() {
        let a = |id: &str, kind| Hit { id: id.into(), title: String::new(), detail: String::new(), kind, icon: None };
        assert!(open(&a("ms-settings:inventada", HitKind::SettingPage)).is_err());
        assert!(open(&a(r"C:\Windows\System32\calc.exe", HitKind::SettingPage)).is_err());
        for id in ["Chrome", "https://a.b", "calc.exe", r"C:\nao\existe\nunca.txt"] {
            assert!(open(&a(id, HitKind::File)).is_err(), "{id}");
        }
    }
}
