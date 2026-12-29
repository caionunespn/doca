//! Mostra o estado e testa o vigia. `status 65` vigia por 65 s, o bastante para ver o minuto virar.
use doca_status::{read, set_volume, toggle_mute, watch};
use doca_types::{Status, Volume};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Devolve o volume e o mudo originais, também em pânico.
struct GivesBack(Volume);
impl Drop for GivesBack {
    fn drop(&mut self) {
        set_volume(self.0.level);
        if read().volume.is_some_and(|v| v.muted != self.0.muted) {
            toggle_mute();
        }
    }
}

fn cpu() -> Duration {
    let [mut a, mut b, mut kernel_time, mut user_time] = [FILETIME::default(); 4];
    if let Err(e) = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel_time, &mut user_time) } {
        println!("GetProcessTimes: {e}");
    }
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((t(kernel_time) + t(user_time)) * 100)
}

fn measure(name: &str, notices: &Receiver<(Instant, Status)>, arrived: impl Fn(Volume) -> bool, change: impl Fn()) {
    let start = Instant::now();
    change();
    let call = start.elapsed();
    while let Ok((when, s)) = notices.recv_timeout(Duration::from_secs(1)) {
        if s.volume.is_some_and(&arrived) {
            println!("{name}: aviso {:?} depois do pedido (a chamada levou {call:?}), {:?}", when - start, s.volume);
            return;
        }
    }
    panic!("{name}: sem aviso");
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(5);
    for _ in 0..2 {
        let t = Instant::now();
        let s = read();
        println!("{s:?} em {:?}", t.elapsed());
    }
    let (sender, notices) = channel();
    let watcher = watch(move |s| {
        let _ = sender.send((Instant::now(), s));
    });

    // O vigia ainda está se registrando: a primeira medida seria da partida, não do aviso.
    std::thread::sleep(Duration::from_millis(500));
    match read().volume {
        // Tirar do mudo faria barulho para quem está usando o computador.
        Some(v) if v.muted => println!("no mudo: teste de volume pulado"),
        None => println!("sem saída de som"),
        Some(v) => {
            {
                let _gives_back = GivesBack(v);
                let target = if v.level > 0.5 { v.level - 0.02 } else { v.level + 0.02 };
                measure("volume", &notices, |n| (n.level - target).abs() < 0.005, || set_volume(target));
                measure("mudo", &notices, |n| n.muted, toggle_mute);
                measure("volume tira do mudo", &notices, |n| !n.muted, || set_volume(target));
            }
            println!("antes {v:?}, devolvido {:?}", read().volume);
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    while notices.try_recv().is_ok() {}

    println!("vigiando por {seconds} s");
    let (start, before) = (Instant::now(), cpu());
    while let Some(left_over) = Duration::from_secs(seconds).checked_sub(start.elapsed()) {
        if let Ok((_, s)) = notices.recv_timeout(left_over) {
            let on_the_minute = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() % 60_000);
            println!("{on_the_minute} ms depois da virada: {s:?}");
        }
    }
    println!("CPU parado: {:?} em {:?}", cpu() - before, start.elapsed());
    let t = Instant::now();
    drop(watcher);
    println!("vigia encerrado em {:?}, canal fechado: {}", t.elapsed(), notices.recv().is_err());
}
