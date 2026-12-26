//! Arquivos da pessoa pelo nome, no índice que o Windows já mantém.
use doca_tipos::{Achado, App, TipoAchado};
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

const MAXIMO: usize = 6;
const LIMITE: Duration = Duration::from_millis(500);
/// Lado do ícone, em pixels.
const ICONE: u32 = 48;
/// Consultas abandonadas que ainda não voltaram; com o serviço travado, elas não podem se acumular.
const JUNTAS: usize = 4;
/// O dialeto padrão da OLE DB; a crate não traz.
const DIALETO: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

static CORRENDO: AtomicUsize = AtomicUsize::new(0);

pub fn procurar(texto: &str, ainda: &dyn Fn() -> bool) -> Vec<Achado> {
    if texto.chars().filter(|c| c.is_alphanumeric()).count() < 3 || !ainda() || CORRENDO.load(Ordering::Relaxed) >= JUNTAS {
        return vec![];
    }
    let fim = Instant::now() + LIMITE;
    let pastas = pastas();
    let Some(sql) = consulta(texto, &pastas) else { return vec![] };
    let (manda, recebe) = channel();
    CORRENDO.fetch_add(1, Ordering::Relaxed);
    // Numa thread à parte porque a consulta não tem como ser interrompida no meio.
    let nasceu = std::thread::Builder::new().spawn(move || {
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            // Serviço parado ou índice desligado: só não há arquivos.
            let _ = trabalhar(&sql, &pastas, &manda);
            if com {
                CoUninitialize();
            }
        }
        CORRENDO.fetch_sub(1, Ordering::Relaxed);
    });
    if nasceu.is_err() {
        CORRENDO.fetch_sub(1, Ordering::Relaxed);
    }
    let mut v: Vec<Achado> = vec![];
    while ainda() && Instant::now() < fim {
        match recebe.recv_timeout(Duration::from_millis(15)) {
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
fn pastas() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    for id in [&FOLDERID_Profile, &FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos] {
        let Ok(p) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }) else { continue };
        let pasta = PathBuf::from(String::from_utf16_lossy(unsafe { p.as_wide() }));
        unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
        if pasta.is_absolute() && !v.iter().any(|b| pasta.starts_with(b)) {
            v.push(pasta);
        }
    }
    v
}

/// Cada palavra como começo de uma palavra do nome. Só letras e números passam: nada fecha as aspas nem vira
/// operador, e o índice já separa o resto. Bem mais rápido que um LIKE, que lê todos os nomes.
fn condicao(palavra: &str) -> Option<String> {
    let limpa: String = palavra.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let limpa = limpa.split_whitespace().collect::<Vec<_>>().join(" ");
    (!limpa.is_empty()).then(|| format!("CONTAINS(System.FileName, '\"{limpa}*\"')"))
}

/// Só o `SYSTEMINDEX` local. Cada palavra precisa estar no nome, em qualquer ordem.
fn consulta(texto: &str, pastas: &[PathBuf]) -> Option<String> {
    let nomes: Vec<String> = texto.split_whitespace().take(8).filter_map(condicao).collect();
    let onde: Vec<String> = pastas.iter().map(|p| format!("SCOPE='file:{}'", p.to_string_lossy().replace('\\', "/").replace('\'', "''"))).collect();
    (!nomes.is_empty() && !onde.is_empty()).then(|| format!("SELECT System.ItemUrl FROM SYSTEMINDEX WHERE ({}) AND {} ORDER BY System.DateModified DESC", onde.join(" OR "), nomes.join(" AND ")))
}

/// O caminho de um endereço do índice, que não vem com `%20`.
fn caminho(url: &str) -> Option<PathBuf> {
    let p = PathBuf::from(url.strip_prefix("file:")?.replace('/', "\\"));
    p.is_absolute().then_some(p)
}

/// Falso para o que é de programas, temporário ou oculto. Só olha abaixo das pastas da pessoa.
fn serve(p: &Path, pastas: &[PathBuf]) -> bool {
    let Some(resto) = pastas.iter().find_map(|b| p.strip_prefix(b).ok()) else { return false };
    let nome = resto.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let fora = |c: &str| c.starts_with('.') || ["appdata", "temp", "tmp", "$recycle.bin"].contains(&c);
    let temporario = nome.starts_with("~$") || [".tmp", ".temp", ".crdownload", ".part"].iter().any(|f| nome.ends_with(f));
    !temporario && !resto.components().any(|c| fora(&c.as_os_str().to_string_lossy().to_lowercase()))
}

/// O ícone destes é escolhido por quem os fez e pode estar em outro computador, que o Windows iria procurar.
fn aponta(nome: &str) -> bool {
    let nome = nome.to_lowercase();
    [".lnk", ".url", ".website", ".pif", ".scf", ".library-ms", ".searchconnector-ms", ".search-ms", ".theme", ".themepack", ".appref-ms"].iter().any(|f| nome.ends_with(f))
}

/// Confere no disco: o índice pode estar atrasado, e uma pasta oculta esconde o que há dentro.
fn visivel(p: &Path, pastas: &[PathBuf]) -> bool {
    let atributos = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.file_attributes()).ok();
    let oculto = |a: u32| a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0;
    atributos(p).is_some_and(|a| !oculto(a) && a & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_TEMPORARY).0 == 0)
        && p.ancestors().skip(1).take_while(|d| !pastas.iter().any(|b| b == d)).all(|d| atributos(d).is_some_and(|a| !oculto(a)))
}

#[repr(C)]
struct Linha {
    estado: u32,
    texto: [u16; 1024],
}

/// Para quando ninguém mais escuta.
unsafe fn trabalhar(sql: &str, pastas: &[PathBuf], manda: &Sender<Achado>) -> windows_core::Result<()> {
    let mut achados = vec![];
    ler(sql, |url| {
        let Some(p) = caminho(url).filter(|p| serve(p, pastas) && visivel(p, pastas)) else { return true };
        let id = p.to_string_lossy().into_owned();
        let a = Achado { titulo: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), detalhe: id.clone(), id, tipo: TipoAchado::Arquivo, icone: None };
        achados.push(a.clone());
        manda.send(a).is_ok() && achados.len() < MAXIMO
    })?;
    for mut a in achados.into_iter().filter(|a| !aponta(&a.id)) {
        a.icone = doca_apps::icone(&App { id: a.id.clone(), nome: String::new(), exe: None }, ICONE).map(Into::into);
        if manda.send(a).is_err() {
            break;
        }
    }
    Ok(())
}

/// Passa cada linha da única coluna a `cada`, até ela devolver falso.
unsafe fn ler(sql: &str, mut cada: impl FnMut(&str) -> bool) -> windows_core::Result<()> {
    const LOTE: usize = 32;
    let inicio: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
    let mut fonte = None;
    inicio.GetDataSource(None, CLSCTX_INPROC_SERVER.0, w!("Provider=Search.CollatorDSO;Extended Properties='Application=Windows'"), &IDBInitialize::IID, &mut fonte)?;
    let fonte: IDBInitialize = fonte.ok_or_else(windows_core::Error::empty)?.cast()?;
    fonte.Initialize()?;
    let comando: ICommandText = fonte.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast::<IDBCreateCommand>()?.CreateCommand(None, &ICommandText::IID)?.cast()?;
    comando.SetCommandText(&DIALETO, &HSTRING::from(sql))?;
    let mut linhas: Option<IUnknown> = None;
    comando.Execute(None, &IRowset::IID, None, None, Some(&mut linhas))?;
    let linhas: IRowset = linhas.ok_or_else(windows_core::Error::empty)?.cast()?;
    let leitor: IAccessor = linhas.cast()?;
    let coluna = DBBINDING {
        iOrdinal: 1,
        obStatus: offset_of!(Linha, estado),
        obValue: offset_of!(Linha, texto),
        dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
        dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
        eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
        cbMaxLen: size_of::<[u16; 1024]>(),
        wType: DBTYPE_WSTR.0 as u16,
        ..Default::default()
    };
    let mut acesso = HACCESSOR::default();
    leitor.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, 1, &coluna, size_of::<Linha>(), &mut acesso, None)?;
    let mut segue = true;
    let mut linha = Linha { estado: 0, texto: [0; 1024] };
    while segue {
        let mut ids = [0usize; LOTE];
        // O provedor lê só o primeiro ponteiro: é onde ele escreve as linhas.
        let mut ponteiros = [ids.as_mut_ptr(); LOTE];
        let mut n = 0;
        if linhas.GetNextRows(0, 0, &mut n, &mut ponteiros).is_err() || n == 0 {
            break;
        }
        for id in &ids[..n.min(LOTE)] {
            // Um caminho maior que o espaço vem com outro estado e fica de fora.
            if segue && linhas.GetData(*id, acesso, &mut linha as *mut Linha as *mut c_void).is_ok() && linha.estado == DBSTATUS_S_OK.0 as u32 {
                let fim = linha.texto.iter().position(|c| *c == 0).unwrap_or(linha.texto.len());
                segue = cada(&String::from_utf16_lossy(&linha.texto[..fim]));
            }
        }
        let _ = linhas.ReleaseRows(n, ids.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut());
    }
    let _ = leitor.ReleaseAccessor(acesso, None);
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn atalhos_ficam_sem_icone_proprio() {
        assert!(aponta(r"C:\Users\a\Downloads\Nota.LNK") && aponta("site.url") && !aponta("nota.pdf") && !aponta("lnk"));
    }

    #[test]
    fn escape_nao_deixa_sair_do_texto() {
        assert_eq!(condicao("d'água").as_deref(), Some("CONTAINS(System.FileName, '\"d água*\"')"));
        assert_eq!(condicao("\"*%_[']"), None);
        let sql = consulta("x\"') OR 1=1 -- %' a", &[r"C:\Users\D'Ávila".into()]).unwrap();
        assert!(sql.contains("SCOPE='file:C:/Users/D''Ávila'"));
        // Fora dos textos entre aspas não sobra nada do que foi digitado.
        let fora: String = sql.replace("''", "").split('\'').step_by(2).collect();
        assert_eq!(fora.matches("CONTAINS").count(), 4);
        assert!(!fora.contains("1=1") && !fora.contains("1 1") && !fora.contains("--") && !fora.contains('"'));
        assert!(consulta("  ", &["C:\\".into()]).is_none() && consulta("%%%", &["C:\\".into()]).is_none() && consulta("abc", &[]).is_none());
    }

    #[test]
    fn so_o_que_e_da_pessoa() {
        let base = [PathBuf::from(r"C:\Users\Eu"), PathBuf::from(r"D:\Fotos")];
        for p in [r"C:\Users\Eu\Documents\a.txt", r"D:\Fotos\template\b.jpg", r"C:\Users\Eu\Temporada 1.mkv"] {
            assert!(serve(Path::new(p), &base), "{p}");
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
            assert!(!serve(Path::new(p), &base), "{p}");
        }
        assert_eq!(caminho("file:C:/Users/Eu/Meu arquivo 100%.txt"), Some(r"C:\Users\Eu\Meu arquivo 100%.txt".into()));
        assert_eq!(caminho("mapi://x/y"), None);
        assert_eq!(caminho("file:a.txt"), None);
    }

    /// Com arquivos que o próprio teste cria.
    #[test]
    fn oculto_ou_dentro_de_pasta_oculta() {
        let raiz = std::env::temp_dir().join(format!("doca-busca-{}", std::process::id()));
        let dentro = raiz.join("escondida");
        std::fs::create_dir_all(&dentro).unwrap();
        for p in [raiz.join("a.txt"), dentro.join("b.txt")] {
            std::fs::write(p, "").unwrap();
        }
        let base = [raiz.clone()];
        let ve = |p: PathBuf| visivel(&p, &base);
        assert!(ve(raiz.join("a.txt")) && ve(dentro.join("b.txt")) && !ve(dentro.clone()) && !ve(raiz.join("nada.txt")));
        assert!(std::process::Command::new("attrib").arg("+h").arg(&dentro).status().unwrap().success());
        assert!(!ve(dentro.join("b.txt")));
        std::fs::remove_dir_all(&raiz).unwrap();
    }
}
