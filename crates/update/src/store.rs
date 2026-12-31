//! The store's downloads. The catalog has a key of its own: approving items doesn't allow publishing Docas, nor the
//! other way around.
use crate::{from_hex, in_hex, network, signature};
use doca_i18n::t;

/// The other half never leaves the computer of whoever publishes the store.
const KEY_ID: &str = include_str!("store.pub");
const RELEASES: &str = "/caionunespn/doca-loja/releases";
/// Goes before what is signed, so a signature made for something else is no use here.
const PURPOSE: &[u8] = b"Doca loja\n";
const LARGER: u64 = 1 << 20;

/// The content of `catalogo.assinatura`. Only for the publisher.
pub fn sign(private_key: &[u8], catalog: &[u8]) -> Result<String, String> {
    signature::sign(private_key, &[PURPOSE, catalog].concat()).map(|s| in_hex(&s) + "\n")
}

fn check(catalog: &[u8], signed: &[u8], key_id: &str) -> bool {
    let read = || Some((from_hex(key_id.trim())?, from_hex(std::str::from_utf8(signed).ok()?.trim_end())?));
    read().is_some_and(|(key, signed)| signature::check(&key, &[PURPOSE, catalog].concat(), &signed))
}

/// A catalog and what proves where it came from. Together they can be kept, and checked again later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub catalog: Vec<u8>,
    pub signature: Vec<u8>,
}
impl Signed {
    pub fn is_ours(&self) -> bool {
        nearby().is_some() || check(&self.catalog, &self.signature, KEY_ID)
    }
}

/// Only while developing: a folder made by `loja montar` in place of GitHub.
fn nearby() -> Option<std::path::PathBuf> {
    std::env::var_os("DOCA_LOJA").filter(|_| cfg!(debug_assertions)).map(Into::into)
}

/// The published catalog, already checked.
pub fn catalog() -> Result<Signed, String> {
    if let Some(f) = nearby() {
        return std::fs::read(f.join("catalogo.json")).map(|catalog| Signed { catalog, signature: vec![] }).map_err(|e| e.to_string());
    }
    let get = |name: &str, limit| {
        let mut b = vec![];
        network::download(&format!("{RELEASES}/latest/download/{name}"), limit, &mut b).map(|_| b)
    };
    let (catalog, signed) = (get("catalogo.json", LARGER)?, get("catalogo.assinatura", 1024)?);
    let s = Signed { catalog, signature: signed };
    if !s.is_ours() {
        return Err(t("O catálogo da loja não tem a assinatura certa").into());
    }
    Ok(s)
}

/// An item's file. `id`, `size` and `digest` come from the signed catalog.
pub fn package(release: u32, id: &str, size: u64, digest: &str) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    if let Some(f) = nearby() {
        b = std::fs::read(f.join(format!("{id}.doca"))).map_err(|e| e.to_string())?;
        return matches(&b, size, digest).map(|_| b);
    }
    network::download(&format!("{RELEASES}/download/c{release}/{id}.doca"), size, &mut b)?;
    matches(&b, size, digest)?;
    Ok(b)
}
fn matches(b: &[u8], size: u64, digest: &str) -> Result<(), String> {
    if b.len() as u64 != size || in_hex(&signature::digest(b)?) != digest {
        return Err(t("O item baixado não é o que foi publicado. Nada foi instalado.").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &[u8] = br#"{"numero":1,"itens":[]}"#;

    #[test]
    fn changed_byte_breaks_the_signature() {
        let (private, public) = signature::generate().unwrap();
        let (signed, public) = (sign(&private, CATALOG).unwrap(), in_hex(&public));
        assert!(check(CATALOG, signed.as_bytes(), &public));
        assert!(!check(&CATALOG.to_ascii_uppercase(), signed.as_bytes(), &public));
        for bad in [&b""[..], b"\xff", &signed.as_bytes()[2..]] {
            assert!(!check(CATALOG, bad, &public));
        }
    }

    #[test]
    fn only_the_store_key_signs_the_store() {
        let (private, _) = signature::generate().unwrap();
        let signed = sign(&private, CATALOG).unwrap();
        for key in [&in_hex(&signature::generate().unwrap().1), crate::KEY_ID, ""] {
            assert!(!check(CATALOG, signed.as_bytes(), key));
        }
        assert_ne!(KEY_ID.trim(), crate::KEY_ID.trim());
        assert!(KEY_ID.trim().is_empty() || from_hex(KEY_ID.trim()).is_some_and(|k| k.len() == 64));
    }

    #[test]
    fn signature_is_bound_to_the_store() {
        let (private, public) = signature::generate().unwrap();
        let loose = in_hex(&signature::sign(&private, CATALOG).unwrap());
        assert!(!check(CATALOG, loose.as_bytes(), &in_hex(&public)));
    }

    #[test]
    fn package_must_match_size_and_digest() {
        let digest = in_hex(&signature::digest(&b"item"[..]).unwrap());
        assert!(matches(b"item", 4, &digest).is_ok());
        assert!(matches(b"item", 5, &digest).is_err() && matches(b"itex", 4, &digest).is_err());
    }
}
