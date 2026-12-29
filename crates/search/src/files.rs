//! Arquivos da pessoa pelo nome, no índice que o Windows já mantém.
use doca_types::{App, Hit, HitKind};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_ATTRIBUTE_TEMPORARY};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::Search::*;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};
use windows_core::{w, IUnknown, Interface, GUID, HSTRING};

const MAXIMUM: usize = 6;
const LIMIT: Duration = Duration::from_millis(500);
/// Lado do ícone, em pixels.
const ICON: u32 = 48;
/// Consultas abandonadas que ainda não voltaram; com o serviço travado, elas não podem se acumular.
const JOINED: usize = 4;
/// O dialeto padrão da OLE DB; a crate não traz.
const DIALECT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

static RUNNING_NOW: AtomicUsize = AtomicUsize::new(0);

pub fn find_all(text: &str, still: &dyn Fn() -> bool) -> Vec<Hit> {
    if text.chars().filter(|c| c.is_alphanumeric()).count() < 3 || !still() || RUNNING_NOW.load(Ordering::Relaxed) >= JOINED {
        return vec![];
    }
    let end = Instant::now() + LIMIT;
    let folders = folders();
    let Some(sql) = query(text, &folders) else { return vec![] };
    let (commands, receives) = channel();
    RUNNING_NOW.fetch_add(1, Ordering::Relaxed);
    // Numa thread à parte porque a consulta não tem como ser interrompida no meio.
    let born = std::thread::Builder::new().spawn(move || {
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            // Serviço parado ou índice desligado: só não há arquivos.
            let _ = do_work(&sql, &folders, &commands);
            if com {
                CoUninitialize();
            }
        }
        RUNNING_NOW.fetch_sub(1, Ordering::Relaxed);
    });
    if born.is_err() {
        RUNNING_NOW.fetch_sub(1, Ordering::Relaxed);
    }
    let mut v: Vec<Hit> = vec![];
    while still() && Instant::now() < end {
        match receives.recv_timeout(Duration::from_millis(15)) {
            // Primeiro todos sem ícone; depois, de novo, cada um com o seu.
            Ok(a) => match v.iter_mut().find(|x| x.id == a.id) {
                Some(x) => *x = a,
                None => v.push(a),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    v
}

/// O perfil e as pastas dele que a pessoa mudou de lugar.
fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    for id in [&FOLDERID_Profile, &FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos] {
        let Ok(p) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }) else { continue };
        let folder = PathBuf::from(String::from_utf16_lossy(unsafe { p.as_wide() }));
        unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
        if folder.is_absolute() && !v.iter().any(|b| folder.starts_with(b)) {
            v.push(folder);
        }
    }
    v
}

/// Cada palavra como começo de uma palavra do nome. Só letras e números passam: nada fecha as aspas nem vira
/// operador, e o índice já separa o resto. Bem mais rápido que um LIKE, que lê todos os nomes.
fn condition(word: &str) -> Option<String> {
    let cleaned_one: String = word.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let cleaned_one = cleaned_one.split_whitespace().collect::<Vec<_>>().join(" ");
    (!cleaned_one.is_empty()).then(|| format!("CONTAINS(System.FileName, '\"{cleaned_one}*\"')"))
}

/// Só o `SYSTEMINDEX` local. Cada palavra precisa estar no nome, em qualquer ordem.
fn query(text: &str, folders: &[PathBuf]) -> Option<String> {
    let names: Vec<String> = text.split_whitespace().take(8).filter_map(condition).collect();
    let where_to: Vec<String> = folders.iter().map(|p| format!("SCOPE='file:{}'", p.to_string_lossy().replace('\\', "/").replace('\'', "''"))).collect();
    (!names.is_empty() && !where_to.is_empty())
        .then(|| format!("SELECT System.ItemUrl FROM SYSTEMINDEX WHERE ({}) AND {} ORDER BY System.DateModified DESC", where_to.join(" OR "), names.join(" AND ")))
}

/// O caminho de um endereço do índice, que não vem com `%20`.
fn path(url: &str) -> Option<PathBuf> {
    let p = PathBuf::from(url.strip_prefix("file:")?.replace('/', "\\"));
    p.is_absolute().then_some(p)
}

/// Falso para o que é de programas, temporário ou oculto. Só olha abaixo das pastas da pessoa.
fn suits(p: &Path, folders: &[PathBuf]) -> bool {
    let Some(rest) = folders.iter().find_map(|b| p.strip_prefix(b).ok()) else { return false };
    let name = rest.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let outside = |c: &str| c.starts_with('.') || ["appdata", "temp", "tmp", "$recycle.bin"].contains(&c);
    let temporary = name.starts_with("~$") || [".tmp", ".temp", ".crdownload", ".part"].iter().any(|f| name.ends_with(f));
    !temporary && !rest.components().any(|c| outside(&c.as_os_str().to_string_lossy().to_lowercase()))
}

/// O ícone destes é escolhido por quem os fez e pode estar em outro computador, que o Windows iria procurar.
fn point_at(name: &str) -> bool {
    let name = name.to_lowercase();
    [".lnk", ".url", ".website", ".pif", ".scf", ".library-ms", ".searchconnector-ms", ".search-ms", ".theme", ".themepack", ".appref-ms"].iter().any(|f| name.ends_with(f))
}

/// Confere no disco: o índice pode estar atrasado, e uma pasta oculta esconde o que há dentro.
fn visible(p: &Path, folders: &[PathBuf]) -> bool {
    let attributes = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.file_attributes()).ok();
    let concealed = |a: u32| a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0;
    attributes(p).is_some_and(|a| !concealed(a) && a & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_TEMPORARY).0 == 0)
        && p.ancestors().skip(1).take_while(|d| !folders.iter().any(|b| b == d)).all(|d| attributes(d).is_some_and(|a| !concealed(a)))
}

#[repr(C)]
struct Row {
    state: u32,
    text: [u16; 1024],
}

/// Para quando ninguém mais escuta.
unsafe fn do_work(sql: &str, folders: &[PathBuf], commands: &Sender<Hit>) -> windows_core::Result<()> {
    let mut hits = vec![];
    read(sql, |url| {
        let Some(p) = path(url).filter(|p| suits(p, folders) && visible(p, folders)) else { return true };
        let id = p.to_string_lossy().into_owned();
        let a = Hit { title: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), detail: id.clone(), id, kind: HitKind::File, icon: None };
        hits.push(a.clone());
        commands.send(a).is_ok() && hits.len() < MAXIMUM
    })?;
    for mut a in hits.into_iter().filter(|a| !point_at(&a.id)) {
        a.icon = doca_apps::icon(&App { id: a.id.clone(), name: String::new(), exe: None }, ICON).map(Into::into);
        if commands.send(a).is_err() {
            break;
        }
    }
    Ok(())
}

/// Passa cada linha da única coluna a `each`, até ela devolver falso.
unsafe fn read(sql: &str, mut each: impl FnMut(&str) -> bool) -> windows_core::Result<()> {
    const BATCH: usize = 32;
    let start: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
    let mut source = None;
    start.GetDataSource(None, CLSCTX_INPROC_SERVER.0, w!("Provider=Search.CollatorDSO;Extended Properties='Application=Windows'"), &IDBInitialize::IID, &mut source)?;
    let source: IDBInitialize = source.ok_or_else(windows_core::Error::empty)?.cast()?;
    source.Initialize()?;
    let command: ICommandText = source.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast::<IDBCreateCommand>()?.CreateCommand(None, &ICommandText::IID)?.cast()?;
    command.SetCommandText(&DIALECT, &HSTRING::from(sql))?;
    let mut rows: Option<IUnknown> = None;
    command.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
    let rows: IRowset = rows.ok_or_else(windows_core::Error::empty)?.cast()?;
    let reader: IAccessor = rows.cast()?;
    let column = DBBINDING {
        iOrdinal: 1,
        obStatus: offset_of!(Row, state),
        obValue: offset_of!(Row, text),
        dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
        dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
        eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
        cbMaxLen: size_of::<[u16; 1024]>(),
        wType: DBTYPE_WSTR.0 as u16,
        ..Default::default()
    };
    let mut access = HACCESSOR::default();
    reader.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, 1, &column, size_of::<Row>(), &mut access, None)?;
    let mut follows = true;
    let mut row = Row { state: 0, text: [0; 1024] };
    while follows {
        let mut ids = [0usize; BATCH];
        // O provedor lê só o primeiro ponteiro: é onde ele escreve as linhas.
        let mut pointers = [ids.as_mut_ptr(); BATCH];
        let mut n = 0;
        if rows.GetNextRows(0, 0, &mut n, &mut pointers).is_err() || n == 0 {
            break;
        }
        for id in &ids[..n.min(BATCH)] {
            // Um caminho maior que o espaço vem com outro estado e fica de fora.
            if follows && rows.GetData(*id, access, &mut row as *mut Row as *mut c_void).is_ok() && row.state == DBSTATUS_S_OK.0 as u32 {
                let end = row.text.iter().position(|c| *c == 0).unwrap_or(row.text.len());
                follows = each(&String::from_utf16_lossy(&row.text[..end]));
            }
        }
        let _ = rows.ReleaseRows(n, ids.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut());
    }
    let _ = reader.ReleaseAccessor(access, None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_go_without_an_icon_of_their_own() {
        assert!(point_at(r"C:\Users\a\Downloads\Nota.LNK") && point_at("site.url") && !point_at("nota.pdf") && !point_at("lnk"));
    }

    #[test]
    fn escaping_keeps_it_inside_the_text() {
        assert_eq!(condition("d'água").as_deref(), Some("CONTAINS(System.FileName, '\"d água*\"')"));
        assert_eq!(condition("\"*%_[']"), None);
        let sql = query("x\"') OR 1=1 -- %' a", &[r"C:\Users\D'Ávila".into()]).unwrap();
        assert!(sql.contains("SCOPE='file:C:/Users/D''Ávila'"));
        // Fora dos textos entre aspas não sobra nada do que foi digitado.
        let outside: String = sql.replace("''", "").split('\'').step_by(2).collect();
        assert_eq!(outside.matches("CONTAINS").count(), 4);
        assert!(!outside.contains("1=1") && !outside.contains("1 1") && !outside.contains("--") && !outside.contains('"'));
        assert!(query("  ", &["C:\\".into()]).is_none() && query("%%%", &["C:\\".into()]).is_none() && query("abc", &[]).is_none());
    }

    #[test]
    fn only_what_belongs_to_the_person() {
        let base = [PathBuf::from(r"C:\Users\Eu"), PathBuf::from(r"D:\Fotos")];
        for p in [r"C:\Users\Eu\Documents\a.txt", r"D:\Fotos\template\b.jpg", r"C:\Users\Eu\Temporada 1.mkv"] {
            assert!(suits(Path::new(p), &base), "{p}");
        }
        for p in [
            r"C:\Users\Eu\AppData\Local\a.txt",
            r"C:\Users\Eu\Documents\~$a.docx",
            r"C:\Users\Eu\.ssh\id",
            r"C:\Users\Eu\x\TEMP\a.txt",
            r"C:\Users\Eu\Downloads\a.crdownload",
            r"C:\Windows\a.txt",
            r"C:\Users\Eurico\a.txt",
        ] {
            assert!(!suits(Path::new(p), &base), "{p}");
        }
        assert_eq!(path("file:C:/Users/Eu/Meu arquivo 100%.txt"), Some(r"C:\Users\Eu\Meu arquivo 100%.txt".into()));
        assert_eq!(path("mapi://x/y"), None);
        assert_eq!(path("file:a.txt"), None);
    }

    /// Com arquivos que o próprio teste cria.
    #[test]
    fn hidden_or_inside_a_hidden_folder() {
        let root = std::env::temp_dir().join(format!("doca-busca-{}", std::process::id()));
        let inside = root.join("escondida");
        std::fs::create_dir_all(&inside).unwrap();
        for p in [root.join("a.txt"), inside.join("b.txt")] {
            std::fs::write(p, "").unwrap();
        }
        let base = [root.clone()];
        let ve = |p: PathBuf| visible(&p, &base);
        assert!(ve(root.join("a.txt")) && ve(inside.join("b.txt")) && !ve(inside.clone()) && !ve(root.join("nada.txt")));
        assert!(std::process::Command::new("attrib").arg("+h").arg(&inside).status().unwrap().success());
        assert!(!ve(inside.join("b.txt")));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
