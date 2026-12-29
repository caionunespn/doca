//! Abre uma sessão de som só deste exemplo, tocando silêncio por dois segundos, e gira a roda nela. Não toca em mais nada.
use doca_controls::{read, run_program};
use std::time::Duration;
use windows::Win32::Media::Audio::{eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

fn main() -> windows_core::Result<()> {
    let myself = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let names = [myself.clone()];
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        assert!(!read().programs.iter().any(|p| p.id.eq_ignore_ascii_case(&myself)), "este exemplo já está aberto");
        assert_eq!(run_program(&names, 1.0), None, "sem som aberto não há o que mudar");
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
            println!("{steps} passos: {:?}", run_program(&names, steps));
        }
        let now = read().programs;
        println!("o Windows diz: {:?}", now.iter().find(|p| p.id.eq_ignore_ascii_case(&myself)).map(|p| (p.level, p.muted)));
        println!("os outros programas ficaram como estavam: {}", others(now) == before);
        // O Windows lembra o volume de cada programa.
        run_program(&names, 50.0);
        std::thread::sleep(Duration::from_millis(300));
        c.Stop()?;
    }
    Ok(())
}
