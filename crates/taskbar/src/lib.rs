//! A barra de tarefas do Windows: esconder, e sempre conseguir devolver.
mod guard;
mod system;
mod watcher;

use doca_types::{Side, Window};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use system::{Latch, Windows};
use windows::Win32::UI::Shell::{ABS_ALWAYSONTOP, ABS_AUTOHIDE};

/// O que `hide` e `restore` pedem ao Windows; nos testes, um sistema falso.
trait TaskbarSystem {
    /// A barra principal e as dos outros monitores. Vazio se o Explorer não está rodando.
    fn bars(&self) -> Vec<Window>;
    /// Os bits `ABS_*`, ou `None` se o Explorer não responde.
    fn state(&self) -> Option<u32>;
    fn set_state(&self, state: u32);
    /// Só pede, sem esperar o Explorer. Falso se o pedido nem foi aceito.
    fn show(&self, bar: Window, sim: bool) -> bool;
    fn visible(&self, bar: Window) -> bool;
    fn wait_until(&self);
}

/// Barra visível e sem auto-ocultar, para quando a anotação não diz nada que preste.
const DEFAULT_ONE: u32 = 0;

/// Anota o estado atual em disco e só então esconde a barra em todos os monitores.
/// Com erro, a barra ficou como estava ou foi devolvida.
pub fn hide() -> Result<(), String> {
    let file = file().ok_or("sem LOCALAPPDATA para anotar o estado da barra")?;
    let _latch = Latch::take_hold().ok_or("a barra está sendo mexida por outro processo da Doca")?;
    hide_with(&Windows, &file)
}

/// Devolve o que a anotação diz e a apaga. Sem anotação, não faz nada. Pode ser chamada de novo.
pub fn restore() {
    let Some(file) = file() else { return };
    if !pending_in(&file) {
        return;
    }
    let Some(_latch) = Latch::take_hold() else { return };
    // Falhou: a anotação continua lá, `pending` diz isso e o guarda ou a próxima execução tentam de novo.
    let _ = restore_with(&Windows, &file);
}

/// Existe uma anotação: a barra é nossa para devolver.
pub fn pending() -> bool {
    file().is_some_and(|a| pending_in(&a))
}

/// Inicia o processo guarda (`exe --guarda <pid>`), fora da árvore deste processo.
pub fn start_guard() -> Result<(), String> {
    guard::start_up()
}

/// O que o processo guarda faz: espera `pid` acabar e devolve a barra.
pub fn keep(pid: u32) {
    guard::wait_and_restore(pid, guard::creation_in_arguments(std::env::args()), || {
        restore();
        !pending()
    });
}

/// Reserva `thickness` pixels físicos nesse lado do monitor da janela, para as janelas maximizadas.
pub fn reserve(window: Window, side: Side, thickness: i32) {
    system::reserve(window, side, thickness);
}

pub use watcher::{watch, Watcher};

pub fn release(window: Window) {
    system::release(window);
}

fn file() -> Option<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty())?;
    Some(Path::new(&folder).join("Doca").join("barra.json"))
}

fn pending_in(file: &Path) -> bool {
    file.try_exists().unwrap_or(true)
}

fn hide_with(s: &impl TaskbarSystem, file: &Path) -> Result<(), String> {
    let noted = read(file)?;
    // Logo depois de o Explorer reiniciar, a barra pode levar um instante para responder.
    let state = (0..5)
        .find_map(|_| {
            s.state().or_else(|| {
                s.wait_until();
                None
            })
        })
        .ok_or("o Explorer não está respondendo")?;
    if noted.is_none() {
        note_down(file, state).map_err(|e| format!("não deu para anotar o estado da barra: {e}"))?;
    }
    s.set_state(state | ABS_AUTOHIDE);
    let bars = s.bars();
    if bars.is_empty() || !bars.iter().all(|&b| s.show(b, false)) {
        let comes_back = restore_with(s, file).err().map(|e| format!("; {e}")).unwrap_or_default();
        return Err(format!("o Windows não deixou esconder a barra{comes_back}"));
    }
    Ok(())
}

fn restore_with(s: &impl TaskbarSystem, file: &Path) -> Result<(), String> {
    let read_result = read(file);
    if read_result == Ok(None) {
        return Ok(());
    }
    let target = read_result.as_ref().ok().copied().flatten().unwrap_or(DEFAULT_ONE);
    for _ in 0..20 {
        // Pede sempre, mesmo que já pareça visível: um "esconder" assíncrono pode ainda estar na fila.
        let bars = s.bars();
        for &b in &bars {
            s.show(b, true);
        }
        if s.state().is_some() {
            s.set_state(target);
        }
        s.wait_until();
        // As mesmas barras de antes: se o Explorer reiniciou no meio, o pedido foi para as antigas.
        let given_back = !bars.is_empty() && s.bars() == bars && bars.iter().all(|&b| s.visible(b)) && s.state().is_some_and(|e| (e ^ target) & ABS_AUTOHIDE == 0);
        if given_back {
            // Se a leitura falhou, a barra voltou, mas a preferência ainda está no arquivo.
            read_result?;
            return std::fs::remove_file(file).map_err(|e| format!("não deu para apagar a anotação: {e}"));
        }
    }
    Err("a barra ainda não voltou; a anotação foi mantida".into())
}

/// `None` sem anotação; o padrão se ela está corrompida; erro se existe e não deu para ler.
fn read(file: &Path) -> Result<Option<u32>, String> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("não deu para ler a anotação da barra: {e}")),
    };
    let state = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|v| v["estado"].as_u64());
    Ok(Some(state.filter(|&e| e <= u64::from(ABS_AUTOHIDE | ABS_ALWAYSONTOP)).map_or(DEFAULT_ONE, |e| e as u32)))
}

fn note_down(file: &Path, state: u32) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("tmp");
    let mut f = std::fs::File::create(&temporary)?;
    f.write_all(serde_json::json!({ "estado": state }).to_string().as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests;
