use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_core::Result;

pub const FIM: u32 = 1;
/// Uma operação do WinRT acabou.
const PRONTO: u32 = 2;
pub const NIVEL: u32 = 4;
pub const DISPOSITIVO: u32 = 8;
pub const SESSAO: u32 = 16;
pub const MIDIA: u32 = 32;
pub const TEMPO: u32 = 64;
pub const BRILHO: u32 = 128;
pub const SEM_FIO: u32 = 256;

/// O que mudou desde a última olhada. Mil eventos iguais ocupam o mesmo bit, então nada se acumula.
#[derive(Default)]
pub struct Sinal(Mutex<u32>, Condvar);

impl Sinal {
    pub fn avisar(&self, bit: u32) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) |= bit;
        self.1.notify_all();
    }
    pub fn acabou(&self) -> bool {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) & FIM != 0
    }
    /// Espera e consome tudo, menos `PRONTO`. Zero se o prazo acabou; `FIM` nunca é consumido.
    pub fn esperar(&self, prazo: Option<Duration>) -> u32 {
        self.consumir(!PRONTO, prazo)
    }
    fn consumir(&self, quais: u32, prazo: Option<Duration>) -> u32 {
        let quais = quais | FIM;
        let mut bits = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let ate = prazo.map(|p| Instant::now() + p);
        while *bits & quais == 0 {
            bits = match ate.map(|a| a.saturating_duration_since(Instant::now())) {
                None => self.1.wait(bits).unwrap_or_else(PoisonError::into_inner),
                Some(Duration::ZERO) => return 0,
                Some(resta) => self.1.wait_timeout(bits, resta).unwrap_or_else(PoisonError::into_inner).0,
            };
        }
        let vieram = *bits & quais;
        *bits &= !quais | FIM;
        vieram
    }
}

/// Falso se o outro programa não responde a tempo ou se o vigia foi solto.
pub fn aguardar(sinal: &Arc<Sinal>, ao_acabar: impl FnOnce(Box<dyn FnOnce() + Send>) -> Result<()>) -> bool {
    let (envia, recebe) = channel();
    let dele = sinal.clone();
    let registro = ao_acabar(Box::new(move || {
        let _ = envia.send(());
        dele.avisar(PRONTO);
    }));
    let ate = Instant::now() + Duration::from_secs(3);
    while registro.is_ok() {
        // O bit pode ser de uma operação anterior, da qual já se desistiu: quem confirma é o canal.
        if recebe.try_recv().is_ok() {
            return true;
        }
        let bits = sinal.consumir(PRONTO, Some(ate.saturating_duration_since(Instant::now())));
        if bits == 0 || bits & FIM != 0 {
            break;
        }
    }
    false
}

/// O resultado de uma operação do WinRT, como `Option`.
macro_rules! resultado {
    ($sinal:expr, $operacao:expr) => {{
        let operacao = $operacao;
        $crate::sinal::aguardar($sinal, |ao| operacao.when(move |_| ao())).then(|| operacao.GetResults().ok()).flatten()
    }};
}
pub(crate) use resultado;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn eventos_repetidos_viram_um_e_o_fim_fica() {
        let s = Sinal::default();
        (0..1000).for_each(|_| s.avisar(NIVEL));
        s.avisar(PRONTO);
        assert_eq!(s.esperar(None), NIVEL);
        assert_eq!(s.esperar(Some(Duration::ZERO)), 0);
        assert_eq!(s.consumir(PRONTO, None), PRONTO);
        s.avisar(FIM);
        assert_eq!((s.esperar(None), s.esperar(None)), (FIM, FIM));
    }

    #[test]
    fn operacao_pronta_e_vigia_solto() {
        let s = Arc::new(Sinal::default());
        assert!(aguardar(&s, |ao| {
            let _: () = ao();
            Ok(())
        }));
        s.avisar(FIM);
        let mut guardado = None;
        assert!(!aguardar(&s, |ao| {
            let _: () = guardado = Some(ao);
            Ok(())
        }));
    }
}
