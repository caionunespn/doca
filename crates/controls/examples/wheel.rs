//! Opens a sound session just for this example, playing silence for two seconds, and turns the wheel on it. Touches
//! nothing else.
use doca_controls::{read, run_program};
use std::time::Duration;
use windows::Win32::Media::Audio::{eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

fn main() -> windows_core::Result<()> {
    let myself = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let names = [myself.clone()];
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        assert!(!read().programs.iter().any(|p| p.id.eq_ignore_ascii_case(&myself)), "this example is already open");
        assert_eq!(run_program(&names, 1.0), None, "with no sound open there is nothing to change");
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let format_id = c.GetMixFormat()?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 20_000_000, 0, format_id, None)?;
        CoTaskMemFree(Some(format_id as _));
        let r: IAudioRenderClient = c.GetService()?;
        let n = c.GetBufferSize()?;
        r.GetBuffer(n)?;
        r.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        c.Start()?;
        let others = |v: Vec<doca_types::ProgramSound>| v.into_iter().filter(|p| !p.id.eq_ignore_ascii_case(&myself)).map(|p| (p.id, p.level, p.muted)).collect::<Vec<_>>();
        let before = others(read().programs);
        for steps in [50.0, -10.0, 5.0] {
            println!("{steps} steps: {:?}", run_program(&names, steps));
        }
        let now = read().programs;
        println!("Windows says: {:?}", now.iter().find(|p| p.id.eq_ignore_ascii_case(&myself)).map(|p| (p.level, p.muted)));
        println!("the other programs stayed as they were: {}", others(now) == before);
        // Windows remembers each program's volume.
        run_program(&names, 50.0);
        std::thread::sleep(Duration::from_millis(300));
        c.Stop()?;
    }
    Ok(())
}
