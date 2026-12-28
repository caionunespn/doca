//! ECDSA P-256 com SHA-256, pela criptografia do próprio Windows.
use doca_idioma::tf;
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::*;
use windows_core::PCWSTR;

const LADO: usize = 32;

fn certo(r: NTSTATUS) -> Result<(), String> {
    r.ok().map_err(|e| tf("A criptografia do Windows falhou: {}", &[&e.message()]))
}

struct Chave(BCRYPT_KEY_HANDLE);
impl Drop for Chave {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}
impl Chave {
    /// `numeros` são os da chave, de 32 bytes cada: x, y e, na privada, o segredo.
    fn abrir(tipo: PCWSTR, magica: u32, numeros: &[u8]) -> Result<Chave, String> {
        let bytes = [&magica.to_le_bytes(), &(LADO as u32).to_le_bytes(), numeros].concat();
        let mut k = BCRYPT_KEY_HANDLE::default();
        certo(unsafe { BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, tipo, &mut k, &bytes, 0) })?;
        Ok(Chave(k))
    }
}

struct Conta(BCRYPT_HASH_HANDLE);
impl Drop for Conta {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

/// O SHA-256 de tudo o que `de` tem.
pub fn resumo(de: impl std::io::Read) -> Result<[u8; 32], String> {
    let mut h = BCRYPT_HASH_HANDLE::default();
    certo(unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0) })?;
    let conta = Conta(h);
    crate::pedacos(de, |b| certo(unsafe { BCryptHashData(conta.0, b, 0) }))?;
    let mut r = [0; 32];
    certo(unsafe { BCryptFinishHash(conta.0, &mut r, 0) })?;
    Ok(r)
}

pub fn confere(publica: &[u8], dados: &[u8], assinada: &[u8]) -> bool {
    if publica.len() != 2 * LADO || assinada.len() != 2 * LADO {
        return false;
    }
    let ok = || -> Result<(), String> {
        let k = Chave::abrir(BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, publica)?;
        certo(unsafe { BCryptVerifySignature(k.0, None, &resumo(dados)?, assinada, BCRYPT_FLAGS(0)) })
    };
    ok().is_ok()
}

/// Só para quem publica.
pub fn assinar(privada: &[u8], dados: &[u8]) -> Result<Vec<u8>, String> {
    if privada.len() != 3 * LADO {
        return Err("a chave não tem o tamanho certo".into());
    }
    let k = Chave::abrir(BCRYPT_ECCPRIVATE_BLOB, BCRYPT_ECDSA_PRIVATE_P256_MAGIC, privada)?;
    let (mut r, mut n) = (vec![0; 2 * LADO], 0);
    certo(unsafe { BCryptSignHash(k.0, None, &resumo(dados)?, Some(&mut r), &mut n, BCRYPT_FLAGS(0)) })?;
    Ok(r)
}

/// Um par novo: a privada e a pública.
pub fn gerar() -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut k = BCRYPT_KEY_HANDLE::default();
    certo(unsafe { BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut k, 256, 0) })?;
    let k = Chave(k);
    let (mut b, mut n) = (vec![0; 8 + 3 * LADO], 0);
    certo(unsafe { BCryptFinalizeKeyPair(k.0, 0) })?;
    certo(unsafe { BCryptExportKey(k.0, None, BCRYPT_ECCPRIVATE_BLOB, Some(&mut b), &mut n, 0) })?;
    let privada = b.split_off(8);
    let publica = privada[..2 * LADO].to_vec();
    Ok((privada, publica))
}
