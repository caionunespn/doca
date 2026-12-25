//! Bytes que são apagados antes de voltar para o Windows.
use std::ops::Deref;
use std::sync::atomic::{compiler_fence, Ordering};

/// Quem cria já reserva o tamanho todo: crescer deixaria uma cópia para trás.
pub struct Segredo(Vec<u8>);

#[cfg(test)]
thread_local! {
    pub static ZERADOS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Escrita volátil: uma comum em memória que ninguém mais lê o compilador pode tirar.
pub fn zerar(b: &mut [u8]) {
    for x in b.iter_mut() {
        unsafe { std::ptr::write_volatile(x, 0) };
    }
    compiler_fence(Ordering::SeqCst);
    #[cfg(test)]
    ZERADOS.set(ZERADOS.get() + b.len());
}

pub fn zerar_texto(s: String) {
    drop(Segredo(s.into_bytes()));
}

impl Segredo {
    pub fn novo(v: Vec<u8>) -> Segredo {
        Segredo(v)
    }
    pub fn mexer(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl Deref for Segredo {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
impl Drop for Segredo {
    fn drop(&mut self) {
        zerar(&mut self.0);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn soltar_zera() {
        let mut v = *b"senha inventada";
        zerar(&mut v);
        assert_eq!(v, [0; 15]);
        let antes = ZERADOS.get();
        drop(Segredo::novo(vec![7; 100]));
        zerar_texto("busca".into());
        assert_eq!(ZERADOS.get() - antes, 105);
    }
}
