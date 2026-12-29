//! Which uninstaller belongs to an app, according to the Windows list of programs.
use crate::Com;
use doca_types::App;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};
use windows_core::{w, HSTRING, PCWSTR, PWSTR};

#[derive(Debug, PartialEq)]
pub enum Uninstaller {
    /// The name is the one in the Windows list, so the user can check it.
    Program { name: String, command: String },
    /// An `ms-settings:` address.
    Page(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct RegistryEntry {
    name: String,
    command: String,
    icon: String,
    folder: String,
}

pub fn uninstaller(app: &App) -> Uninstaller {
    // Store apps have a page of their own, with the uninstall button.
    if let Some((family, _)) = app.id.split_once('!') {
        return Uninstaller::Page(format!("ms-settings:appsfeatures-app?{family}"));
    }
    match choose(app, &registrations()) {
        Some(r) => Uninstaller::Program { name: r.name.trim().into(), command: r.command.clone() },
        None => Uninstaller::Page("ms-settings:appsfeatures".into()),
    }
}

/// From the most reliable clue to the least; in each, two different candidates is the same as none.
fn choose<'a>(app: &App, everything: &'a [RegistryEntry]) -> Option<&'a RegistryEntry> {
    let exe = app.exe.as_ref().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = app.name.trim().to_lowercase();
    let icon = |r: &RegistryEntry| {
        let i = r.icon.to_lowercase();
        let i = i.rsplit_once(',').filter(|(_, n)| n.trim().parse::<i32>().is_ok()).map_or(i.as_str(), |x| x.0);
        !exe.is_empty() && i.trim().trim_matches('"') == exe
    };
    let folder = |r: &RegistryEntry| {
        let p = r.folder.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
        // `C:\Arquivos de Programas` is nobody's folder.
        p.matches('\\').count() >= 2 && exe.strip_prefix(&p).is_some_and(|rest| rest.starts_with('\\'))
    };
    let called = |r: &RegistryEntry| {
        let r = r.name.trim().to_lowercase();
        // "Cursor (User)", "WinRAR 7.23" and "Doca versão 0.1.0".
        r.strip_prefix(&name).is_some_and(|rest| {
            let rest = rest.trim_start_matches(" versão").trim_start_matches(" version");
            rest.is_empty() || rest.strip_prefix(' ').is_some_and(|t| t.starts_with(|c: char| c == '(' || c.is_ascii_digit()))
        })
    };
    let clues: [&dyn Fn(&RegistryEntry) -> bool; 3] = [&icon, &folder, &called];
    let hit = clues.iter().map(|p| everything.iter().filter(|r| p(r)).collect::<Vec<_>>()).find(|v| !v.is_empty())?;
    hit.iter().all(|r| r.command == hit[0].command).then_some(hit[0])
}

fn registrations() -> Vec<RegistryEntry> {
    let list = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
    let mut v = vec![];
    for (root, sight) in [(HKEY_CURRENT_USER, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        unsafe {
            let mut key_id = HKEY::default();
            if RegOpenKeyExW(root, list, None, KEY_READ | sight, &mut key_id) != ERROR_SUCCESS {
                continue;
            }
            for i in 0.. {
                let (mut name, mut n) = ([0u16; 256], 256);
                if RegEnumKeyExW(key_id, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                let sub = PCWSTR(name.as_ptr());
                let r = RegistryEntry {
                    name: read(key_id, sub, w!("DisplayName")),
                    command: read(key_id, sub, w!("UninstallString")),
                    icon: read(key_id, sub, w!("DisplayIcon")),
                    folder: read(key_id, sub, w!("InstallLocation")),
                };
                let (mut concealed, mut t) = (0u32, 4u32);
                let _ = RegGetValueW(key_id, sub, w!("SystemComponent"), RRF_RT_REG_DWORD, None, Some(&mut concealed as *mut u32 as _), Some(&mut t));
                if concealed != 1 && !r.name.trim().is_empty() && !r.command.trim().is_empty() {
                    v.push(r);
                }
            }
            let _ = RegCloseKey(key_id);
        }
    }
    v
}

pub(crate) unsafe fn read(key_id: HKEY, sub: PCWSTR, value: PCWSTR) -> String {
    let mut b = [0u16; 2048];
    let mut n = size_of_val(&b) as u32;
    if RegGetValueW(key_id, sub, value, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) != ERROR_SUCCESS {
        return String::new();
    }
    // Some write an extra zero at the end.
    String::from_utf16_lossy(&b[..n as usize / 2]).split('\0').next().unwrap_or_default().into()
}

/// The program and the arguments. Some write the path with spaces and no quotes.
fn separate(command: &str) -> (String, String) {
    let c = command.trim();
    let (exe, rest) = if let Some((exe, rest)) = c.strip_prefix('"').and_then(|r| r.split_once('"')) {
        (exe, rest)
    } else {
        let lowercase = c.to_ascii_lowercase();
        let end = lowercase.match_indices(".exe").map(|(i, _)| i + 4).find(|&i| i == c.len() || c.as_bytes()[i] == b' ');
        c.split_at(end.or_else(|| c.find(' ')).unwrap_or(c.len()))
    };
    let mut rest = rest.trim().to_string();
    // With /I the installer would open the modify screen.
    if exe.to_ascii_lowercase().ends_with("msiexec.exe") && rest.get(..2).is_some_and(|r| r.eq_ignore_ascii_case("/i")) {
        rest.replace_range(..2, "/X");
    }
    (exe.into(), rest)
}

/// Windows asks for administrator permission if the uninstaller needs it.
pub fn run_uninstaller(command: &str) -> Result<(), String> {
    let (exe, rest) = separate(command);
    let _com = Com::fresh();
    let code_text = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(&exe), &HSTRING::from(rest), PCWSTR::null(), SW_SHOWNORMAL).0 as isize
    };
    // 5 is also the user refusing permission.
    (code_text > 32 || code_text == 5).then_some(()).ok_or_else(|| doca_i18n::tf("não abriu {}: código {}", &[&exe, &code_text]))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(name: &str, exe: &str) -> App {
        App { id: "x".into(), name: name.into(), exe: (!exe.is_empty()).then(|| exe.into()) }
    }
    fn reg(name: &str, icon: &str, folder: &str) -> RegistryEntry {
        RegistryEntry { name: name.into(), command: format!("tira {name}"), icon: icon.into(), folder: folder.into() }
    }

    #[test]
    fn chooses_by_the_best_clue() {
        let everything = [
            reg("Cursor (User)", r"C:\P\cursor\Cursor.exe", r"C:\P\cursor\"),
            reg("Unity 6000.4", r"C:\P\Unity\A\Unity.exe", ""),
            reg("Unity 6000.6", r"C:\P\Unity\B\Unity.exe", ""),
            reg("Unity Hub 3.22", r#""C:\P\Unity Hub\Unity Hub.exe",0"#, ""),
            reg("WinRAR 7.23 (64-bit)", "", r"C:\Program Files\WinRAR"),
            reg("Tudo", "", r"C:\Program Files"),
        ];
        let finds = |a: App| choose(&a, &everything).map(|r| r.name.as_str());
        assert_eq!(finds(app("Grok", r"c:\p\cursor\cursor.exe")), Some("Cursor (User)"));
        assert_eq!(finds(app("Unity", r"C:\P\Unity\B\Unity.exe")), Some("Unity 6000.6"));
        assert_eq!(finds(app("Hub", r"C:\P\Unity Hub\Unity Hub.exe")), Some("Unity Hub 3.22"));
        assert_eq!(finds(app("Ajuda", r"C:\Program Files\WinRAR\ajuda.exe")), Some("WinRAR 7.23 (64-bit)"));
        assert_eq!(finds(app("WinRAR", "")), Some("WinRAR 7.23 (64-bit)"));
        // Two candidates, or none: the user decides, in the Windows list.
        assert_eq!(finds(app("Unity", "")), None);
        assert_eq!(finds(app("Outro", r"C:\Program Files\Outro\outro.exe")), None);
        assert_eq!(finds(app("Win", "")), None);
    }

    #[test]
    fn splits_the_command() {
        let s = |c| {
            let (a, b) = separate(c);
            format!("{a}|{b}")
        };
        assert_eq!(s(r#""C:\A b\un.exe" /allusers"#), r"C:\A b\un.exe|/allusers");
        assert_eq!(s(r"C:\Program Files\WinRAR\uninstall.exe"), r"C:\Program Files\WinRAR\uninstall.exe|");
        assert_eq!(s(r"C:\A b\un.exe -u x.exe"), r"C:\A b\un.exe|-u x.exe");
        assert_eq!(s("MsiExec.exe /I{AB}"), "MsiExec.exe|/X{AB}");
        assert_eq!(s("winget uninstall --product-code x"), "winget|uninstall --product-code x");
    }

    #[test]
    fn a_store_app_goes_to_its_page() {
        let a = App { id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(), name: "Calculadora".into(), exe: None };
        assert_eq!(uninstaller(&a), Uninstaller::Page("ms-settings:appsfeatures-app?Microsoft.WindowsCalculator_8wekyb3d8bbwe".into()));
    }
}
