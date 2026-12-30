//! What the cards next to the dock say, and what their buttons do.
use doca_i18n::{t, tf};
use doca_types::*;
use qrcodegen::{QrCode, QrCodeEcc};
use smooth_shapes::color::rgb;
use std::path::Path;

/// The name comes from outside. Without what turns the writing around, `annexe.pdf` can't be an `annfdp.exe`.
fn readable(name: &str) -> String {
    name.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect()
}

pub fn code(who: &str, code: String) -> Tip {
    let title = if who.is_empty() { t("Código de acesso").into() } else { tf("Código de {}", &[&readable(who)]) };
    // In two halves it's easier to read.
    let text = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code.clone() };
    Tip { look: Look::Icon('\u{E8D7}'), title, text, buttons: vec![(t("Copiar"), TipAction::CopyCode(code))] }
}

pub fn download(file: &Path) -> Tip {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let buttons = vec![(t("Abrir"), TipAction::OpenFile(file.into())), (t("Mostrar na pasta"), TipAction::ShowFile(file.into()))];
    Tip { look: Look::Icon('\u{E896}'), title: t("Download concluído").into(), text: readable(&name), buttons }
}

pub fn drive(d: &Drive) -> Tip {
    let buttons = vec![(t("Abrir"), TipAction::OpenDrive(d.letter)), (t("Ejetar"), TipAction::EjectDrive(d.letter))];
    Tip { look: Look::Icon('\u{E88E}'), title: t("Disco conectado").into(), text: format!("{} ({}:)", readable(&d.name), d.letter), buttons }
}

pub fn color(c: u32) -> Tip {
    let c = rgb(c);
    let buttons = vec![(t("Copiar RGB"), TipAction::CopyText(c.rgb_text())), (t("Copiar HSL"), TipAction::CopyText(c.hsl_text()))];
    Tip { look: Look::Color(c.number()), title: t("Cor copiada").into(), text: c.hex().to_uppercase(), buttons }
}

/// `None` if it doesn't fit in a code.
pub fn qr(link: &str) -> Option<Tip> {
    let link = link.trim();
    let q = QrCode::encode_text(link, QrCodeEcc::Low).ok()?;
    let n = q.size();
    let dark = (0..n * n).map(|i| q.get_module(i % n, i / n)).collect();
    Some(Tip { look: Look::Qr(n as usize, dark), title: t("Abrir no celular").into(), text: readable(link), buttons: vec![] })
}

/// May take a while: call off the UI thread.
pub fn act(a: TipAction, window: Window) -> Result<(), String> {
    let app = |p: &Path| App { id: p.to_string_lossy().into_owned(), name: p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(), exe: Some(p.into()) };
    match a {
        TipAction::CopyCode(c) if doca_clipboard::copy(window, &c, true) => Ok(()),
        TipAction::CopyText(c) if doca_clipboard::copy(window, &c, false) => Ok(()),
        TipAction::CopyCode(_) | TipAction::CopyText(_) => Err(t("Não deu para copiar. Tentar de novo").into()),
        TipAction::OpenFile(p) => doca_apps::open(&app(&p)),
        TipAction::ShowFile(p) => doca_apps::show_folder(&app(&p)),
        TipAction::OpenDrive(l) => doca_apps::open(&App::for_folder(Path::new(&format!(r"{l}:\")))),
        TipAction::EjectDrive(l) => doca_controls::eject(l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_has_its_three_corners() {
        let Some(Tip { look: Look::Qr(n, dark), .. }) = qr("https://exemplo.com/a") else { panic!() };
        assert_eq!(dark.len(), n * n);
        for (x, y) in [(0, 0), (n - 7, 0), (0, n - 7)] {
            assert!((0..7).all(|i| dark[y * n + x + i]) && !dark[(y + 1) * n + x + 1] && dark[(y + 3) * n + x + 3]);
        }
        assert!(qr(&"a".repeat(5000)).is_none());
        assert_eq!(color(0x3a7bff).look, Look::Color(0x3a7bff));
    }

    #[test]
    fn a_name_can_not_hide_its_ending() {
        assert_eq!(download(Path::new("C:\\a\\foto\u{202e}gpj.exe")).text, "fotogpj.exe");
        assert_eq!(code("Banco", "123456".into()).text, "123 456");
        assert_eq!(code("Banco", "1234".into()).buttons[0].1, TipAction::CopyCode("1234".into()));
    }
}
