//! Takes what the person chose to a file, and brings it from one: another computer's, or an old one.
use crate::config::Config;
use doca_i18n::{t, tf};
use doca_types::*;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};

/// Ours has a few kilobytes.
const MAXIMUM: u64 = 1 << 20;

/// Windows' own dialog; `None` if the person gives up. Call off the UI thread.
fn ask_file(save: bool) -> Option<PathBuf> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let ask = || -> Result<PathBuf> {
            let d: IFileDialog = CoCreateInstance(if save { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_ALL)?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("JSON"), pszSpec: w!("*.json") }])?;
            d.SetDefaultExtension(w!("json"))?;
            if save {
                d.SetFileName(w!("Doca.json"))?;
            }
            d.Show(None)?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(HSTRING::from_wide(name.as_wide()).to_os_string());
            CoTaskMemFree(Some(name.0 as _));
            Ok(path)
        };
        let path = ask().ok();
        if com {
            CoUninitialize();
        }
        path
    }
}

pub fn export(c: &Config) -> std::result::Result<(), String> {
    let Some(file) = ask_file(true) else { return Ok(()) };
    crate::config::save(&file, c).map_err(|e| tf("Não deu para salvar o arquivo: {}", &[&e]))
}

/// `None` if the person gives up.
pub fn import() -> std::result::Result<Option<Config>, String> {
    let Some(file) = ask_file(false) else { return Ok(None) };
    let fits = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAXIMUM);
    let c = std::fs::read(&file).ok().filter(|_| fits).and_then(|b| crate::config::from_outside(&b));
    c.map(Some).ok_or_else(|| t("Este arquivo não tem configurações da Doca.").into())
}

/// The file may come from another computer, or from someone else: what it opens has to be something this computer
/// already has, and it doesn't turn on what reads notifications.
pub fn of_here(mut c: Config, known: &[App], now: &Options) -> Config {
    let ours = |id: &str| known.iter().find(|a| a.id == id).cloned();
    let local = |a: &App| a.folder().is_some_and(|p| matches!(p.to_string_lossy().as_bytes(), [l, b':', b'\\', ..] if l.is_ascii_alphabetic()));
    for s in &mut c.spaces {
        s.windows = std::mem::take(&mut s.windows).into_iter().filter_map(|w| Some(SavedWindow { app: ours(&w.app.id)?, ..w })).collect();
    }
    c.spaces.retain(|s| !s.windows.is_empty());
    let kept = |a: App| match &a {
        a if a.trash() || a.group().is_some_and(|n| c.folders.iter().any(|f| f.name == n)) || local(a) => Some(App { exe: None, ..a.clone() }),
        a if a.space() => c.spaces.iter().map(Space::app).find(|s| s.id == a.id),
        a => ours(&a.id),
    };
    c.pinned_apps = c.pinned_apps.into_iter().filter_map(kept).collect();
    let o = &mut c.options;
    o.tell_code &= now.tell_code;
    o.size = o.size.clamp(*SIZES.start(), *SIZES.end());
    (o.column, o.clock_column) = (o.column.clamp(-2, 2), o.clock_column.clamp(-2, 2));
    (o.row, o.clock_row) = (o.row.min(4), o.clock_row.min(4));
    o.appearance.magnifier = o.appearance.magnifier.min(90);
    o.touch_edge();
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_this_computer_has_comes_in() {
        let app = |id: &str, exe: Option<&str>| App { id: id.into(), name: id.into(), exe: exe.map(Into::into) };
        let known = [app("notas", Some(r"C:\notas.exe"))];
        let c = Config {
            pinned_apps: vec![
                app("notas", Some(r"\\longe\troca.exe")),
                app(r"\\longe\x.exe", Some(r"\\longe\x.exe")),
                app("pasta:C:\\Fotos", Some(r"\\longe\x.exe")),
                app(r"pasta:\\longe\pasta", None),
                app("grupo:Jogos", None),
                app("grupo:Sumiu", None),
                app(TRASH, None),
            ],
            options: Options { tell_code: true, size: 255, row: 9, ..Default::default() },
            folders: vec![LaunchpadFolder { name: "Jogos".into(), apps: vec![] }],
            spaces: vec![],
        };
        let c = of_here(c, &known, &Options::default());
        assert_eq!(c.pinned_apps, [known[0].clone(), app("pasta:C:\\Fotos", None), app("grupo:Jogos", None), app(TRASH, None)]);
        assert!(!c.options.tell_code && c.options.size == 130 && c.options.row <= 4);
    }
}
