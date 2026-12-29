//! O menu nativo dos ícones.
use doca_types::Side;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Row<T> {
    MenuOption(String, T),
    /// Com ou sem o sinal de ligada.
    Mark(String, bool, T),
    /// Só para ler.
    Title(String),
    Sub(String, Vec<Row<T>>),
    Dash,
}

impl<T> Row<T> {
    pub fn map<U>(self, f: &impl Fn(T) -> U) -> Row<U> {
        match self {
            Row::MenuOption(s, v) => Row::MenuOption(s, f(v)),
            Row::Mark(s, m, v) => Row::Mark(s, m, f(v)),
            Row::Title(s) => Row::Title(s),
            Row::Sub(s, v) => Row::Sub(s, v.into_iter().map(|l| l.map(f)).collect()),
            Row::Dash => Row::Dash,
        }
    }
}

/// Sem isto o menu sai branco ao lado de uma dock escura. Não documentado: se sumir, só volta a ser branco.
fn theme(is_dark: bool) {
    unsafe {
        let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let (Some(mode), Some(cleaned_one)) = (GetProcAddress(m, PCSTR(135 as _)), GetProcAddress(m, PCSTR(136 as _))) {
            let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            let cleaned_one: unsafe extern "system" fn() = std::mem::transmute(cleaned_one);
            mode(if is_dark { 2 } else { 3 });
            cleaned_one();
        }
    }
}

/// O `&` viraria sublinhado, e um título enorme, um menu enorme.
fn caption(s: &str) -> HSTRING {
    let mut t: String = s.chars().take(60).collect();
    if t.len() < s.len() {
        t.push('…');
    }
    t.replace('&', "&&").replace('\t', " ").into()
}

/// O número de cada opção é a posição dela em `values_of`, contando de 1; os submenus entram na mesma conta.
unsafe fn assembles<T>(rows: Vec<Row<T>>, values_of: &mut Vec<T>) -> Result<HMENU> {
    let m = CreatePopupMenu()?;
    for l in rows {
        let mut puts = |style_of, name: &str, v| {
            values_of.push(v);
            AppendMenuW(m, MF_STRING | style_of, values_of.len(), &caption(name))
        };
        let _ = match l {
            Row::MenuOption(s, v) => puts(MENU_ITEM_FLAGS(0), &s, v),
            Row::Mark(s, sim, v) => puts(if sim { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, &s, v),
            Row::Title(s) => AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &caption(&s)),
            Row::Sub(s, inside) => assembles(inside, values_of).and_then(|sub| AppendMenuW(m, MF_POPUP, sub.0 as usize, &caption(&s))),
            Row::Dash => AppendMenuW(m, MF_SEPARATOR, 0, None),
        };
    }
    Ok(m)
}

/// Bloqueia até a escolha, com o menu encostado em `x`, `y` da tela, do lado de dentro da dock em `side`.
pub fn open<T>(owner: HWND, rows: Vec<Row<T>>, (x, y): (i32, i32), side: Side, is_dark: bool) -> Option<T> {
    unsafe {
        let mut values_of = vec![];
        let m = assembles(rows, &mut values_of).ok()?;
        theme(is_dark);
        // Um menu só fecha com clique fora se o dono estiver na frente; depois o foco volta a quem o tinha.
        let dock_edges = match side {
            Side::Bottom => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
            Side::Top => TPM_CENTERALIGN | TPM_TOPALIGN,
            Side::Left => TPM_LEFTALIGN | TPM_VCENTERALIGN,
            Side::Right => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
        };
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | dock_edges | TPM_RIGHTBUTTON, x, y, None, owner, None).0;
        if GetForegroundWindow() == owner && !before.is_invalid() {
            let _ = SetForegroundWindow(before);
        }
        let _ = DestroyMenu(m);
        values_of.into_iter().nth((n as usize).checked_sub(1)?)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn captions() {
        assert_eq!(super::caption("A & B").to_string(), "A && B");
        assert_eq!(super::caption(&"é".repeat(80)).to_string(), "é".repeat(60) + "…");
    }
}
