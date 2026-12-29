//! The wheel over a program's icon: changes all of its audio sessions at once.
use super::*;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};

/// Changes the volume of the program that has one of these names (AUMID or path) and returns how it ended up, or
/// `None` if it doesn't have audio open. Each step is 2%.
pub fn run_program(names: &[String], steps: f32) -> Result<Option<Volume>> {
    let (_, _, sessions) = lift(&enumerator()?, |_| {})?;
    let its_own: Vec<_> = sessions.iter().filter(|s| belongs(&s.id, names, || unsafe { host(s.control.GetProcessId().ok()?) })).filter_map(|s| Some((s.read()?, &s.volume))).collect();
    // With the same id, they become a single program.
    let Some(was_seen) = group_up(its_own.iter().map(|(l, _)| ReadOne { id: String::new(), ..l.clone() })).pop() else { return Ok(None) };
    let fresh = wheeled(Volume { level: was_seen.level, muted: was_seen.muted }, steps);
    // A session that just closed doesn't stop the others.
    let change = |s: &ISimpleAudioVolume| unsafe { s.SetMasterVolume(fresh.level, std::ptr::null()).and_then(|_| s.SetMute(fresh.muted, std::ptr::null())) };
    let have_changed = its_own.iter().filter(|(_, s)| change(s).is_ok()).count();
    Ok((have_changed > 0).then_some(fresh))
}

/// Going up unmutes; going down doesn't.
fn wheeled(v: Volume, steps: f32) -> Volume {
    Volume { level: (v.level + steps * 0.02).clamp(0.0, 1.0), muted: v.muted && steps <= 0.0 }
}

/// WebView2 plays in a Microsoft process, the same across all programs: what counts is who opened it.
fn belongs(session: &str, names: &[String], host: impl FnOnce() -> Option<String>) -> bool {
    let has = |id: &str| names.iter().any(|n| n.eq_ignore_ascii_case(id));
    has(session) || (webview(session) && host().is_some_and(|h| has(&h)))
}

fn webview(id: &str) -> bool {
    Path::new(id).file_name().is_some_and(|n| n.eq_ignore_ascii_case("msedgewebview2.exe"))
}

/// The first program above this process that isn't WebView2.
fn host(mut process_of: u32) -> Option<String> {
    let country = country().ok()?;
    // The real chain has two or three; the limit is for a reused number that closes a loop.
    for _ in 0..6 {
        process_of = *country.get(&process_of)?;
        let id = program(process_of)?;
        if !webview(&id) {
            return Some(id);
        }
    }
    None
}

fn country() -> Result<HashMap<u32, u32>> {
    unsafe {
        let photo = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut v = HashMap::new();
        let mut has = Process32FirstW(photo, &mut p);
        while has.is_ok() {
            v.insert(p.th32ProcessID, p.th32ParentProcessID);
            has = Process32NextW(photo, &mut p);
        }
        let _ = CloseHandle(photo);
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_program_with_the_session() {
        let names = ["Musica_x!App".to_string(), r"C:\Musica\Musica.exe".into()];
        let lacking = || panic!("only WebView2 needs whoever opened it");
        assert!(belongs("musica_X!app", &names, lacking) && belongs(r"c:\musica\MUSICA.EXE", &names, lacking));
        assert!(!belongs(r"C:\Outra\Musica.exe", &names, lacking) && !belongs(SYSTEM, &names, lacking));
        let web = r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\1\msedgewebview2.exe";
        assert!(belongs(web, &names, || Some(r"C:\Musica\musica.exe".into())));
        assert!(!belongs(web, &names, || Some(r"C:\outro.exe".into())) && !belongs(web, &names, || None));
    }

    #[test]
    fn two_percent_and_mute() {
        let v = |level, muted| Volume { level, muted };
        let near = |a: Volume, b: Volume| (a.level - b.level).abs() < 1e-5 && a.muted == b.muted;
        assert!(near(wheeled(v(0.5, false), 3.0), v(0.56, false)));
        assert!(near(wheeled(v(0.01, false), -1.0), v(0.0, false)) && near(wheeled(v(0.99, false), 5.0), v(1.0, false)));
        assert!(near(wheeled(v(0.5, true), 1.0), v(0.52, false)) && near(wheeled(v(0.5, true), -1.0), v(0.48, true)));
    }

    #[test]
    fn the_parent_of_this_process_shows_up() {
        crate::com();
        assert!(country().unwrap().contains_key(&std::process::id()));
    }
}
