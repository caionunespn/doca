//! The Windows taskbar: hide it, and always be able to give it back.
mod guard;
mod system;
mod watcher;

use doca_types::{Side, Window};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use system::{Latch, Windows};
use windows::Win32::UI::Shell::{ABS_ALWAYSONTOP, ABS_AUTOHIDE};

/// What `hide` and `restore` ask of Windows; in tests, a fake system.
trait TaskbarSystem {
    /// The main taskbar and the ones on other monitors. Empty if Explorer isn't running.
    fn bars(&self) -> Vec<Window>;
    /// The `ABS_*` bits, or `None` if Explorer doesn't answer.
    fn state(&self) -> Option<u32>;
    fn set_state(&self, state: u32);
    /// Only asks, without waiting for Explorer. False if the request wasn't even accepted.
    fn show(&self, bar: Window, sim: bool) -> bool;
    fn visible(&self, bar: Window) -> bool;
    fn wait_until(&self);
}

/// Taskbar visible and without auto-hide, for when the note says nothing usable.
const DEFAULT_ONE: u32 = 0;

/// Notes the current state on disk and only then hides the taskbar on all monitors. On error, the taskbar stayed as it
/// was or was given back.
pub fn hide() -> Result<(), String> {
    let file = file().ok_or("sem LOCALAPPDATA para anotar o estado da barra")?;
    let _latch = Latch::take_hold().ok_or("a barra está sendo mexida por outro processo da Doca")?;
    hide_with(&Windows, &file)
}

/// Gives back what the note says and deletes it. With no note, does nothing. Can be called again.
pub fn restore() {
    let Some(file) = file() else { return };
    if !pending_in(&file) {
        return;
    }
    let Some(_latch) = Latch::take_hold() else { return };
    // Failed: the note is still there, `pending` says so and the guard or the next run tries again.
    let _ = restore_with(&Windows, &file);
}

/// A note exists: the taskbar is ours to give back.
pub fn pending() -> bool {
    file().is_some_and(|a| pending_in(&a))
}

/// Starts the guard process (`exe --guarda <pid>`), outside this process's tree.
pub fn start_guard() -> Result<(), String> {
    guard::start_up()
}

/// What the guard process does: waits for `pid` to end and gives the taskbar back.
pub fn keep(pid: u32) {
    guard::wait_and_restore(pid, guard::creation_in_arguments(std::env::args()), || {
        restore();
        !pending()
    });
}

/// Reserves `thickness` physical pixels on that side of the window's monitor, for maximized windows.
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
    // Right after Explorer restarts, the taskbar may take a moment to respond.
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
        // Always asks, even if it already looks visible: an async "hide" may still be queued.
        let bars = s.bars();
        for &b in &bars {
            s.show(b, true);
        }
        if s.state().is_some() {
            s.set_state(target);
        }
        s.wait_until();
        // The same taskbars as before: if Explorer restarted midway, the request went to the old ones.
        let given_back = !bars.is_empty() && s.bars() == bars && bars.iter().all(|&b| s.visible(b)) && s.state().is_some_and(|e| (e ^ target) & ABS_AUTOHIDE == 0);
        if given_back {
            // If the read failed, the taskbar is back, but the preference is still in the file.
            read_result?;
            return std::fs::remove_file(file).map_err(|e| format!("não deu para apagar a anotação: {e}"));
        }
    }
    Err("a barra ainda não voltou; a anotação foi mantida".into())
}

/// `None` with no note; the default if it is corrupted; error if it exists and couldn't be read.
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
