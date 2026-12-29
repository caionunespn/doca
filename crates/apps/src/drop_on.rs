//! O que acontece com arquivos soltos em cima de um ícone da dock.
use crate::recents::{executable, explorer_app};
use crate::{extension, ignore_cancel, item, launch, open, text, Com};
use doca_i18n::{t, tf};
use doca_types::App;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_Arguments;
use windows::Win32::Storage::FileSystem::GetVolumePathNameW;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDataObject, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    BHID_DataObject, FileOperation, IAssocHandler, IFileOperation, IObjectWithAppUserModelID, IShellItem, IShellItem2, IShellItemArray, SHAssocEnumHandlers, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHGetIDListFromObject, ASSOC_FILTER_NONE, FILEOPERATION_FLAGS, FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOF_WANTNUKEWARNING,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
use windows_core::{Interface, HSTRING, PCWSTR};

/// Num programa, abre com ele; numa pasta, move para lá (copia, se vier de outro disco); na Lixeira, joga fora.
/// Só volta quando o Windows termina, com as janelas dele no meio.
pub fn drop_on(app: &App, files: &[PathBuf]) -> Result<(), String> {
    drop_as(app, files, FILEOPERATION_FLAGS(0))
}

fn drop_as(app: &App, files: &[PathBuf], extra: FILEOPERATION_FLAGS) -> Result<(), String> {
    // Um nome relativo seria procurado pelo shell na Área de Trabalho.
    if let Some(a) = files.iter().find(|a| !a.is_absolute()) {
        return Err(format!("caminho recusado: {}", a.display()));
    }
    if files.is_empty() {
        return Ok(());
    }
    if app.trash() {
        return throw_away(files, extra).map_err(|e| tf("Não mandou para a Lixeira: {}", &[&e.message()]));
    }
    if let Some(destination) = app.folder() {
        return move_by(files, destination, extra).map_err(|e| tf("Não moveu para {}: {}", &[&app.name, &e.message()]));
    }
    if explorer_app(app) {
        let mut folders: Vec<&Path> = files.iter().filter_map(|a| if a.is_dir() { Some(a.as_path()) } else { a.parent() }).collect();
        folders.sort();
        folders.dedup();
        return folders.into_iter().try_for_each(|p| open(&App::for_folder(p)));
    }
    open_with(app, &files.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>())
}

/// Abre os caminhos com o programa, todos num pedido só. Um endereço da web também serve, fora os apps da loja.
pub(crate) fn open_with(app: &App, targets: &[impl AsRef<str>]) -> Result<(), String> {
    let _com = Com::fresh();
    let failure = |e: windows_core::Error| tf("{} não abriu: {}", &[&app.name, &e.message()]);
    let Some(exe) = executable(app) else {
        if !app.id.contains('!') {
            return Err(tf("{} não recebe arquivos", &[&app.name]));
        }
        return with_store_app(app, targets);
    };
    // Os do próprio atalho vêm antes, como quando se solta em cima dele: há quem seja um script de outro programa.
    let from_shortcut = item(&app.id).and_then(|i| i.cast::<IShellItem2>()).ok().and_then(|i| text(unsafe { i.GetString(&PKEY_Link_Arguments) }));
    let arguments = arguments(from_shortcut.as_deref().unwrap_or_default(), targets)?;
    let (file, arguments, directory) = (HSTRING::from(exe.as_path()), HSTRING::from(arguments), exe.parent().map(HSTRING::from).unwrap_or_default());
    launch(SHELLEXECUTEINFOW { lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(arguments.as_ptr()), lpDirectory: PCWSTR(directory.as_ptr()), ..Default::default() }).map_err(failure)
}

/// Pelo mesmo caminho do "Abrir com" do Windows, que só tem o app nos tipos que ele aceita. O pedido direto,
/// `ActivateForFile`, é recusado pelos que são programas comuns empacotados, como o Paint.
fn with_store_app(app: &App, targets: &[impl AsRef<str>]) -> Result<(), String> {
    let mut opener = None;
    let mut seen_ones = vec![];
    for target in targets.iter().map(|a| Path::new(a.as_ref())) {
        let ext = extension(target);
        if seen_ones.contains(&ext) {
            continue;
        }
        let hit = if target.is_dir() { None } else { store_opener(&app.id, &ext) };
        opener = Some(hit.ok_or_else(|| tf("{} não abre {}", &[&app.name, &target.file_name().unwrap_or_default().to_string_lossy()]))?);
        seen_ones.push(ext);
    }
    let Some(opener) = opener else { return Ok(()) };
    let opens = || unsafe {
        let info_data: IDataObject = items(targets.iter().map(|a| HSTRING::from(a.as_ref())))?.BindToHandler(None, &BHID_DataObject)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        opener.Invoke(&info_data).or_else(ignore_cancel)
    };
    opens().map_err(|e| tf("{} não abriu: {}", &[&app.name, &e.message()]))
}

fn store_opener(aumid: &str, ext: &str) -> Option<IAssocHandler> {
    let everything = unsafe { SHAssocEnumHandlers(&HSTRING::from(format!(".{ext}")), ASSOC_FILTER_NONE) }.ok()?;
    std::iter::from_fn(|| {
        let mut v = [None];
        unsafe { everything.Next(&mut v, None) }.ok()?;
        let [a] = v;
        a
    })
    .find(|a| a.cast::<IObjectWithAppUserModelID>().ok().and_then(|o| text(unsafe { o.GetAppID() })).is_some_and(|i| i.eq_ignore_ascii_case(aumid)))
}

fn arguments(from_shortcut: &str, targets: &[impl AsRef<str>]) -> Result<String, String> {
    let mut s = from_shortcut.trim().to_string();
    for a in targets.iter().map(|a| a.as_ref()) {
        if a.contains('"') {
            return Err(format!("caminho recusado: {a}"));
        }
        if !s.is_empty() {
            s.push(' ');
        }
        // Barras antes da aspa a anulariam, como em "C:\": cada uma vai em dobro.
        s += &format!("\"{a}{}\"", &a[a.trim_end_matches('\\').len()..]);
    }
    // O limite do Windows é 32767, com o executável junto.
    (s.encode_utf16().count() < 32000).then_some(s).ok_or_else(|| t("Arquivos demais de uma vez").into())
}

fn items(paths: impl Iterator<Item = HSTRING>) -> windows_core::Result<IShellItemArray> {
    unsafe {
        let mut pidls = vec![];
        let r = paths
            .map(|c| SHGetIDListFromObject(&SHCreateItemFromParsingName::<_, _, IShellItem>(&c, None)?))
            .try_for_each(|p| p.map(|p| pidls.push(p as *const _)))
            .and_then(|()| SHCreateShellItemArrayFromIDLists(&pidls));
        pidls.iter().for_each(|p| CoTaskMemFree(Some(*p as *const c_void)));
        r
    }
}

fn of_files<'a>(v: impl IntoIterator<Item = &'a PathBuf>) -> windows_core::Result<IShellItemArray> {
    items(v.into_iter().map(|a| HSTRING::from(a.as_path())))
}

fn operation(options: FILEOPERATION_FLAGS) -> windows_core::Result<IFileOperation> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | options)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        Ok(op)
    }
}

fn move_by(files: &[PathBuf], destination: &Path, extra: FILEOPERATION_FLAGS) -> windows_core::Result<()> {
    let _com = Com::fresh();
    let same_as = |a: &Path| a.as_os_str().eq_ignore_ascii_case(destination.as_os_str());
    // O que já está lá fica como está.
    let (here, outsider): (Vec<_>, Vec<_>) = files.iter().filter(|a| !same_as(a) && !a.parent().is_some_and(same_as)).partition(|a| same_volume(a, destination));
    if here.is_empty() && outsider.is_empty() {
        return Ok(());
    }
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(destination), None)?;
        let op = operation(FOF_NOCONFIRMMKDIR | extra)?;
        if !here.is_empty() {
            op.MoveItems(&of_files(here)?, &folder)?;
        }
        if !outsider.is_empty() {
            op.CopyItems(&of_files(outsider)?, &folder)?;
        }
        op.PerformOperations().or_else(ignore_cancel)
    }
}

/// O que não cabe na Lixeira, ou vem de um disco sem uma, o Windows pergunta antes de apagar.
fn throw_away(files: &[PathBuf], extra: FILEOPERATION_FLAGS) -> windows_core::Result<()> {
    let _com = Com::fresh();
    unsafe {
        let op = operation(FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | extra)?;
        op.DeleteItems(&of_files(files)?)?;
        op.PerformOperations().or_else(ignore_cancel)
    }
}

/// Na dúvida, `false`: copiar não tira nada do lugar.
fn same_volume(a: &Path, b: &Path) -> bool {
    let volume = |p: &Path| {
        let mut v = vec![0u16; 1024];
        unsafe { GetVolumePathNameW(&HSTRING::from(p), &mut v) }.ok()?;
        Some(String::from_utf16_lossy(&v).trim_end_matches('\0').to_lowercase())
    };
    // O volume de uma pasta que é ela mesma um ponto de montagem é o de dentro; quem se move é a entrada na de fora.
    volume(a.parent().unwrap_or(a)).is_some_and(|v| Some(v) == volume(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trash_is_empty;
    use doca_types::TRASH;
    use windows::Win32::UI::Shell::FOF_NO_UI;

    fn app(id: &str) -> App {
        App { id: id.into(), name: "x".into(), exe: None }
    }

    #[test]
    fn quoted_arguments() {
        assert_eq!(arguments("", &[r"C:\a b.txt", r"D:\"]).unwrap(), r#""C:\a b.txt" "D:\\""#);
        assert_eq!(arguments("", &[r"C:\a\\", "b"]).unwrap(), r#""C:\a\\\\" "b""#);
        assert_eq!(arguments(" --x ", &["https://a.b/"]).unwrap(), r#"--x "https://a.b/""#);
        assert!(arguments("", &["a\" b"]).is_err());
        assert!(arguments("", &vec!["x".repeat(200); 200]).is_err());
    }

    #[test]
    fn refuses_without_opening_anything() {
        assert!(drop_on(&app("x"), &[]).is_ok());
        assert!(drop_on(&app(TRASH), &["solto.txt".into()]).is_err());
        assert!(drop_on(&app("steam://rungameid/1"), &[r"C:\x.txt".into()]).is_err());
        assert!(drop_on(&app(r"pasta:C:\nao\existe"), &[std::env::temp_dir()]).is_err());
    }

    /// Um tipo que nenhum app da loja declara, e uma pasta: recusa antes de abrir.
    #[test]
    fn a_store_app_only_with_what_it_opens() {
        let store_app = app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert!(drop_on(&store_app, &[r"C:\nao\existe.docaxyz".into()]).is_err());
        assert!(drop_on(&store_app, &[std::env::temp_dir()]).is_err());
    }

    #[test]
    fn volumes() {
        let t = std::env::temp_dir();
        assert!(same_volume(&t.join("a"), &t));
        assert!(!same_volume(Path::new(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\a\b"), &t));
    }

    #[test]
    fn moves_to_the_folder_and_sends_to_the_trash() {
        let base = std::env::temp_dir().join(format!("doca-soltar-{}", std::process::id()));
        let destination = base.join("destino");
        std::fs::create_dir_all(&destination).unwrap();
        let files = ["um.txt", "dois.txt"].map(|n| base.join(n));
        files.iter().for_each(|a| std::fs::write(a, "doca").unwrap());
        let folder = App::for_folder(&destination);
        drop_as(&folder, &files, FOF_NO_UI).unwrap();
        let moved_ones = ["um.txt", "dois.txt"].map(|n| destination.join(n));
        assert!(files.iter().all(|a| !a.exists()) && moved_ones.iter().all(|a| a.exists()));
        // Soltar o que já está lá, ou a pasta nela mesma, não faz nada.
        drop_as(&folder, &[moved_ones[0].clone(), destination.clone()], FOF_NO_UI).unwrap();
        assert!(moved_ones[0].exists());

        drop_as(&app(TRASH), &moved_ones[..1], FOF_NO_UI).unwrap();
        assert!(!moved_ones[0].exists() && moved_ones[1].exists() && !trash_is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
