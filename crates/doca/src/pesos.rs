//! Quanto cada programa usa do processador e da memória, e como acalmar ou encerrar um deles.
use crate::alivio::{processos, Processo};
use doca_idioma::t;
use doca_tipos::{App, Imagem, Peso};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{Owned, PWSTR};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;

/// O navegador embutido em outros programas: conta para quem o abriu.
const EMBUTIDO: &str = "msedgewebview2.exe";
const PASSO: Duration = Duration::from_secs(2);
/// Quantos entram de cada vez. Os que já foram continuam indo: sem eles, o cartão os daria por fechados.
const QUANTOS: usize = 40;

/// Os processos acalmados; `None` depois que a Doca começou a sair.
static CALMOS: Mutex<Option<Vec<Calmo>>> = Mutex::new(Some(vec![]));

#[derive(Clone, Debug, PartialEq)]
struct Calmo {
    exe: String,
    id: u32,
    nasceu: u64,
    /// Quem ele abriu a partir daqui herdou a prioridade baixa.
    desde: u64,
    /// A de antes.
    prioridade: PROCESS_CREATION_FLAGS,
}

/// Enquanto existir, mede de tempos em tempos.
#[derive(Clone)]
pub struct Vigia(Sender<()>);

impl Vigia {
    /// Não espera a próxima vez.
    pub fn agora(&self) {
        _ = self.0.send(());
    }
}

/// `nomes`: como a pessoa conhece cada executável, com o caminho em minúsculas.
pub fn vigiar(nomes: HashMap<String, String>, avisa: impl Fn(Vec<Peso>) + Send + 'static) -> Vigia {
    let (pede, pedidos) = channel::<()>();
    std::thread::spawn(move || {
        let mut vistos: HashMap<String, (String, Option<Arc<Imagem>>)> = HashMap::new();
        let mut antes = medir();
        // Curta, para o cartão não ficar vazio.
        let mut espera = Duration::from_millis(700);
        loop {
            if pedidos.recv_timeout(espera) == Err(std::sync::mpsc::RecvTimeoutError::Disconnected) {
                return;
            }
            // Dois pedidos seguidos dariam uma medida curta demais.
            std::thread::sleep(Duration::from_millis(300).saturating_sub(antes.quando.elapsed()));
            let agora = medir();
            let mut n = 0;
            let mut v = pesar(&antes, &agora);
            v.retain(|p| {
                n += 1;
                n <= QUANTOS || vistos.contains_key(&p.id)
            });
            for p in &mut v {
                let (nome, icone) = vistos.entry(p.id.clone()).or_insert_with(|| {
                    let app = App { id: p.id.clone(), nome: String::new(), exe: Some(p.id.clone().into()) };
                    (nomes.get(&p.id.to_lowercase()).cloned().unwrap_or_else(|| doca_apps::nome(Path::new(&p.id))), doca_apps::icone(&app, 48).map(Arc::new))
                });
                (p.nome, p.icone) = (nome.clone(), icone.clone());
            }
            avisa(v);
            antes = agora;
            espera = PASSO;
        }
    });
    Vigia(pede)
}

struct Medida {
    quando: Instant,
    de: Vec<Um>,
}

/// Um processo, com o programa para o qual ele conta.
struct Um {
    id: u32,
    nasceu: u64,
    exe: String,
    /// Em centésimos de microssegundo de processador desde que nasceu.
    gasto: u64,
    memoria: u64,
}

fn abre(id: u32, acesso: PROCESS_ACCESS_RIGHTS) -> Option<Owned<HANDLE>> {
    unsafe { OpenProcess(acesso, false, id).ok().map(|h| Owned::new(h)) }
}

/// O mesmo processo que foi medido, e não outro que tenha ficado com o número dele.
fn abre_este(id: u32, nasceu: u64, acesso: PROCESS_ACCESS_RIGHTS) -> Option<Owned<HANDLE>> {
    abre(id, acesso | PROCESS_QUERY_LIMITED_INFORMATION).filter(|h| tempos(**h).is_some_and(|t| t.0 == nasceu))
}

/// Os que não se deixam abrir, do sistema ou de outra conta, ficam de fora.
fn medir() -> Medida {
    let todos = processos();
    let mut de: Vec<Um> = todos.iter().filter_map(|p| um(p.id)).collect();
    let donos: Vec<Option<String>> = todos.iter().map(|p| dono(p, &todos).and_then(|d| de.iter().find(|u| u.id == d)).map(|u| u.exe.clone())).collect();
    for (p, dono) in todos.iter().zip(donos) {
        if let (Some(d), Some(u)) = (dono, de.iter_mut().find(|u| u.id == p.id)) {
            u.exe = d;
        }
    }
    Medida { quando: Instant::now(), de }
}

/// O programa que abriu este navegador embutido, passando pelos outros processos dele.
fn dono(p: &Processo, todos: &[Processo]) -> Option<u32> {
    let mut atual = p;
    // O número de um pai que já saiu pode voltar em outro, e formar uma volta.
    for _ in 0..8 {
        if !atual.nome.eq_ignore_ascii_case(EMBUTIDO) {
            return (atual.id != p.id).then_some(atual.id);
        }
        atual = todos.iter().find(|x| x.id == atual.pai)?;
    }
    None
}

fn um(id: u32) -> Option<Um> {
    let h = abre(id, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (nasceu, gasto) = tempos(*h)?;
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        // A que é só dele, como no Gerenciador de Tarefas.
        let memoria = if K32GetProcessMemoryInfo(*h, (&raw mut m).cast(), m.cb).as_bool() { m.PrivateWorkingSetSize as u64 } else { 0 };
        Some(Um { id, nasceu, exe: caminho(*h)?, gasto, memoria })
    }
}

fn caminho(h: HANDLE) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()? };
    Some(String::from_utf16_lossy(&b[..n as usize]))
}

fn tempos(h: HANDLE) -> Option<(u64, u64)> {
    let mut t = [FILETIME::default(); 4];
    let [nasceu, saiu, nucleo, dele] = &mut t;
    unsafe { GetProcessTimes(h, nasceu, saiu, nucleo, dele).ok()? };
    Some((numero(&t[0]), numero(&t[2]) + numero(&t[3])))
}

fn numero(t: &FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

fn pesar(antes: &Medida, agora: &Medida) -> Vec<Peso> {
    let processadores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let havia = agora.quando.duration_since(antes.quando).as_nanos() as f32 / 100.0 * processadores as f32;
    let calmos = CALMOS.lock().unwrap_or_else(PoisonError::into_inner);
    somar(&antes.de, &agora.de, havia, |u| calmos.iter().flatten().any(|c| c.id == u.id && c.nasceu == u.nasceu))
}

fn somar(antes: &[Um], agora: &[Um], havia: f32, calmo: impl Fn(&Um) -> bool) -> Vec<Peso> {
    let era: HashMap<(u32, u64), u64> = antes.iter().map(|u| ((u.id, u.nasceu), u.gasto)).collect();
    let mut soma: HashMap<String, Peso> = HashMap::new();
    let eu = std::env::current_exe().unwrap_or_default();
    // A própria Doca também não se fecha daqui.
    let fixo = |exe: &str| eu.as_os_str().eq_ignore_ascii_case(exe) || App { id: String::new(), nome: String::new(), exe: Some(exe.into()) }.do_windows();
    for u in agora {
        // O de quem acabou de nascer é todo de agora.
        let gasto = u.gasto.saturating_sub(era.get(&(u.id, u.nasceu)).copied().unwrap_or(0));
        let p = soma.entry(u.exe.to_lowercase()).or_insert_with(|| Peso { id: u.exe.clone(), do_windows: fixo(&u.exe), ..Default::default() });
        p.processador += gasto as f32 / havia.max(1.0);
        p.memoria += u.memoria;
        p.calmo |= calmo(u);
    }
    let mut v: Vec<Peso> = soma.into_values().collect();
    v.iter_mut().for_each(|p| p.processador = p.processador.min(1.0));
    v.sort_by(|a, b| (b.processador, b.memoria).partial_cmp(&(a.processador, a.memoria)).unwrap_or(std::cmp::Ordering::Equal));
    // Os que usam muita memória parados ficariam no fim da fila.
    let mut por_memoria = v.split_off(v.len().min(QUANTOS / 2));
    por_memoria.sort_by_key(|p| std::cmp::Reverse(p.memoria));
    v.extend(por_memoria);
    v
}

/// Modo de eficiência: núcleos econômicos e prioridade baixa. shortcut: vale para os processos que o programa tem
/// agora; os que ele abrir depois só entram se a pessoa pedir de novo.
pub fn acalmar(exe: &str, sim: bool) {
    let mut guarda = CALMOS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(calmos) = guarda.as_mut() else { return };
    let (deste, outros) = std::mem::take(calmos).into_iter().partition(|c| c.exe.eq_ignore_ascii_case(exe));
    *calmos = outros;
    if !sim {
        return soltar(deste);
    }
    calmos.extend(deste);
    for u in medir().de.into_iter().filter(|u| u.exe.eq_ignore_ascii_case(exe)) {
        if calmos.iter().any(|c| c.id == u.id && c.nasceu == u.nasceu) {
            continue;
        }
        let Some(h) = abre_este(u.id, u.nasceu, PROCESS_SET_INFORMATION) else { continue };
        let prioridade = PROCESS_CREATION_FLAGS(unsafe { GetPriorityClass(*h) });
        if prioridade.0 != 0 && economia(*h, true) {
            let desde = numero(&unsafe { GetSystemTimeAsFileTime() });
            _ = unsafe { SetPriorityClass(*h, IDLE_PRIORITY_CLASS) };
            calmos.push(Calmo { exe: u.exe, id: u.id, nasceu: u.nasceu, desde, prioridade });
        }
    }
}

/// Ao sair: quem fica rodando não pode ficar lento sem ninguém para desfazer.
pub fn soltar_todos() {
    soltar(CALMOS.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default());
}

fn soltar(calmos: Vec<Calmo>) {
    if calmos.is_empty() {
        return;
    }
    let vivos: Vec<_> = processos().iter().filter_map(|p| Some((p.id, p.pai, tempos(*abre(p.id, PROCESS_QUERY_LIMITED_INFORMATION)?)?.0))).collect();
    for c in com_herdeiros(calmos, &vivos) {
        let Some(h) = abre_este(c.id, c.nasceu, PROCESS_SET_INFORMATION) else { continue };
        economia(*h, false);
        // Outra prioridade foi o próprio programa que escolheu.
        if unsafe { GetPriorityClass(*h) } == IDLE_PRIORITY_CLASS.0 {
            _ = unsafe { SetPriorityClass(*h, c.prioridade) };
        }
    }
}

/// Com os que eles abriram desde então, e os que estes abriram. `vivos`: número, pai e quando nasceu.
fn com_herdeiros(mut v: Vec<Calmo>, vivos: &[(u32, u32, u64)]) -> Vec<Calmo> {
    let mut i = 0;
    while let Some(c) = v.get(i).cloned() {
        for &(id, _, nasceu) in vivos.iter().filter(|(_, pai, nasceu)| *pai == c.id && *nasceu >= c.desde) {
            if !v.iter().any(|o| o.id == id) {
                v.push(Calmo { id, nasceu, desde: nasceu, ..c.clone() });
            }
        }
        i += 1;
    }
    v
}

fn economia(h: HANDLE, sim: bool) -> bool {
    // Sem a máscara, o Windows volta a decidir sozinho.
    let quais = if sim { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: quais, StateMask: quais };
    unsafe { SetProcessInformation(h, ProcessPowerThrottling, (&raw const s).cast(), size_of_val(&s) as u32).is_ok() }
}

/// Seguros abertos: enquanto isso, o número de cada um não passa para outro.
pub fn processos_de(exe: &str) -> Vec<Owned<HANDLE>> {
    medir().de.iter().filter(|u| u.exe.eq_ignore_ascii_case(exe)).filter_map(|u| abre_este(u.id, u.nasceu, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)).collect()
}

pub fn encerrar(alvos: Vec<Owned<HANDLE>>) -> Result<(), String> {
    if alvos.is_empty() {
        return Err(t("o Windows não deixa").into());
    }
    // Um que já saiu com o fim do principal não é erro.
    let erros: Vec<_> = alvos.iter().filter_map(|h| unsafe { TerminateProcess(**h, 1) }.err()).collect();
    match erros.into_iter().next() {
        Some(e) if alvos.iter().all(|h| unsafe { WaitForSingleObject(**h, 0) }.0 != 0) => Err(e.message()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn soma_por_programa_so_o_de_agora() {
        let u = |id, exe: &str, gasto, memoria| Um { id, nasceu: id.into(), exe: exe.into(), gasto, memoria };
        let v = somar(&[u(1, "a", 100, 5), u(2, "b", 0, 5)], &[u(1, "a", 200, 5), u(3, "A", 50, 7), u(2, "b", 10, 1)], 1000.0, |u| u.id == 3);
        assert_eq!(v.iter().map(|p| (p.id.as_str(), (p.processador * 100.0).round(), p.memoria, p.calmo)).collect::<Vec<_>>(), [("a", 15.0, 12, true), ("b", 1.0, 1, false)]);
    }

    #[test]
    fn o_navegador_embutido_e_de_quem_abriu() {
        let p = |id, pai, nome: &str| Processo { id, pai, nome: nome.into() };
        let v = [p(1, 0, "teams.exe"), p(2, 1, EMBUTIDO), p(3, 2, EMBUTIDO), p(4, 99, EMBUTIDO), p(5, 1, "outro.exe")];
        assert_eq!(v.iter().map(|p| dono(p, &v)).collect::<Vec<_>>(), [None, Some(1), Some(1), None, None]);
    }

    #[test]
    fn quem_nasceu_de_um_acalmado_tambem_volta() {
        let c = |id, nasceu, desde| Calmo { exe: "a".into(), id, nasceu, desde, prioridade: NORMAL_PRIORITY_CLASS };
        // O 2 já existia; o 3 e o neto 4, não; o 5 é de outro.
        let vivos = [(1, 0, 10), (2, 1, 20), (3, 1, 60), (4, 3, 70), (5, 9, 80)];
        assert_eq!(com_herdeiros(vec![c(1, 10, 50)], &vivos), [c(1, 10, 50), c(3, 60, 60), c(4, 70, 70)]);
    }

    /// Num programa daqui mesmo, que ninguém está usando.
    #[test]
    fn acalma_e_devolve() {
        let copia = std::env::temp_dir().join(format!("doca-pesos-{}.exe", std::process::id()));
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &copia).unwrap();
        let mut filho = std::process::Command::new(&copia).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let exe = copia.to_string_lossy().into_owned();
        let prioridade = || unsafe { GetPriorityClass(*abre(filho.id(), PROCESS_QUERY_LIMITED_INFORMATION).unwrap()) };
        let era = prioridade();
        acalmar(&exe, true);
        let calma = prioridade();
        acalmar(&exe, false);
        let (voltou, alvos) = (prioridade(), processos_de(&exe));
        let fim = encerrar(alvos);
        _ = filho.wait();
        _ = std::fs::remove_file(&copia);
        assert_eq!((calma, voltou), (IDLE_PRIORITY_CLASS.0, era));
        assert_eq!(fim, Ok(()));
    }
}
