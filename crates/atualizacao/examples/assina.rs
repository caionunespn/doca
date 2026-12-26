//! Para quem publica a Doca; veja `instalador/publicar.sh`.
//! `assina gerar <chave>` cria o par, sem nunca passar por cima de uma chave que já existe.
//! `assina publicar <chave> <versão> <instalador>` escreve o `atualizacao.txt` na saída.
use doca_atualizacao::{assinatura, de_hexa, em_hexa, Nova, Versao};
use std::io::Write;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["gerar", chave] => {
            let (privada, publica) = assinatura::gerar()?;
            let mut f = std::fs::File::create_new(chave).map_err(|e| format!("{chave}: {e}"))?;
            f.write_all(em_hexa(&privada).as_bytes()).map_err(|e| e.to_string())?;
            println!("{}", em_hexa(&publica));
        }
        ["publicar", chave, versao, instalador] => {
            let privada = std::fs::read_to_string(chave).map_err(|e| format!("{chave}: {e}"))?;
            let privada = de_hexa(privada.trim()).ok_or("a chave está estragada")?;
            // Assinada com outra, todas as Docas a recusariam.
            if em_hexa(privada.get(..64).unwrap_or_default()) != include_str!("../src/chave.pub").trim() {
                return Err("esta chave não é a que a Doca conhece".into());
            }
            print!("{}", Nova::publicar(Versao::ler(versao).ok_or("versão inválida")?, instalador.as_ref(), &privada)?);
        }
        _ => return Err("uso: assina gerar <chave> | assina publicar <chave> <versão> <instalador>".into()),
    }
    Ok(())
}
