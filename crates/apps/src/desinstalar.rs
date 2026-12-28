//! Qual desinstalador é o de um app, segundo a lista de programas do Windows.
use crate::Com;
use doca_tipos::App;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};
use windows_core::{w, HSTRING, PCWSTR, PWSTR};

#[derive(Debug, PartialEq)]
pub enum Desinstalador {
    /// O nome é o da lista do Windows, para a pessoa conferir.
    Programa { nome: String, comando: String },
    /// Um endereço `ms-settings:`.
    Pagina(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Registro {
    nome: String,
    comando: String,
    icone: String,
    pasta: String,
}

pub fn desinstalador(app: &App) -> Desinstalador {
    // Os da loja têm uma página só deles, com o botão de desinstalar.
    if let Some((familia, _)) = app.id.split_once('!') {
        return Desinstalador::Pagina(format!("ms-settings:appsfeatures-app?{familia}"));
    }
    match escolher(app, &registros()) {
        Some(r) => Desinstalador::Programa { nome: r.nome.trim().into(), comando: r.comando.clone() },
        None => Desinstalador::Pagina("ms-settings:appsfeatures".into()),
    }
}

/// Da pista mais certa para a menos; em cada uma, dois candidatos diferentes é o mesmo que nenhum.
fn escolher<'a>(app: &App, todos: &'a [Registro]) -> Option<&'a Registro> {
    let exe = app.exe.as_ref().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let nome = app.nome.trim().to_lowercase();
    let icone = |r: &Registro| {
        let i = r.icone.to_lowercase();
        let i = i.rsplit_once(',').filter(|(_, n)| n.trim().parse::<i32>().is_ok()).map_or(i.as_str(), |x| x.0);
        !exe.is_empty() && i.trim().trim_matches('"') == exe
    };
    let pasta = |r: &Registro| {
        let p = r.pasta.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
        // `C:\Arquivos de Programas` não é a pasta de ninguém.
        p.matches('\\').count() >= 2 && exe.strip_prefix(&p).is_some_and(|resto| resto.starts_with('\\'))
    };
    let chamado = |r: &Registro| {
        let r = r.nome.trim().to_lowercase();
        // "Cursor (User)", "WinRAR 7.23" e "Doca versão 0.1.0".
        r.strip_prefix(&nome).is_some_and(|resto| {
            let resto = resto.trim_start_matches(" versão").trim_start_matches(" version");
            resto.is_empty() || resto.strip_prefix(' ').is_some_and(|t| t.starts_with(|c: char| c == '(' || c.is_ascii_digit()))
        })
    };
    let pistas: [&dyn Fn(&Registro) -> bool; 3] = [&icone, &pasta, &chamado];
    let achado = pistas.iter().map(|p| todos.iter().filter(|r| p(r)).collect::<Vec<_>>()).find(|v| !v.is_empty())?;
    achado.iter().all(|r| r.comando == achado[0].comando).then_some(achado[0])
}

fn registros() -> Vec<Registro> {
    let lista = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
    let mut v = vec![];
    for (raiz, visao) in [(HKEY_CURRENT_USER, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        unsafe {
            let mut chave = HKEY::default();
            if RegOpenKeyExW(raiz, lista, None, KEY_READ | visao, &mut chave) != ERROR_SUCCESS {
                continue;
            }
            for i in 0.. {
                let (mut nome, mut n) = ([0u16; 256], 256);
                if RegEnumKeyExW(chave, i, Some(PWSTR(nome.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                let sub = PCWSTR(nome.as_ptr());
                let r = Registro {
                    nome: ler(chave, sub, w!("DisplayName")),
                    comando: ler(chave, sub, w!("UninstallString")),
                    icone: ler(chave, sub, w!("DisplayIcon")),
                    pasta: ler(chave, sub, w!("InstallLocation")),
                };
                let (mut oculto, mut t) = (0u32, 4u32);
                let _ = RegGetValueW(chave, sub, w!("SystemComponent"), RRF_RT_REG_DWORD, None, Some(&mut oculto as *mut u32 as _), Some(&mut t));
                if oculto != 1 && !r.nome.trim().is_empty() && !r.comando.trim().is_empty() {
                    v.push(r);
                }
            }
            let _ = RegCloseKey(chave);
        }
    }
    v
}

pub(crate) unsafe fn ler(chave: HKEY, sub: PCWSTR, valor: PCWSTR) -> String {
    let mut b = [0u16; 2048];
    let mut n = size_of_val(&b) as u32;
    if RegGetValueW(chave, sub, valor, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) != ERROR_SUCCESS {
        return String::new();
    }
    // Há quem grave um zero a mais no fim.
    String::from_utf16_lossy(&b[..n as usize / 2]).split('\0').next().unwrap_or_default().into()
}

/// O programa e os argumentos. Há quem escreva o caminho com espaços e sem aspas.
fn separar(comando: &str) -> (String, String) {
    let c = comando.trim();
    let (exe, resto) = if let Some((exe, resto)) = c.strip_prefix('"').and_then(|r| r.split_once('"')) {
        (exe, resto)
    } else {
        let minusculo = c.to_ascii_lowercase();
        let fim = minusculo.match_indices(".exe").map(|(i, _)| i + 4).find(|&i| i == c.len() || c.as_bytes()[i] == b' ');
        c.split_at(fim.or_else(|| c.find(' ')).unwrap_or(c.len()))
    };
    let mut resto = resto.trim().to_string();
    // Com /I o instalador abriria a tela de modificar.
    if exe.to_ascii_lowercase().ends_with("msiexec.exe") && resto.get(..2).is_some_and(|r| r.eq_ignore_ascii_case("/i")) {
        resto.replace_range(..2, "/X");
    }
    (exe.into(), resto)
}

/// O Windows pede a permissão de administrador se o desinstalador precisar.
pub fn executar_desinstalador(comando: &str) -> Result<(), String> {
    let (exe, resto) = separar(comando);
    let _com = Com::novo();
    let codigo = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(&exe), &HSTRING::from(resto), PCWSTR::null(), SW_SHOWNORMAL).0 as isize
    };
    // 5 também é a pessoa recusando a permissão.
    (codigo > 32 || codigo == 5).then_some(()).ok_or_else(|| doca_idioma::tf("não abriu {}: código {}", &[&exe, &codigo]))
}

#[cfg(test)]
mod testes {
    use super::*;
    fn app(nome: &str, exe: &str) -> App {
        App { id: "x".into(), nome: nome.into(), exe: (!exe.is_empty()).then(|| exe.into()) }
    }
    fn reg(nome: &str, icone: &str, pasta: &str) -> Registro {
        Registro { nome: nome.into(), comando: format!("tira {nome}"), icone: icone.into(), pasta: pasta.into() }
    }

    #[test]
    fn escolhe_pela_melhor_pista() {
        let todos = [
            reg("Cursor (User)", r"C:\P\cursor\Cursor.exe", r"C:\P\cursor\"),
            reg("Unity 6000.4", r"C:\P\Unity\A\Unity.exe", ""),
            reg("Unity 6000.6", r"C:\P\Unity\B\Unity.exe", ""),
            reg("Unity Hub 3.22", r#""C:\P\Unity Hub\Unity Hub.exe",0"#, ""),
            reg("WinRAR 7.23 (64-bit)", "", r"C:\Program Files\WinRAR"),
            reg("Tudo", "", r"C:\Program Files"),
        ];
        let acha = |a: App| escolher(&a, &todos).map(|r| r.nome.as_str());
        assert_eq!(acha(app("Grok", r"c:\p\cursor\cursor.exe")), Some("Cursor (User)"));
        assert_eq!(acha(app("Unity", r"C:\P\Unity\B\Unity.exe")), Some("Unity 6000.6"));
        assert_eq!(acha(app("Hub", r"C:\P\Unity Hub\Unity Hub.exe")), Some("Unity Hub 3.22"));
        assert_eq!(acha(app("Ajuda", r"C:\Program Files\WinRAR\ajuda.exe")), Some("WinRAR 7.23 (64-bit)"));
        assert_eq!(acha(app("WinRAR", "")), Some("WinRAR 7.23 (64-bit)"));
        // Dois possíveis, ou nenhum: quem decide é a pessoa, na lista do Windows.
        assert_eq!(acha(app("Unity", "")), None);
        assert_eq!(acha(app("Outro", r"C:\Program Files\Outro\outro.exe")), None);
        assert_eq!(acha(app("Win", "")), None);
    }

    #[test]
    fn separa_o_comando() {
        let s = |c| {
            let (a, b) = separar(c);
            format!("{a}|{b}")
        };
        assert_eq!(s(r#""C:\A b\un.exe" /allusers"#), r"C:\A b\un.exe|/allusers");
        assert_eq!(s(r"C:\Program Files\WinRAR\uninstall.exe"), r"C:\Program Files\WinRAR\uninstall.exe|");
        assert_eq!(s(r"C:\A b\un.exe -u x.exe"), r"C:\A b\un.exe|-u x.exe");
        assert_eq!(s("MsiExec.exe /I{AB}"), "MsiExec.exe|/X{AB}");
        assert_eq!(s("winget uninstall --product-code x"), "winget|uninstall --product-code x");
    }

    #[test]
    fn da_loja_vai_para_a_pagina_dele() {
        let a = App { id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(), nome: "Calculadora".into(), exe: None };
        assert_eq!(desinstalador(&a), Desinstalador::Pagina("ms-settings:appsfeatures-app?Microsoft.WindowsCalculator_8wekyb3d8bbwe".into()));
    }
}
