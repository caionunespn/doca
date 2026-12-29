//! O que o próprio programa oferece no menu dele na barra do Windows, como "Nova janela anônima". O Windows guarda
//! isso num arquivo por programa, com um atalho para cada opção.
use crate::recents::{executable, ids};
use crate::{launch, Com};
use doca_i18n::tf;
use doca_types::{App, Task};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_IsDestListSeparator, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::PropVariantToBoolean;
use windows::Win32::System::Com::{CoCreateInstance, IPersistStream, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SHCreateMemStream, SHLoadIndirectString, ShellLink, SEE_MASK_DEFAULT, SHELLEXECUTEINFOW, SLGP_RAWPATH};
use windows_core::{Interface, BSTR, GUID, HSTRING, PCWSTR};

const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
/// O fim de cada grupo do arquivo.
const END: [u8; 4] = 0xBABF_FBABu32.to_le_bytes();
const NAMED_GROUP: u32 = 0;
const WINDOWS_GROUP: u32 = 1;
const TASKS_GROUP: u32 = 2;
/// Um arquivo estranho não pode prender a leitura.
const LARGER: u64 = 4 << 20;

/// As tarefas do app, na ordem dele. Lê o disco: chamar fora da thread da interface.
pub fn tasks(app: &App, max: usize) -> Vec<Task> {
    if app.folder().is_some() || app.trash() {
        return vec![];
    }
    let Some(folder) = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Recent\CustomDestinations")) else { return vec![] };
    let _com = Com::fresh();
    ids(app)
        .iter()
        .filter_map(|id| {
            let file = folder.join(format!("{:x}.customDestinations-ms", digest(id)));
            let size = file.metadata().ok()?.len();
            (size <= LARGER).then(|| std::fs::read(file).ok())?
        })
        .map(|b| read(&b, max))
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

pub fn open_task(t: &Task) -> Result<(), String> {
    let _com = Com::fresh();
    let (program, arguments, folder) = (HSTRING::from(t.program.as_path()), HSTRING::from(&t.arguments), HSTRING::from(&t.folder));
    let or_nothing = |s: &HSTRING| if s.is_empty() { PCWSTR::null() } else { PCWSTR(s.as_ptr()) };
    launch(SHELLEXECUTEINFOW { fMask: SEE_MASK_DEFAULT, lpFile: PCWSTR(program.as_ptr()), lpParameters: or_nothing(&arguments), lpDirectory: or_nothing(&folder), ..Default::default() })
        .map_err(|e| tf("Não abriu {}: {}", &[&t.name, &e.message()]))
}

/// O nome do arquivo é um CRC-64 do id em maiúsculas.
fn digest(id: &str) -> u64 {
    id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |r, b| (0..8).fold(r ^ u64::from(b), |r, _| if r & 1 == 1 { r >> 1 ^ 0x92C6_4265_D321_39A4 } else { r >> 1 }))
}

fn read(b: &[u8], max: usize) -> Vec<Task> {
    let number = |i: usize| b.get(i..i + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
    // Versão, quantos grupos e um campo sem uso.
    let (mut i, groups) = (12, number(4).unwrap_or(0));
    for _ in 0..groups.min(32) {
        let Some(kind) = number(i) else { break };
        i += 4;
        if kind == WINDOWS_GROUP {
            i += 8;
            continue;
        }
        if kind == NAMED_GROUP {
            let Some(n) = b.get(i..i + 2) else { break };
            i += 2 + 2 * usize::from(u16::from_le_bytes([n[0], n[1]]));
        }
        let Some(how_many_of) = number(i) else { break };
        if kind == TASKS_GROUP {
            return b.get(i + 4..).map(|rest| shortcuts(rest, how_many_of.min(64) as usize, max)).unwrap_or_default();
        }
        // Um grupo com nome pode ter documentos no meio, que não dizem o tamanho: vai-se ao fim dele.
        let Some(end) = b.get(i..).and_then(|r| r.windows(4).position(|w| w == END)) else { break };
        i += end + 4;
    }
    vec![]
}

fn shortcuts(b: &[u8], how_many_of: usize, max: usize) -> Vec<Task> {
    let mut v = vec![];
    let Some(s) = (unsafe { SHCreateMemStream(Some(b)) }) else { return v };
    for _ in 0..how_many_of {
        match shortcut(&s) {
            Ok(t) => v.extend(t),
            Err(_) => break,
        }
    }
    v.truncate(max);
    v
}

/// `Ok(None)` para um separador, ou o que não se sabe abrir.
fn shortcut(s: &IStream) -> windows_core::Result<Option<Task>> {
    unsafe {
        let mut class_name = GUID::zeroed();
        s.Read(&raw mut class_name as _, 16, None).ok()?;
        // Só atalhos: o arquivo não escolhe que objeto se cria.
        if class_name != LINK {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistStream>()?.Load(s)?;
        let chip: IPropertyStore = link.cast()?;
        if chip.GetValue(&PKEY_AppUserModel_IsDestListSeparator).and_then(|v| PropVariantToBoolean(&v)).is_ok_and(|b| b.as_bool()) {
            return Ok(None);
        }
        let mut b = vec![0u16; 32768];
        let mut reads = |f: &dyn Fn(&mut [u16]) -> windows_core::Result<()>| {
            b[0] = 0;
            f(&mut b).ok()?;
            Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?)).filter(|s| !s.is_empty())
        };
        let title = chip.GetValue(&PKEY_Title).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let name = title.or_else(|| reads(&|b| link.GetDescription(b)));
        // "@arquivo.dll,-123" aponta para um texto na língua da pessoa.
        let name = name.and_then(|n| if n.starts_with('@') { reads(&|b| SHLoadIndirectString(&HSTRING::from(&n), b, None)) } else { Some(n) });
        let program = reads(&|b| link.GetPath(b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)).map(|p| expanded(&p)).filter(|p| Path::new(p).is_absolute());
        let (Some(name), Some(program)) = (name, program) else { return Ok(None) };
        let arguments = reads(&|b| link.GetArguments(b)).unwrap_or_default();
        let folder = reads(&|b| link.GetWorkingDirectory(b)).map(|p| expanded(&p)).unwrap_or_default();
        Ok(Some(Task { name, program: program.into(), arguments, folder }))
    }
}

fn expanded(p: &str) -> String {
    let mut b = vec![0u16; 32768];
    let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(p), Some(&mut b)) } as usize;
    if n == 0 || n > b.len() {
        return p.into();
    }
    String::from_utf16_lossy(&b[..n - 1])
}

/// Só para o exemplo: em que arquivo procurar.
#[doc(hidden)]
pub fn tasks_file(app: &App) -> Vec<String> {
    ids(app).iter().map(|i| format!("{i} -> {:x}", digest(i))).chain(executable(app).map(|e| e.display().to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_is_the_windows_one() {
        // Conhecidos: o Bloco de Notas pelo caminho e o Explorador.
        assert_eq!(format!("{:x}", digest("Microsoft.Windows.Explorer")), "f01b4d95cf55d32a");
    }

    #[test]
    fn a_strange_file_gives_nothing() {
        assert!(read(b"", 9).is_empty());
        assert!(read(&[2, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0, 1, 2, 3], 9).is_empty());
        assert!(read(&[0xff; 64], 9).is_empty());
    }
}
