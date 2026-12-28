//! O que um app abriu há pouco, como na lista de atalhos da barra do Windows.
use crate::soltar::abrir_com;
use crate::{abrir, pasta, texto, Com};
use doca_idioma::tf;
use doca_tipos::{App, Recente};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_HIDDEN};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    ApplicationDocumentLists, Common::IObjectArray, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows, IApplicationDocumentLists, IShellItem,
    ADLT_RECENT, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};
use windows_core::HSTRING;

/// Os mais novos primeiro. Lê o disco: chamar fora da thread da interface.
pub fn recentes(app: &App, max: usize) -> Vec<Recente> {
    if let Some(p) = app.pasta() {
        return dentro_da_pasta(p, max);
    }
    if app.lixeira() {
        return vec![];
    }
    let _com = Com::novo();
    ids(app).iter().map(|id| do_id(id, max)).find(|v| !v.is_empty()).unwrap_or_default()
}

/// Os nomes com que o Windows pode ter guardado a lista: o do menu Iniciar e, para quem não declara um, o
/// feito do caminho do executável.
pub(crate) fn ids(app: &App) -> Vec<String> {
    let mut v = vec![app.id.clone()];
    if let Some(exe) = executavel(app) {
        v.extend([pelo_caminho(&exe), Some(exe.to_string_lossy().into_owned())].into_iter().flatten());
    }
    v.dedup();
    v
}

/// O executável; o de um programa aberto que não está no menu é o próprio id.
pub(crate) fn executavel(app: &App) -> Option<PathBuf> {
    app.exe.clone().or_else(|| Some(PathBuf::from(&app.id)).filter(|p| p.is_absolute() && crate::extensao(p) == "exe"))
}

/// `{pasta conhecida}\resto`, o contrário de `resolver`.
fn pelo_caminho(exe: &Path) -> Option<String> {
    // System32 antes de Windows, que a contém.
    [FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows].iter().find_map(|g| {
        let (base, exe) = (pasta(g)?.to_string_lossy().into_owned() + "\\", exe.to_string_lossy());
        let resto = exe.get(..base.len()).filter(|i| i.eq_ignore_ascii_case(&base)).map(|_| &exe[base.len()..])?;
        Some(format!("{{{g:?}}}\\{resto}"))
    })
}

fn do_id(id: &str, max: usize) -> Vec<Recente> {
    let lista = || unsafe {
        let listas: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        listas.SetAppID(&HSTRING::from(id))?;
        listas.GetList::<IObjectArray>(ADLT_RECENT, 0)
    };
    // Sem lista é um erro para uns ids e uma lista vazia para outros.
    let Ok(lista) = lista() else { return vec![] };
    let n = unsafe { lista.GetCount() }.unwrap_or(0);
    (0..n).filter_map(|i| ler(&unsafe { lista.GetAt(i) }.ok()?)).take(max).collect()
}

fn ler(item: &IShellItem) -> Option<Recente> {
    let nome = |forma| texto(unsafe { item.GetDisplayName(forma) });
    let alvo = nome(SIGDN_DESKTOPABSOLUTEPARSING)?;
    // O resto são chamadas internas entre programas, como `ms-gamingoverlay:`, que nada dizem à pessoa.
    let serve = match nome(SIGDN_FILESYSPATH) {
        Some(p) => !sumiu(Path::new(&p)),
        None => pagina(&alvo),
    };
    serve.then_some(())?;
    Some(Recente { nome: nome(SIGDN_NORMALDISPLAY)?, alvo })
}

pub(crate) fn pagina(alvo: &str) -> bool {
    alvo.starts_with("https://") || alvo.starts_with("http://")
}

/// Só afirma quando dá para saber sem esperar pela rede.
fn sumiu(p: &Path) -> bool {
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

fn dentro_da_pasta(p: &Path, max: usize) -> Vec<Recente> {
    let mut v: Vec<_> = std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 == 0)?;
            // Um arquivo baixado ou copiado pode trazer a data de modificação antiga.
            Some((m.creation_time().max(m.last_write_time()), Recente { nome: e.file_name().to_string_lossy().into_owned(), alvo: e.path().to_string_lossy().into_owned() }))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nome.cmp(&b.1.nome)));
    v.into_iter().take(max).map(|x| x.1).collect()
}

/// Abre com o app do ícone ou, se ele não abre, com o programa padrão.
pub fn abrir_recente(app: &App, r: &Recente) -> Result<(), String> {
    let caminho = Path::new(&r.alvo);
    if sumiu(caminho) {
        return Err(tf("{} não existe mais", &[&r.nome]));
    }
    let com_o_app = app.pasta().is_none() && !app.lixeira() && !explorador(app) && (caminho.is_absolute() || pagina(&r.alvo));
    if com_o_app && abrir_com(app, &[&r.alvo]).is_ok() {
        return Ok(());
    }
    abrir(&App { id: r.alvo.clone(), nome: r.nome.clone(), exe: None })
}

/// O Explorador não abre arquivos: só passa adiante, ou mostra a pasta.
pub(crate) fn explorador(app: &App) -> bool {
    executavel(app).and_then(|e| Some(e.file_name()?.eq_ignore_ascii_case("explorer.exe"))).unwrap_or(false)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::resolver;
    use std::time::{Duration, SystemTime};

    #[test]
    fn id_pelo_caminho_e_o_do_menu() {
        for id in [r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe", r"{6D809377-6AF0-444B-8957-A3773F02200E}\A b\c.exe"] {
            assert_eq!(pelo_caminho(Path::new(&resolver(id).unwrap())).as_deref(), Some(id));
        }
        assert_eq!(pelo_caminho(Path::new(r"C:\á\é.exe")), None);
    }

    #[test]
    fn o_que_sumiu_sai_e_a_rede_fica_sem_conferir() {
        assert!(sumiu(Path::new(r"C:\nao\existe\nunca.txt")));
        assert!(!sumiu(&std::env::temp_dir()));
        assert!(!sumiu(Path::new(r"\\maquina-que-nao-existe\x\y.txt")));
        assert!(!sumiu(Path::new("https://a.b/")));
        let r = Recente { nome: "nunca".into(), alvo: r"C:\nao\existe\nunca.txt".into() };
        assert!(abrir_recente(&App { id: "x".into(), nome: "x".into(), exe: None }, &r).is_err());
    }

    #[test]
    fn pasta_mostra_os_novos_primeiro_sem_ocultos() {
        let p = std::env::temp_dir().join(format!("doca-recentes-{}", std::process::id()));
        std::fs::create_dir_all(p.join("sub")).unwrap();
        for (nome, daqui_a) in [("b.txt", 100), ("a.txt", 200), ("oculto.txt", 300)] {
            std::fs::File::create(p.join(nome)).unwrap().set_modified(SystemTime::now() + Duration::from_secs(daqui_a)).unwrap();
        }
        use windows::Win32::Storage::FileSystem::SetFileAttributesW;
        unsafe { SetFileAttributesW(&HSTRING::from(p.join("oculto.txt").as_path()), FILE_ATTRIBUTE_HIDDEN) }.unwrap();
        let app = App::de_pasta(&p);
        let nomes = |max| recentes(&app, max).into_iter().map(|r| r.nome).collect::<Vec<_>>();
        assert_eq!(nomes(9), ["a.txt", "b.txt", "sub"]);
        assert_eq!(nomes(1), ["a.txt"]);
        std::fs::remove_dir_all(&p).unwrap();
        assert!(nomes(9).is_empty());
        assert!(recentes(&App { id: doca_tipos::LIXEIRA.into(), nome: "Lixeira".into(), exe: None }, 9).is_empty());
    }
}
