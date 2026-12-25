//! Mostra o estado e testa o vigia. `status 65` vigia por 65 s, o bastante para ver o minuto virar.
use doca_status::{alternar_mudo, definir_volume, ler, vigiar};
use doca_tipos::{Status, Volume};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Devolve o volume e o mudo originais, também em pânico.
struct Devolve(Volume);
impl Drop for Devolve {
    fn drop(&mut self) {
        definir_volume(self.0.nivel);
        if ler().volume.is_some_and(|v| v.mudo != self.0.mudo) {
            alternar_mudo();
        }
    }
}

fn cpu() -> Duration {
    let [mut a, mut b, mut nucleo, mut usuario] = [FILETIME::default(); 4];
    if let Err(e) = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut nucleo, &mut usuario) } {
        println!("GetProcessTimes: {e}");
    }
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((t(nucleo) + t(usuario)) * 100)
}

fn medir(nome: &str, avisos: &Receiver<(Instant, Status)>, chegou: impl Fn(Volume) -> bool, mudar: impl Fn()) {
    let inicio = Instant::now();
    mudar();
    let chamada = inicio.elapsed();
    while let Ok((quando, s)) = avisos.recv_timeout(Duration::from_secs(1)) {
        if s.volume.is_some_and(&chegou) {
            println!("{nome}: aviso {:?} depois do pedido (a chamada levou {chamada:?}), {:?}", quando - inicio, s.volume);
            return;
        }
    }
    panic!("{nome}: sem aviso");
}

fn main() {
    let segundos = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(5);
    for _ in 0..2 {
        let t = Instant::now();
        let s = ler();
        println!("{s:?} em {:?}", t.elapsed());
    }
    let (envia, avisos) = channel();
    let vigia = vigiar(move |s| {
        let _ = envia.send((Instant::now(), s));
    });

    // O vigia ainda está se registrando: a primeira medida seria da partida, não do aviso.
    std::thread::sleep(Duration::from_millis(500));
    match ler().volume {
        // Tirar do mudo faria barulho para quem está usando o computador.
        Some(v) if v.mudo => println!("no mudo: teste de volume pulado"),
        None => println!("sem saída de som"),
        Some(v) => {
            {
                let _devolve = Devolve(v);
                let alvo = if v.nivel > 0.5 { v.nivel - 0.02 } else { v.nivel + 0.02 };
                medir("volume", &avisos, |n| (n.nivel - alvo).abs() < 0.005, || definir_volume(alvo));
                medir("mudo", &avisos, |n| n.mudo, alternar_mudo);
                medir("volume tira do mudo", &avisos, |n| !n.mudo, || definir_volume(alvo));
            }
            println!("antes {v:?}, devolvido {:?}", ler().volume);
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    while avisos.try_recv().is_ok() {}

    println!("vigiando por {segundos} s");
    let (inicio, antes) = (Instant::now(), cpu());
    while let Some(resta) = Duration::from_secs(segundos).checked_sub(inicio.elapsed()) {
        if let Ok((_, s)) = avisos.recv_timeout(resta) {
            let no_minuto = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() % 60_000);
            println!("{no_minuto} ms depois da virada: {s:?}");
        }
    }
    println!("CPU parado: {:?} em {:?}", cpu() - antes, inicio.elapsed());
    let t = Instant::now();
    drop(vigia);
    println!("vigia encerrado em {:?}, canal fechado: {}", t.elapsed(), avisos.recv().is_err());
}
