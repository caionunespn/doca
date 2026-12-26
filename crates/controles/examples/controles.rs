//! Confere tudo no Windows de verdade. Só imprime quantidades: nada de nomes de programas, dispositivos ou músicas.
//! Com `musica`, confere só ela, sem pedir nada a tocador nenhum nem mexer em som e brilho.
//! Muda volume geral e brilho em 2 pontos e devolve; o resto mexe só no som e na música do próprio exemplo.
#![allow(clippy::zombie_processes)]
use doca_controles::{agir, ler, vigiar, vigiar_musica};
use doca_tipos::{Controle, Controles, SomPrograma};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Gerente;
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsTimelineProperties};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Media::Audio::{waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_MAPPER};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows_core::{h, w, Result};

const EU: &str = "Doca.ExemploControles";

type Avisos = Receiver<(Instant, Controles)>;

/// Espera um aviso que sirva, e diz quanto demorou desde `desde`.
fn esperar(avisos: &Avisos, desde: Instant, serve: impl Fn(&Controles) -> bool) -> Option<f32> {
    let ate = Instant::now() + Duration::from_secs(4);
    while Instant::now() < ate {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        while let Ok((quando, c)) = avisos.recv_timeout(Duration::from_millis(5)) {
            if serve(&c) {
                return Some(quando.saturating_duration_since(desde).as_secs_f32() * 1000.);
            }
        }
    }
    None
}

fn processador() -> f32 {
    let (mut a, mut b, mut nucleo, mut usuario) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut nucleo, &mut usuario) };
    (nucleo.dwLowDateTime + usuario.dwLowDateTime) as f32 / 10_000.
}

fn main() -> Result<()> {
    // O tom toca em outro processo, como o de um programa qualquer, até a entrada dele fechar.
    if std::env::args().nth(1).as_deref() == Some("tom") {
        let _som = Som::tocar();
        let _ = std::io::stdin().read_line(&mut String::new());
        return Ok(());
    }
    unsafe { SetCurrentProcessExplicitAppUserModelID(&windows_core::HSTRING::from(EU))? };
    if std::env::args().nth(1).as_deref() == Some("musica") {
        return so_musica();
    }
    let t = Instant::now();
    let c = ler();
    println!("ler: {:?}", t.elapsed());
    println!("saidas {} (ativas {}, com nome {})", c.saidas.len(), c.saidas.iter().filter(|s| s.ativa).count(), c.saidas.iter().filter(|s| !s.nome.is_empty()).count());
    println!("entradas {} (ativas {}, com nome {})", c.entradas.len(), c.entradas.iter().filter(|s| s.ativa).count(), c.entradas.iter().filter(|s| !s.nome.is_empty()).count());
    println!(
        "programas {} (com icone {}, com nome que nao e o id {})",
        c.programas.len(),
        c.programas.iter().filter(|p| p.icone.is_some()).count(),
        c.programas.iter().filter(|p| p.nome != p.id).count()
    );
    println!(
        "volume {} | microfone {} | brilho {} | musica {} (capa {})",
        c.volume.is_some(),
        c.microfone.is_some(),
        c.brilho.is_some(),
        c.musica.is_some(),
        c.musica.as_ref().is_some_and(|m| m.capa.is_some())
    );

    let lento = Arc::new(AtomicBool::new(false));
    let quantos = Arc::new(AtomicU32::new(0));
    let (envia, avisos) = channel();
    let (l, q) = (lento.clone(), quantos.clone());
    let t = Instant::now();
    let vigia = vigiar(move |c| {
        let quando = Instant::now();
        q.fetch_add(1, SeqCst);
        if l.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = envia.send((quando, c));
    });
    println!("vigiar voltou em {:?}; volume em {:?} ms", t.elapsed(), esperar(&avisos, t, |c| c.volume.is_some()));
    println!("icones todos em {:?} ms", esperar(&avisos, t, |n| n.programas.iter().filter(|p| p.icone.is_some()).count() >= c.programas.iter().filter(|p| p.icone.is_some()).count()));
    std::thread::sleep(Duration::from_secs(1));

    println!("-- som proprio");
    let nasceu = Instant::now();
    let mut som = std::process::Command::new(std::env::current_exe().unwrap_or_default()).arg("tom").stdin(std::process::Stdio::piped()).spawn().expect("o proprio exemplo abre");
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let eu = |c: &Controles| -> Option<SomPrograma> { c.programas.iter().find(|p| p.id.eq_ignore_ascii_case(&exe)).cloned() };
    println!("apareceu em {:?} ms", esperar(&avisos, nasceu, |c| eu(c).is_some()));
    let Some(antes) = eu(&ler()) else { panic!("o som do exemplo nao apareceu") };
    for n in [0.3, 0.6] {
        let t = Instant::now();
        agir(Controle::VolumePrograma(exe.clone(), n));
        let chamada = t.elapsed();
        println!("volume {n}: aviso {:?} ms, chamada {chamada:?}", esperar(&avisos, t, |c| eu(c).is_some_and(|p| (p.nivel - n).abs() < 0.001)));
    }
    agir(Controle::MudoPrograma(exe.clone()));
    println!("mudo {:?} ms", esperar(&avisos, Instant::now(), |c| eu(c).is_some_and(|p| p.mudo)));
    agir(Controle::VolumePrograma(exe.clone(), 0.5));
    println!("mexer tira do mudo {:?} ms", esperar(&avisos, Instant::now(), |c| eu(c).is_some_and(|p| !p.mudo)));
    lento.store(true, SeqCst);
    let (n0, t) = (quantos.load(SeqCst), Instant::now());
    (1..=200).for_each(|i| agir(Controle::VolumePrograma(exe.clone(), i as f32 / 400. + 0.25)));
    let (durou, fim) = (t.elapsed(), Instant::now());
    let ultimo = esperar(&avisos, fim, |c| eu(c).is_some_and(|p| (p.nivel - 0.75).abs() < 0.001));
    println!("200 mudancas em {durou:?} com aviso lento: {} avisos, o ultimo {ultimo:?} ms depois da ultima", quantos.load(SeqCst) - n0);
    lento.store(false, SeqCst);
    agir(Controle::VolumePrograma(exe.clone(), antes.nivel));

    println!("-- devolvendo o que e da pessoa");
    if let Some(v) = c.volume.filter(|v| !v.mudo) {
        let outro = if v.nivel > 0.5 { v.nivel - 0.02 } else { v.nivel + 0.02 };
        let t = Instant::now();
        agir(Controle::Volume(outro));
        let foi = esperar(&avisos, t, |c| c.volume.is_some_and(|x| (x.nivel - outro).abs() < 0.005));
        agir(Controle::Volume(v.nivel));
        println!("volume geral {foi:?} ms, devolvido {}", ler().volume.is_some_and(|x| (x.nivel - v.nivel).abs() < 0.005));
    } else {
        println!("volume geral pulado: mudo ou sem saida");
    }
    // No mudo, `agir` tiraria do mudo: o nível é mexido por fora, só para ver o aviso.
    if let Some(v) = c.volume.filter(|v| v.mudo) {
        let geral: IAudioEndpointVolume = unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?
        };
        let outro = if v.nivel > 0.5 { v.nivel - 0.02 } else { v.nivel + 0.02 };
        let t = Instant::now();
        unsafe { geral.SetMasterVolumeLevelScalar(outro, std::ptr::null())? };
        let foi = esperar(&avisos, t, |c| c.volume.is_some_and(|x| (x.nivel - outro).abs() < 0.005));
        unsafe { geral.SetMasterVolumeLevelScalar(v.nivel, std::ptr::null())? };
        println!("volume geral, no mudo: {foi:?} ms, devolvido {}", ler().volume.is_some_and(|x| x.mudo && (x.nivel - v.nivel).abs() < 0.005));
    }
    if let Some(b) = c.brilho {
        let outro = if b > 0.5 { b - 0.02 } else { b + 0.02 };
        let t = Instant::now();
        agir(Controle::Brilho(outro));
        let chamada = t.elapsed();
        let foi = esperar(&avisos, t, |c| c.brilho.is_some_and(|x| (x - outro).abs() < 0.006));
        agir(Controle::Brilho(b));
        std::thread::sleep(Duration::from_millis(300));
        std::thread::sleep(Duration::from_secs(1));
        println!("brilho {foi:?} ms, chamada {chamada:?}, era {b}, foi a {outro}, ficou {:?}", ler().brilho);
    }
    let padroes = || unsafe {
        let e: Result<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        let id = |papel| e.as_ref().ok().and_then(|e| e.GetDefaultAudioEndpoint(eRender, papel).ok()?.GetId().ok()?.to_string().ok());
        [id(eConsole), id(eMultimedia), id(eCommunications)]
    };
    let antes_padroes = padroes();
    match c.saidas.iter().find(|s| s.ativa) {
        // Se a de chamadas for outra, até escolher a que já está ativa mudaria algo da pessoa.
        Some(s) if antes_padroes.iter().all(|p| p.as_ref() == Some(&s.id)) => {
            agir(Controle::UsarSaida(s.id.clone()));
            agir(Controle::UsarSaida("nao existe".into()));
            println!("saida padrao igual depois de pedir a mesma: {}", padroes() == antes_padroes);
        }
        _ => println!("saida pulada: as padroes sao diferentes"),
    }

    println!("-- musica propria");
    if Gerente::RequestAsync()?.join()?.GetCurrentSession().is_ok() {
        println!("pulada: a pessoa tem uma sessao de musica aberta");
    } else {
        musica(&avisos, &quantos, true)?;
    }

    let (n0, p0) = (quantos.load(SeqCst), processador());
    std::thread::sleep(Duration::from_secs(3));
    println!("parado 3 s: {} avisos, {} ms de processador", quantos.load(SeqCst) - n0, processador() - p0);
    drop(som.stdin.take());
    let _ = som.wait();
    println!("sumiu da lista {:?} ms", esperar(&avisos, Instant::now(), |c| eu(c).is_none()));
    let t = Instant::now();
    drop(vigia);
    println!("soltar {:?}; avisos encerrados {}", t.elapsed(), std::iter::from_fn(|| avisos.recv_timeout(Duration::from_millis(200)).ok()).count() < 1000 && avisos.recv().is_err());
    Ok(())
}

fn so_musica() -> Result<()> {
    let quantos = Arc::new(AtomicU32::new(0));
    let (envia, avisos) = channel();
    let (q, t) = (quantos.clone(), Instant::now());
    let vigia = vigiar_musica(move |m| {
        q.fetch_add(1, SeqCst);
        let _ = envia.send((Instant::now(), Controles { musica: m, ..Default::default() }));
    });
    println!("primeiro aviso {:?} ms", esperar(&avisos, t, |_| true));
    if Gerente::RequestAsync()?.join()?.GetCurrentSession().is_ok() {
        println!("sessao propria pulada: a pessoa tem uma aberta");
    } else {
        musica(&avisos, &quantos, false)?;
    }
    let (n0, p0) = (quantos.load(SeqCst), processador());
    std::thread::sleep(Duration::from_secs(3));
    println!("parado 3 s: {} avisos, {} ms de processador", quantos.load(SeqCst) - n0, processador() - p0);
    let t = Instant::now();
    drop(vigia);
    println!("soltar {:?}", t.elapsed());
    let t = Instant::now();
    drop(vigiar_musica(|_| ()));
    println!("criar e soltar na hora {:?}", t.elapsed());
    Ok(())
}

/// Uma sessão de música deste processo, que só responde a ela mesma.
/// Sem `completo` não confere o pulo de posição, que `vigiar_musica` não avisa, nem os pedidos.
fn musica(avisos: &Avisos, quantos: &AtomicU32, completo: bool) -> Result<()> {
    let janela = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None)? };
    let interop: ISystemMediaTransportControlsInterop = windows_core::factory::<SystemMediaTransportControls, _>()?;
    let s: SystemMediaTransportControls = unsafe { interop.GetForWindow(janela)? };
    let (envia, pedidos) = channel();
    let outro = envia.clone();
    s.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, _>::new(move |_, e: windows_core::Ref<windows::Media::SystemMediaTransportControlsButtonPressedEventArgs>| {
        let _ = envia.send(e.ok()?.Button()?.0 as f32);
        Ok(())
    }))?;
    s.PlaybackPositionChangeRequested(&TypedEventHandler::<SystemMediaTransportControls, _>::new(move |_, e: windows_core::Ref<windows::Media::PlaybackPositionChangeRequestedEventArgs>| {
        let _ = outro.send(1000. + e.ok()?.RequestedPlaybackPosition()?.Duration as f32 / 1e7);
        Ok(())
    }))?;
    s.SetIsPlayEnabled(true)?;
    s.SetIsPauseEnabled(true)?;
    s.SetIsNextEnabled(true)?;
    let tempo = |posicao: i64| {
        let t = SystemMediaTransportControlsTimelineProperties::new()?;
        let segundos = |s: i64| TimeSpan { Duration: s * 10_000_000 };
        t.SetEndTime(segundos(200))?;
        t.SetMaxSeekTime(segundos(200))?;
        t.SetPosition(segundos(posicao))?;
        s.UpdateTimelineProperties(&t)
    };
    let t = Instant::now();
    s.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
    let tela = s.DisplayUpdater()?;
    tela.SetType(MediaPlaybackType::Music)?;
    tela.MusicProperties()?.SetTitle(h!("Titulo do exemplo"))?;
    tela.MusicProperties()?.SetArtist(h!("Artista do exemplo"))?;
    let fluxo = InMemoryRandomAccessStream::new()?;
    let escritor = DataWriter::CreateDataWriter(&fluxo)?;
    escritor.WriteBytes(&bmp(600, 300))?;
    escritor.StoreAsync()?.join()?;
    tela.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&fluxo)?)?;
    tela.Update()?;
    tempo(10)?;
    let minha = |c: &Controles| c.musica.clone().filter(|m| m.titulo == "Titulo do exemplo" && m.artista == "Artista do exemplo");
    println!("titulo {:?} ms", esperar(avisos, t, |c| minha(c).is_some()));
    std::thread::sleep(Duration::from_millis(500));
    let m = ler().musica;
    println!("capa {:?}", m.as_ref().and_then(|m| m.capa.as_ref()).map(|i| (i.largura, i.altura, i.bgra[0], i.bgra[3])));
    println!(
        "posicao {:?} duracao {:?} tocando {:?} voltar {:?} avancar {:?}",
        m.as_ref().map(|m| m.posicao),
        m.as_ref().map(|m| m.duracao),
        m.as_ref().map(|m| m.tocando),
        m.as_ref().map(|m| m.pode_voltar),
        m.as_ref().map(|m| m.pode_avancar)
    );
    let (n0, base) = (quantos.load(SeqCst), Instant::now());
    for i in 1..=4 {
        std::thread::sleep(Duration::from_secs(1).saturating_sub(base.elapsed().saturating_sub(Duration::from_secs(i - 1))));
        tempo(10 + i as i64 + 1)?;
    }
    std::thread::sleep(Duration::from_millis(200));
    println!("4 atualizacoes de posicao: {} avisos", quantos.load(SeqCst) - n0);
    let t = Instant::now();
    tempo(100)?;
    if completo {
        println!("pulo para 100: {:?} ms", esperar(avisos, t, |c| minha(c).is_some_and(|m| (m.posicao - 100.).abs() < 0.5)));
    }
    for c in [Controle::TocarPausar, Controle::Proxima, Controle::IrPara(42.), Controle::IrPara(900.)].into_iter().filter(|_| completo) {
        // Se a pessoa abriu um tocador agora, os pedidos iriam para ele.
        if Gerente::RequestAsync()?.join()?.GetCurrentSession()?.SourceAppUserModelId()? != EU {
            println!("parou: a sessao atual nao e a do exemplo");
            break;
        }
        agir(c.clone());
        println!("{c:?}: chegou {:?} (0 tocar, 1 pausar, 6 proxima, 1000+s ir para)", pedidos.recv_timeout(Duration::from_secs(1)).ok());
    }
    let t = Instant::now();
    s.SetPlaybackStatus(MediaPlaybackStatus::Paused)?;
    println!("pausou {:?} ms", esperar(avisos, t, |c| minha(c).is_some_and(|m| !m.tocando)));
    let t = Instant::now();
    s.SetIsEnabled(false)?;
    println!("musica sumiu {:?} ms", esperar(avisos, t, |c| c.musica.is_none()));
    unsafe { DestroyWindow(janela) }
}

fn bmp(l: i32, a: i32) -> Vec<u8> {
    let mut b = b"BM".to_vec();
    for v in [54 + l * a * 4, 0, 54, 40, l, a, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    b.extend([10, 20, 30, 255].repeat((l * a) as usize));
    b
}

/// Um tom a -72 dB, que ninguém ouve.
struct Som(HWAVEOUT, Box<WAVEHDR>, #[allow(dead_code)] Vec<i16>);

impl Som {
    fn tocar() -> Som {
        let formato = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: 48000, nAvgBytesPerSec: 96000, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let mut onda: Vec<i16> = (0..48000).map(|i| ((i as f32 * 440. * std::f32::consts::TAU / 48000.).sin() * 8.) as i16).collect();
        // Um segundo repetido enquanto o exemplo durar.
        let mut parte = Box::new(WAVEHDR { lpData: windows_core::PSTR(onda.as_mut_ptr() as _), dwBufferLength: 96000, dwFlags: 0x4 | 0x8, dwLoops: 120, ..Default::default() });
        let mut saida = HWAVEOUT::default();
        unsafe {
            let tamanho = size_of::<WAVEHDR>() as u32;
            let r = [waveOutOpen(Some(&mut saida), WAVE_MAPPER, &formato, None, None, CALLBACK_NULL), waveOutPrepareHeader(saida, &mut *parte, tamanho), waveOutWrite(saida, &mut *parte, tamanho)];
            println!("tom aberto: {}", r == [0; 3]);
        }
        Som(saida, parte, onda)
    }
}

impl Drop for Som {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.0);
            waveOutUnprepareHeader(self.0, &mut *self.1, size_of::<WAVEHDR>() as u32);
            waveOutClose(self.0);
        }
    }
}
