//! Com a Doca no lugar da barra, o Iniciar e a busca do Windows ficam abertos sem uso. Encerrá-los não
//! adianta, porque voltam em segundos; o Windows aceita tirar da memória física o que eles não usam.
use std::collections::HashSet;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA};

const PECAS: [&str; 5] = ["SearchHost.exe", "StartMenuExperienceHost.exe", "WidgetService.exe", "WidgetBoard.exe", "Widgets.exe"];
/// O navegador que a busca abre para os resultados da web.
const NAVEGADOR: &str = "msedgewebview2.exe";

/// Enquanto existir, repete de tempos em tempos.
pub struct Alivio(#[allow(dead_code)] Sender<()>);

pub fn comecar() -> Alivio {
    let (vive, fim) = channel::<()>();
    std::thread::spawn(move || {
        // A primeira espera deixa o Windows terminar de reagir à barra que sumiu.
        let mut espera = Duration::from_secs(20);
        while fim.recv_timeout(espera) == Err(RecvTimeoutError::Timeout) {
            sem_uso(&processos()).into_iter().for_each(aliviar);
            espera = Duration::from_secs(10 * 60);
        }
    });
    Alivio(vive)
}

pub struct Processo {
    pub id: u32,
    pub pai: u32,
    pub nome: String,
}

/// As peças e o navegador que descende delas; o de outros programas fica em paz.
fn sem_uso(todos: &[Processo]) -> Vec<u32> {
    let mut ids: HashSet<u32> = todos.iter().filter(|p| PECAS.iter().any(|n| n.eq_ignore_ascii_case(&p.nome))).map(|p| p.id).collect();
    loop {
        let filhos: Vec<u32> = todos.iter().filter(|p| ids.contains(&p.pai) && !ids.contains(&p.id) && p.nome.eq_ignore_ascii_case(NAVEGADOR)).map(|p| p.id).collect();
        if filhos.is_empty() {
            return ids.into_iter().collect();
        }
        ids.extend(filhos);
    }
}

pub fn processos() -> Vec<Processo> {
    let mut v = vec![];
    unsafe {
        let Ok(foto) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(foto, &mut p).is_ok();
        while tem {
            let fim = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            v.push(Processo { id: p.th32ProcessID, pai: p.th32ParentProcessID, nome: String::from_utf16_lossy(&p.szExeFile[..fim]) });
            tem = Process32NextW(foto, &mut p).is_ok();
        }
        _ = CloseHandle(foto);
    }
    v
}

fn aliviar(id: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, id) {
            _ = EmptyWorkingSet(h);
            _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_as_pecas_e_o_navegador_delas() {
        let p = |id, pai, nome: &str| Processo { id, pai, nome: nome.into() };
        let todos = [p(1, 0, "explorer.exe"), p(5, 4, NAVEGADOR), p(2, 1, "searchhost.exe"), p(4, 2, NAVEGADOR), p(6, 1, "outro.exe"), p(7, 6, NAVEGADOR), p(8, 2, "outro.exe")];
        let mut ids = sem_uso(&todos);
        ids.sort();
        assert_eq!(ids, [2, 4, 5]);
    }
}
