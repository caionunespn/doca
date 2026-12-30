//! ECDSA P-256 with SHA-256, via Windows' own cryptography.
use doca_i18n::tf;
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::*;
use windows_core::PCWSTR;

const SIDE: usize = 32;

fn correct(r: NTSTATUS) -> Result<(), String> {
    r.ok().map_err(|e| tf("A criptografia do Windows falhou: {}", &[&e.message()]))
}

struct Key(BCRYPT_KEY_HANDLE);
impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}
impl Key {
    /// `numbers` are the key's, 32 bytes each: x, y and, in the private one, the secret.
    fn open(kind: PCWSTR, magic: u32, numbers: &[u8]) -> Result<Key, String> {
        let bytes = [&magic.to_le_bytes(), &(SIDE as u32).to_le_bytes(), numbers].concat();
        let mut k = BCRYPT_KEY_HANDLE::default();
        correct(unsafe { BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, kind, &mut k, &bytes, 0) })?;
        Ok(Key(k))
    }
}

struct Calc(BCRYPT_HASH_HANDLE);
impl Drop for Calc {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

/// The SHA-256 of everything `de` has.
pub fn digest(de: impl std::io::Read) -> Result<[u8; 32], String> {
    let mut h = BCRYPT_HASH_HANDLE::default();
    correct(unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0) })?;
    let calc = Calc(h);
    crate::fragments(de, |b| correct(unsafe { BCryptHashData(calc.0, b, 0) }))?;
    let mut r = [0; 32];
    correct(unsafe { BCryptFinishHash(calc.0, &mut r, 0) })?;
    Ok(r)
}

pub fn check(public_key: &[u8], info_data: &[u8], signed: &[u8]) -> bool {
    if public_key.len() != 2 * SIDE || signed.len() != 2 * SIDE {
        return false;
    }
    let ok = || -> Result<(), String> {
        let k = Key::open(BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, public_key)?;
        correct(unsafe { BCryptVerifySignature(k.0, None, &digest(info_data)?, signed, BCRYPT_FLAGS(0)) })
    };
    ok().is_ok()
}

/// Only for the publisher.
pub fn sign(private_key: &[u8], info_data: &[u8]) -> Result<Vec<u8>, String> {
    if private_key.len() != 3 * SIDE {
        return Err("a chave não tem o tamanho certo".into());
    }
    let k = Key::open(BCRYPT_ECCPRIVATE_BLOB, BCRYPT_ECDSA_PRIVATE_P256_MAGIC, private_key)?;
    let (mut r, mut n) = (vec![0; 2 * SIDE], 0);
    correct(unsafe { BCryptSignHash(k.0, None, &digest(info_data)?, Some(&mut r), &mut n, BCRYPT_FLAGS(0)) })?;
    Ok(r)
}

/// A new pair: private and public.
pub fn generate() -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut k = BCRYPT_KEY_HANDLE::default();
    correct(unsafe { BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut k, 256, 0) })?;
    let k = Key(k);
    let (mut b, mut n) = (vec![0; 8 + 3 * SIDE], 0);
    correct(unsafe { BCryptFinalizeKeyPair(k.0, 0) })?;
    correct(unsafe { BCryptExportKey(k.0, None, BCRYPT_ECCPRIVATE_BLOB, Some(&mut b), &mut n, 0) })?;
    let private_key = b.split_off(8);
    let public_key = private_key[..2 * SIDE].to_vec();
    Ok((private_key, public_key))
}
