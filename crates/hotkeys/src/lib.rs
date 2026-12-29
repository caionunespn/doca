//! A tecla Windows sozinha vira Win+`KEY`, que a Doca registra como atalho, e Win+1 a Win+9 (fileira de cima, sem
//! Ctrl, Alt ou Shift) são engolidos e viram um aviso. O gancho vê todas as teclas passarem, mas só compara: na
//! memória ficam se a tecla Windows desceu sozinha, quais desses números engolidos ainda não subiram e a hora do
//! último. Alt+Tab também é engolido e vira aviso, e até o Alt subir todas as teclas vão para a troca de janelas, que
//! as usa para andar e filtrar. Fora disso, das demais teclas nada é guardado, enviado, registrado ou mudado.
use std::cell::Cell;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Um código que nenhum teclado manda. As F mais altas não servem: o Windows já usa várias com a tecla dele.
pub const KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Entra no meio de Win+número. Não pode ser a `KEY`, que com a tecla Windows abre o launchpad. O 0xFF é o código
/// das teclas sem função: não escreve nada nem é atalho do Windows, e o PowerToys o usa para este mesmo fim.
const NEUTRAL: VIRTUAL_KEY = VIRTUAL_KEY(0xFF);

/// O número engolido, na fila da thread do gancho.
const NUMBER: u32 = WM_APP;
/// Uma tecla da troca de janelas, com o Shift no bit 16, ou zero quando o Alt subiu.
const SWAPS: u32 = WM_APP + 1;

/// O que vem de nós, para o gancho não tratar de novo.
const OURS: usize = 0x0D0C_A001;

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { alone: false, held_ones: 0, hour: 0 }) };
    /// Se cuida da tecla Windows e do Alt+Tab.
    static WHICH_ONES: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    static SWITCHING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrokeKey {
    /// Win+1 a Win+9.
    Number(u8),
    /// Uma tecla com o Alt+Tab em curso, o próprio Tab inclusive, e se o Shift estava embaixo.
    Swaps(u16, bool),
    /// O Alt subiu: fica a janela escolhida.
    Released,
}

/// Enquanto existir, um toque na tecla Windows vira Win+`KEY` no lugar do menu Iniciar, e Win+número vira aviso.
pub struct Watcher {
    thread: u32,
    end: Option<JoinHandle<()>>,
}

/// `notice` é chamado na thread do gancho: tem de ser breve, porque o teclado inteiro espera por ela, e não
/// pode soltar o `Watcher` nem esperar por quem o solta.
pub fn watch(windows: bool, alt_tab: bool, notice: impl Fn(StrokeKey) + Send + 'static) -> Result<Watcher, String> {
    let (says, listens) = channel();
    let end = std::thread::spawn(move || unsafe {
        WHICH_ONES.set((windows, alt_tab));
        let hook = GetModuleHandleW(None).and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(m.into()), 0));
        let hook = match hook {
            Ok(g) => g,
            Err(e) => {
                _ = says.send(Err(format!("não deu para ver a tecla Windows: {e}")));
                return;
            }
        };
        let mut m = MSG::default();
        // Cria a fila desta thread antes de alguém poder mandar o WM_QUIT.
        _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        _ = says.send(Ok(GetCurrentThreadId()));
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            // Outro programa também pode pôr mensagens nesta fila.
            match (m.message, m.wParam.0) {
                (NUMBER, n @ 1..=9) => notice(StrokeKey::Number(n as u8)),
                (SWAPS, 0) => notice(StrokeKey::Released),
                (SWAPS, n) => notice(StrokeKey::Swaps(n as u16, n >> 16 & 1 == 1)),
                _ => {}
            }
        }
        _ = UnhookWindowsHookEx(hook);
    });
    let thread = listens.recv().map_err(|e| e.to_string())??;
    Ok(Watcher { thread, end: Some(end) })
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
        _ = self.end.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn hook(code_text: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code_text == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != OURS {
            let key = VIRTUAL_KEY(k.vkCode as u16);
            let went_down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let (windows, alt_tab) = WHICH_ONES.get();
            if alt_tab {
                let (switching, action) = swaps(SWITCHING.get(), key, went_down, holds_on);
                let began = !SWITCHING.replace(switching) && switching;
                match action {
                    // Sem outra tecla no meio, o Alt solto abriria o menu do programa que estava na frente.
                    Swaps::Key if (!began || make_dirty()) && post(SWAPS, key.0 as usize | usize::from(holds_on(VK_SHIFT)) << 16) => return LRESULT(1),
                    Swaps::Key => SWITCHING.set(false),
                    Swaps::Released => _ = post(SWAPS, 0),
                    Swaps::PassOver => {}
                }
            }
            if !windows {
                return unsafe { CallNextHookEx(None, code_text, w, l) };
            }
            let (mut e, action) = step(STATE.get(), key, went_down, k.time, holds_on);
            let swallow = match action {
                Action::PassOver => false,
                Action::Swallow => true,
                Action::StrokeKey => switch(key),
                Action::Number(n) => make_dirty() && post(NUMBER, n.into()),
            };
            // O número que não deu para tratar segue para o Windows, e o soltar dele também.
            if let (Action::Number(n), false) = (action, swallow) {
                e.held_ones &= !(1 << n);
            }
            STATE.set(e);
            if swallow {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code_text, w, l) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    PassOver,
    Swallow,
    /// O fim de um toque na tecla Windows sozinha.
    StrokeKey,
    Number(u8),
}

#[derive(Clone, Copy)]
struct State {
    /// A tecla Windows desceu e nada mais veio depois.
    alone: bool,
    /// Um bit por número engolido que ainda não subiu.
    held_ones: u16,
    /// Quando um número engolido desceu pela última vez, em milissegundos.
    hour: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Swaps {
    PassOver,
    /// Engolida, e quem troca as janelas a recebe.
    Key,
    Released,
}

/// Se a troca segue em curso, e o que fazer com a tecla. `holds_on` é como em `step`.
fn swaps(switching: bool, key: VIRTUAL_KEY, went_down: bool, holds_on: impl Fn(VIRTUAL_KEY) -> bool) -> (bool, Swaps) {
    let alt = [VK_MENU, VK_LMENU, VK_RMENU].contains(&key);
    // Também se o soltar passou sem ser visto, com uma janela de administrador na frente.
    if switching && (if alt { !went_down } else { !holds_on(VK_MENU) }) {
        return (false, Swaps::Released);
    }
    let modifier_key = alt || [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_LWIN, VK_RWIN].contains(&key);
    let starts = key == VK_TAB && holds_on(VK_MENU) && ![VK_CONTROL, VK_LWIN, VK_RWIN].into_iter().any(&holds_on);
    if went_down && !modifier_key && (switching || starts) {
        (true, Swaps::Key)
    } else {
        (switching, Swaps::PassOver)
    }
}

/// Maior que a maior espera do teclado até repetir (1 s).
const REPETITION: u32 = 1500;

/// `holds_on` diz se uma tecla já estava embaixo antes desta, como o Windows a vê: as engolidas não aparecem.
fn step(e: State, key: VIRTUAL_KEY, went_down: bool, hour: u32, holds_on: impl Fn(VIRTUAL_KEY) -> bool) -> (State, Action) {
    let windows = || holds_on(VK_LWIN) || holds_on(VK_RWIN);
    let another = || [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(&holds_on);
    if key == VK_LWIN || key == VK_RWIN {
        return if went_down {
            // Com a própria tecla já no estado, esta descida é repetição: não recomeça um toque que outra estragou.
            (State { alone: e.alone || !(another() || windows()), ..e }, Action::PassOver)
        } else {
            (State { alone: false, ..e }, if e.alone { Action::StrokeKey } else { Action::PassOver })
        };
    }
    let e = State { alone: e.alone && !went_down, ..e };
    // Só a fileira de cima: o teclado numérico tem outros códigos.
    let Some(n) = key.0.checked_sub(VK_0.0).filter(|n| (1..=9).contains(n)) else { return (e, Action::PassOver) };
    let (bit, held) = (1 << n, e.held_ones & 1 << n != 0);
    let loose = State { held_ones: e.held_ones & !bit, ..e };
    match went_down {
        false => (loose, if held { Action::Swallow } else { Action::PassOver }),
        // Sem o prazo, um soltar que não vimos (janela de administrador na frente) comeria o próximo número digitado.
        true if held && hour.wrapping_sub(e.hour) < REPETITION => (State { hour, ..e }, Action::Swallow),
        // Já embaixo para o Windows, é repetição de um que passou, como em Win+Shift+1 depois de soltar o Shift.
        true if windows() && !another() && !holds_on(key) => (State { held_ones: e.held_ones | bit, hour, ..e }, Action::Number(n as u8)),
        true => (loose, Action::PassOver),
    }
}

fn holds_on(t: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(t.0 as i32) < 0 }
}

/// Engole o soltar da tecla e o repõe depois da nossa: com outra tecla no meio, o Iniciar não abre.
fn switch(windows: VIRTUAL_KEY) -> bool {
    send_to(&[(KEY, KEYBD_EVENT_FLAGS(0)), (KEY, KEYEVENTF_KEYUP), (windows, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)])
}

/// O Windows não vê o número engolido: sem outra tecla no meio, soltar a tecla Windows abriria o Iniciar.
fn make_dirty() -> bool {
    send_to(&[(NEUTRAL, KEYBD_EVENT_FLAGS(0)), (NEUTRAL, KEYEVENTF_KEYUP)])
}

fn send_to(hotkeys: &[(VIRTUAL_KEY, KEYBD_EVENT_FLAGS)]) -> bool {
    let input_window = |&(vk, flags)| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } };
    let all_of: Vec<INPUT> = hotkeys.iter().map(input_window).collect();
    unsafe { SendInput(&all_of, size_of::<INPUT>() as i32) == all_of.len() as u32 }
}

/// Deixa o recado na fila desta thread: o gancho tem de voltar logo.
fn post(which: u32, n: usize) -> bool {
    unsafe { PostThreadMessageW(GetCurrentThreadId(), which, WPARAM(n), LPARAM(0)).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    const WIN: VIRTUAL_KEY = VK_LWIN;

    /// Passa cada (tecla, desceu, hora), com o Windows vendo só o que não foi engolido.
    fn run_along(hotkeys: &[(VIRTUAL_KEY, bool, u32)]) -> Vec<Action> {
        let (mut e, mut bottom_side) = (State { alone: false, held_ones: 0, hour: 0 }, Vec::new());
        let one = |&(key, went_down, hour): &(VIRTUAL_KEY, bool, u32)| {
            let (after, action) = step(e, key, went_down, hour, |t| bottom_side.contains(&t));
            e = after;
            if matches!(action, PassOver | StrokeKey) {
                bottom_side.retain(|t| *t != key);
                bottom_side.extend(went_down.then_some(key));
            }
            action
        };
        hotkeys.iter().map(one).collect()
    }

    #[test]
    fn only_a_lone_press_counts() {
        assert_eq!(run_along(&[(WIN, true, 0), (WIN, false, 0)]), [PassOver, StrokeKey]);
        assert_eq!(run_along(&[(WIN, true, 0), (WIN, true, 0), (WIN, false, 0)]), [PassOver, PassOver, StrokeKey]);
        assert_eq!(run_along(&[(WIN, true, 0), (VK_D, true, 0), (WIN, true, 0), (VK_D, false, 0), (WIN, false, 0)]), [PassOver; 5]);
        assert_eq!(run_along(&[(WIN, false, 0)]), [PassOver]);
        assert_eq!(run_along(&[(VK_CONTROL, true, 0), (WIN, true, 0), (WIN, false, 0)]), [PassOver; 3]);
    }

    #[test]
    fn a_number_with_the_windows_key_is_swallowed_once() {
        for (i, key) in [VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9].into_iter().enumerate() {
            let view = run_along(&[(VK_RWIN, true, 0), (key, true, 10), (key, true, 1010), (key, true, 1040), (key, false, 1050), (key, true, 1100), (key, false, 1110), (VK_RWIN, false, 1200)]);
            let n = Number(i as u8 + 1);
            assert_eq!(view, [PassOver, n, Swallow, Swallow, Swallow, n, Swallow, PassOver]);
        }
        // Soltar a tecla Windows antes não deixa o número escapar para o programa da frente.
        assert_eq!(
            run_along(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 500), (VK_1, false, 510), (VK_1, true, 600)]),
            [PassOver, Number(1), PassOver, Swallow, Swallow, PassOver]
        );
        assert_eq!(run_along(&[(WIN, true, 0), (VK_1, true, 10), (VK_2, true, 20), (VK_1, false, 30), (VK_2, false, 40)]), [PassOver, Number(1), Number(2), Swallow, Swallow]);
    }

    #[test]
    fn the_rest_passes_untouched() {
        for key in [VK_0, VK_NUMPAD1, VK_NUMPAD9, VK_A, VK_D, VK_E, VK_F1, VK_END, KEY] {
            assert_eq!(run_along(&[(WIN, true, 0), (key, true, 0), (key, false, 0), (WIN, false, 0)]), [PassOver; 4]);
        }
        for another in [VK_CONTROL, VK_MENU, VK_SHIFT] {
            // Soltar a outra com o número ainda embaixo não o transforma em Win+número.
            assert_eq!(run_along(&[(WIN, true, 0), (another, true, 0), (VK_1, true, 0), (another, false, 0), (VK_1, true, 0), (VK_1, false, 0)]), [PassOver; 6]);
        }
        assert_eq!(run_along(&[(VK_1, true, 0), (VK_1, true, 0), (VK_1, false, 0)]), [PassOver; 3]);
    }

    #[test]
    fn alt_tab_from_start_to_end() {
        let com = |v: &'static [VIRTUAL_KEY]| move |t: VIRTUAL_KEY| v.contains(&t);
        assert_eq!(swaps(false, VK_TAB, true, com(&[])), (false, Swaps::PassOver));
        assert_eq!(swaps(false, VK_TAB, true, com(&[VK_MENU, VK_CONTROL])), (false, Swaps::PassOver), "Ctrl+Alt+Tab é do Windows");
        assert_eq!(swaps(false, VK_A, true, com(&[VK_MENU])), (false, Swaps::PassOver));
        assert_eq!(swaps(false, VK_TAB, true, com(&[VK_MENU])), (true, Swaps::Key));
        assert_eq!(swaps(true, VK_TAB, false, com(&[VK_MENU])), (true, Swaps::PassOver));
        assert_eq!(swaps(true, VK_LSHIFT, true, com(&[VK_MENU])), (true, Swaps::PassOver));
        assert_eq!(swaps(true, VK_A, true, com(&[VK_MENU])), (true, Swaps::Key));
        assert_eq!(swaps(true, VK_LMENU, false, com(&[VK_MENU])), (false, Swaps::Released));
        assert_eq!(swaps(true, VK_A, true, com(&[])), (false, Swaps::Released), "o soltar do Alt não foi visto");
    }

    #[test]
    fn an_unseen_release_does_not_eat_the_next_number() {
        assert_eq!(run_along(&[(WIN, true, 0), (VK_1, true, 10), (WIN, false, 20), (VK_1, true, 5000), (VK_1, false, 5010)]), [PassOver, Number(1), PassOver, PassOver, PassOver]);
    }
}
