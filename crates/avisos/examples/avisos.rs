//! Cria uma notificação de teste, vê se ela aparece, tira só ela e mede o vigia parado.
//! Das notificações da pessoa sai só a quantidade.
use doca_avisos::Avisos;
use doca_tipos::Aviso;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use windows::core::h;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (envia, listas) = channel();
    let t = Instant::now();
    let avisos = Avisos::novo(move |l| drop(envia.send(l)))?;
    println!("aberto em {:?}", t.elapsed());
    let primeira = listas.recv_timeout(Duration::from_secs(5))?;
    println!(
        "primeira lista em {:?}: {} notificações, {} sem app, {} sem nome, {} sem título",
        t.elapsed(),
        primeira.len(),
        conta(&primeira, |a| a.app.is_empty()),
        conta(&primeira, |a| a.nome.is_empty()),
        conta(&primeira, |a| a.titulo.is_empty())
    );

    let xml = XmlDocument::new()?;
    xml.LoadXml(h!("<toast><visual><binding template='ToastGeneric'><text>teste da Doca</text><text>linha 1</text><text>linha 2</text></binding></visual><audio silent='true'/></toast>"))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetSuppressPopup(true)?;
    let powershell = h!(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe");
    let t = Instant::now();
    ToastNotificationManager::CreateToastNotifierWithId(powershell)?.Show(&toast)?;
    let Some((lista, a)) = espera(&listas, |l| l.iter().find(|a| a.titulo == "teste da Doca").cloned()) else {
        return Err("a de teste não apareceu".into());
    };
    println!(
        "a de teste apareceu em {:?}; na frente: {}; texto certo: {}; app certo: {}; nome: {}; hora: {}",
        t.elapsed(),
        lista[0].id == a.id,
        a.texto == "linha 1\nlinha 2",
        powershell == a.app.as_str(),
        a.nome,
        a.hora
    );

    let t = Instant::now();
    avisos.tirar(a.id);
    let saiu = espera(&listas, |l| l.iter().all(|x| x.id != a.id).then_some(()));
    println!("tirada: {} em {:?}; restam {}", saiu.is_some(), t.elapsed(), saiu.map_or(0, |s| s.0.len()));

    let (c, t) = (cpu(), Instant::now());
    std::thread::sleep(Duration::from_secs(35));
    println!("parado {:?}: {} ms de CPU, {} listas novas", t.elapsed(), (cpu() - c) / 10_000, listas.try_iter().count());
    let t = Instant::now();
    drop(avisos);
    println!("encerrado em {:?}; thread viva: {}", t.elapsed(), listas.try_recv() != Err(std::sync::mpsc::TryRecvError::Disconnected));
    Ok(())
}

fn conta(l: &[Aviso], f: impl Fn(&Aviso) -> bool) -> usize {
    l.iter().filter(|a| f(a)).count()
}

fn espera<T>(listas: &Receiver<Vec<Aviso>>, f: impl Fn(&[Aviso]) -> Option<T>) -> Option<(Vec<Aviso>, T)> {
    let fim = Instant::now() + Duration::from_secs(8);
    while let Ok(l) = listas.recv_timeout(fim.saturating_duration_since(Instant::now())) {
        if let Some(r) = f(&l) {
            return Some((l, r));
        }
    }
    None
}

fn cpu() -> u64 {
    let [mut c, mut s, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut s, &mut k, &mut u) };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    n(k) + n(u)
}
