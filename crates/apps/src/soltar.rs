//! O que acontece com arquivos soltos em cima de um ícone da dock.
use crate::recentes::{executavel, explorador};
use crate::{abrir, extensao, item, lancar, sem_cancelar, texto, Com};
use doca_idioma::{t, tf};
use doca_tipos::App;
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
pub fn soltar(app: &App, arquivos: &[PathBuf]) -> Result<(), String> {
    soltar_como(app, arquivos, FILEOPERATION_FLAGS(0))
}

fn soltar_como(app: &App, arquivos: &[PathBuf], extra: FILEOPERATION_FLAGS) -> Result<(), String> {
    // Um nome relativo seria procurado pelo shell na Área de Trabalho.
    if let Some(a) = arquivos.iter().find(|a| !a.is_absolute()) {
        return Err(format!("caminho recusado: {}", a.display()));
    }
    if arquivos.is_empty() {
        return Ok(());
    }
    if app.lixeira() {
        return jogar_fora(arquivos, extra).map_err(|e| tf("Não mandou para a Lixeira: {}", &[&e.message()]));
    }
    if let Some(destino) = app.pasta() {
        return mover(arquivos, destino, extra).map_err(|e| tf("Não moveu para {}: {}", &[&app.nome, &e.message()]));
    }
    if explorador(app) {
        let mut pastas: Vec<&Path> = arquivos.iter().filter_map(|a| if a.is_dir() { Some(a.as_path()) } else { a.parent() }).collect();
        pastas.sort();
        pastas.dedup();
        return pastas.into_iter().try_for_each(|p| abrir(&App::de_pasta(p)));
    }
    abrir_com(app, &arquivos.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>())
}

/// Abre os caminhos com o programa, todos num pedido só. Um endereço da web também serve, fora os apps da loja.
pub(crate) fn abrir_com(app: &App, alvos: &[impl AsRef<str>]) -> Result<(), String> {
    let _com = Com::novo();
    let falha = |e: windows_core::Error| tf("{} não abriu: {}", &[&app.nome, &e.message()]);
    let Some(exe) = executavel(app) else {
        if !app.id.contains('!') {
            return Err(tf("{} não recebe arquivos", &[&app.nome]));
        }
        return com_app_da_loja(app, alvos);
    };
    // Os do próprio atalho vêm antes, como quando se solta em cima dele: há quem seja um script de outro programa.
    let do_atalho = item(&app.id).and_then(|i| i.cast::<IShellItem2>()).ok().and_then(|i| texto(unsafe { i.GetString(&PKEY_Link_Arguments) }));
    let argumentos = argumentos(do_atalho.as_deref().unwrap_or_default(), alvos)?;
    let (arquivo, argumentos, diretorio) = (HSTRING::from(exe.as_path()), HSTRING::from(argumentos), exe.parent().map(HSTRING::from).unwrap_or_default());
    lancar(SHELLEXECUTEINFOW { lpFile: PCWSTR(arquivo.as_ptr()), lpParameters: PCWSTR(argumentos.as_ptr()), lpDirectory: PCWSTR(diretorio.as_ptr()), ..Default::default() }).map_err(falha)
}

/// Pelo mesmo caminho do "Abrir com" do Windows, que só tem o app nos tipos que ele aceita. O pedido direto,
/// `ActivateForFile`, é recusado pelos que são programas comuns empacotados, como o Paint.
fn com_app_da_loja(app: &App, alvos: &[impl AsRef<str>]) -> Result<(), String> {
    let mut abridor = None;
    let mut vistas = vec![];
    for alvo in alvos.iter().map(|a| Path::new(a.as_ref())) {
        let ext = extensao(alvo);
        if vistas.contains(&ext) {
            continue;
        }
        let achado = if alvo.is_dir() { None } else { abridor_da_loja(&app.id, &ext) };
        abridor = Some(achado.ok_or_else(|| tf("{} não abre {}", &[&app.nome, &alvo.file_name().unwrap_or_default().to_string_lossy()]))?);
        vistas.push(ext);
    }
    let Some(abridor) = abridor else { return Ok(()) };
    let abre = || unsafe {
        let dados: IDataObject = itens(alvos.iter().map(|a| HSTRING::from(a.as_ref())))?.BindToHandler(None, &BHID_DataObject)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        abridor.Invoke(&dados).or_else(sem_cancelar)
    };
    abre().map_err(|e| tf("{} não abriu: {}", &[&app.nome, &e.message()]))
}

fn abridor_da_loja(aumid: &str, ext: &str) -> Option<IAssocHandler> {
    let todos = unsafe { SHAssocEnumHandlers(&HSTRING::from(format!(".{ext}")), ASSOC_FILTER_NONE) }.ok()?;
    std::iter::from_fn(|| {
        let mut v = [None];
        unsafe { todos.Next(&mut v, None) }.ok()?;
        let [a] = v;
        a
    })
    .find(|a| a.cast::<IObjectWithAppUserModelID>().ok().and_then(|o| texto(unsafe { o.GetAppID() })).is_some_and(|i| i.eq_ignore_ascii_case(aumid)))
}

fn argumentos(do_atalho: &str, alvos: &[impl AsRef<str>]) -> Result<String, String> {
    let mut s = do_atalho.trim().to_string();
    for a in alvos.iter().map(|a| a.as_ref()) {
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

fn itens(caminhos: impl Iterator<Item = HSTRING>) -> windows_core::Result<IShellItemArray> {
    unsafe {
        let mut pidls = vec![];
        let r = caminhos
            .map(|c| SHGetIDListFromObject(&SHCreateItemFromParsingName::<_, _, IShellItem>(&c, None)?))
            .try_for_each(|p| p.map(|p| pidls.push(p as *const _)))
            .and_then(|()| SHCreateShellItemArrayFromIDLists(&pidls));
        pidls.iter().for_each(|p| CoTaskMemFree(Some(*p as *const c_void)));
        r
    }
}

fn dos_arquivos<'a>(v: impl IntoIterator<Item = &'a PathBuf>) -> windows_core::Result<IShellItemArray> {
    itens(v.into_iter().map(|a| HSTRING::from(a.as_path())))
}

fn operacao(opcoes: FILEOPERATION_FLAGS) -> windows_core::Result<IFileOperation> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | opcoes)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        Ok(op)
    }
}

fn mover(arquivos: &[PathBuf], destino: &Path, extra: FILEOPERATION_FLAGS) -> windows_core::Result<()> {
    let _com = Com::novo();
    let igual = |a: &Path| a.as_os_str().eq_ignore_ascii_case(destino.as_os_str());
    // O que já está lá fica como está.
    let (aqui, de_fora): (Vec<_>, Vec<_>) = arquivos.iter().filter(|a| !igual(a) && !a.parent().is_some_and(igual)).partition(|a| mesmo_volume(a, destino));
    if aqui.is_empty() && de_fora.is_empty() {
        return Ok(());
    }
    unsafe {
        let pasta: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(destino), None)?;
        let op = operacao(FOF_NOCONFIRMMKDIR | extra)?;
        if !aqui.is_empty() {
            op.MoveItems(&dos_arquivos(aqui)?, &pasta)?;
        }
        if !de_fora.is_empty() {
            op.CopyItems(&dos_arquivos(de_fora)?, &pasta)?;
        }
        op.PerformOperations().or_else(sem_cancelar)
    }
}

/// O que não cabe na Lixeira, ou vem de um disco sem uma, o Windows pergunta antes de apagar.
fn jogar_fora(arquivos: &[PathBuf], extra: FILEOPERATION_FLAGS) -> windows_core::Result<()> {
    let _com = Com::novo();
    unsafe {
        let op = operacao(FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | extra)?;
        op.DeleteItems(&dos_arquivos(arquivos)?)?;
        op.PerformOperations().or_else(sem_cancelar)
    }
}

/// Na dúvida, `false`: copiar não tira nada do lugar.
fn mesmo_volume(a: &Path, b: &Path) -> bool {
    let volume = |p: &Path| {
        let mut v = vec![0u16; 1024];
        unsafe { GetVolumePathNameW(&HSTRING::from(p), &mut v) }.ok()?;
        Some(String::from_utf16_lossy(&v).trim_end_matches('\0').to_lowercase())
    };
    // O volume de uma pasta que é ela mesma um ponto de montagem é o de dentro; quem se move é a entrada na de fora.
    volume(a.parent().unwrap_or(a)).is_some_and(|v| Some(v) == volume(b))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::lixeira_vazia;
    use doca_tipos::LIXEIRA;
    use windows::Win32::UI::Shell::FOF_NO_UI;

    fn app(id: &str) -> App {
        App { id: id.into(), nome: "x".into(), exe: None }
    }

    #[test]
    fn argumentos_entre_aspas() {
        assert_eq!(argumentos("", &[r"C:\a b.txt", r"D:\"]).unwrap(), r#""C:\a b.txt" "D:\\""#);
        assert_eq!(argumentos("", &[r"C:\a\\", "b"]).unwrap(), r#""C:\a\\\\" "b""#);
        assert_eq!(argumentos(" --x ", &["https://a.b/"]).unwrap(), r#"--x "https://a.b/""#);
        assert!(argumentos("", &["a\" b"]).is_err());
        assert!(argumentos("", &vec!["x".repeat(200); 200]).is_err());
    }

    #[test]
    fn recusa_sem_abrir_nada() {
        assert!(soltar(&app("x"), &[]).is_ok());
        assert!(soltar(&app(LIXEIRA), &["solto.txt".into()]).is_err());
        assert!(soltar(&app("steam://rungameid/1"), &[r"C:\x.txt".into()]).is_err());
        assert!(soltar(&app(r"pasta:C:\nao\existe"), &[std::env::temp_dir()]).is_err());
    }

    /// Um tipo que nenhum app da loja declara, e uma pasta: recusa antes de abrir.
    #[test]
    fn app_da_loja_so_com_o_que_ele_abre() {
        let loja = app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert!(soltar(&loja, &[r"C:\nao\existe.docaxyz".into()]).is_err());
        assert!(soltar(&loja, &[std::env::temp_dir()]).is_err());
    }

    #[test]
    fn volumes() {
        let t = std::env::temp_dir();
        assert!(mesmo_volume(&t.join("a"), &t));
        assert!(!mesmo_volume(Path::new(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\a\b"), &t));
    }

    #[test]
    fn move_para_a_pasta_e_manda_para_a_lixeira() {
        let base = std::env::temp_dir().join(format!("doca-soltar-{}", std::process::id()));
        let destino = base.join("destino");
        std::fs::create_dir_all(&destino).unwrap();
        let arquivos = ["um.txt", "dois.txt"].map(|n| base.join(n));
        arquivos.iter().for_each(|a| std::fs::write(a, "doca").unwrap());
        let pasta = App::de_pasta(&destino);
        soltar_como(&pasta, &arquivos, FOF_NO_UI).unwrap();
        let movidos = ["um.txt", "dois.txt"].map(|n| destino.join(n));
        assert!(arquivos.iter().all(|a| !a.exists()) && movidos.iter().all(|a| a.exists()));
        // Soltar o que já está lá, ou a pasta nela mesma, não faz nada.
        soltar_como(&pasta, &[movidos[0].clone(), destino.clone()], FOF_NO_UI).unwrap();
        assert!(movidos[0].exists());

        soltar_como(&app(LIXEIRA), &movidos[..1], FOF_NO_UI).unwrap();
        assert!(!movidos[0].exists() && movidos[1].exists() && !lixeira_vazia());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
