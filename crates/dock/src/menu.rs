//! O menu nativo dos ícones.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Linha<T> {
    Opcao(String, T),
    /// Com ou sem o sinal de ligada.
    Marca(String, bool, T),
    /// Só para ler.
    Titulo(String),
    Traco,
}

/// Sem isto o menu sai branco ao lado de uma dock escura. Não documentado: se sumir, só volta a ser branco.
fn tema(escuro: bool) {
    unsafe {
        let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let (Some(modo), Some(limpa)) = (GetProcAddress(m, PCSTR(135 as _)), GetProcAddress(m, PCSTR(136 as _))) {
            let modo: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(modo);
            let limpa: unsafe extern "system" fn() = std::mem::transmute(limpa);
            modo(if escuro { 2 } else { 3 });
            limpa();
        }
    }
}

/// O `&` viraria sublinhado, e um título enorme, um menu enorme.
fn rotulo(s: &str) -> HSTRING {
    let mut t: String = s.chars().take(60).collect();
    if t.len() < s.len() {
        t.push('…');
    }
    t.replace('&', "&&").replace('\t', " ").into()
}

/// Bloqueia até a escolha, com o meio da base do menu em `x`, `y` da tela.
pub fn abrir<T>(dono: HWND, linhas: Vec<Linha<T>>, x: i32, y: i32, escuro: bool) -> Option<T> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, l) in linhas.iter().enumerate() {
            let _ = match l {
                Linha::Opcao(s, _) => AppendMenuW(m, MF_STRING, i + 1, &rotulo(s)),
                Linha::Marca(s, sim, _) => AppendMenuW(m, if *sim { MF_STRING | MF_CHECKED } else { MF_STRING }, i + 1, &rotulo(s)),
                Linha::Titulo(s) => AppendMenuW(m, MF_STRING | MF_GRAYED, i + 1, &rotulo(s)),
                Linha::Traco => AppendMenuW(m, MF_SEPARATOR, 0, None),
            };
        }
        tema(escuro);
        // Um menu só fecha com clique fora se o dono estiver na frente; depois o foco volta a quem o tinha.
        let antes = GetForegroundWindow();
        let _ = SetForegroundWindow(dono);
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_CENTERALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, x, y, None, dono, None).0;
        if GetForegroundWindow() == dono && !antes.is_invalid() {
            let _ = SetForegroundWindow(antes);
        }
        let _ = DestroyMenu(m);
        match linhas.into_iter().nth((n as usize).checked_sub(1)?)? {
            Linha::Opcao(_, v) | Linha::Marca(_, _, v) => Some(v),
            Linha::Titulo(_) | Linha::Traco => None,
        }
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn rotulos() {
        assert_eq!(super::rotulo("A & B").to_string(), "A && B");
        assert_eq!(super::rotulo(&"é".repeat(80)).to_string(), "é".repeat(60) + "…");
    }
}
