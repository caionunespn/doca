//! Põe o ícone, o nome e a versão do produto no `doca.exe`: quem assina o programa os confere. O recurso é
//! escrito aqui, já no formato final, para não depender do compilador de recursos de cada ferramenta.
use std::path::Path;

fn texto(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn alinhar(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(4), 0);
}

/// Um nó do VERSIONINFO: tamanho, tamanho do valor, tipo, chave, valor e filhos, cada parte alinhada em 4.
fn no(chave: &str, letras: bool, valor: &[u8], filhos: &[Vec<u8>]) -> Vec<u8> {
    let conta = if letras { valor.len() / 2 } else { valor.len() };
    let mut b = vec![0, 0];
    b.extend((conta as u16).to_le_bytes());
    b.extend((letras as u16).to_le_bytes());
    b.extend(texto(chave));
    alinhar(&mut b);
    b.extend(valor);
    for f in filhos {
        alinhar(&mut b);
        b.extend(f);
    }
    let n = (b.len() as u16).to_le_bytes();
    b[..2].copy_from_slice(&n);
    b
}

fn versao(v: &str) -> Vec<u8> {
    let n: Vec<u32> = v.split('.').map(|p| p.parse().expect("versão só com números")).collect();
    let (alto, baixo) = (n[0] << 16 | n[1], n[2] << 16);
    // VS_FIXEDFILEINFO: assinatura, formato, versão do arquivo e do produto, máscara, marcas, Windows, aplicativo.
    let fixo: Vec<u8> = [0xfeef04bd, 0x10000, alto, baixo, alto, baixo, 0x3f, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|d: &u32| d.to_le_bytes()).collect();
    let par = |k: &str, v: &str| no(k, true, &texto(v), &[]);
    let pares = [
        par("CompanyName", "Caio Nunes"),
        par("FileDescription", "Doca"),
        par("FileVersion", v),
        par("InternalName", "doca"),
        par("LegalCopyright", "Caio Nunes, licença MIT"),
        par("OriginalFilename", "doca.exe"),
        par("ProductName", "Doca"),
        par("ProductVersion", v),
    ];
    // Português do Brasil, Unicode.
    let textos = no("StringFileInfo", true, &[], &[no("041604b0", true, &[], &pares)]);
    let lingua = no("VarFileInfo", true, &[], &[no("Translation", false, &[0x16, 0x04, 0xb0, 0x04], &[])]);
    no("VS_VERSION_INFO", false, &fixo, &[textos, lingua])
}

/// Um item de arquivo `.res`, com tipo e nome por número.
fn recurso(tipo: u16, nome: u16, lingua: u16, dados: &[u8]) -> Vec<u8> {
    let mut b: Vec<u8> = [dados.len() as u32, 32].iter().flat_map(|n| n.to_le_bytes()).collect();
    b.extend([0xffff, tipo, 0xffff, nome, 0, 0, 0x30, lingua, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()));
    b.extend(dados);
    alinhar(&mut b);
    b
}

/// O `.ico` vira um recurso por imagem (3 é RT_ICON) e a lista delas (14 é RT_GROUP_ICON), que troca o lugar no
/// arquivo pelo número do recurso.
fn icone(ico: &[u8]) -> Vec<u8> {
    let numero = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().expect("quatro bytes")) as usize;
    let mut lista = ico[..6].to_vec();
    let mut b = Vec::new();
    for (n, item) in (1..=u16::from_le_bytes([ico[4], ico[5]])).zip((6..).step_by(16)) {
        let (tamanho, lugar) = (numero(item + 8), numero(item + 12));
        b.extend(recurso(3, n, 0, &ico[lugar..lugar + tamanho]));
        lista.extend(&ico[item..item + 12]);
        lista.extend(n.to_le_bytes());
    }
    b.extend(recurso(14, 1, 0, &lista));
    b
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../instalador/doca.ico");
    let saida = std::env::var("OUT_DIR").expect("o cargo define OUT_DIR");
    let arquivo = Path::new(&saida).join("doca.res");
    // Todo `.res` começa com um item vazio; 16 é RT_VERSION.
    let ico = std::fs::read("../../instalador/doca.ico").expect("falta instalador/doca.ico");
    let conteudo = [recurso(0, 0, 0, &[]), icone(&ico), recurso(16, 1, 0x416, &versao(env!("CARGO_PKG_VERSION")))].concat();
    std::fs::write(&arquivo, conteudo).expect("não deu para escrever os recursos");
    println!("cargo::rustc-link-arg-bins={}", arquivo.display());
}
