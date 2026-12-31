//! For whoever publishes Doca; see `instalador/publicar.sh`.
//! `assina gerar <chave>` creates the pair, never overwriting a key that already exists.
//! `assina publicar <chave> <versão> <instalador>` writes `atualizacao.txt` to the output.
//! `assina loja <chave> <catalogo.json>` writes `catalogo.assinatura` to the output.
use doca_update::{from_hex, in_hex, signature, store, NewOne, Version};
use std::io::Write;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["gerar", key_id] => {
            let (private_key, public_key) = signature::generate()?;
            let mut f = std::fs::File::create_new(key_id).map_err(|e| format!("{key_id}: {e}"))?;
            f.write_all(in_hex(&private_key).as_bytes()).map_err(|e| e.to_string())?;
            println!("{}", in_hex(&public_key));
        }
        ["publicar", key_id, version, installer] => {
            let private_key = open(key_id, include_str!("../src/key.pub"))?;
            print!("{}", NewOne::publish(Version::read(version).ok_or("versão inválida")?, installer.as_ref(), &private_key)?);
        }
        ["loja", key_id, catalog] => {
            let catalog = std::fs::read(catalog).map_err(|e| format!("{catalog}: {e}"))?;
            print!("{}", store::sign(&open(key_id, include_str!("../src/store.pub"))?, &catalog)?);
        }
        _ => return Err("uso: assina gerar <chave> | assina publicar <chave> <versão> <instalador> | assina loja <chave> <catalogo.json>".into()),
    }
    Ok(())
}

/// Signed with another key, every Doca would reject it.
fn open(key_id: &str, public_key: &str) -> Result<Vec<u8>, String> {
    let private_key = std::fs::read_to_string(key_id).map_err(|e| format!("{key_id}: {e}"))?;
    let private_key = from_hex(private_key.trim()).ok_or("a chave está estragada")?;
    if in_hex(private_key.get(..64).unwrap_or_default()) != public_key.trim() {
        return Err("esta chave não é a que a Doca conhece".into());
    }
    Ok(private_key)
}
