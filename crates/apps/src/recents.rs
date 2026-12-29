//! What an app opened lately, as in the jump list of the Windows taskbar.
use crate::drop_on::open_with;
use crate::{folder, open, text, Com};
use doca_i18n::tf;
use doca_types::{App, Recent};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_HIDDEN};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    ApplicationDocumentLists, Common::IObjectArray, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows, IApplicationDocumentLists, IShellItem,
    ADLT_RECENT, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};
use windows_core::HSTRING;

/// Newest first. Reads the disk: call off the UI thread.
pub fn recents(app: &App, max: usize) -> Vec<Recent> {
    if let Some(p) = app.folder() {
        return in_folder(p, max);
    }
    if app.trash() {
        return vec![];
    }
    let _com = Com::fresh();
    ids(app).iter().map(|id| from_id(id, max)).find(|v| !v.is_empty()).unwrap_or_default()
}

/// The names Windows may have stored the list under: the Start menu one and, for apps that don't declare one, the one
/// made from the executable path.
pub(crate) fn ids(app: &App) -> Vec<String> {
    let mut v = vec![app.id.clone()];
    if let Some(exe) = executable(app) {
        v.extend([by_path(&exe), Some(exe.to_string_lossy().into_owned())].into_iter().flatten());
    }
    v.dedup();
    v
}

/// The executable; for an open program that isn't in the menu it is the id itself.
pub(crate) fn executable(app: &App) -> Option<PathBuf> {
    app.exe.clone().or_else(|| Some(PathBuf::from(&app.id)).filter(|p| p.is_absolute() && crate::extension(p) == "exe"))
}

/// `{pasta conhecida}\resto`, the reverse of `resolve`.
fn by_path(exe: &Path) -> Option<String> {
    // System32 before Windows, which contains it.
    [FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows].iter().find_map(|g| {
        let (base, exe) = (folder(g)?.to_string_lossy().into_owned() + "\\", exe.to_string_lossy());
        let rest = exe.get(..base.len()).filter(|i| i.eq_ignore_ascii_case(&base)).map(|_| &exe[base.len()..])?;
        Some(format!("{{{g:?}}}\\{rest}"))
    })
}

fn from_id(id: &str, max: usize) -> Vec<Recent> {
    let list = || unsafe {
        let listings: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        listings.SetAppID(&HSTRING::from(id))?;
        listings.GetList::<IObjectArray>(ADLT_RECENT, 0)
    };
    // No list is an error for some ids and an empty list for others.
    let Ok(list) = list() else { return vec![] };
    let n = unsafe { list.GetCount() }.unwrap_or(0);
    (0..n).filter_map(|i| read(&unsafe { list.GetAt(i) }.ok()?)).take(max).collect()
}

fn read(item: &IShellItem) -> Option<Recent> {
    let name = |shape| text(unsafe { item.GetDisplayName(shape) });
    let target = name(SIGDN_DESKTOPABSOLUTEPARSING)?;
    // The rest are internal calls between programs, like `ms-gamingoverlay:`, which tell the user nothing.
    let suits = match name(SIGDN_FILESYSPATH) {
        Some(p) => !has_vanished(Path::new(&p)),
        None => page(&target),
    };
    suits.then_some(())?;
    Some(Recent { name: name(SIGDN_NORMALDISPLAY)?, target })
}

pub(crate) fn page(target: &str) -> bool {
    target.starts_with("https://") || target.starts_with("http://")
}

/// Only claims it when it can tell without waiting on the network.
fn has_vanished(p: &Path) -> bool {
    const DRIVE_REMOTE: u32 = 4;
    let local = match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => unsafe { GetDriveTypeW(&HSTRING::from(format!("{}:\\", d as char))) != DRIVE_REMOTE },
            _ => false,
        },
        _ => false,
    };
    local && matches!(p.try_exists(), Ok(false))
}

fn in_folder(p: &Path, max: usize) -> Vec<Recent> {
    let mut v: Vec<_> = std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 == 0)?;
            // A downloaded or copied file may carry an old modification date.
            Some((m.creation_time().max(m.last_write_time()), Recent { name: e.file_name().to_string_lossy().into_owned(), target: e.path().to_string_lossy().into_owned() }))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    v.into_iter().take(max).map(|x| x.1).collect()
}

/// Opens with the icon's app or, if that doesn't open it, with the default program.
pub fn open_recent(app: &App, r: &Recent) -> Result<(), String> {
    let path = Path::new(&r.target);
    if has_vanished(path) {
        return Err(tf("{} não existe mais", &[&r.name]));
    }
    let with_app = app.folder().is_none() && !app.trash() && !explorer_app(app) && (path.is_absolute() || page(&r.target));
    if with_app && open_with(app, &[&r.target]).is_ok() {
        return Ok(());
    }
    open(&App { id: r.target.clone(), name: r.name.clone(), exe: None })
}

/// Explorer doesn't open files: it only passes them on, or shows the folder.
pub(crate) fn explorer_app(app: &App) -> bool {
    executable(app).and_then(|e| Some(e.file_name()?.eq_ignore_ascii_case("explorer.exe"))).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve;
    use std::time::{Duration, SystemTime};

    #[test]
    fn the_id_from_the_path_is_the_menu_one() {
        for id in [r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe", r"{6D809377-6AF0-444B-8957-A3773F02200E}\A b\c.exe"] {
            assert_eq!(by_path(Path::new(&resolve(id).unwrap())).as_deref(), Some(id));
        }
        assert_eq!(by_path(Path::new(r"C:\á\é.exe")), None);
    }

    #[test]
    fn what_vanished_leaves_and_the_network_is_not_checked() {
        assert!(has_vanished(Path::new(r"C:\nao\existe\nunca.txt")));
        assert!(!has_vanished(&std::env::temp_dir()));
        assert!(!has_vanished(Path::new(r"\\maquina-que-nao-existe\x\y.txt")));
        assert!(!has_vanished(Path::new("https://a.b/")));
        let r = Recent { name: "nunca".into(), target: r"C:\nao\existe\nunca.txt".into() };
        assert!(open_recent(&App { id: "x".into(), name: "x".into(), exe: None }, &r).is_err());
    }

    #[test]
    fn a_folder_shows_the_new_ones_first_without_hidden() {
        let p = std::env::temp_dir().join(format!("doca-recentes-{}", std::process::id()));
        std::fs::create_dir_all(p.join("sub")).unwrap();
        for (name, in_secs) in [("b.txt", 100), ("a.txt", 200), ("oculto.txt", 300)] {
            std::fs::File::create(p.join(name)).unwrap().set_modified(SystemTime::now() + Duration::from_secs(in_secs)).unwrap();
        }
        use windows::Win32::Storage::FileSystem::SetFileAttributesW;
        unsafe { SetFileAttributesW(&HSTRING::from(p.join("oculto.txt").as_path()), FILE_ATTRIBUTE_HIDDEN) }.unwrap();
        let app = App::for_folder(&p);
        let names = |max| recents(&app, max).into_iter().map(|r| r.name).collect::<Vec<_>>();
        assert_eq!(names(9), ["a.txt", "b.txt", "sub"]);
        assert_eq!(names(1), ["a.txt"]);
        std::fs::remove_dir_all(&p).unwrap();
        assert!(names(9).is_empty());
        assert!(recents(&App { id: doca_types::TRASH.into(), name: "Lixeira".into(), exe: None }, 9).is_empty());
    }
}
