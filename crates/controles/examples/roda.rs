//! Abre uma sessão de som só deste exemplo, tocando silêncio por dois segundos, e gira a roda nela. Não toca em mais nada.
use doca_controles::{ler, rodar_programa};
use std::time::Duration;
use windows::Win32::Media::Audio::{eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

fn main() -> windows_core::Result<()> {
    let eu = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let nomes = [eu.clone()];
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        assert!(!ler().programas.iter().any(|p| p.id.eq_ignore_ascii_case(&eu)), "este exemplo já está aberto");
        assert_eq!(rodar_programa(&nomes, 1.0), None, "sem som aberto não há o que mudar");
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let formato = c.GetMixFormat()?;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 20_000_000, 0, formato, None)?;
        CoTaskMemFree(Some(formato as _));
        let r: IAudioRenderClient = c.GetService()?;
        let n = c.GetBufferSize()?;
        r.GetBuffer(n)?;
        r.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        c.Start()?;
        let outros = |v: Vec<doca_tipos::SomPrograma>| v.into_iter().filter(|p| !p.id.eq_ignore_ascii_case(&eu)).map(|p| (p.id, p.nivel, p.mudo)).collect::<Vec<_>>();
        let antes = outros(ler().programas);
        for passos in [50.0, -10.0, 5.0] {
            println!("{passos} passos: {:?}", rodar_programa(&nomes, passos));
        }
        let agora = ler().programas;
        println!("o Windows diz: {:?}", agora.iter().find(|p| p.id.eq_ignore_ascii_case(&eu)).map(|p| (p.nivel, p.mudo)));
        println!("os outros programas ficaram como estavam: {}", outros(agora) == antes);
        // O Windows lembra o volume de cada programa.
        rodar_programa(&nomes, 50.0);
        std::thread::sleep(Duration::from_millis(300));
        c.Stop()?;
    }
    Ok(())
}
