//! As notificações que o Windows guarda.
use doca_tipos::Aviso;
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, SYSTEMTIME, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
use windows::Win32::System::Registry::{
    RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Acesso};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows_core::{w, Owned, Result as Res, PCWSTR};

const MAXIMO: usize = 50;
/// Sem pacote o Windows recusa o evento `NotificationChanged` (0x80070490). Listar custa uns 45 ms de CPU, então quem
/// diz que chegou algo é a chave onde o Windows anota o último aviso de cada programa; ela não conta as que saíram.
const CONFERIR: Duration = Duration::from_secs(30);
/// Sem o sinal da chave.
const CONFERIR_SEM_SINAL: Duration = Duration::from_secs(5);
/// Junta uma rajada numa leitura só.
const JUNTAR: Duration = Duration::from_millis(200);
const NEGADO: &str = "O Windows não deixa a Doca ler as notificações. Para liberar, abra Configurações > Privacidade e segurança > \
Notificações e ligue o acesso dos aplicativos às notificações.";

enum Pedido {
    Tirar(u32),
    Limpar,
}

/// Um evento do Windows que se rearma sozinho.
struct Evento(HANDLE);
// SAFETY: um evento pode ser sinalizado e esperado de qualquer thread.
unsafe impl Send for Evento {}
unsafe impl Sync for Evento {}
impl Evento {
    fn novo() -> Res<Evento> {
        unsafe { CreateEventW(None, false, false, None) }.map(Evento)
    }
}
impl Drop for Evento {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Enquanto existir, `aviso` é chamado (de outra thread) com a lista nova, a mais recente primeiro.
/// Soltar espera o aviso em curso acabar, então `aviso` não pode esperar pela thread que solta.
pub struct Avisos {
    pedidos: Option<Sender<Pedido>>,
    acordar: Arc<Evento>,
    vigia: Option<JoinHandle<()>>,
}

impl Avisos {
    /// Erro se o Windows não deixa ler as notificações.
    /// Se a pessoa ainda não decidiu, espera a resposta dela: não chame da thread das janelas.
    pub fn novo(aviso: impl Fn(Vec<Aviso>) + Send + 'static) -> Result<Avisos, String> {
        let acordar = Arc::new(Evento::novo().map_err(|e| format!("Não deu para vigiar as notificações: {e}"))?);
        let acorda = acordar.clone();
        let (pedidos, recebe) = channel();
        let (responde, resposta) = channel();
        let vigia = std::thread::Builder::new()
            .name("doca-avisos".into())
            .spawn(move || match abrir() {
                Ok(ouvinte) => {
                    let _ = responde.send(Ok(()));
                    vigiar(&ouvinte, &recebe, &acorda, aviso);
                }
                Err(e) => {
                    let _ = responde.send(Err(e));
                }
            })
            .map_err(|e| format!("Não deu para vigiar as notificações: {e}"))?;
        resposta.recv().map_err(|_| "A leitura das notificações parou sozinha.".to_string())??;
        Ok(Avisos { pedidos: Some(pedidos), acordar, vigia: Some(vigia) })
    }
    pub fn tirar(&self, id: u32) {
        self.pedir(Pedido::Tirar(id));
    }
    pub fn limpar(&self) {
        self.pedir(Pedido::Limpar);
    }
    fn pedir(&self, pedido: Pedido) {
        if let Some(p) = &self.pedidos {
            let _ = p.send(pedido);
            let _ = unsafe { SetEvent(self.acordar.0) };
        }
    }
}

impl Drop for Avisos {
    fn drop(&mut self) {
        self.pedidos = None;
        let _ = unsafe { SetEvent(self.acordar.0) };
        if let Some(v) = self.vigia.take() {
            // Se quem larga é o próprio `aviso`, esperar por ele travaria.
            if v.thread().id() != std::thread::current().id() {
                let _ = v.join();
            }
        }
    }
}

fn abrir() -> Result<UserNotificationListener, String> {
    let falhou = |e: windows_core::Error| format!("O Windows não abriu a lista de notificações: {e}");
    let ouvinte = UserNotificationListener::Current().map_err(falhou)?;
    let mut acesso = ouvinte.GetAccessStatus().map_err(falhou)?;
    if acesso == Acesso::Unspecified {
        acesso = ouvinte.RequestAccessAsync().and_then(|o| o.join()).map_err(falhou)?;
    }
    if acesso == Acesso::Allowed { Ok(ouvinte) } else { Err(NEGADO.into()) }
}

/// Uma notificação já lida, com o instante dela em FILETIME (UTC).
struct Lida {
    criada: i64,
    aviso: Aviso,
}

fn vigiar(ouvinte: &UserNotificationListener, pedidos: &Receiver<Pedido>, acordar: &Evento, aviso: impl Fn(Vec<Aviso>)) {
    let mut lidas: Vec<Lida> = vec![];
    let mut dia_anterior = None;
    let chegada = Chegada::nova().ok();
    let mut armada = chegada.as_ref().is_some_and(Chegada::armar);
    loop {
        let hoje = unsafe { GetLocalTime() };
        let dia = (hoje.wYear, hoje.wMonth, hoje.wDay);
        if let Some(agora) = listar(ouvinte) {
            let mudou = atualizar(&mut lidas, &agora, |n| n.0, |n| ler(n.0, &n.1));
            // Na virada do dia a hora das antigas vira data.
            if mudou || dia_anterior != Some(dia) {
                dia_anterior = Some(dia);
                aviso(montar(&lidas, |criada| local(criada).map(|t| quando(&t, &hoje, PCWSTR::null())).unwrap_or_default()));
            }
        }
        let eventos = [acordar.0, chegada.as_ref().map_or(acordar.0, |c| c.evento.0)];
        let eventos = &eventos[..1 + armada as usize];
        let prazo = if armada { CONFERIR } else { CONFERIR_SEM_SINAL };
        let motivo = unsafe { WaitForMultipleObjects(eventos, false, prazo.as_millis() as u32) };
        if motivo == WAIT_FAILED {
            return;
        }
        if armada && motivo.0 == WAIT_OBJECT_0.0 + 1 {
            std::thread::sleep(JUNTAR);
            // Antes de listar, para não perder a que chegar no meio.
            armada = chegada.as_ref().is_some_and(Chegada::armar);
        }
        loop {
            match pedidos.try_recv() {
                Ok(Pedido::Tirar(id)) => drop(ouvinte.RemoveNotification(id)),
                Ok(Pedido::Limpar) => drop(ouvinte.ClearNotifications()),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }
}

/// O sinal de que chegou uma notificação. Nada da chave é lido nem escrito, só se espera ela mudar.
struct Chegada {
    // A chave vem antes: fechá-la ainda sinaliza o evento.
    chave: Owned<HKEY>,
    evento: Evento,
}
impl Chegada {
    fn nova() -> Res<Chegada> {
        let evento = Evento::novo()?;
        let mut chave = HKEY::default();
        let caminho = w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, caminho, None, KEY_NOTIFY, &mut chave) }.ok()?;
        // SAFETY: a chave acabou de ser aberta e só este dono a fecha.
        Ok(Chegada { chave: unsafe { Owned::new(chave) }, evento })
    }
    /// Vale para uma mudança só.
    fn armar(&self) -> bool {
        unsafe { RegNotifyChangeKeyValue(*self.chave, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(self.evento.0), true) }.is_ok()
    }
}

/// `None` numa falha passageira; vazia se a permissão foi tirada no meio do caminho.
fn listar(ouvinte: &UserNotificationListener) -> Option<Vec<(u32, UserNotification)>> {
    match ouvinte.GetNotificationsAsync(NotificationKinds::Toast).and_then(|o| o.join()) {
        Ok(v) => Some(v.into_iter().filter_map(|n| Some((n.Id().ok()?, n))).collect()),
        Err(_) => (ouvinte.GetAccessStatus() != Ok(Acesso::Allowed)).then(Vec::new),
    }
}

/// Esquece as que saíram e lê só as novas. Diz se algo mudou.
fn atualizar<N>(lidas: &mut Vec<Lida>, agora: &[N], id: impl Fn(&N) -> u32, ler: impl Fn(&N) -> Lida) -> bool {
    let ids: HashSet<u32> = agora.iter().map(&id).collect();
    let antes = lidas.len();
    lidas.retain(|l| ids.contains(&l.aviso.id));
    let sairam = lidas.len() != antes;
    let conhecidas: HashSet<u32> = lidas.iter().map(|l| l.aviso.id).collect();
    let ficaram = lidas.len();
    lidas.extend(agora.iter().filter(|n| !conhecidas.contains(&id(n))).map(ler));
    sairam || lidas.len() != ficaram
}

fn montar(lidas: &[Lida], hora: impl Fn(i64) -> String) -> Vec<Aviso> {
    let mut ordem: Vec<&Lida> = lidas.iter().collect();
    ordem.sort_by_key(|l| std::cmp::Reverse((l.criada, l.aviso.id)));
    ordem.into_iter().take(MAXIMO).map(|l| Aviso { hora: hora(l.criada), ..l.aviso.clone() }).collect()
}

fn ler(id: u32, n: &UserNotification) -> Lida {
    let programa = n.AppInfo();
    let app = programa.as_ref().ok().and_then(|p| p.AppUserModelId().ok()).unwrap_or_default().to_string();
    let nome = programa.ok().and_then(|p| p.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default().to_string();
    let (titulo, texto) = separar(&textos(n).unwrap_or_default());
    let criada = n.CreationTime().map(|t| t.UniversalTime).unwrap_or_default();
    Lida { criada, aviso: Aviso { id, app, nome, titulo, texto, hora: String::new() } }
}

fn textos(n: &UserNotification) -> Res<Vec<String>> {
    let modelo = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    modelo.GetTextElements()?.into_iter().map(|t| Ok(t.Text()?.to_string())).collect()
}

/// A primeira linha escrita é o título; as outras são o texto.
fn separar(textos: &[String]) -> (String, String) {
    let mut linhas = textos.iter().flat_map(|t| t.lines()).map(str::trim).filter(|l| !l.is_empty());
    let titulo = linhas.next().unwrap_or_default().to_string();
    (titulo, linhas.collect::<Vec<_>>().join("\n"))
}

fn local(criada: i64) -> Res<SYSTEMTIME> {
    let f = FILETIME { dwLowDateTime: criada as u32, dwHighDateTime: (criada >> 32) as u32 };
    let (mut utc, mut local) = Default::default();
    unsafe {
        FileTimeToSystemTime(&f, &mut utc)?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local)?;
    }
    Ok(local)
}

/// A hora curta, ou a data curta se não foi hoje. Idioma nulo é o do usuário.
fn quando(t: &SYSTEMTIME, hoje: &SYSTEMTIME, idioma: PCWSTR) -> String {
    let mut b = [0u16; 80];
    let n = if (t.wYear, t.wMonth, t.wDay) == (hoje.wYear, hoje.wMonth, hoje.wDay) {
        unsafe { GetTimeFormatEx(idioma, TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut b)) }
    } else {
        unsafe { GetDateFormatEx(idioma, DATE_SHORTDATE, Some(t), PCWSTR::null(), Some(&mut b), PCWSTR::null()) }
    };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lida(id: u32, criada: i64) -> Lida {
        Lida { criada, aviso: Aviso { id, app: String::new(), nome: String::new(), titulo: String::new(), texto: String::new(), hora: String::new() } }
    }

    #[test]
    fn primeira_linha_e_titulo() {
        let s = |v: &[&str]| separar(&v.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&["Ana", "oi", "tudo bem?"]), ("Ana".into(), "oi\ntudo bem?".into()));
        assert_eq!(s(&["", " Ana\r\noi "]), ("Ana".into(), "oi".into()));
        assert_eq!(s(&["só título"]), ("só título".into(), String::new()));
        assert_eq!(s(&[]), (String::new(), String::new()));
    }

    #[test]
    fn mais_recente_primeiro_e_no_maximo_cinquenta() {
        let lidas: Vec<_> = (0..60).map(|i| lida(i, (i as i64 * 7) % 60)).collect();
        let r = montar(&lidas, |c| c.to_string());
        assert_eq!(r.iter().map(|a| a.hora.clone()).collect::<Vec<_>>(), (10..60).rev().map(|c| c.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn hora_de_hoje_e_data_dos_outros_dias() {
        let t = SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 24, wHour: 14, wMinute: 32, ..Default::default() };
        assert_eq!(quando(&t, &t, w!("de-DE")), "14:32");
        assert_eq!(quando(&t, &SYSTEMTIME { wDay: 25, ..t }, w!("de-DE")), "24.12.2026");
        assert_eq!(quando(&t, &SYSTEMTIME { wYear: 2027, ..t }, w!("de-DE")), "24.12.2026");
    }

    #[test]
    fn so_le_as_novas() {
        let mut lidas = vec![];
        let mut passo = |agora: &[u32]| {
            let leu = std::cell::RefCell::new(vec![]);
            let mudou = atualizar(&mut lidas, agora, |n| *n, |n| { leu.borrow_mut().push(*n); lida(*n, 0) });
            (mudou, leu.into_inner(), lidas.iter().map(|l| l.aviso.id).collect::<Vec<_>>())
        };
        assert_eq!(passo(&[1, 2]), (true, vec![1, 2], vec![1, 2]));
        assert_eq!(passo(&[2, 1]), (false, vec![], vec![1, 2]));
        assert_eq!(passo(&[2, 3]), (true, vec![3], vec![2, 3]));
        assert_eq!(passo(&[2]), (true, vec![], vec![2]));
        assert_eq!(passo(&[]), (true, vec![], vec![]));
    }
}
