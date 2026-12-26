//! Devolver o foco a quem o tinha e só então apertar Ctrl+V.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Passou disto, fica só copiado.
const PACIENCIA: Duration = Duration::from_millis(1200);

/// Uma janela de outro programa, para reconhecer se o número dela foi reaproveitado.
#[derive(Clone, Copy, PartialEq)]
pub struct Alvo {
    janela: HWND,
    thread: u32,
}

impl Alvo {
    pub fn da_frente(menos: HWND) -> Option<Alvo> {
        let janela = unsafe { GetForegroundWindow() };
        (!janela.is_invalid() && janela != menos).then(|| Alvo { janela, thread: unsafe { GetWindowThreadProcessId(janela, None) } })
    }
    pub fn devolver(&self) {
        unsafe {
            if GetWindowThreadProcessId(self.janela, None) == self.thread {
                let _ = SetForegroundWindow(self.janela);
            }
        }
    }
    /// Na frente e com o teclado nela, não só a caminho.
    fn recebeu(&self) -> bool {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        unsafe { GetForegroundWindow() == self.janela && GetWindowThreadProcessId(self.janela, None) == self.thread && GetGUIThreadInfo(self.thread, &mut g).is_ok() && !g.hwndFocus.is_invalid() }
    }
}

pub struct Colagem {
    alvo: Alvo,
    desde: Instant,
    pub devolvido: bool,
}

#[derive(Debug, PartialEq)]
pub enum Passo {
    Esperar,
    Devolver,
    Colar,
    Desistir,
}

/// `soltas`: nem Enter, que iria repetir na outra janela, nem uma tecla que mudaria o Ctrl+V.
fn decidir(devolvido: bool, soltas: bool, somos_a_frente: bool, recebeu: bool, tarde: bool) -> Passo {
    match (devolvido, soltas) {
        _ if tarde => Passo::Desistir,
        // A pessoa já foi para outro lugar.
        (false, _) if !somos_a_frente && !recebeu => Passo::Desistir,
        (_, false) => Passo::Esperar,
        (_, true) if recebeu => Passo::Colar,
        (false, true) => Passo::Devolver,
        (true, true) => Passo::Esperar,
    }
}

impl Colagem {
    pub fn nova(alvo: Alvo) -> Colagem {
        Colagem { alvo, desde: Instant::now(), devolvido: false }
    }
    /// `false` quando acabou, tendo colado ou não.
    pub fn andar(&mut self, nossa: HWND) -> bool {
        let soltas = [VK_RETURN, VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0);
        let nos = unsafe { GetForegroundWindow() } == nossa;
        match decidir(self.devolvido, soltas, nos, self.alvo.recebeu(), self.desde.elapsed() > PACIENCIA) {
            Passo::Esperar => return true,
            Passo::Devolver => {
                self.devolvido = true;
                self.alvo.devolver();
                return true;
            }
            Passo::Colar => ctrl_v(),
            Passo::Desistir if nos => self.alvo.devolver(),
            Passo::Desistir => {}
        }
        false
    }
}

fn ctrl_v() {
    let tecla = |k: VIRTUAL_KEY, solta: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: k, wScan: unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_VSC) } as u16, dwFlags: if solta { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    };
    let v = [tecla(VK_CONTROL, false), tecla(VK_V, false), tecla(VK_V, true), tecla(VK_CONTROL, true)];
    unsafe {
        let n = SendInput(&v, size_of::<INPUT>() as i32) as usize;
        // Se só uma parte entrou, o Ctrl não pode ficar apertado.
        if (1..v.len()).contains(&n) {
            SendInput(&v[2..], size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::{decidir, Passo::*};
    #[test]
    fn so_cola_com_o_foco_la() {
        // devolvido, soltas, somos a frente, recebeu, tarde
        assert_eq!(decidir(false, false, true, false, false), Esperar);
        assert_eq!(decidir(false, true, true, false, false), Devolver);
        assert_eq!(decidir(true, true, false, false, false), Esperar);
        assert_eq!(decidir(true, false, false, true, false), Esperar);
        assert_eq!(decidir(true, true, false, true, false), Colar);
        assert_eq!(decidir(false, true, false, true, false), Colar);
        assert_eq!(decidir(false, true, false, false, false), Desistir);
        assert_eq!(decidir(true, true, false, true, true), Desistir);
    }
}
