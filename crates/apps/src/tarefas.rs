//! O que o próprio programa oferece no menu dele na barra do Windows, como "Nova janela anônima". O Windows guarda
//! isso num arquivo por programa, com um atalho para cada opção.
use crate::recentes::{executavel, ids};
use crate::{lancar, Com};
use doca_idioma::tf;
use doca_tipos::{App, Tarefa};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_IsDestListSeparator, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::PropVariantToBoolean;
use windows::Win32::System::Com::{CoCreateInstance, IPersistStream, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SHCreateMemStream, SHLoadIndirectString, ShellLink, SEE_MASK_DEFAULT, SHELLEXECUTEINFOW, SLGP_RAWPATH};
use windows_core::{Interface, BSTR, GUID, HSTRING, PCWSTR};

const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
/// O fim de cada grupo do arquivo.
const FIM: [u8; 4] = 0xBABF_FBABu32.to_le_bytes();
const GRUPO_COM_NOME: u32 = 0;
const GRUPO_DO_WINDOWS: u32 = 1;
const GRUPO_DAS_TAREFAS: u32 = 2;
/// Um arquivo estranho não pode prender a leitura.
const MAIOR: u64 = 4 << 20;

/// As tarefas do app, na ordem dele. Lê o disco: chamar fora da thread da interface.
pub fn tarefas(app: &App, max: usize) -> Vec<Tarefa> {
    if app.pasta().is_some() || app.lixeira() {
        return vec![];
    }
    let Some(pasta) = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Recent\CustomDestinations")) else { return vec![] };
    let _com = Com::novo();
    ids(app)
        .iter()
        .filter_map(|id| {
            let arquivo = pasta.join(format!("{:x}.customDestinations-ms", resumo(id)));
            let tamanho = arquivo.metadata().ok()?.len();
            (tamanho <= MAIOR).then(|| std::fs::read(arquivo).ok())?
        })
        .map(|b| ler(&b, max))
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

pub fn abrir_tarefa(t: &Tarefa) -> Result<(), String> {
    let _com = Com::novo();
    let (programa, argumentos, pasta) = (HSTRING::from(t.programa.as_path()), HSTRING::from(&t.argumentos), HSTRING::from(&t.pasta));
    let ou_nada = |s: &HSTRING| if s.is_empty() { PCWSTR::null() } else { PCWSTR(s.as_ptr()) };
    lancar(SHELLEXECUTEINFOW { fMask: SEE_MASK_DEFAULT, lpFile: PCWSTR(programa.as_ptr()), lpParameters: ou_nada(&argumentos), lpDirectory: ou_nada(&pasta), ..Default::default() })
        .map_err(|e| tf("Não abriu {}: {}", &[&t.nome, &e.message()]))
}

/// O nome do arquivo é um CRC-64 do id em maiúsculas.
fn resumo(id: &str) -> u64 {
    id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |r, b| (0..8).fold(r ^ u64::from(b), |r, _| if r & 1 == 1 { r >> 1 ^ 0x92C6_4265_D321_39A4 } else { r >> 1 }))
}

fn ler(b: &[u8], max: usize) -> Vec<Tarefa> {
    let numero = |i: usize| b.get(i..i + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
    // Versão, quantos grupos e um campo sem uso.
    let (mut i, grupos) = (12, numero(4).unwrap_or(0));
    for _ in 0..grupos.min(32) {
        let Some(tipo) = numero(i) else { break };
        i += 4;
        if tipo == GRUPO_DO_WINDOWS {
            i += 8;
            continue;
        }
        if tipo == GRUPO_COM_NOME {
            let Some(n) = b.get(i..i + 2) else { break };
            i += 2 + 2 * usize::from(u16::from_le_bytes([n[0], n[1]]));
        }
        let Some(quantos) = numero(i) else { break };
        if tipo == GRUPO_DAS_TAREFAS {
            return b.get(i + 4..).map(|resto| atalhos(resto, quantos.min(64) as usize, max)).unwrap_or_default();
        }
        // Um grupo com nome pode ter documentos no meio, que não dizem o tamanho: vai-se ao fim dele.
        let Some(fim) = b.get(i..).and_then(|r| r.windows(4).position(|w| w == FIM)) else { break };
        i += fim + 4;
    }
    vec![]
}

fn atalhos(b: &[u8], quantos: usize, max: usize) -> Vec<Tarefa> {
    let mut v = vec![];
    let Some(s) = (unsafe { SHCreateMemStream(Some(b)) }) else { return v };
    for _ in 0..quantos {
        match atalho(&s) {
            Ok(t) => v.extend(t),
            Err(_) => break,
        }
    }
    v.truncate(max);
    v
}

/// `Ok(None)` para um separador, ou o que não se sabe abrir.
fn atalho(s: &IStream) -> windows_core::Result<Option<Tarefa>> {
    unsafe {
        let mut classe = GUID::zeroed();
        s.Read(&raw mut classe as _, 16, None).ok()?;
        // Só atalhos: o arquivo não escolhe que objeto se cria.
        if classe != LINK {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistStream>()?.Load(s)?;
        let ficha: IPropertyStore = link.cast()?;
        if ficha.GetValue(&PKEY_AppUserModel_IsDestListSeparator).and_then(|v| PropVariantToBoolean(&v)).is_ok_and(|b| b.as_bool()) {
            return Ok(None);
        }
        let mut b = vec![0u16; 32768];
        let mut le = |f: &dyn Fn(&mut [u16]) -> windows_core::Result<()>| {
            b[0] = 0;
            f(&mut b).ok()?;
            Some(String::from_utf16_lossy(b.split(|c| *c == 0).next()?)).filter(|s| !s.is_empty())
        };
        let titulo = ficha.GetValue(&PKEY_Title).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let nome = titulo.or_else(|| le(&|b| link.GetDescription(b)));
        // "@arquivo.dll,-123" aponta para um texto na língua da pessoa.
        let nome = nome.and_then(|n| if n.starts_with('@') { le(&|b| SHLoadIndirectString(&HSTRING::from(&n), b, None)) } else { Some(n) });
        let programa = le(&|b| link.GetPath(b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)).map(|p| expandido(&p)).filter(|p| Path::new(p).is_absolute());
        let (Some(nome), Some(programa)) = (nome, programa) else { return Ok(None) };
        let argumentos = le(&|b| link.GetArguments(b)).unwrap_or_default();
        let pasta = le(&|b| link.GetWorkingDirectory(b)).map(|p| expandido(&p)).unwrap_or_default();
        Ok(Some(Tarefa { nome, programa: programa.into(), argumentos, pasta }))
    }
}

fn expandido(p: &str) -> String {
    let mut b = vec![0u16; 32768];
    let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(p), Some(&mut b)) } as usize;
    if n == 0 || n > b.len() {
        return p.into();
    }
    String::from_utf16_lossy(&b[..n - 1])
}

/// Só para o exemplo: em que arquivo procurar.
#[doc(hidden)]
pub fn arquivo_das_tarefas(app: &App) -> Vec<String> {
    ids(app).iter().map(|i| format!("{i} -> {:x}", resumo(i))).chain(executavel(app).map(|e| e.display().to_string())).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_nome_do_arquivo_e_o_do_windows() {
        // Conhecidos: o Bloco de Notas pelo caminho e o Explorador.
        assert_eq!(format!("{:x}", resumo("Microsoft.Windows.Explorer")), "f01b4d95cf55d32a");
    }

    #[test]
    fn arquivo_estranho_nao_da_nada() {
        assert!(ler(b"", 9).is_empty());
        assert!(ler(&[2, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 5, 0, 0, 0, 1, 2, 3], 9).is_empty());
        assert!(ler(&[0xff; 64], 9).is_empty());
    }
}
