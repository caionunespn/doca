//! O menu nativo dos ícones.
use doca_tipos::Lado;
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
    Sub(String, Vec<Linha<T>>),
    Traco,
}

impl<T> Linha<T> {
    pub fn map<U>(self, f: &impl Fn(T) -> U) -> Linha<U> {
        match self {
            Linha::Opcao(s, v) => Linha::Opcao(s, f(v)),
            Linha::Marca(s, m, v) => Linha::Marca(s, m, f(v)),
            Linha::Titulo(s) => Linha::Titulo(s),
            Linha::Sub(s, v) => Linha::Sub(s, v.into_iter().map(|l| l.map(f)).collect()),
            Linha::Traco => Linha::Traco,
        }
    }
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

/// O número de cada opção é a posição dela em `valores`, contando de 1; os submenus entram na mesma conta.
unsafe fn monta<T>(linhas: Vec<Linha<T>>, valores: &mut Vec<T>) -> Result<HMENU> {
    let m = CreatePopupMenu()?;
    for l in linhas {
        let mut poe = |estilo, nome: &str, v| {
            valores.push(v);
            AppendMenuW(m, MF_STRING | estilo, valores.len(), &rotulo(nome))
        };
        let _ = match l {
            Linha::Opcao(s, v) => poe(MENU_ITEM_FLAGS(0), &s, v),
            Linha::Marca(s, sim, v) => poe(if sim { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, &s, v),
            Linha::Titulo(s) => AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &rotulo(&s)),
            Linha::Sub(s, dentro) => monta(dentro, valores).and_then(|sub| AppendMenuW(m, MF_POPUP, sub.0 as usize, &rotulo(&s))),
            Linha::Traco => AppendMenuW(m, MF_SEPARATOR, 0, None),
        };
    }
    Ok(m)
}

/// Bloqueia até a escolha, com o menu encostado em `x`, `y` da tela, do lado de dentro da dock em `lado`.
pub fn abrir<T>(dono: HWND, linhas: Vec<Linha<T>>, (x, y): (i32, i32), lado: Lado, escuro: bool) -> Option<T> {
    unsafe {
        let mut valores = vec![];
        let m = monta(linhas, &mut valores).ok()?;
        tema(escuro);
        // Um menu só fecha com clique fora se o dono estiver na frente; depois o foco volta a quem o tinha.
        let encosta = match lado {
            Lado::Embaixo => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
            Lado::Cima => TPM_CENTERALIGN | TPM_TOPALIGN,
            Lado::Esquerda => TPM_LEFTALIGN | TPM_VCENTERALIGN,
            Lado::Direita => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
        };
        let antes = GetForegroundWindow();
        let _ = SetForegroundWindow(dono);
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | encosta | TPM_RIGHTBUTTON, x, y, None, dono, None).0;
        if GetForegroundWindow() == dono && !antes.is_invalid() {
            let _ = SetForegroundWindow(antes);
        }
        let _ = DestroyMenu(m);
        valores.into_iter().nth((n as usize).checked_sub(1)?)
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
