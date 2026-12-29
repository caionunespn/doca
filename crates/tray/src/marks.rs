//! O que os programas mandam por ITaskbarList3, guardado por janela. Sem chamadas ao Windows.
//! Os números das mensagens são os do ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell),
//! conferidos no explorerframe.dll do Windows 11 26300 e com `examples/progresso.rs`.
use doca_types::{Image, Mark, Progress, Window};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::UI::Shell::{TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NORMAL, TBPF_PAUSED};
use windows::Win32::UI::WindowsAndMessaging::WM_USER;

/// wParam é a janela; lParam, a fração.
pub const PROGRESS: u32 = WM_USER + 64;
/// lParam são os TBPF_*.
pub const STATE: u32 = WM_USER + 65;
/// lParam é um HICON que só vale enquanto quem mandou espera.
pub const BADGE: u32 = WM_USER + 79;
/// As que levam memória dividida em lParam: botões da miniatura (pôr, mudar, imagens), dica, recorte e
/// descrição do selo.
pub const WITH_MEMORY: [u32; 6] = [WM_USER + 76, WM_USER + 77, WM_USER + 78, WM_USER + 80, WM_USER + 81, WM_USER + 85];
/// O que o explorerframe manda quando terminou.
const FILLED: f32 = 0xfffe as f32;

#[derive(Default)]
pub struct Marks(HashMap<Window, State>);

#[derive(Default)]
struct State {
    /// TBPF_*; 0 é sem progresso.
    kind: i32,
    value: f32,
    badge: Option<Arc<Image>>,
}

impl Marks {
    fn change(&mut self, window: Window, f: impl FnOnce(&mut State)) {
        let e = self.0.entry(window).or_default();
        f(e);
        if e.kind == 0 && e.badge.is_none() {
            self.0.remove(&window);
        }
    }

    pub fn progress(&mut self, window: Window, value: isize) {
        self.change(window, |e| {
            e.value = (value as f32 / FILLED).clamp(0.0, 1.0);
            // Dar um valor mostra o progresso normal, menos se estiver parado ou com erro.
            if e.kind & (TBPF_ERROR.0 | TBPF_PAUSED.0) == 0 {
                e.kind = TBPF_NORMAL.0;
            }
        });
    }

    pub fn state(&mut self, window: Window, kind: isize) {
        self.change(window, |e| {
            e.kind = kind as i32 & (TBPF_INDETERMINATE.0 | TBPF_NORMAL.0 | TBPF_ERROR.0 | TBPF_PAUSED.0);
            if e.kind == 0 {
                e.value = 0.0;
            }
        });
    }

    pub fn badge(&mut self, window: Window, badge: Option<Arc<Image>>) {
        self.change(window, |e| e.badge = badge);
    }

    pub fn remove_dead(&mut self, is_alive: impl Fn(Window) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|j, _| is_alive(*j));
        self.0.len() != before
    }

    pub fn map(&self) -> HashMap<Window, Mark> {
        self.0
            .iter()
            .map(|(j, e)| {
                let progress = match e.kind {
                    0 => None,
                    t if t & TBPF_ERROR.0 != 0 => Some(Progress::Fault(e.value)),
                    t if t & TBPF_PAUSED.0 != 0 => Some(Progress::Paused(e.value)),
                    t if t & TBPF_NORMAL.0 != 0 => Some(Progress::Normal(e.value)),
                    _ => Some(Progress::Lacking),
                };
                (*j, Mark { countdown: None, badge: e.badge.clone(), progress })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_state_and_badge() {
        let mut m = Marks::default();
        let p = |m: &Marks| m.map().get(&1).and_then(|m| m.progress);
        m.progress(1, 0x7fff);
        assert_eq!(p(&m), Some(Progress::Normal(0.5)), "sem estado, vira normal");
        m.state(1, 8);
        assert_eq!(p(&m), Some(Progress::Paused(0.5)), "guarda o valor");
        m.progress(1, 0xfffe);
        assert_eq!(p(&m), Some(Progress::Paused(1.0)), "o valor não tira a pausa");
        m.state(1, 4);
        assert_eq!(p(&m), Some(Progress::Fault(1.0)));
        m.state(1, 1);
        assert_eq!(p(&m), Some(Progress::Lacking));
        m.progress(1, -5);
        assert_eq!(p(&m), Some(Progress::Normal(0.0)), "número estranho não passa da faixa");
        let badge = Some(Arc::new(Image { width: 1, height: 1, bgra: vec![1, 2, 3, 255] }));
        m.badge(1, badge.clone());
        m.state(1, 0);
        assert_eq!(m.map(), HashMap::from([(1, Mark { countdown: None, badge, progress: None })]));
        m.badge(1, None);
        assert!(m.0.is_empty(), "marca vazia sai");
        m.state(2, 2);
        assert!(!m.remove_dead(|_| true) && m.remove_dead(|_| false) && m.map().is_empty());
    }
}
