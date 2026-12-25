//! A tecla Windows sozinha vira Win+`TECLA`, que a Doca registra como atalho, e Win+1 a Win+9 (fileira de cima, sem
//! Ctrl, Alt ou Shift) são engolidos e viram um aviso. O gancho vê todas as teclas passarem, mas só compara: na
//! memória ficam se a tecla Windows desceu sozinha, quais desses números engolidos ainda não subiram e a hora do
//! último. Das demais teclas nada é guardado, enviado, registrado ou mudado.
use std::cell::Cell;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Um código que nenhum teclado manda. As F mais altas não servem: o Windows já usa várias com a tecla dele.
pub const TECLA: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Entra no meio de Win+número. Não pode ser a `TECLA`, que com a tecla Windows abre o launchpad. O 0xFF é o código
/// das teclas sem função: não escreve nada nem é atalho do Windows, e o PowerToys o usa para este mesmo fim.
const NEUTRA: VIRTUAL_KEY = VIRTUAL_KEY(0xFF);

/// O número engolido, na fila da thread do gancho.
const NUMERO: u32 = WM_APP;

/// O que vem de nós, para o gancho não tratar de novo.
const NOSSO: usize = 0x0D0C_A001;

thread_local! {
    static ESTADO: Cell<Estado> = const { Cell::new(Estado { sozinha: false, presos: 0, hora: 0 }) };
}

/// Enquanto existir, um toque na tecla Windows vira Win+`TECLA` no lugar do menu Iniciar, e Win+número vira aviso.
pub struct Vigia {
    thread: u32,
    fim: Option<JoinHandle<()>>,
}

/// `numero` recebe de 1 a 9, na thread do gancho: tem de ser breve, porque o teclado inteiro espera por ela, e não
/// pode soltar o `Vigia` nem esperar por quem o solta.
pub fn vigiar(numero: impl Fn(u8) + Send + 'static) -> Result<Vigia, String> {
    let (diz, ouve) = channel();
    let fim = std::thread::spawn(move || unsafe {
        let gancho = GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), Some(m.into()), 0));
        let gancho = match gancho {
            Ok(g) => g,
            Err(e) => {
                _ = diz.send(Err(format!("não deu para ver a tecla Windows: {e}")));
                return;
            }
        };
        let mut m = MSG::default();
        // Cria a fila desta thread antes de alguém poder mandar o WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = diz.send(Ok(GetCurrentThreadId()));
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            // Outro programa também pode pôr mensagens nesta fila.
            if m.message == NUMERO && (1..=9).contains(&m.wParam.0) {
                numero(m.wParam.0 as u8);
            }
        }
        _ = UnhookWindowsHookEx(gancho);
    });
    let thread = ouve.recv().map_err(|e| e.to_string())??;
    Ok(Vigia { thread, fim: Some(fim) })
}

impl Drop for Vigia {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.fim.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn gancho(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != NOSSO {
            let tecla = VIRTUAL_KEY(k.vkCode as u16);
            let desceu = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let (mut e, acao) = passo(ESTADO.get(), tecla, desceu, k.time, segura);
            let engolir = match acao {
                Acao::Passar => false,
                Acao::Engolir => true,
                Acao::Toque => trocar(tecla),
                Acao::Numero(n) => sujar() && avisar(n),
            };
            // O número que não deu para tratar segue para o Windows, e o soltar dele também.
            if let (Acao::Numero(n), false) = (acao, engolir) {
                e.presos &= !(1 << n);
            }
            ESTADO.set(e);
            if engolir {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, codigo, w, l) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Acao {
    Passar,
    Engolir,
    /// O fim de um toque na tecla Windows sozinha.
    Toque,
    Numero(u8),
}

#[derive(Clone, Copy)]
struct Estado {
    /// A tecla Windows desceu e nada mais veio depois.
    sozinha: bool,
    /// Um bit por número engolido que ainda não subiu.
    presos: u16,
    /// Quando um número engolido desceu pela última vez, em milissegundos.
    hora: u32,
}

/// Maior que a maior espera do teclado até repetir (1 s).
const REPETICAO: u32 = 1500;

/// `segura` diz se uma tecla já estava embaixo antes desta, como o Windows a vê: as engolidas não aparecem.
fn passo(e: Estado, tecla: VIRTUAL_KEY, desceu: bool, hora: u32, segura: impl Fn(VIRTUAL_KEY) -> bool) -> (Estado, Acao) {
    let windows = || segura(VK_LWIN) || segura(VK_RWIN);
    let outra = || [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(&segura);
    if tecla == VK_LWIN || tecla == VK_RWIN {
        return if desceu {
            // Com a própria tecla já no estado, esta descida é repetição: não recomeça um toque que outra estragou.
            (Estado { sozinha: e.sozinha || !(outra() || windows()), ..e }, Acao::Passar)
        } else {
            (Estado { sozinha: false, ..e }, if e.sozinha { Acao::Toque } else { Acao::Passar })
        };
    }
    let e = Estado { sozinha: e.sozinha && !desceu, ..e };
    // Só a fileira de cima: o teclado numérico tem outros códigos.
    let Some(n) = tecla.0.checked_sub(VK_0.0).filter(|n| (1..=9).contains(n)) else { return (e, Acao::Passar) };
    let (bit, preso) = (1 << n, e.presos & 1 << n != 0);
    let solto = Estado { presos: e.presos & !bit, ..e };
    match desceu {
        false => (solto, if preso { Acao::Engolir } else { Acao::Passar }),
        // Sem o prazo, um soltar que não vimos (janela de administrador na frente) comeria o próximo número digitado.
        true if preso && hora.wrapping_sub(e.hora) < REPETICAO => (Estado { hora, ..e }, Acao::Engolir),
        // Já embaixo para o Windows, é repetição de um que passou, como em Win+Shift+1 depois de soltar o Shift.
        true if windows() && !outra() && !segura(tecla) => (Estado { presos: e.presos | bit, hora, ..e }, Acao::Numero(n as u8)),
        true => (solto, Acao::Passar),
    }
}

fn segura(t: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(t.0 as i32) < 0 }
}

/// Engole o soltar da tecla e o repõe depois da nossa: com outra tecla no meio, o Iniciar não abre.
fn trocar(windows: VIRTUAL_KEY) -> bool {
    mandar(&[(TECLA, KEYBD_EVENT_FLAGS(0)), (TECLA, KEYEVENTF_KEYUP), (windows, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)])
}

/// O Windows não vê o número engolido: sem outra tecla no meio, soltar a tecla Windows abriria o Iniciar.
fn sujar() -> bool {
    mandar(&[(NEUTRA, KEYBD_EVENT_FLAGS(0)), (NEUTRA, KEYEVENTF_KEYUP)])
}

fn mandar(teclas: &[(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)]) -> bool {
    let entrada = |&(vk, flags)| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: NOSSO, ..Default::default() } } };
    let todas: Vec<INPUT> = teclas.iter().map(entrada).collect();
    unsafe { SendInput(&todas, size_of::<INPUT>() as i32) == todas.len() as u32 }
}

/// Deixa o número na fila desta thread: o gancho tem de voltar logo.
fn avisar(n: u8) -> bool {
    unsafe { PostThreadMessageW(GetCurrentThreadId(), NUMERO, WPARAM(n.into()), LPARAM(0)).is_ok() }
}

#[cfg(test)]
mod testes {
    use super::*;
    use Acao::*;

    const WIN: VIRTUAL_KEY = VK_LWIN;

    /// Passa cada (tecla, desceu, hora), com o Windows vendo só o que não foi engolido.
    fn correr(teclas: &[(VIRTUAL_KEY, bool, u32)]) -> Vec<Acao> {
        let (mut e, mut embaixo) = (Estado { sozinha: false, presos: 0, hora: 0 }, Vec::new());
        let um = |&(tecla, desceu, hora): &(VIRTUAL_KEY, bool, u32)| {
            let (depois, acao) = passo(e, tecla, desceu, hora, |t| embaixo.contains(&t));
            e = depois;
            if matches!(acao, Passar | Toque) {
                embaixo.retain(|t| *t != tecla);
                embaixo.extend(desceu.then_some(tecla));
            }
            acao
        };
        teclas.iter().map(um).collect()
    }

    #[test]
    fn so_o_toque_sozinho_conta() {
        assert_eq!(correr(&[(WIN, true, 0), (WIN, false, 0)]), [Passar, Toque]);
        assert_eq!(correr(&[(WIN, true, 0), (WIN, true, 0), (WIN, false, 0)]), [Passar, Passar, Toque]);
        assert_eq!(correr(&[(WIN, true, 0), (VK_D, true, 0), (WIN, true, 0), (VK_D, false, 0), (WIN, false, 0)]), [Passar; 5]);
        assert_eq!(correr(&[(WIN, false, 0)]), [Passar]);
        assert_eq!(correr(&[(VK_CONTROL, true, 0), (WIN, true, 0), (WIN, false, 0)]), [Passar; 3]);
    }

    #[test]
    fn numero_com_a_tecla_windows_e_engolido_uma_vez() {
        for (i, tecla) in [VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9].into_iter().enumerate() {
            let vista = correr(&[(VK_RWIN, true, 0), (tecla, true, 10), (tecla, true, 1010), (tecla, true, 1040), (tecla, false, 1050), (tecla, true, 1100), (tecla, false, 1110), (VK_RWIN, false, 1200)]);
            let n = Numero(i as u8 + 1);
            assert_eq!(vista, [Passar, n, Engolir, Engolir, Engolir, n, Engolir, Passar]);
        }
        // Soltar a tecla Windows antes não deixa o número escapar para o programa da frente.
        assert_eq!(correr(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 500), (VK_1, false, 510), (VK_1, true, 600)]), [Passar, Numero(1), Passar, Engolir, Engolir, Passar]);
        assert_eq!(correr(&[(WIN, true, 0), (VK_1, true, 10), (VK_2, true, 20), (VK_1, false, 30), (VK_2, false, 40)]), [Passar, Numero(1), Numero(2), Engolir, Engolir]);
    }

    #[test]
    fn o_resto_passa_intacto() {
        for tecla in [VK_0, VK_NUMPAD1, VK_NUMPAD9, VK_A, VK_D, VK_E, VK_F1, VK_END, TECLA] {
            assert_eq!(correr(&[(WIN, true, 0), (tecla, true, 0), (tecla, false, 0), (WIN, false, 0)]), [Passar; 4]);
        }
        for outra in [VK_CONTROL, VK_MENU, VK_SHIFT] {
            // Soltar a outra com o número ainda embaixo não o transforma em Win+número.
            assert_eq!(correr(&[(WIN, true, 0), (outra, true, 0), (VK_1, true, 0), (outra, false, 0), (VK_1, true, 0), (VK_1, false, 0)]), [Passar; 6]);
        }
        assert_eq!(correr(&[(VK_1, true, 0), (VK_1, true, 0), (VK_1, false, 0)]), [Passar; 3]);
    }

    #[test]
    fn soltar_que_nao_vimos_nao_come_o_proximo_numero() {
        assert_eq!(correr(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 5000), (VK_1, false, 5010)]), [Passar, Numero(1), Passar, Passar, Passar]);
    }
}
