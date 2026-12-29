//! Programas instalados: lista, ícones e abertura.
use doca_i18n::tf;
use doca_types::{App, Image, Page, FOLDER, TRASH};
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

mod drop_on;
mod recents;
mod tasks;
mod trash;
mod uninstall;
pub use drop_on::drop_on;
pub use recents::{open_recent, recents};
pub use tasks::{open_task, tasks, tasks_file};
pub use trash::{empty_trash, trash_is_empty};
pub use uninstall::{run_uninstaller, uninstaller, Uninstaller};

/// COM ligado nesta thread enquanto existir. Se a thread já tinha outro modo, usa o dela.
struct Com(bool);
impl Com {
    fn fresh() -> Com {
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
fn text(p: windows_core::Result<PWSTR>) -> Option<String> {
    let p = p.ok().filter(|p| !p.is_null())?;
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const c_void));
        Some(s).filter(|s| !s.is_empty())
    }
}

/// Tudo que está no menu Iniciar, em ordem alfabética. Lento: chamar fora da thread da interface.
pub fn enumerate_all() -> Vec<App> {
    let _com = Com::fresh();
    let enumerates = || unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None)?.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) };
    let Ok(items) = enumerates() else { return vec![] };
    let mut apps = vec![];
    loop {
        let mut item = [None];
        if unsafe { items.Next(&mut item, None) }.is_err() {
            break;
        }
        let [Some(item)] = item else { break };
        apps.extend(read(&item));
    }
    clean_exes(&mut apps);
    apps.sort_by(|a, b| compare(&a.name, &b.name).then_with(|| a.id.cmp(&b.id)));
    apps
}

fn read(item: &IShellItem) -> Option<App> {
    let id = text(unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) })?;
    let name = text(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })?;
    let prop = |key_id: &PROPERTYKEY| item.cast::<IShellItem2>().ok().and_then(|i| text(unsafe { i.GetString(key_id) }));
    let target = prop(&PKEY_Link_TargetParsingPath).or_else(|| resolve(&id)).unwrap_or_default();
    if !suits(&id, &name, &target, &prop(&PKEY_Link_Arguments).unwrap_or_default()) {
        return None;
    }
    // O Explorador é um item virtual, sem alvo, mas as janelas dele são deste executável.
    let exe =
        if id == "Microsoft.Windows.Explorer" { folder(&FOLDERID_Windows).map(|p| p.join("explorer.exe")) } else { Some(PathBuf::from(target)).filter(|p| p.is_absolute() && extension(p) == "exe") };
    Some(App { id, name, exe })
}

/// O programa de um atalho `.lnk`, com o caminho do executável como id.
pub fn shortcut(file: &Path) -> Option<App> {
    let _com = Com::fresh();
    let item: IShellItem2 = unsafe { SHCreateItemFromParsingName(&HSTRING::from(file), None) }.ok()?;
    let id = text(unsafe { item.GetString(&PKEY_Link_TargetParsingPath) })?;
    let exe = PathBuf::from(&id);
    (extension(&exe) == "exe" && exe.exists()).then(|| App { id, name: file.file_stem().unwrap_or_default().to_string_lossy().into_owned(), exe: Some(exe) })
}

fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn folder(id: &GUID) -> Option<PathBuf> {
    text(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None::<HANDLE>) }).map(PathBuf::from)
}

/// A pasta Downloads, onde quer que a pessoa a tenha posto.
pub fn downloads() -> Option<PathBuf> {
    folder(&FOLDERID_Downloads)
}

/// O caminho de um id que é um caminho, direto ou no formato `{pasta conhecida}\resto`.
fn resolve(id: &str) -> Option<String> {
    if let Some((guid, rest)) = id.strip_prefix('{').and_then(|r| r.split_once("}\\")) {
        return Some(folder(&GUID::try_from(guid).ok()?)?.join(rest).to_string_lossy().into_owned());
    }
    Path::new(id).is_absolute().then(|| id.to_string())
}

/// Falso para o que o menu Iniciar mostra e não é programa: desinstaladores, sites e documentos.
fn suits(id: &str, name: &str, target: &str, arguments: &str) -> bool {
    // Pacotes da loja não põem essas coisas no menu, e "Obter Ajuda" é um programa.
    if target.is_empty() && id.contains('!') {
        return true;
    }
    let web = |s: &str| ["http://", "https://"].iter().any(|p| s.get(..p.len()).is_some_and(|i| i.eq_ignore_ascii_case(p)));
    let path = Path::new(target);
    let file = path.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = name.to_lowercase();
    let word = |list: &[&str]| name.split(|c: char| !c.is_alphanumeric() && c != '-').any(|p| list.contains(&p));
    let remove_msi = file == "msiexec" && arguments.split_whitespace().any(|a| a.get(..2).is_some_and(|i| i.eq_ignore_ascii_case("/x") || i.eq_ignore_ascii_case("-x")));
    !(web(id)
        || web(target)
        || ["htm", "html", "mht", "url", "txt", "rtf", "pdf", "md", "chm", "hlp"].contains(&extension(path).as_str())
        || file.starts_with("unins")
        || remove_msi
        || word(&["uninstall", "desinstalar", "desinstalador", "ajuda", "help", "readme", "leiame", "leia-me"])
        || name.contains("read me"))
}

/// Atalhos como "Developer Command Prompt" rodam o cmd.exe de outro item. O executável fica só com o
/// dono, senão as janelas do Prompt de Comando cairiam no atalho.
fn clean_exes(apps: &mut [App]) {
    let generated = |a: &App| a.id.starts_with("Microsoft.AutoGenerated.");
    let same_as = |a: &PathBuf, b: &PathBuf| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    let owners: Vec<PathBuf> = apps.iter().filter(|a| !generated(a)).filter_map(|a| a.exe.clone()).collect();
    for a in apps.iter_mut().filter(|a| generated(a)) {
        a.exe = a.exe.take().filter(|e| !owners.iter().any(|d| same_as(d, e)));
    }
}

fn compare(a: &str, b: &str) -> Ordering {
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
        if let Some(placement) = id.strip_prefix(FOLDER).or(Some(id).filter(|i| *i == TRASH)) {
            return SHCreateItemFromParsingName(&HSTRING::from(placement), None);
        }
        SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).or_else(|e| {
            if Path::new(id).is_absolute() || recents::page(id) {
                SHCreateItemFromParsingName(&HSTRING::from(id), None)
            } else {
                Err(e)
            }
        })
    }
}

/// O ícone do app com `side` pixels. Também serve para um app que é só um caminho de executável.
/// O nome que o próprio programa se dá; sem ele, o do arquivo.
pub fn name(exe: &Path) -> String {
    description(exe).unwrap_or_else(|| exe.file_stem().unwrap_or(exe.as_os_str()).to_string_lossy().into_owned())
}

fn description(exe: &Path) -> Option<String> {
    let file = HSTRING::from(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(&file, None);
        let mut b = vec![0u32; n.div_ceil(4) as usize];
        GetFileVersionInfoW(&file, None, n, b.as_mut_ptr() as _).ok()?;
        // De um texto o tamanho vem em letras; do resto, em bytes.
        let reads = |which: &str, per_letter: u32| {
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            // O endereço devolvido é de dentro de `b`.
            (VerQueryValueW(b.as_ptr() as _, &HSTRING::from(which), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then(|| std::slice::from_raw_parts(p as *const u16, (n / per_letter) as usize))
        };
        let tongue = reads(r"\VarFileInfo\Translation", 2).filter(|l| l.len() >= 2).map(|l| (l[0], l[1]))?;
        let s = String::from_utf16_lossy(reads(&format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", tongue.0, tongue.1), 1)?);
        Some(s.trim_matches(['\0', ' ']).to_string()).filter(|s| !s.is_empty())
    }
}

pub fn icon(app: &App, side: u32) -> Option<Image> {
    let _com = Com::fresh();
    if app.trash() {
        if let Some(mut image) = trash::drawing(trash_is_empty(), side) {
            fix_alpha(&mut image.bgra);
            return fit_frame(image, side);
        }
    }
    let maker: IShellItemImageFactory = item(&app.id).ok()?.cast().ok()?;
    let cx = i32::try_from(side).ok().filter(|l| *l > 0)?;
    let mut image = unsafe {
        let hbm = maker.GetImage(SIZE { cx, cy: cx }, SIIGBF_ICONONLY).ok()?;
        let image = pixels(hbm);
        let _ = DeleteObject(hbm.into());
        image?
    };
    fix_alpha(&mut image.bgra);
    fit_frame(image, side)
}

/// O shell devolve alfa reto quase sempre, às vezes pré-multiplicado, e nada de alfa em bitmaps antigos.
fn fix_alpha(bgra: &mut [u8]) {
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        if bgra.iter().any(|b| *b != 0) {
            bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        }
        return;
    }
    // Pré-multiplicada, nenhuma cor passa do alfa, fora o arredondamento.
    let straight_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[..3].iter().any(|c| *c > p[3].saturating_add(2)));
    for p in bgra.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = if straight_alpha { ((*c as u32 * a + 127) / 255) as u8 } else { (*c).min(a as u8) };
        }
    }
}

/// Deixa a imagem com `side` x `side`. Um desenho pequeno no meio de um quadro grande é ampliado até enchê-lo.
/// Nada visível dá `None`.
fn fit_frame(img: Image, side: u32) -> Option<Image> {
    let (l, a) = (img.width as usize, img.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (l, a, 0, 0);
    for (i, _) in img.bgra.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 8) {
        let (x, y) = (i % l, i / l);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
    }
    if x1 == 0 {
        return None;
    }
    let drawing = (x1 - x0).max(y1 - y0);
    let small = drawing * 3 < l.max(a) * 2;
    if !small && l == side as usize && a == l {
        return Some(img);
    }
    let (origin, cx, cy) = if small { (drawing as f32, (x0 + x1) as f32 / 2., (y0 + y1) as f32 / 2.) } else { (l.max(a) as f32, l as f32 / 2., a as f32 / 2.) };
    let scale = origin / side as f32;
    // Bilinear: posição na origem do ponto de destino, em pixels, com o centro do pixel em .5.
    let pos = |d: u32, middle_point: f32| {
        let p = (d as f32 + 0.5) * scale - origin / 2. + middle_point - 0.5;
        (p.floor() as i32, p - p.floor())
    };
    let point = |x: i32, y: i32, c: usize| if x < 0 || y < 0 || x >= l as i32 || y >= a as i32 { 0. } else { img.bgra[(y as usize * l + x as usize) * 4 + c] as f32 };
    let mut bgra = Vec::with_capacity(side as usize * side as usize * 4);
    for y in 0..side {
        let (sy, fy) = pos(y, cy);
        for x in 0..side {
            let (sx, fx) = pos(x, cx);
            bgra.extend((0..4).map(|c| {
                let row = |y| point(sx, y, c) * (1. - fx) + point(sx + 1, y, c) * fx;
                (row(sy) * (1. - fy) + row(sy + 1) * fy).round() as u8
            }));
        }
    }
    Some(Image { width: side, height: side, bgra })
}

fn pixels(hbm: HBITMAP) -> Option<Image> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            return None;
        }
        // Altura negativa: linhas de cima para baixo.
        let header =
            BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bm.bmWidth, biHeight: -bm.bmHeight, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bgra = vec![0u8; bm.bmWidth as usize * bm.bmHeight as usize * 4];
        let dc = GetDC(None);
        let rows = GetDIBits(dc, hbm, 0, bm.bmHeight as u32, Some(bgra.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (rows == bm.bmHeight).then_some(Image { width: bm.bmWidth as u32, height: bm.bmHeight as u32, bgra })
    }
}

/// Abre o app, ou mais uma janela dele.
pub fn open(app: &App) -> Result<(), String> {
    execute(app, SEE_MASK_IDLIST, PCWSTR::null(), HWND::default())
}

/// O Windows pede a confirmação à pessoa; se ela recusa, não é um erro.
pub fn open_as_admin(app: &App) -> Result<(), String> {
    // `runas` é um comando do menu do item, e só com INVOKEIDLIST o shell procura lá.
    let front = Front::new_one();
    execute(app, SEE_MASK_INVOKEIDLIST, w!("runas"), front.0)
}

/// Uma janela que não se vê, na frente enquanto existir. Sem ela, o pedido de administrador só pisca na barra do
/// Windows, que a Doca esconde: o launchpad e o menu já fecharam.
struct Front(HWND);
impl Front {
    fn new_one() -> Front {
        unsafe {
            // Em camadas e sem dizer a transparência, o Windows não a desenha.
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST, w!("STATIC"), w!("Doca"), WS_POPUP | WS_VISIBLE, 0, 0, 1, 1, None, None, None, None).unwrap_or_default();
            // O clique que pediu isto foi na Doca, e é ele que dá o direito.
            let _ = SetForegroundWindow(h);
            Front(h)
        }
    }
}
impl Drop for Front {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn execute(app: &App, item_by: u32, verb: PCWSTR, owner: HWND) -> Result<(), String> {
    let _com = Com::fresh();
    let failure = |e: windows_core::Error| tf("Não abriu {}: {}", &[&app.name, &e.message()]);
    let directory = Path::new(&app.id).parent().filter(|p| p.is_absolute()).map(|p| HSTRING::from(p.as_os_str()));
    unsafe {
        let pidl = SHGetIDListFromObject(&item(&app.id).map_err(failure)?).map_err(failure)?;
        let r = launch(SHELLEXECUTEINFOW {
            fMask: item_by,
            hwnd: owner,
            lpVerb: verb,
            lpIDList: pidl as *mut c_void,
            lpDirectory: directory.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            ..Default::default()
        });
        CoTaskMemFree(Some(pidl as *const c_void));
        r.map_err(failure)
    }
}

fn launch(mut info: SHELLEXECUTEINFOW) -> windows_core::Result<()> {
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    // A thread pode acabar logo depois, então o shell termina o trabalho antes de voltar.
    info.fMask |= SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.nShow = SW_SHOWNORMAL.0;
    unsafe {
        // Só vale quando a Doca acabou de receber o clique; se não, a janela abre atrás e pisca.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteExW(&mut info).or_else(ignore_cancel)
    }
}

/// Desistir no pedido do Windows é uma escolha da pessoa.
fn ignore_cancel(e: windows_core::Error) -> windows_core::Result<()> {
    if [ERROR_CANCELLED.to_hresult(), E_ABORT, COPYENGINE_E_USER_CANCELLED].contains(&e.code()) {
        Ok(())
    } else {
        Err(e)
    }
}

/// Abre o Explorador na pasta do programa, com ele selecionado.
pub fn show_folder(app: &App) -> Result<(), String> {
    let exe = app.exe.as_ref().ok_or_else(|| tf("{} não tem um executável", &[&app.name]))?;
    let failure = |e: windows_core::Error| tf("não mostrou a pasta de {}: {}", &[&app.name, &e.message()]);
    let _com = Com::fresh();
    unsafe {
        let file: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(exe.as_path()), None).map_err(failure)?;
        let pidl = SHGetIDListFromObject(&file).map_err(failure)?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        // Sem filhos, o item inteiro é o selecionado, na pasta em que ele está.
        let r = SHOpenFolderAndSelectItems(pidl, None, 0).map_err(failure);
        CoTaskMemFree(Some(pidl as *const c_void));
        r
    }
}

/// Abre um endereço do Windows, como `ms-settings:network`.
pub fn open_address(uri: &str) -> Result<(), String> {
    if !valid_address(uri) {
        return Err(format!("endereço recusado: {uri}"));
    }
    open_uri(uri)
}

pub fn open_page(p: Page) -> Result<(), String> {
    open_uri(p.address())
}

fn open_uri(uri: &str) -> Result<(), String> {
    let _com = Com::fresh();
    let code_text = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as isize
    };
    // O valor de volta é um código, e acima de 32 quer dizer que abriu.
    (code_text > 32).then_some(()).ok_or_else(|| tf("não abriu {}: código {}", &[&uri, &code_text]))
}

fn valid_address(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else { return false };
    let name = scheme.to_ascii_lowercase();
    name.strip_prefix("ms-").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) && uri.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::UI::Shell::{BHID_SFUIObject, IContextMenu, CMF_OPTIMIZEFORINVOKE, GCS_VERBW};
    use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu};
    use windows_core::PSTR;

    #[test]
    fn removes_what_is_not_a_program() {
        let outside = [
            ("https://nodejs.org/", "Node.js website", "https://nodejs.org/", ""),
            ("x", "Uninstall Node.js", r"C:\Windows\SysWOW64\msiexec.exe", "/x {DC5B}"),
            ("x", "Tirar o Foo", r"C:\Windows\System32\msiexec.exe", "/X{DC5B}"),
            ("x", "Foo", r"C:\Foo\unins000.exe", ""),
            ("x", "O que há de novo", r"C:\Foo\WhatsNew.TXT", ""),
            ("x", "Ajuda do WinRAR", r"C:\Foo\a.exe", ""),
            ("x", "Leia-me", r"C:\Foo\a.exe", ""),
        ];
        for (id, name, target, args) in outside {
            assert!(!suits(id, name, target, args), "{name}");
        }
        let inside = [
            ("Microsoft.GetHelp_8wekyb3d8bbwe!App", "Obter Ajuda", "", ""),
            ("steam://rungameid/1", "Jogo", "steam://rungameid/1", ""),
            ("x", "Revo Uninstaller", r"C:\Revo\RevoUnin.exe", ""),
            ("x", "Serviços", r"C:\WINDOWS\system32\services.msc", ""),
            ("x", "Painel", "::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}", ""),
        ];
        for (id, name, target, args) in inside {
            assert!(suits(id, name, target, args), "{name}");
        }
    }

    #[test]
    fn resolves_a_known_folder() {
        let windir = std::env::var("windir").unwrap();
        assert!(resolve(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe").unwrap().eq_ignore_ascii_case(&format!(r"{windir}\regedit.exe")));
        assert_eq!(resolve(r"C:\a\b.exe").as_deref(), Some(r"C:\a\b.exe"));
        for id in ["Chrome", "Loja_x!App", r"{nothing}\x.exe", "]cJNHze3C?4noZ*Xfp-$>"] {
            assert_eq!(resolve(id), None, "{id}");
        }
    }

    #[test]
    fn a_generated_shortcut_does_not_take_the_exe_of_another() {
        let app = |id: &str, exe: &str| App { id: id.into(), name: id.into(), exe: Some(exe.into()) };
        let mut v = [app("Microsoft.AutoGenerated.{1}", r"C:\cmd.exe"), app("cmd", r"c:\CMD.exe"), app("Microsoft.AutoGenerated.{2}", r"C:\git.exe")];
        clean_exes(&mut v);
        assert_eq!(v.map(|a| a.exe.is_some()), [false, true, true]);
    }

    #[test]
    fn order_ignores_accents_and_case() {
        let mut v = ["Zebra", "câmera", "Calculadora", "Ícone", "Cama", "idle"];
        v.sort_by(|a, b| compare(a, b));
        assert_eq!(v, ["Calculadora", "Cama", "câmera", "Ícone", "idle", "Zebra"]);
    }

    #[test]
    fn straight_premultiplied_and_missing_alpha() {
        let case = |mut v: Vec<u8>| {
            fix_alpha(&mut v);
            v
        };
        assert_eq!(case(vec![255, 100, 0, 128, 9, 9, 9, 0]), [128, 50, 0, 128, 0, 0, 0, 0]);
        assert_eq!(case(vec![128, 50, 0, 128]), [128, 50, 0, 128]);
        assert_eq!(case(vec![10, 20, 30, 0, 0, 0, 0, 0]), [10, 20, 30, 255, 0, 0, 0, 255]);
        assert_eq!(case(vec![0; 8]), [0; 8]);
    }

    #[test]
    fn a_small_icon_fills_the_frame() {
        let quad = |l: u32, a: u32, inside: std::ops::Range<u32>| Image {
            width: l,
            height: a,
            bgra: (0..l * a).flat_map(|i| if inside.contains(&(i % l)) && inside.contains(&(i / l)) { [200, 100, 50, 255] } else { [0; 4] }).collect(),
        };
        let r = fit_frame(quad(64, 64, 24..40), 64).unwrap();
        assert_eq!((r.width, r.height, r.bgra.len()), (64, 64, 64 * 64 * 4));
        assert!(r.bgra[(32 * 64 + 2) * 4 + 3] == 255 && r.bgra[(32 * 64 + 61) * 4 + 3] == 255);
        // Margem normal fica como veio, e outro tamanho vira o pedido.
        assert_eq!(fit_frame(quad(64, 64, 8..56), 64).unwrap(), quad(64, 64, 8..56));
        assert_eq!(fit_frame(quad(48, 32, 0..48), 96).unwrap().bgra.len(), 96 * 96 * 4);
        assert_eq!(fit_frame(quad(16, 16, 0..0), 16), None);
    }

    #[test]
    fn only_ms_addresses() {
        for u in ["ms-settings:network", "MS-Settings:", "ms-availablenetworks:", "ms-actioncenter:controlcenter/&showFooter=true"] {
            assert!(valid_address(u), "{u}");
        }
        for u in ["", "ms-:x", "ms-settings", "https://a.b", "file:///c:/x", r"C:\ms-a.exe", r"ms-x\..\calc.exe:a", "ms-settings:a b", "ms-settings:a\"b", " ms-settings:", "ms-settings:\0"] {
            assert!(!valid_address(u), "{u}");
        }
    }

    #[test]
    fn icon_of_a_folder_and_of_the_trash() {
        let p = std::env::temp_dir();
        for app in [App::for_folder(&p), App { id: TRASH.into(), name: "Lixeira".into(), exe: None }] {
            assert_eq!(icon(&app, 96).unwrap().bgra.len(), 96 * 96 * 4, "{}", app.name);
        }
        assert!(icon(&App::for_folder(&p.join("doca-nao-existe")), 96).is_none());
        assert!(downloads().is_some_and(|d| d.is_dir()));
    }

    /// Só os caminhos que não abrem nada.
    #[test]
    fn cancelling_is_no_error_and_without_exe_there_is_no_folder() {
        assert!(ignore_cancel(ERROR_CANCELLED.to_hresult().into()).is_ok());
        assert!(ignore_cancel(ERROR_FILE_NOT_FOUND.to_hresult().into()).is_err());
        let mut app = App { id: r"C:\nao\existe\nunca.exe".into(), name: "Nunca".into(), exe: None };
        assert!(show_folder(&app).is_err());
        app.exe = Some(app.id.clone().into());
        assert!(show_folder(&app).is_err() && open_as_admin(&app).is_err());
    }

    /// Pergunta ao menu do Explorador se ele tem o comando, sem acionar nada.
    #[test]
    fn the_shell_menu_has_the_admin_command() {
        let _com = Com::fresh();
        let id = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe";
        let has = |i: IShellItem| unsafe {
            let menu: IContextMenu = i.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let h = CreatePopupMenu().unwrap();
            // O menu completo carrega extensões de outros programas, e uma delas pode nunca responder.
            let n = menu.QueryContextMenu(h, 0, 1, 0x7fff, CMF_OPTIMIZEFORINVOKE).0 & 0xffff;
            let did_find = (0..n as usize).any(|c| {
                let mut name = [0u16; 64];
                menu.GetCommandString(c, GCS_VERBW, None, PSTR(name.as_mut_ptr() as *mut u8), 64).is_ok() && String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("runas")
            });
            let _ = DestroyMenu(h);
            did_find
        };
        assert!(has(item(&resolve(id).unwrap()).unwrap()));
    }
}
