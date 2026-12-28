//! Volume por programa, saídas de som, brilho, a música tocando, Wi-Fi e Bluetooth.
mod brilho;
mod musica;
mod sem_fio;
mod sinal;
mod som;

use doca_tipos::{Bluetooth, Controle, Controles, Musica, Volume, Wifi};
use sinal::{Sinal, FIM};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::System::Com::CoIncrementMTAUsage;

/// Pode demorar: chamar fora da thread da interface.
pub fn ler() -> Controles {
    com();
    let l = som::ler();
    Controles {
        saidas: l.saidas,
        entradas: l.entradas,
        programas: l.programas,
        volume: l.volume,
        microfone: l.microfone,
        brilho: brilho::ler(),
        musica: musica::ler(),
        wifi: sem_fio::ler_wifi(&Arc::default()),
        bluetooth: sem_fio::ler_bluetooth(&Arc::default()),
    }
}

/// Pode demorar: chamar fora da thread da interface.
pub fn agir(c: Controle) {
    com();
    // Sem dispositivo, tela ou música não há o que mudar: o vigia conta o estado real.
    match c {
        Controle::Volume(n) => doca_status::definir_volume(n),
        Controle::AlternarMudo => doca_status::alternar_mudo(),
        Controle::UsarSaida(id) => drop(som::usar_saida(&id)),
        Controle::Microfone(n) => som::definir_microfone(n),
        Controle::AlternarMudoMicrofone => som::alternar_mudo_microfone(),
        Controle::CalarMicrofones(sim) => drop(som::calar_microfones(sim)),
        Controle::UsarEntrada(id) => drop(som::usar_entrada(&id)),
        Controle::VolumePrograma(id, n) => drop(som::volume_programa(&id, n)),
        Controle::MudoPrograma(id) => drop(som::mudo_programa(&id)),
        Controle::Brilho(n) => brilho::definir(n),
        Controle::LigarWifi(sim) => sem_fio::ligar_wifi(sim),
        Controle::ConectarWifi(perfil) => sem_fio::conectar_wifi(&perfil),
        Controle::DesconectarWifi => sem_fio::desconectar_wifi(),
        Controle::LigarBluetooth(sim) => sem_fio::ligar_bluetooth(sim),
        // Um fone desligado leva segundos para não responder, e o volume não pode esperar por ele.
        Controle::ConectarBluetooth(id, sim) => drop(std::thread::spawn(move || sem_fio::conectar_bluetooth(&id, sim))),
        Controle::TocarPausar | Controle::Anterior | Controle::Proxima | Controle::IrPara(_) => drop(musica::agir(&c)),
    }
}

/// Gira o volume do programa que tem um destes nomes (AUMID ou caminho do executável), em passos de 2%. Devolve como
/// ficou, ou `None` se ele não está com o som aberto. Pode demorar: chamar fora da thread da interface.
pub fn rodar_programa(nomes: &[String], passos: f32) -> Option<Volume> {
    com();
    som::rodar_programa(nomes, passos).ok().flatten()
}

/// Enquanto existir, `aviso` é chamado (de outra thread) com o estado novo, só quando ele muda.
/// O estado inicial também vem por `aviso`, em partes, conforme cada uma é lida.
/// Soltar espera o aviso em curso acabar, então `aviso` não pode esperar pela thread que solta.
pub struct Vigia {
    partes: Vec<(Arc<Sinal>, JoinHandle<()>)>,
}

pub fn vigiar(aviso: impl Fn(Controles) + Send + 'static) -> Vigia {
    com();
    let quadro = Arc::new(Quadro(Mutex::new((Controles::default(), Instant::now(), Box::new(aviso)))));
    // Cada parte tem a sua thread: um monitor ou um tocador lento não segura o volume.
    let partes: [(&str, fn(&Arc<Sinal>, &Quadro)); 5] = [
        ("doca-som", som::vigiar),
        ("doca-musica", |s, q| musica::vigiar(s, true, |m| q.musica(m))),
        ("doca-brilho", brilho::vigiar),
        ("doca-wifi", sem_fio::vigiar_wifi),
        ("doca-bluetooth", sem_fio::vigiar_bluetooth),
    ];
    let partes = partes.into_iter().filter_map(|(nome, laco)| {
        let quadro = quadro.clone();
        parte(nome, move |sinal| laco(sinal, &quadro))
    });
    Vigia { partes: partes.collect() }
}

fn parte(nome: &str, laco: impl FnOnce(&Arc<Sinal>) + Send + 'static) -> Option<(Arc<Sinal>, JoinHandle<()>)> {
    let sinal = Arc::new(Sinal::default());
    let dela = sinal.clone();
    let thread = std::thread::Builder::new().name(nome.into()).spawn(move || laco(&dela)).ok()?;
    Some((sinal, thread))
}

/// Como o `Vigia`, só da música: soltar espera o aviso em curso acabar.
pub struct VigiaMusica {
    _vigia: Vigia,
}

/// `aviso` é chamado (de outra thread) uma vez no começo e quando muda a música, a capa ou se está tocando.
/// `None` se nada diz o que toca. A posição é a do instante do aviso: mudança só nela não avisa.
pub fn vigiar_musica(aviso: impl Fn(Option<Musica>) + Send + 'static) -> VigiaMusica {
    com();
    let partes = parte("doca-so-musica", |sinal| musica::vigiar(sinal, false, musica::so_ao_mudar(aviso)));
    VigiaMusica { _vigia: Vigia { partes: partes.into_iter().collect() } }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        self.partes.iter().for_each(|(s, _)| s.avisar(FIM));
        // Solto de dentro do aviso, as outras threads podem estar esperando por ele: acabam sozinhas.
        let aqui = std::thread::current().id();
        if self.partes.iter().all(|(_, t)| t.thread().id() != aqui) {
            for (_, t) in self.partes.drain(..) {
                let _ = t.join();
            }
        }
    }
}

/// O último estado avisado, quando a música dele foi medida, e quem recebe.
struct Quadro(Mutex<(Controles, Instant, Box<dyn Fn(Controles) + Send>)>);

impl Quadro {
    fn som(&self, l: som::Leitura) {
        self.trocar(|c, _| {
            let novo = Controles { saidas: l.saidas, entradas: l.entradas, programas: l.programas, volume: l.volume, microfone: l.microfone, ..c.clone() };
            let mudou = *c != novo;
            *c = novo;
            mudou
        });
    }
    fn brilho(&self, brilho: Option<f32>) {
        self.trocar(|c, _| std::mem::replace(&mut c.brilho, brilho) != brilho);
    }
    fn wifi(&self, wifi: Option<Wifi>) {
        self.trocar(|c, _| {
            let era = std::mem::replace(&mut c.wifi, wifi);
            era != c.wifi
        });
    }
    fn bluetooth(&self, bluetooth: Option<Bluetooth>) {
        self.trocar(|c, _| {
            let era = std::mem::replace(&mut c.bluetooth, bluetooth);
            era != c.bluetooth
        });
    }
    fn musica(&self, musica: Option<Musica>) {
        self.trocar(|c, medida| {
            let mudou = musica::mudou(c.musica.as_ref(), musica.as_ref(), medida.elapsed().as_secs_f32());
            if mudou {
                (c.musica, *medida) = (musica, Instant::now());
            }
            mudou
        });
    }
    /// O aviso sai com a trava presa: um de cada vez, e quem espera avisa só o estado mais novo.
    fn trocar(&self, mudar: impl FnOnce(&mut Controles, &mut Instant) -> bool) {
        let mut q = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (estado, medida, aviso) = &mut *q;
        if mudar(estado, medida) {
            let mut agora = estado.clone();
            if let Some(m) = &mut agora.musica {
                m.posicao = musica::adiantada(m, medida.elapsed().as_secs_f32());
            }
            aviso(agora);
        }
    }
}

/// Deixa o COM pronto para qualquer thread do processo, sem mudar o modo da thread de quem chama.
fn com() {
    static UMA_VEZ: std::sync::Once = std::sync::Once::new();
    UMA_VEZ.call_once(|| {
        // Se falhar, as chamadas seguintes devolvem erro e o campo fica vazio.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn avisa_so_quando_muda_e_com_a_posicao_de_agora() {
        let (envia, recebe) = std::sync::mpsc::channel();
        let q = Quadro(Mutex::new((Controles::default(), Instant::now(), Box::new(move |c| drop(envia.send(c))))));
        q.brilho(None);
        q.musica(None);
        assert!(recebe.try_recv().is_err());
        let m = Musica { titulo: "a".into(), artista: String::new(), capa: None, tocando: true, posicao: 10., duracao: 60., pode_voltar: false, pode_avancar: false };
        q.musica(Some(m.clone()));
        assert!((recebe.try_recv().unwrap().musica.unwrap().posicao - 10.).abs() < 0.2);
        q.0.lock().unwrap().1 -= std::time::Duration::from_secs(5);
        q.musica(Some(Musica { posicao: 15.1, ..m }));
        assert!(recebe.try_recv().is_err());
        q.som(som::Leitura { volume: Some(Volume { nivel: 0.5, mudo: false }), ..Default::default() });
        assert!((recebe.try_recv().unwrap().musica.unwrap().posicao - 15.).abs() < 0.2);
        q.som(som::Leitura { volume: Some(Volume { nivel: 0.5, mudo: false }), ..Default::default() });
        assert!(recebe.try_recv().is_err());
    }
}
