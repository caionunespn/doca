//! Bytes that are erased before going back to Windows.
use std::ops::Deref;
use std::sync::atomic::{compiler_fence, Ordering};

/// The creator reserves the full size up front: growing would leave a copy behind.
pub struct Secret(Vec<u8>);

#[cfg(test)]
thread_local! {
    pub static ZEROED_ONES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Volatile write: the compiler may remove an ordinary one to memory nobody reads again.
pub fn zero_out(b: &mut [u8]) {
    for x in b.iter_mut() {
        unsafe { std::ptr::write_volatile(x, 0) };
    }
    compiler_fence(Ordering::SeqCst);
    #[cfg(test)]
    ZEROED_ONES.set(ZEROED_ONES.get() + b.len());
}

pub fn zero_text(s: String) {
    drop(Secret(s.into_bytes()));
}

impl Secret {
    pub fn fresh(v: Vec<u8>) -> Secret {
        Secret(v)
    }
    pub fn stir(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl Deref for Secret {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        zero_out(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releasing_resets() {
        let mut v = *b"senha inventada";
        zero_out(&mut v);
        assert_eq!(v, [0; 15]);
        let before = ZEROED_ONES.get();
        drop(Secret::fresh(vec![7; 100]));
        zero_text("busca".into());
        assert_eq!(ZEROED_ONES.get() - before, 105);
    }
}
