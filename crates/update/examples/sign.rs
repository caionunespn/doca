//! Para quem publica a Doca; veja `instalador/publicar.sh`.
//! `assina gerar <chave>` cria o par, sem nunca passar por cima de uma chave que já existe.
//! `assina publicar <chave> <versão> <instalador>` escreve o `atualizacao.txt` na saída.
use doca_update::{from_hex, in_hex, signature, NewOne, Version};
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
            let private_key = std::fs::read_to_string(key_id).map_err(|e| format!("{key_id}: {e}"))?;
            let private_key = from_hex(private_key.trim()).ok_or("a chave está estragada")?;
            // Assinada com outra, todas as Docas a recusariam.
            if in_hex(private_key.get(..64).unwrap_or_default()) != include_str!("../src/key.pub").trim() {
                return Err("esta chave não é a que a Doca conhece".into());
            }
            print!("{}", NewOne::publish(Version::read(version).ok_or("versão inválida")?, installer.as_ref(), &private_key)?);
        }
        _ => return Err("uso: assina gerar <chave> | assina publicar <chave> <versão> <instalador>".into()),
    }
    Ok(())
}
