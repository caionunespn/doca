//! Takes what the person chose to a file, and brings it from one: another computer's, or an old one.
use crate::config::Config;
use doca_i18n::{t, tf};
use doca_types::*;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};

/// Ours has a few kilobytes.
const MAXIMUM: u64 = 1 << 20;

/// Windows' own dialog; `None` if the person gives up. Call off the UI thread.
/// `name` is of the file to save, and its ending is the kind.
pub fn ask_file(kind: &str, save: Option<&str>) -> Option<PathBuf> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let ask = || -> Result<PathBuf> {
            let d: IFileDialog = CoCreateInstance(if save.is_some() { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_ALL)?;
            let (name, ending) = (HSTRING::from(kind.to_uppercase()), HSTRING::from(format!("*.{kind}")));
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(ending.as_ptr()) }])?;
            d.SetDefaultExtension(&HSTRING::from(kind))?;
            if let Some(n) = save {
                d.SetFileName(&HSTRING::from(n))?;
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
    let Some(file) = ask_file("json", Some("Doca.json")) else { return Ok(()) };
    crate::config::save(&file, c).map_err(|e| tf("Não deu para salvar o arquivo: {}", &[&e]))
}

/// `None` if the person gives up.
pub fn import() -> std::result::Result<Option<Config>, String> {
    let Some(file) = ask_file("json", None) else { return Ok(None) };
    bring(&file).map(Some).ok_or_else(|| t("Este arquivo não tem configurações da Doca.").into())
}

fn bring(file: &Path) -> Option<Config> {
    let fits = std::fs::metadata(file).is_ok_and(|m| m.len() <= MAXIMUM);
    std::fs::read(file).ok().filter(|_| fits).and_then(|b| crate::config::from_outside(&b))
}

/// The file may come from another computer, or from someone else: what it opens has to be something this computer
/// already has, and it doesn't turn on what reads notifications. `installed` are the store's items.
pub fn of_here(mut c: Config, known: &[App], installed: &[String], now: &Options) -> Config {
    c.store.theme = c.store.theme.filter(|t| installed.contains(t));
    c.store.widgets.retain(|w| w.key > BAR && installed.contains(&w.item));
    c.blocks.0.retain(|b| b.key <= BAR || c.store.widgets.iter().any(|w| w.key == b.key));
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
            store: StoreConfig {
                theme: Some("sumiu".into()),
                widgets: [(2, "mes"), (3, "sumiu"), (DOCK, "mes")].map(|(key, item)| Placed { key, item: item.into(), full: true, leaves_doca: true, options: Default::default() }).into(),
                last_catalog: 9,
            },
            blocks: Board(
                [DOCK, 2, 3, 8]
                    .map(|key| Block { key, place: Place::Held { to: DOCK, flank: Flank::Left, along: Along { align: Align::Start, off: 0 } }, upright: false, below: true, reserves: false })
                    .into(),
            ),
        };
        let c = of_here(c, &known, &["mes".into()], &Options::default());
        assert_eq!((c.store.theme, c.store.widgets.len(), c.store.widgets[0].key), (None, 1, 2));
        assert_eq!(c.blocks.0.iter().map(|b| b.key).collect::<Vec<_>>(), [DOCK, 2]);
        assert_eq!(c.pinned_apps, [known[0].clone(), app("pasta:C:\\Fotos", None), app("grupo:Jogos", None), app(TRASH, None)]);
        assert!(!c.options.tell_code && c.options.size == 130 && c.options.row <= 4);
    }

    #[test]
    fn what_was_exported_comes_back_and_the_rest_is_refused() {
        let folder = std::env::temp_dir().join(format!("doca-copia-{}", std::process::id()));
        let file = folder.join("Doca ção.json");
        let app = App { id: "notas".into(), name: "Notas".into(), exe: Some(r"C:\notas.exe".into()) };
        let mut c = Config {
            pinned_apps: vec![app.clone()],
            options: Options { size: 80, tell_drive: false, side: Side::Left, ..Default::default() },
            folders: vec![LaunchpadFolder { name: "Jogos".into(), apps: vec!["notas".into()] }],
            spaces: vec![],
            ..Default::default()
        };
        // As every change in the Settings does.
        c.options.touch_edge();
        crate::config::save(&file, &c).unwrap();
        let came = bring(&file).unwrap();
        assert_eq!(came, c);
        assert_eq!(of_here(came, &[app], &[], &c.options), c, "on the same computer nothing is lost");
        for bad in ["", "{", "[]", r#"{"opcoes":3}"#, r#"{"outro":"programa"}"#] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(bring(&file), None, "{bad}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bad, "the person's file stays as it was");
        }
        std::fs::write(&file, format!(r#"{{"opcoes":{{}}}}{}"#, " ".repeat(MAXIMUM as usize))).unwrap();
        assert_eq!(bring(&file), None, "too big to be ours");
        assert_eq!(bring(&folder.join("nada.json")), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
