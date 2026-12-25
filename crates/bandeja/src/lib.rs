//! Os ícones de programas em segundo plano.
//!
//! Uma janela `Shell_TrayWnd` nossa, invisível, fica à frente da do Explorer na busca do shell32, lê os
//! pedidos de Shell_NotifyIcon e repassa tudo à verdadeira. Quando ela morre, o Explorer volta a ser achado
//! sozinho. A técnica é a do ManagedShell (Apache-2.0, github.com/cairoshell/ManagedShell).
//!
//! O mesmo vale para ITaskbarList3: o explorerframe, dentro de cada programa, manda as mensagens à janela
//! guardada na propriedade `TaskbandHWND` da primeira `Shell_TrayWnd`. A nossa aponta para uma filha dela, que
//! lê e repassa à do Explorer. O programa guarda a janela que achou e só procura outra quando ela morre.
mod icone;
mod marcas;
mod modelo;

use doca_tipos::{Botao, IconeBandeja, Janela, Marca};
use marcas::Marcas;
use modelo::Modelo;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{GetHandleInformation, GetLastError, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::{SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;

const TITULO: PCWSTR = w!("DocaBandeja");
const CLASSE_TAREFAS: PCWSTR = w!("DocaTarefas");
const TASKBAND: PCWSTR = w!("TaskbandHWND");
/// Menos que os 4 s que Shell_NotifyIcon espera por nós.
const LIMITE_MS: u32 = 3500;
const VIGIA_MS: u32 = 200;
/// Quanto o Explorer fica em paz depois de voltar, em voltas do vigia.
const ESPERA: u32 = 15;
/// Mensagens de thread, que não passam pela janela e por isso não são repassadas.
const AVISAR: u32 = WM_APP;
const SAIR: u32 = WM_APP + 1;
/// Só acorda o laço, que depois de cada mensagem vê se há marcas a avisar.
const ACORDAR: u32 = WM_APP + 2;
const ENTRE_MARCAS: Duration = Duration::from_millis(100);
/// O ManagedShell só posta esta; mandada, ela prende quem espera.
const SO_POSTAR: u32 = WM_USER + 372;

thread_local! {
    static MODELO: OnceCell<Arc<Mutex<Modelo>>> = const { OnceCell::new() };
    /// A barra do Explorer.
    static VERDADEIRA: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static AVISO_PEDIDO: Cell<bool> = const { Cell::new(false) };
    static MARCAS: RefCell<Marcas> = RefCell::default();
    static MARCAS_MUDARAM: Cell<bool> = const { Cell::new(false) };
}

/// Enquanto existir, `aviso` é chamado (de outra thread) com a lista nova, só quando ela muda, e `marcas` com
/// o mapa inteiro das janelas que têm progresso ou selo, também só quando muda.
pub struct Bandeja {
    modelo: Arc<Mutex<Modelo>>,
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Bandeja {
    pub fn nova(aviso: impl Fn(Vec<IconeBandeja>) + Send + 'static, marcas: impl Fn(HashMap<Janela, Marca>) + Send + 'static) -> Result<Bandeja, String> {
        Self::na_classe(w!("Shell_TrayWnd"), true, aviso, marcas)
    }

    /// Os testes usam outra classe, para não tocar no Explorer nem nos programas abertos.
    fn na_classe(classe: PCWSTR, pedir: bool, aviso: impl Fn(Vec<IconeBandeja>) + Send + 'static, marcas: impl Fn(HashMap<Janela, Marca>) + Send + 'static) -> Result<Bandeja, String> {
        let modelo = Arc::new(Mutex::new(Modelo::default()));
        let (envia, recebe) = sync_channel(1);
        let (m, classe) = (modelo.clone(), classe.0 as usize);
        let thread = std::thread::Builder::new()
            .name("doca-bandeja".into())
            .spawn(move || rodar(PCWSTR(classe as _), pedir, m, aviso, marcas, |r| _ = envia.send(r)))
            .map_err(|e| format!("bandeja: {e}"))?;
        let id = recebe.recv().map_err(|_| "bandeja: a thread caiu".to_string())??;
        Ok(Bandeja { modelo, thread: Some(thread), id })
    }

    /// Repassa o clique ao programa; `x` e `y` em pixels físicos da tela.
    pub fn clicar(&self, id: &str, b: Botao, x: i32, y: i32) {
        let Some((janela, mensagens)) = trancar(&self.modelo).clique(id, b, x, y) else { return };
        let janela = HWND(janela as _);
        unsafe {
            // Sem isto o menu do programa abre atrás e não fecha com um clique fora.
            _ = AllowSetForegroundWindow(processo(janela));
            for (msg, w, l) in mensagens {
                _ = SendNotifyMessageW(janela, msg, WPARAM(w), LPARAM(l));
            }
        }
    }
}

impl Drop for Bandeja {
    fn drop(&mut self) {
        _ = unsafe { PostThreadMessageW(self.id, SAIR, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.thread.take() {
            // Solta de dentro do próprio `aviso`, esperar por si mesma travaria.
            if t.thread().id() != std::thread::current().id() {
                _ = t.join();
            }
        }
    }
}

fn trancar(m: &Mutex<Modelo>) -> MutexGuard<'_, Modelo> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn processo(janela: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(janela, Some(&mut pid)) };
    pid
}

fn viva(janela: Janela) -> bool {
    unsafe { IsWindow(Some(HWND(janela as _))).as_bool() }
}

fn rodar(classe: PCWSTR, pedir: bool, modelo: Arc<Mutex<Modelo>>, aviso: impl Fn(Vec<IconeBandeja>), marcas: impl Fn(HashMap<Janela, Marca>), pronto: impl FnOnce(Result<u32, String>)) {
    MODELO.with(|m| _ = m.set(modelo.clone()));
    let mut nossa = None;
    let mut espera = 0;
    let mut mensagem = MSG::default();
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        // Garante a fila antes de alguém mandar SAIR.
        _ = PeekMessageW(&mut mensagem, None, 0, 0, PM_NOREMOVE);
        let inicio = registrar(classe, tratar).and_then(|()| registrar(CLASSE_TAREFAS, tratar_tarefas)).and_then(|()| {
            if SetTimer(None, 0, VIGIA_MS, None) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            vigiar(classe, pedir, &mut nossa, &mut espera)
        });
        let deu = inicio.is_ok();
        pronto(inicio.map(|()| GetCurrentThreadId()).map_err(|e| format!("bandeja: {}", e.message())));
        if !deu {
            return;
        }
        let mut anterior = vec![];
        let (mut marcas_antes, mut marcas_quando) = (HashMap::new(), None::<Instant>);
        while GetMessageW(&mut mensagem, None, 0, 0).0 > 0 {
            match (mensagem.hwnd.is_invalid(), mensagem.message) {
                (true, SAIR) => break,
                (true, AVISAR) => {
                    AVISO_PEDIDO.set(false);
                    let lista = trancar(&modelo).lista();
                    if lista != anterior {
                        anterior = lista.clone();
                        aviso(lista);
                    }
                }
                (true, WM_TIMER) => {
                    // Falhou em criar: a volta seguinte tenta de novo.
                    _ = vigiar(classe, pedir, &mut nossa, &mut espera);
                    if trancar(&modelo).tirar_mortos(viva) {
                        pedir_aviso();
                    }
                    mudar_marcas(|m| m.tirar_mortas(viva));
                }
                _ => _ = DispatchMessageW(&mensagem),
            }
            // Cedo demais: fica para uma mensagem seguinte, no pior caso a do vigia.
            if MARCAS_MUDARAM.get() && marcas_quando.is_none_or(|q| q.elapsed() >= ENTRE_MARCAS) {
                MARCAS_MUDARAM.set(false);
                let mapa = MARCAS.with_borrow(Marcas::mapa);
                if mapa != marcas_antes {
                    marcas_antes = mapa.clone();
                    marcas_quando = Some(Instant::now());
                    marcas(mapa);
                }
            }
        }
        if let Some(j) = nossa {
            _ = DestroyWindow(j);
        }
    }
}

fn pedir_aviso() {
    if !AVISO_PEDIDO.replace(true) {
        _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), AVISAR, WPARAM(0), LPARAM(0)) };
    }
}

/// `f` diz se mudou algo.
fn mudar_marcas(f: impl FnOnce(&mut Marcas) -> bool) {
    if MARCAS.with_borrow_mut(f) && !MARCAS_MUDARAM.replace(true) {
        _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), ACORDAR, WPARAM(0), LPARAM(0)) };
    }
}

type Procedimento = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn registrar(classe: PCWSTR, proc: Procedimento) -> windows::core::Result<()> {
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: classe, ..Default::default() };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

/// Mantém a nossa janela à frente da verdadeira, e só enquanto a verdadeira existe: um Explorer que está
/// começando e acha uma `Shell_TrayWnd` pronta poderia concluir que já há outra barra.
fn vigiar(classe: PCWSTR, pedir: bool, nossa: &mut Option<HWND>, espera: &mut u32) -> windows::core::Result<()> {
    unsafe {
        let verdadeira = Some(VERDADEIRA.get()).filter(|v| IsWindow(Some(*v)).as_bool()).or_else(|| {
            // Trocou de janela, mesmo que tão depressa que não vimos a falta.
            if let Some(j) = nossa.take() {
                _ = DestroyWindow(j);
                *espera = ESPERA;
                // Até voltarmos, os programas falam direto com o Explorer: o que temos ficaria velho.
                mudar_marcas(|m| m.tirar_mortas(|_| false));
            }
            procurar(classe)
        });
        let Some(verdadeira) = verdadeira else {
            VERDADEIRA.set(HWND::default());
            *espera = ESPERA;
            return Ok(());
        };
        VERDADEIRA.set(verdadeira);
        if *espera > 0 {
            *espera -= 1;
            return Ok(());
        }
        let (janela, nova) = match *nossa {
            Some(j) => (j, false),
            None => {
                // Em camadas e sem atributos definidos, nunca aparece, nem se alguém mandar mostrar a barra.
                let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
                let j = CreateWindowExW(ex, classe, TITULO, WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
                *nossa = Some(j);
                // Morre com a mãe, e com ela a propriedade. Se falhar, só ficam faltando as marcas.
                if let Ok(t) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASSE_TAREFAS, None, WS_CHILD, 0, 0, 0, 0, Some(j), None, Some(GetModuleHandleW(None)?.into()), None) {
                    _ = SetPropW(j, TASKBAND, Some(HANDLE(t.0)));
                }
                (j, true)
            }
        };
        // Há programas que acham a barra pela classe e medem a janela.
        let (mut dela, mut minha) = (RECT::default(), RECT::default());
        if GetWindowRect(verdadeira, &mut dela).is_ok() && GetWindowRect(janela, &mut minha).is_ok() && dela != minha {
            _ = SetWindowPos(janela, None, dela.left, dela.top, dela.right - dela.left, dela.bottom - dela.top, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        if FindWindowExW(None, None, classe, PCWSTR::null()).is_ok_and(|p| p != janela) {
            _ = SetWindowPos(janela, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
        if nova && pedir {
            pedir_registros(verdadeira);
        }
        Ok(())
    }
}

fn procurar(classe: PCWSTR) -> Option<HWND> {
    let mut anterior = None;
    loop {
        let achada = unsafe { FindWindowExW(None, anterior, classe, PCWSTR::null()) }.ok()?;
        let mut titulo = [0u16; 32];
        let n = unsafe { InternalGetWindowText(achada, &mut titulo) };
        if titulo[..n.max(0) as usize] != *unsafe { TITULO.as_wide() } {
            return Some(achada);
        }
        anterior = Some(achada);
    }
}

/// Pede que os programas registrem os ícones de novo. Em vez de difundir, pula a Doca e o Explorer.
fn pedir_registros(verdadeira: HWND) {
    unsafe extern "system" fn cada(janela: HWND, l: LPARAM) -> BOOL {
        let (explorer, msg) = unsafe { *(l.0 as *const (u32, u32)) };
        let pid = processo(janela);
        if pid != explorer && pid != unsafe { GetCurrentProcessId() } {
            _ = unsafe { SendNotifyMessageW(janela, msg, WPARAM(0), LPARAM(0)) };
        }
        true.into()
    }
    let dados = (processo(verdadeira), TASKBAR_CREATED.get());
    if dados.1 != 0 {
        _ = unsafe { EnumWindows(Some(cada), LPARAM(&dados as *const _ as isize)) };
    }
}

/// Entrega à `barra` do Explorer do mesmo jeito que chegou e devolve a resposta dela, ou 0 se ela não atender.
/// Enquanto espera, outros pedidos entram por `tratar`: nada pode ficar trancado aqui.
fn repassar(barra: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if barra.is_invalid() {
        return LRESULT(0);
    }
    unsafe {
        let como = InSendMessageEx(None);
        if msg == SO_POSTAR || como & (ISMEX_SEND | ISMEX_NOTIFY | ISMEX_CALLBACK) == 0 {
            _ = PostMessageW(Some(barra), msg, w, l);
            return LRESULT(0);
        }
        if como & ISMEX_NOTIFY != 0 {
            _ = SendNotifyMessageW(barra, msg, w, l);
            return LRESULT(0);
        }
        let mut resposta = 0;
        let r = SendMessageTimeoutW(barra, msg, w, l, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, LIMITE_MS, Some(&mut resposta));
        LRESULT(if r.0 == 0 { 0 } else { resposta as isize })
    }
}

/// Chama `f` com uma cópia dos `tamanho` bytes de `nossa` em memória dividida com o Explorer e traz de volta o
/// que ele escreveu. `None` se não houver memória.
unsafe fn com_copia(nossa: *mut c_void, tamanho: usize, explorer: u32, f: impl FnOnce(HANDLE) -> LRESULT) -> Option<LRESULT> {
    unsafe {
        let dele = SHAllocShared(Some(nossa), u32::try_from(tamanho).ok()?, explorer);
        if dele.is_invalid() {
            return None;
        }
        let resposta = f(dele);
        let volta = SHLockShared(dele, explorer);
        if !volta.is_null() {
            std::ptr::copy_nonoverlapping(volta as *const u8, nossa as *mut u8, tamanho);
            _ = SHUnlockShared(volta);
        }
        _ = SHFreeShared(dele, explorer);
        Some(resposta)
    }
}

/// O programa criou a memória dividida para o dono da janela que achou, que somos nós: o Explorer precisa de
/// uma dele. O tamanho não vem junto, então vai tudo até o fim do trecho mapeado.
fn repassar_memoria(barra: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let memoria = HANDLE(l.0 as _);
    unsafe {
        // Entre processos o shcore de hoje manda um átomo; qualquer outro número ele seguiria como ponteiro.
        // shortcut: num Windows que mande um identificador, dica e botões da miniatura não chegam ao Explorer.
        if barra.is_invalid() || !(0xc000..=0xffff).contains(&l.0) {
            return LRESULT(0);
        }
        let nossa = SHLockShared(memoria, GetCurrentProcessId());
        if nossa.is_null() {
            return LRESULT(0);
        }
        let mut trecho = MEMORY_BASIC_INFORMATION::default();
        let resposta = (VirtualQuery(Some(nossa), &mut trecho, size_of::<MEMORY_BASIC_INFORMATION>()) != 0).then(|| {
            let tamanho = trecho.BaseAddress as usize + trecho.RegionSize - nossa as usize;
            com_copia(nossa, tamanho, processo(barra), |dele| repassar(barra, msg, w, LPARAM(dele.0 as isize)))
        });
        _ = SHUnlockShared(nossa);
        resposta.flatten().unwrap_or_default()
    }
}

/// As mensagens de ITaskbarList3 e das irmãs dela.
unsafe extern "system" fn tratar_tarefas(janela: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg < WM_USER {
        // Qualquer um pode mandar fechar; aí o progresso pararia até a Doca reabrir.
        return if msg == WM_CLOSE { LRESULT(0) } else { unsafe { DefWindowProcW(janela, msg, w, l) } };
    }
    let dona = w.0 as Janela;
    if viva(dona) {
        match msg {
            marcas::PROGRESSO => mudar_marcas(|m| (m.progresso(dona, l.0), true).1),
            marcas::ESTADO => mudar_marcas(|m| (m.estado(dona, l.0), true).1),
            marcas::SELO => {
                // Antes de repassar: quem mandou destrói o ícone quando deixa de esperar.
                let selo = (l.0 != 0).then(|| icone::copiar(l.0)).flatten().map(Arc::new);
                mudar_marcas(|m| (m.selo(dona, selo), true).1);
            }
            _ => {}
        }
    }
    let barra = HWND(unsafe { GetPropW(VERDADEIRA.get(), TASKBAND) }.0);
    if l.0 != 0 && marcas::COM_MEMORIA.contains(&msg) { repassar_memoria(barra, msg, w, l) } else { repassar(barra, msg, w, l) }
}

/// SHAppBarMessage chamada pela própria Doca: como a barra achada é do mesmo processo, o shlwapi manda um
/// ponteiro no lugar da memória dividida, e o Explorer não o abre. Troca por memória dele e traz a resposta.
/// `None` para todo o resto, que segue sem alteração.
fn repassar_da_doca(w: WPARAM, copia: &COPYDATASTRUCT) -> Option<LRESULT> {
    /// APPBARDATA de 32 bits, mensagem, memória e o processo dela, com os enchimentos.
    const PEDIDO: usize = 64;
    const DADOS: usize = 40;
    const CABECALHO: usize = 16;
    if copia.dwData != 0 || copia.cbData as usize != PEDIDO || copia.lpData.is_null() {
        return None;
    }
    unsafe {
        let mut pedido = [0u8; PEDIDO];
        pedido.copy_from_slice(std::slice::from_raw_parts(copia.lpData as *const u8, PEDIDO));
        let memoria = HANDLE(u64::from_le_bytes(pedido[48..56].try_into().ok()?) as _);
        let dono = u32::from_le_bytes(pedido[56..60].try_into().ok()?);
        if memoria.is_invalid() || dono != GetCurrentProcessId() || GetHandleInformation(memoria, &mut 0).is_ok() {
            return None;
        }
        // O número veio de fora: confere que é memória nossa antes de alguém seguir o ponteiro.
        let mut teste = [0u8; CABECALHO + DADOS];
        ReadProcessMemory(GetCurrentProcess(), memoria.0, teste.as_mut_ptr() as _, teste.len(), None).ok()?;
        let nossa = SHLockShared(memoria, dono);
        if nossa.is_null() {
            return None;
        }
        let explorer = processo(VERDADEIRA.get());
        let resposta = com_copia(nossa, DADOS, explorer, |dele| {
            pedido[48..56].copy_from_slice(&(dele.0 as u64).to_le_bytes());
            pedido[56..60].copy_from_slice(&explorer.to_le_bytes());
            let nova = COPYDATASTRUCT { lpData: pedido.as_mut_ptr() as _, ..*copia };
            repassar(VERDADEIRA.get(), WM_COPYDATA, w, LPARAM(&nova as *const _ as isize))
        });
        _ = SHUnlockShared(nossa);
        resposta
    }
}

unsafe extern "system" fn tratar(janela: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let copia = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() };
            // 1 é Shell_NotifyIcon; os outros (barras de aplicativo, posição de ícone) só passam.
            let pedido = copia.filter(|c| c.dwData == 1 && !c.lpData.is_null()).and_then(|c| modelo::decodificar(unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) }));
            // Antes de repassar, porque o ícone só vale com certeza enquanto o dono espera.
            let imagem = pedido.as_ref().and_then(|p| p.hicon).and_then(icone::copiar).map(Arc::new);
            let resposta = copia.and_then(|c| repassar_da_doca(w, c)).unwrap_or_else(|| repassar(VERDADEIRA.get(), msg, w, l));
            if let Some(p) = pedido {
                MODELO.with(|m| m.get().map(|m| trancar(m).aplicar(p, imagem, resposta.0 != 0, viva)));
                pedir_aviso();
            }
            resposta
        }
        // Repassado, fechar a Doca pelo Windows abriria o "Desligar o Windows" do Explorer.
        WM_CLOSE => LRESULT(0),
        WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_CLOSE => LRESULT(0),
        // Difundida pelo Explorer, já chega à barra dele.
        _ if msg == TASKBAR_CREATED.get() => LRESULT(0),
        WM_COMMAND | WM_SYSCOMMAND | WM_HOTKEY | WM_APPCOMMAND | WM_USER.. => repassar(VERDADEIRA.get(), msg, w, l),
        _ => unsafe { DefWindowProcW(janela, msg, w, l) },
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    /// Uma barra de mentira em outra thread: responde 7 a tudo que não é básico, até receber WM_CLOSE.
    fn barra(classe: PCWSTR) -> (HWND, JoinHandle<()>, Receiver<u32>) {
        unsafe extern "system" fn proc(j: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            match msg {
                WM_COPYDATA | WM_COMMAND | WM_USER.. => {
                    VISTAS.with(|v| v.get().map(|v: &std::sync::mpsc::Sender<u32>| v.send(msg)));
                    LRESULT(7)
                }
                WM_DESTROY => {
                    unsafe { PostQuitMessage(0) };
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(j, msg, w, l) },
            }
        }
        thread_local!(static VISTAS: OnceCell<std::sync::mpsc::Sender<u32>> = const { OnceCell::new() });
        let (envia, recebe) = channel();
        let (vistas, vistas_r) = channel();
        let classe = classe.0 as usize;
        let t = std::thread::spawn(move || unsafe {
            VISTAS.with(|v| _ = v.set(vistas));
            // A classe precisa ter o mesmo nome, mas outro procedimento: troca depois de criada.
            registrar(PCWSTR(classe as _), tratar).unwrap();
            let j = CreateWindowExW(WS_EX_TOOLWINDOW, PCWSTR(classe as _), w!(""), WS_POPUP, 3, 4, 50, 60, None, None, None, None).unwrap();
            SetWindowLongPtrW(j, GWLP_WNDPROC, proc as *const () as isize);
            envia.send(j.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        });
        (HWND(recebe.recv().unwrap() as _), t, vistas_r)
    }

    fn primeira(classe: PCWSTR) -> Option<HWND> {
        unsafe { FindWindowExW(None, None, classe, PCWSTR::null()) }.ok()
    }
    fn ate(prazo_ms: u64, f: impl Fn() -> bool) -> bool {
        (0..prazo_ms / 20).any(|_| f() || (std::thread::sleep(Duration::from_millis(20)), false).1)
    }

    #[test]
    fn repassa_e_sobrevive_a_barra_que_reinicia() {
        let classe = w!("DocaTesteBandeja");
        let (um, t1, vistas) = barra(classe);
        let b = Bandeja::na_classe(classe, false, |_| {}, |_| {}).unwrap();
        let nossa = primeira(classe).unwrap();
        assert!(nossa != um, "ficou à frente");
        assert_eq!(procurar(classe), Some(um));
        let (mut r, mut s) = (RECT::default(), RECT::default());
        unsafe {
            GetWindowRect(um, &mut r).unwrap();
            GetWindowRect(nossa, &mut s).unwrap();
            assert_eq!(r, s, "mesmas medidas");
            let registrada = RegisterWindowMessageW(w!("DocaTesteMensagem"));
            let copia = COPYDATASTRUCT { dwData: 1, cbData: 0, lpData: std::ptr::null_mut() };
            for m in [WM_COPYDATA, WM_COMMAND, WM_USER + 5, registrada] {
                let l = LPARAM(if m == WM_COPYDATA { &copia as *const _ as isize } else { 0 });
                assert_eq!(SendMessageW(nossa, m, None, Some(l)).0, 7, "{m:x}");
                assert_eq!(vistas.recv_timeout(Duration::from_secs(1)), Ok(m));
            }
            PostMessageW(Some(nossa), WM_USER + 6, WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(vistas.recv_timeout(Duration::from_secs(1)), Ok(WM_USER + 6));
            for m in [WM_CLOSE, RegisterWindowMessageW(w!("TaskbarCreated"))] {
                assert_eq!(SendMessageW(nossa, m, None, None).0, 0);
            }
            assert!(vistas.try_recv().is_err() && viva(nossa.0 as Janela) && viva(um.0 as Janela));
            _ = PostMessageW(Some(um), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        t1.join().unwrap();
        assert!(ate(2000, || primeira(classe).is_none()), "saiu da frente junto com a barra");
        let (dois, t2, _v) = barra(classe);
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(primeira(classe), Some(dois), "espera a barra se arrumar");
        assert!(ate(5000, || primeira(classe) != Some(dois)), "voltou à frente");
        drop(b);
        assert_eq!(primeira(classe), Some(dois), "sem nós, a verdadeira é a achada");
        _ = unsafe { PostMessageW(Some(dois), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        t2.join().unwrap();
    }

    #[test]
    fn marcas_lidas_repassadas_e_contidas() {
        let classe = w!("DocaTesteTarefas");
        // A mesma janela de mentira serve de barra e de lista de tarefas.
        let (explorer, t, vistas) = barra(classe);
        unsafe { SetPropW(explorer, TASKBAND, Some(HANDLE(explorer.0))).unwrap() };
        let (envia, mapas) = channel();
        let b = Bandeja::na_classe(classe, false, |_| {}, move |m| _ = envia.send((Instant::now(), m))).unwrap();
        let prazo = Duration::from_secs(2);
        unsafe {
            let tarefas = HWND(GetPropW(primeira(classe).unwrap(), TASKBAND).0);
            assert!(tarefas != explorer && viva(tarefas.0 as Janela));
            let dona = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            let (w, id) = (WPARAM(dona.0 as usize), dona.0 as Janela);
            for i in 1..=200 {
                PostMessageW(Some(tarefas), marcas::PROGRESSO, w, LPARAM(0xfffe * i / 200)).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!((0..200).all(|_| vistas.recv_timeout(prazo) == Ok(marcas::PROGRESSO)), "tudo segue ao Explorer");
            let mut todos = vec![mapas.recv_timeout(prazo).unwrap()];
            while todos.last().unwrap().1[&id].progresso != Some(doca_tipos::Progresso::Normal(1.0)) {
                todos.push(mapas.recv_timeout(prazo).expect("o último sempre chega"));
            }
            assert!(todos.len() > 2 && todos.windows(2).all(|p| p[1].0 - p[0].0 >= ENTRE_MARCAS - Duration::from_millis(5)), "{} avisos", todos.len());

            let icone = LoadIconW(None, IDI_WARNING).unwrap();
            assert_eq!(SendMessageW(tarefas, marcas::SELO, Some(w), Some(LPARAM(icone.0 as isize))).0, 7);
            assert_eq!(vistas.recv_timeout(prazo), Ok(marcas::SELO));
            assert!(mapas.recv_timeout(prazo).unwrap().1[&id].selo.is_some());
            // Número inventado, átomo ou não: nem seguimos, nem entregamos ao Explorer.
            for falso in [0x1234_5670, 0x2c4, -1, 0xffff] {
                assert_eq!(SendMessageW(tarefas, WM_USER + 85, Some(w), Some(LPARAM(falso))).0, 0);
            }
            assert_eq!(SendMessageW(tarefas, WM_CLOSE, None, None).0, 0);
            assert!(vistas.try_recv().is_err() && viva(tarefas.0 as Janela));
            DestroyWindow(dona).unwrap();
            assert!(mapas.recv_timeout(prazo).unwrap().1.is_empty(), "janela morta sai");
            drop(b);
            assert!(!viva(tarefas.0 as Janela), "sem nós, os programas procuram de novo");
            assert_eq!(GetPropW(explorer, TASKBAND).0, explorer.0, "a do Explorer não foi tocada");
            _ = PostMessageW(Some(explorer), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        t.join().unwrap();
    }
}
