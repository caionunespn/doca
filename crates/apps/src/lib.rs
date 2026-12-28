//! Programas instalados: lista, ícones e abertura.
use doca_idioma::tf;
use doca_tipos::{App, Imagem, Pagina, LIXEIRA, PASTA};
use std::cmp::Ordering;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_CANCELLED, E_ABORT, HANDLE, HWND, PROPERTYKEY, SIZE};
use windows::Win32::Globalization::{CompareStringEx, CSTR_EQUAL, CSTR_GREATER_THAN, CSTR_LESS_THAN, LINGUISTIC_IGNORECASE, LINGUISTIC_IGNOREDIACRITIC};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_Downloads, FOLDERID_Windows, IEnumShellItems, IShellItem, IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetIDListFromObject, SHGetKnownFolderPath,
    SHOpenFolderAndSelectItems, ShellExecuteExW, ShellExecuteW, COPYENGINE_E_USER_CANCELLED, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DestroyWindow, SetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows_core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};

mod desinstalar;
mod lixeira;
mod recentes;
mod soltar;
mod tarefas;
pub use desinstalar::{desinstalador, executar_desinstalador, Desinstalador};
pub use lixeira::{esvaziar_lixeira, lixeira_vazia};
pub use recentes::{abrir_recente, recentes};
pub use soltar::soltar;
pub use tarefas::{abrir_tarefa, arquivo_das_tarefas, tarefas};

/// COM ligado nesta thread enquanto existir. Se a thread já tinha outro modo, usa o dela.
struct Com(bool);
impl Com {
    fn novo() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

/// Copia e libera um texto que o shell alocou.
fn texto(p: windows_core::Result<PWSTR>) -> Option<String> {
    let p = p.ok().filter(|p| !p.is_null())?;
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const c_void));
        Some(s).filter(|s| !s.is_empty())
    }
}

/// Tudo que está no menu Iniciar, em ordem alfabética. Lento: chamar fora da thread da interface.
pub fn listar() -> Vec<App> {
    let _com = Com::novo();
    let enumera = || unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None)?.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) };
    let Ok(itens) = enumera() else { return vec![] };
    let mut apps = vec![];
    loop {
        let mut item = [None];
        if unsafe { itens.Next(&mut item, None) }.is_err() {
            break;
        }
        let [Some(item)] = item else { break };
        apps.extend(ler(&item));
    }
    limpar_exes(&mut apps);
    apps.sort_by(|a, b| comparar(&a.nome, &b.nome).then_with(|| a.id.cmp(&b.id)));
    apps
}

fn ler(item: &IShellItem) -> Option<App> {
    let id = texto(unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) })?;
    let nome = texto(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })?;
    let prop = |chave: &PROPERTYKEY| item.cast::<IShellItem2>().ok().and_then(|i| texto(unsafe { i.GetString(chave) }));
    let alvo = prop(&PKEY_Link_TargetParsingPath).or_else(|| resolver(&id)).unwrap_or_default();
    if !serve(&id, &nome, &alvo, &prop(&PKEY_Link_Arguments).unwrap_or_default()) {
        return None;
    }
    // O Explorador é um item virtual, sem alvo, mas as janelas dele são deste executável.
    let exe = if id == "Microsoft.Windows.Explorer" { pasta(&FOLDERID_Windows).map(|p| p.join("explorer.exe")) } else { Some(PathBuf::from(alvo)).filter(|p| p.is_absolute() && extensao(p) == "exe") };
    Some(App { id, nome, exe })
}

/// O programa de um atalho `.lnk`, com o caminho do executável como id.
pub fn atalho(arquivo: &Path) -> Option<App> {
    let _com = Com::novo();
    let item: IShellItem2 = unsafe { SHCreateItemFromParsingName(&HSTRING::from(arquivo), None) }.ok()?;
    let id = texto(unsafe { item.GetString(&PKEY_Link_TargetParsingPath) })?;
    let exe = PathBuf::from(&id);
    (extensao(&exe) == "exe" && exe.exists()).then(|| App { id, nome: arquivo.file_stem().unwrap_or_default().to_string_lossy().into_owned(), exe: Some(exe) })
}

fn extensao(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn pasta(id: &GUID) -> Option<PathBuf> {
    texto(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None::<HANDLE>) }).map(PathBuf::from)
}

/// A pasta Downloads, onde quer que a pessoa a tenha posto.
pub fn downloads() -> Option<PathBuf> {
    pasta(&FOLDERID_Downloads)
}

/// O caminho de um id que é um caminho, direto ou no formato `{pasta conhecida}\resto`.
fn resolver(id: &str) -> Option<String> {
    if let Some((guid, resto)) = id.strip_prefix('{').and_then(|r| r.split_once("}\\")) {
        return Some(pasta(&GUID::try_from(guid).ok()?)?.join(resto).to_string_lossy().into_owned());
    }
    Path::new(id).is_absolute().then(|| id.to_string())
}

/// Falso para o que o menu Iniciar mostra e não é programa: desinstaladores, sites e documentos.
fn serve(id: &str, nome: &str, alvo: &str, argumentos: &str) -> bool {
    // Pacotes da loja não põem essas coisas no menu, e "Obter Ajuda" é um programa.
    if alvo.is_empty() && id.contains('!') {
        return true;
    }
    let web = |s: &str| ["http://", "https://"].iter().any(|p| s.get(..p.len()).is_some_and(|i| i.eq_ignore_ascii_case(p)));
    let caminho = Path::new(alvo);
    let arquivo = caminho.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let nome = nome.to_lowercase();
    let palavra = |lista: &[&str]| nome.split(|c: char| !c.is_alphanumeric() && c != '-').any(|p| lista.contains(&p));
    let remove_msi = arquivo == "msiexec" && argumentos.split_whitespace().any(|a| a.get(..2).is_some_and(|i| i.eq_ignore_ascii_case("/x") || i.eq_ignore_ascii_case("-x")));
    !(web(id)
        || web(alvo)
        || ["htm", "html", "mht", "url", "txt", "rtf", "pdf", "md", "chm", "hlp"].contains(&extensao(caminho).as_str())
        || arquivo.starts_with("unins")
        || remove_msi
        || palavra(&["uninstall", "desinstalar", "desinstalador", "ajuda", "help", "readme", "leiame", "leia-me"])
        || nome.contains("read me"))
}

/// Atalhos como "Developer Command Prompt" rodam o cmd.exe de outro item. O executável fica só com o
/// dono, senão as janelas do Prompt de Comando cairiam no atalho.
fn limpar_exes(apps: &mut [App]) {
    let gerado = |a: &App| a.id.starts_with("Microsoft.AutoGenerated.");
    let igual = |a: &PathBuf, b: &PathBuf| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    let donos: Vec<PathBuf> = apps.iter().filter(|a| !gerado(a)).filter_map(|a| a.exe.clone()).collect();
    for a in apps.iter_mut().filter(|a| gerado(a)) {
        a.exe = a.exe.take().filter(|e| !donos.iter().any(|d| igual(d, e)));
    }
}

fn comparar(a: &str, b: &str) -> Ordering {
    let [x, y] = [a, b].map(|s| s.encode_utf16().collect::<Vec<u16>>());
    match unsafe { CompareStringEx(PCWSTR::null(), LINGUISTIC_IGNORECASE | LINGUISTIC_IGNOREDIACRITIC, &x, &y, None, None, None) } {
        CSTR_LESS_THAN => Ordering::Less,
        CSTR_EQUAL => Ordering::Equal,
        CSTR_GREATER_THAN => Ordering::Greater,
        _ => a.cmp(b),
    }
}

/// O item do menu Iniciar com este id ou, se não há, o arquivo ou a página.
fn item(id: &str) -> windows_core::Result<IShellItem> {
    unsafe {
        if let Some(lugar) = id.strip_prefix(PASTA).or(Some(id).filter(|i| *i == LIXEIRA)) {
            return SHCreateItemFromParsingName(&HSTRING::from(lugar), None);
        }
        SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).or_else(|e| {
            if Path::new(id).is_absolute() || recentes::pagina(id) {
                SHCreateItemFromParsingName(&HSTRING::from(id), None)
            } else {
                Err(e)
            }
        })
    }
}

/// O ícone do app com `lado` pixels. Também serve para um app que é só um caminho de executável.
/// O nome que o próprio programa se dá; sem ele, o do arquivo.
pub fn nome(exe: &Path) -> String {
    descricao(exe).unwrap_or_else(|| exe.file_stem().unwrap_or(exe.as_os_str()).to_string_lossy().into_owned())
}

fn descricao(exe: &Path) -> Option<String> {
    let arquivo = HSTRING::from(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(&arquivo, None);
        let mut b = vec![0u32; n.div_ceil(4) as usize];
        GetFileVersionInfoW(&arquivo, None, n, b.as_mut_ptr() as _).ok()?;
        // De um texto o tamanho vem em letras; do resto, em bytes.
        let le = |qual: &str, por_letra: u32| {
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            // O endereço devolvido é de dentro de `b`.
            (VerQueryValueW(b.as_ptr() as _, &HSTRING::from(qual), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then(|| std::slice::from_raw_parts(p as *const u16, (n / por_letra) as usize))
        };
        let lingua = le(r"\VarFileInfo\Translation", 2).filter(|l| l.len() >= 2).map(|l| (l[0], l[1]))?;
        let s = String::from_utf16_lossy(le(&format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", lingua.0, lingua.1), 1)?);
        Some(s.trim_matches(['\0', ' ']).to_string()).filter(|s| !s.is_empty())
    }
}

pub fn icone(app: &App, lado: u32) -> Option<Imagem> {
    let _com = Com::novo();
    if app.lixeira() {
        if let Some(mut imagem) = lixeira::desenho(lixeira_vazia(), lado) {
            acertar_alfa(&mut imagem.bgra);
            return enquadrar(imagem, lado);
        }
    }
    let fabrica: IShellItemImageFactory = item(&app.id).ok()?.cast().ok()?;
    let cx = i32::try_from(lado).ok().filter(|l| *l > 0)?;
    let mut imagem = unsafe {
        let hbm = fabrica.GetImage(SIZE { cx, cy: cx }, SIIGBF_ICONONLY).ok()?;
        let imagem = pixels(hbm);
        let _ = DeleteObject(hbm.into());
        imagem?
    };
    acertar_alfa(&mut imagem.bgra);
    enquadrar(imagem, lado)
}

/// O shell devolve alfa reto quase sempre, às vezes pré-multiplicado, e nada de alfa em bitmaps antigos.
fn acertar_alfa(bgra: &mut [u8]) {
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        if bgra.iter().any(|b| *b != 0) {
            bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        }
        return;
    }
    // Pré-multiplicada, nenhuma cor passa do alfa, fora o arredondamento.
    let reto = bgra.as_chunks::<4>().0.iter().any(|p| p[..3].iter().any(|c| *c > p[3].saturating_add(2)));
    for p in bgra.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = if reto { ((*c as u32 * a + 127) / 255) as u8 } else { (*c).min(a as u8) };
        }
    }
}

/// Deixa a imagem com `lado` x `lado`. Um desenho pequeno no meio de um quadro grande é ampliado até enchê-lo.
/// Nada visível dá `None`.
fn enquadrar(img: Imagem, lado: u32) -> Option<Imagem> {
    let (l, a) = (img.largura as usize, img.altura as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (l, a, 0, 0);
    for (i, _) in img.bgra.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 8) {
        let (x, y) = (i % l, i / l);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
    }
    if x1 == 0 {
        return None;
    }
    let desenho = (x1 - x0).max(y1 - y0);
    let pequeno = desenho * 3 < l.max(a) * 2;
    if !pequeno && l == lado as usize && a == l {
        return Some(img);
    }
    let (origem, cx, cy) = if pequeno { (desenho as f32, (x0 + x1) as f32 / 2., (y0 + y1) as f32 / 2.) } else { (l.max(a) as f32, l as f32 / 2., a as f32 / 2.) };
    let escala = origem / lado as f32;
    // Bilinear: posição na origem do ponto de destino, em pixels, com o centro do pixel em .5.
    let pos = |d: u32, centro: f32| {
        let p = (d as f32 + 0.5) * escala - origem / 2. + centro - 0.5;
        (p.floor() as i32, p - p.floor())
    };
    let ponto = |x: i32, y: i32, c: usize| if x < 0 || y < 0 || x >= l as i32 || y >= a as i32 { 0. } else { img.bgra[(y as usize * l + x as usize) * 4 + c] as f32 };
    let mut bgra = Vec::with_capacity(lado as usize * lado as usize * 4);
    for y in 0..lado {
        let (sy, fy) = pos(y, cy);
        for x in 0..lado {
            let (sx, fx) = pos(x, cx);
            bgra.extend((0..4).map(|c| {
                let linha = |y| ponto(sx, y, c) * (1. - fx) + ponto(sx + 1, y, c) * fx;
                (linha(sy) * (1. - fy) + linha(sy + 1) * fy).round() as u8
            }));
        }
    }
    Some(Imagem { largura: lado, altura: lado, bgra })
}

fn pixels(hbm: HBITMAP) -> Option<Imagem> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        // Altura negativa: linhas de cima para baixo.
        let cabecalho =
            BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bm.bmWidth, biHeight: -bm.bmHeight, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: cabecalho, ..Default::default() };
        let mut bgra = vec![0u8; bm.bmWidth as usize * bm.bmHeight as usize * 4];
        let dc = GetDC(None);
        let linhas = GetDIBits(dc, hbm, 0, bm.bmHeight as u32, Some(bgra.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (linhas == bm.bmHeight).then_some(Imagem { largura: bm.bmWidth as u32, altura: bm.bmHeight as u32, bgra })
    }
}

/// Abre o app, ou mais uma janela dele.
pub fn abrir(app: &App) -> Result<(), String> {
    executar(app, SEE_MASK_IDLIST, PCWSTR::null(), HWND::default())
}

/// O Windows pede a confirmação à pessoa; se ela recusa, não é um erro.
pub fn abrir_como_administrador(app: &App) -> Result<(), String> {
    // `runas` é um comando do menu do item, e só com INVOKEIDLIST o shell procura lá.
    let frente = Frente::nova();
    executar(app, SEE_MASK_INVOKEIDLIST, w!("runas"), frente.0)
}

/// Uma janela que não se vê, na frente enquanto existir. Sem ela, o pedido de administrador só pisca na barra do
/// Windows, que a Doca esconde: o launchpad e o menu já fecharam.
struct Frente(HWND);
impl Frente {
    fn nova() -> Frente {
        unsafe {
            // Em camadas e sem dizer a transparência, o Windows não a desenha.
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST, w!("STATIC"), w!("Doca"), WS_POPUP | WS_VISIBLE, 0, 0, 1, 1, None, None, None, None).unwrap_or_default();
            // O clique que pediu isto foi na Doca, e é ele que dá o direito.
            let _ = SetForegroundWindow(h);
            Frente(h)
        }
    }
}
impl Drop for Frente {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn executar(app: &App, item_por: u32, verbo: PCWSTR, dono: HWND) -> Result<(), String> {
    let _com = Com::novo();
    let falha = |e: windows_core::Error| tf("Não abriu {}: {}", &[&app.nome, &e.message()]);
    let diretorio = Path::new(&app.id).parent().filter(|p| p.is_absolute()).map(|p| HSTRING::from(p.as_os_str()));
    unsafe {
        let pidl = SHGetIDListFromObject(&item(&app.id).map_err(falha)?).map_err(falha)?;
        let r = lancar(SHELLEXECUTEINFOW {
            fMask: item_por,
            hwnd: dono,
            lpVerb: verbo,
            lpIDList: pidl as *mut c_void,
            lpDirectory: diretorio.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            ..Default::default()
        });
        CoTaskMemFree(Some(pidl as *const c_void));
        r.map_err(falha)
    }
}

fn lancar(mut info: SHELLEXECUTEINFOW) -> windows_core::Result<()> {
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    // A thread pode acabar logo depois, então o shell termina o trabalho antes de voltar.
    info.fMask |= SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.nShow = SW_SHOWNORMAL.0;
    unsafe {
        // Só vale quando a Doca acabou de receber o clique; se não, a janela abre atrás e pisca.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteExW(&mut info).or_else(sem_cancelar)
    }
}

/// Desistir no pedido do Windows é uma escolha da pessoa.
fn sem_cancelar(e: windows_core::Error) -> windows_core::Result<()> {
    if [ERROR_CANCELLED.to_hresult(), E_ABORT, COPYENGINE_E_USER_CANCELLED].contains(&e.code()) {
        Ok(())
    } else {
        Err(e)
    }
}

/// Abre o Explorador na pasta do programa, com ele selecionado.
pub fn mostrar_pasta(app: &App) -> Result<(), String> {
    let exe = app.exe.as_ref().ok_or_else(|| tf("{} não tem um executável", &[&app.nome]))?;
    let falha = |e: windows_core::Error| tf("não mostrou a pasta de {}: {}", &[&app.nome, &e.message()]);
    let _com = Com::novo();
    unsafe {
        let arquivo: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(exe.as_path()), None).map_err(falha)?;
        let pidl = SHGetIDListFromObject(&arquivo).map_err(falha)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        // Sem filhos, o item inteiro é o selecionado, na pasta em que ele está.
        let r = SHOpenFolderAndSelectItems(pidl, None, 0).map_err(falha);
        CoTaskMemFree(Some(pidl as *const c_void));
        r
    }
}

/// Abre um endereço do Windows, como `ms-settings:network`.
pub fn abrir_endereco(uri: &str) -> Result<(), String> {
    if !endereco_valido(uri) {
        return Err(format!("endereço recusado: {uri}"));
    }
    abrir_uri(uri)
}

pub fn abrir_pagina(p: Pagina) -> Result<(), String> {
    abrir_uri(p.endereco())
}

fn abrir_uri(uri: &str) -> Result<(), String> {
    let _com = Com::novo();
    let codigo = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as isize
    };
    // O valor de volta é um código, e acima de 32 quer dizer que abriu.
    (codigo > 32).then_some(()).ok_or_else(|| tf("não abriu {}: código {}", &[&uri, &codigo]))
}

fn endereco_valido(uri: &str) -> bool {
    let Some((esquema, _)) = uri.split_once(':') else { return false };
    let nome = esquema.to_ascii_lowercase();
    nome.strip_prefix("ms-").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) && uri.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
}

#[cfg(test)]
mod testes {
    use super::*;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::UI::Shell::{BHID_SFUIObject, IContextMenu, CMF_OPTIMIZEFORINVOKE, GCS_VERBW};
    use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu};
    use windows_core::PSTR;

    #[test]
    fn tira_o_que_nao_e_programa() {
        let fora = [
            ("https://nodejs.org/", "Node.js website", "https://nodejs.org/", ""),
            ("x", "Uninstall Node.js", r"C:\Windows\SysWOW64\msiexec.exe", "/x {DC5B}"),
            ("x", "Tirar o Foo", r"C:\Windows\System32\msiexec.exe", "/X{DC5B}"),
            ("x", "Foo", r"C:\Foo\unins000.exe", ""),
            ("x", "O que há de novo", r"C:\Foo\WhatsNew.TXT", ""),
            ("x", "Ajuda do WinRAR", r"C:\Foo\a.exe", ""),
            ("x", "Leia-me", r"C:\Foo\a.exe", ""),
        ];
        for (id, nome, alvo, args) in fora {
            assert!(!serve(id, nome, alvo, args), "{nome}");
        }
        let dentro = [
            ("Microsoft.GetHelp_8wekyb3d8bbwe!App", "Obter Ajuda", "", ""),
            ("steam://rungameid/1", "Jogo", "steam://rungameid/1", ""),
            ("x", "Revo Uninstaller", r"C:\Revo\RevoUnin.exe", ""),
            ("x", "Serviços", r"C:\WINDOWS\system32\services.msc", ""),
            ("x", "Painel", "::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}", ""),
        ];
        for (id, nome, alvo, args) in dentro {
            assert!(serve(id, nome, alvo, args), "{nome}");
        }
    }

    #[test]
    fn resolve_pasta_conhecida() {
        let windir = std::env::var("windir").unwrap();
        assert!(resolver(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe").unwrap().eq_ignore_ascii_case(&format!(r"{windir}\regedit.exe")));
        assert_eq!(resolver(r"C:\a\b.exe").as_deref(), Some(r"C:\a\b.exe"));
        for id in ["Chrome", "Loja_x!App", r"{nada}\x.exe", "]cJNHze3C?4noZ*Xfp-$>"] {
            assert_eq!(resolver(id), None, "{id}");
        }
    }

    #[test]
    fn atalho_gerado_nao_fica_com_o_exe_de_outro() {
        let app = |id: &str, exe: &str| App { id: id.into(), nome: id.into(), exe: Some(exe.into()) };
        let mut v = [app("Microsoft.AutoGenerated.{1}", r"C:\cmd.exe"), app("cmd", r"c:\CMD.exe"), app("Microsoft.AutoGenerated.{2}", r"C:\git.exe")];
        limpar_exes(&mut v);
        assert_eq!(v.map(|a| a.exe.is_some()), [false, true, true]);
    }

    #[test]
    fn ordem_sem_acento_nem_maiuscula() {
        let mut v = ["Zebra", "câmera", "Calculadora", "Ícone", "Cama", "idle"];
        v.sort_by(|a, b| comparar(a, b));
        assert_eq!(v, ["Calculadora", "Cama", "câmera", "Ícone", "idle", "Zebra"]);
    }

    #[test]
    fn alfa_reto_premultiplicado_e_ausente() {
        let caso = |mut v: Vec<u8>| {
            acertar_alfa(&mut v);
            v
        };
        assert_eq!(caso(vec![255, 100, 0, 128, 9, 9, 9, 0]), [128, 50, 0, 128, 0, 0, 0, 0]);
        assert_eq!(caso(vec![128, 50, 0, 128]), [128, 50, 0, 128]);
        assert_eq!(caso(vec![10, 20, 30, 0, 0, 0, 0, 0]), [10, 20, 30, 255, 0, 0, 0, 255]);
        assert_eq!(caso(vec![0; 8]), [0; 8]);
    }

    #[test]
    fn icone_pequeno_enche_o_quadro() {
        let quadro = |l: u32, a: u32, dentro: std::ops::Range<u32>| Imagem {
            largura: l,
            altura: a,
            bgra: (0..l * a).flat_map(|i| if dentro.contains(&(i % l)) && dentro.contains(&(i / l)) { [200, 100, 50, 255] } else { [0; 4] }).collect(),
        };
        let r = enquadrar(quadro(64, 64, 24..40), 64).unwrap();
        assert_eq!((r.largura, r.altura, r.bgra.len()), (64, 64, 64 * 64 * 4));
        assert!(r.bgra[(32 * 64 + 2) * 4 + 3] == 255 && r.bgra[(32 * 64 + 61) * 4 + 3] == 255);
        // Margem normal fica como veio, e outro tamanho vira o pedido.
        assert_eq!(enquadrar(quadro(64, 64, 8..56), 64).unwrap(), quadro(64, 64, 8..56));
        assert_eq!(enquadrar(quadro(48, 32, 0..48), 96).unwrap().bgra.len(), 96 * 96 * 4);
        assert_eq!(enquadrar(quadro(16, 16, 0..0), 16), None);
    }

    #[test]
    fn so_enderecos_ms() {
        for u in ["ms-settings:network", "MS-Settings:", "ms-availablenetworks:", "ms-actioncenter:controlcenter/&showFooter=true"] {
            assert!(endereco_valido(u), "{u}");
        }
        for u in ["", "ms-:x", "ms-settings", "https://a.b", "file:///c:/x", r"C:\ms-a.exe", r"ms-x\..\calc.exe:a", "ms-settings:a b", "ms-settings:a\"b", " ms-settings:", "ms-settings:\0"] {
            assert!(!endereco_valido(u), "{u}");
        }
    }

    #[test]
    fn icone_de_pasta_e_da_lixeira() {
        let p = std::env::temp_dir();
        for app in [App::de_pasta(&p), App { id: LIXEIRA.into(), nome: "Lixeira".into(), exe: None }] {
            assert_eq!(icone(&app, 96).unwrap().bgra.len(), 96 * 96 * 4, "{}", app.nome);
        }
        assert!(icone(&App::de_pasta(&p.join("doca-nao-existe")), 96).is_none());
        assert!(downloads().is_some_and(|d| d.is_dir()));
    }

    /// Só os caminhos que não abrem nada.
    #[test]
    fn cancelar_nao_e_erro_e_sem_exe_nao_ha_pasta() {
        assert!(sem_cancelar(ERROR_CANCELLED.to_hresult().into()).is_ok());
        assert!(sem_cancelar(ERROR_FILE_NOT_FOUND.to_hresult().into()).is_err());
        let mut app = App { id: r"C:\nao\existe\nunca.exe".into(), nome: "Nunca".into(), exe: None };
        assert!(mostrar_pasta(&app).is_err());
        app.exe = Some(app.id.clone().into());
        assert!(mostrar_pasta(&app).is_err() && abrir_como_administrador(&app).is_err());
    }

    /// Pergunta ao menu do Explorador se ele tem o comando, sem acionar nada.
    #[test]
    fn menu_do_shell_tem_o_comando_de_administrador() {
        let _com = Com::novo();
        let id = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe";
        let tem = |i: IShellItem| unsafe {
            let menu: IContextMenu = i.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let h = CreatePopupMenu().unwrap();
            // O menu completo carrega extensões de outros programas, e uma delas pode nunca responder.
            let n = menu.QueryContextMenu(h, 0, 1, 0x7fff, CMF_OPTIMIZEFORINVOKE).0 & 0xffff;
            let achou = (0..n as usize).any(|c| {
                let mut nome = [0u16; 64];
                menu.GetCommandString(c, GCS_VERBW, None, PSTR(nome.as_mut_ptr() as *mut u8), 64).is_ok() && String::from_utf16_lossy(&nome).trim_end_matches('\0').eq_ignore_ascii_case("runas")
            });
            let _ = DestroyMenu(h);
            achou
        };
        assert!(tem(item(&resolver(id).unwrap()).unwrap()));
    }
}
