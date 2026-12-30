//! What the cards next to the dock say, and what their buttons do.
use doca_i18n::{t, tf};
use doca_types::*;
use std::path::Path;

/// The name comes from outside. Without what turns the writing around, `annexe.pdf` can't be an `annfdp.exe`.
fn readable(name: &str) -> String {
    name.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect()
}

pub fn code(who: &str, code: String) -> Tip {
    let title = if who.is_empty() { t("Código de acesso").into() } else { tf("Código de {}", &[&readable(who)]) };
    // In two halves it's easier to read.
    let text = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code.clone() };
    Tip { icon: '\u{E8D7}', title, text, buttons: vec![(t("Copiar"), TipAction::CopyCode(code))] }
}

pub fn download(file: &Path) -> Tip {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let buttons = vec![(t("Abrir"), TipAction::OpenFile(file.into())), (t("Mostrar na pasta"), TipAction::ShowFile(file.into()))];
    Tip { icon: '\u{E896}', title: t("Download concluído").into(), text: readable(&name), buttons }
}

pub fn drive(d: &Drive) -> Tip {
    let buttons = vec![(t("Abrir"), TipAction::OpenDrive(d.letter)), (t("Ejetar"), TipAction::EjectDrive(d.letter))];
    Tip { icon: '\u{E88E}', title: t("Disco conectado").into(), text: format!("{} ({}:)", readable(&d.name), d.letter), buttons }
}

/// May take a while: call off the UI thread.
pub fn act(a: TipAction, window: Window) -> Result<(), String> {
    let app = |p: &Path| App { id: p.to_string_lossy().into_owned(), name: p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(), exe: Some(p.into()) };
    match a {
        TipAction::CopyCode(c) if doca_clipboard::copy_private(window, &c) => Ok(()),
        TipAction::CopyCode(_) => Err(t("Não deu para copiar. Tentar de novo").into()),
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
    fn a_name_can_not_hide_its_ending() {
        assert_eq!(download(Path::new("C:\\a\\foto\u{202e}gpj.exe")).text, "fotogpj.exe");
        assert_eq!(code("Banco", "123456".into()).text, "123 456");
        assert_eq!(code("Banco", "1234".into()).buttons[0].1, TipAction::CopyCode("1234".into()));
    }
}
