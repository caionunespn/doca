//! Procura, confere e instala uma versão nova. É a única parte da Doca que usa a internet, e só fala com o GitHub.
//!
//! Cada versão publicada tem um `atualizacao.txt` assinado com a chave de quem a publica, que nunca sai do
//! computador dessa pessoa. Quem tomar a conta do GitHub não consegue fazer a Doca instalar outra coisa.
mod network;
pub mod signature;

use doca_i18n::{t, tf};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// O par desta fica só com quem publica. Trocá-la deixa para trás todas as Docas já instaladas.
const KEY_ID: &str = include_str!("key.pub");
const REPOSITORY: &str = "/caionunespn/doca/releases";
/// Folga grande sobre os poucos megabytes de hoje.
const LARGER: u64 = 200 << 20;

/// Só números: o texto dela vira nome de arquivo e endereço.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn read(s: &str) -> Option<Version> {
        let mut pieces = s.split('.').map(|p| p.parse().ok().filter(|n: &u32| n.to_string() == p));
        let v = [pieces.next()??, pieces.next()??, pieces.next()??];
        pieces.next().is_none().then_some(Version(v))
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// O que a assinatura garante.
#[derive(Clone, Debug, PartialEq)]
pub struct NewOne {
    pub version: Version,
    size: u64,
    digest: [u8; 32],
}

impl NewOne {
    /// O conteúdo do `atualizacao.txt`: a linha assinada e, na outra, a assinatura.
    pub fn publish(version: Version, installer: &Path, key_id: &[u8]) -> Result<String, String> {
        let file = File::open(installer).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let row = NewOne { version, size, digest: signature::digest(file)? }.row();
        let signed = signature::sign(key_id, row.as_bytes())?;
        Ok(format!("{row}\n{}\n", in_hex(&signed)))
    }
    fn row(&self) -> String {
        format!("Doca {} {} {}", self.version, self.size, in_hex(&self.digest))
    }
    /// `None` se não foi assinado por quem publica, ou se não é exatamente o que `publish` escreve.
    fn read(text: &str, key_id: &str) -> Option<NewOne> {
        let (row, signed) = text.trim_end().split_once('\n')?;
        let row = row.trim_end();
        if !signature::check(&from_hex(key_id.trim())?, row.as_bytes(), &from_hex(signed)?) {
            return None;
        }
        let mut p = row.split(' ');
        (p.next()? == "Doca").then_some(())?;
        let new_one = NewOne { version: Version::read(p.next()?)?, size: p.next()?.parse().ok()?, digest: from_hex(p.next()?)?.try_into().ok()? };
        (new_one.row() == row && new_one.size <= LARGER).then_some(new_one)
    }

    /// Baixa para `folder` e só devolve o instalador se ele for o assinado.
    pub fn download(&self, folder: &Path) -> Result<Installer, String> {
        let name = format!("Doca-Setup-{}.exe", self.version);
        let path = folder.join(&name);
        let disk = |e: std::io::Error| tf("Não deu para guardar o instalador: {}", &[&e]);
        std::fs::create_dir_all(folder).map_err(disk)?;
        network::download(&format!("{REPOSITORY}/download/v{}/{name}", self.version), self.size, &mut File::create(&path).map_err(disk)?)?;
        self.verify(path)
    }
    fn verify(&self, path: PathBuf) -> Result<Installer, String> {
        // Enquanto este ficar aberto, ninguém escreve no arquivo nem o troca por outro.
        let file = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&path).map_err(|e| tf("Não deu para conferir o instalador: {}", &[&e]))?;
        let correct = file.metadata().is_ok_and(|m| m.len() == self.size) && signature::digest(&file)? == self.digest;
        if !correct {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(t("O instalador baixado não é o que foi publicado. Nada foi instalado.").into());
        }
        Ok(Installer { path, _file: file })
    }
}

/// Já conferido.
pub struct Installer {
    path: PathBuf,
    _file: File,
}
impl Installer {
    /// Dando certo não volta: o instalador fecha esta Doca e abre a nova.
    pub fn install(self) -> Result<(), String> {
        let r = std::process::Command::new(&self.path).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).status();
        match r {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(t("O instalador não terminou. A Doca continua na versão de antes.").into()),
            Err(e) => Err(tf("O instalador não abriu: {}", &[&e])),
        }
    }
}

/// A versão publicada, se for mais nova que `current`.
pub fn find_all(current: &str) -> Result<Option<NewOne>, String> {
    let mut text = vec![];
    network::download(&format!("{REPOSITORY}/latest/download/atualizacao.txt"), 1024, &mut text)?;
    let new_one = std::str::from_utf8(&text).ok().and_then(|t| NewOne::read(t, KEY_ID)).ok_or(t("A versão publicada não tem a assinatura certa"))?;
    newer(new_one, Version::read(current).ok_or(t("Esta versão não tem um número válido"))?)
}

/// Uma publicada mais velha que a instalada é um `atualizacao.txt` antigo de volta, e não "em dia".
/// shortcut: o que volta para a mesma versão instalada passa por "em dia"; só uma data assinada e renovada o pegaria.
fn newer(new_one: NewOne, current: Version) -> Result<Option<NewOne>, String> {
    if new_one.version < current {
        return Err(tf("O GitHub oferece a {}, mais antiga que esta", &[&new_one.version]));
    }
    Ok(Some(new_one).filter(|n| n.version > current))
}

pub fn in_hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let s = s.as_bytes();
    s.len().is_multiple_of(2).then(|| s.chunks(2).map(|p| Some(digit(p[0])? << 4 | digit(p[1])?)).collect())?
}

/// Lê tudo, aos pedaços.
fn fragments(mut de: impl Read, mut each: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut b = vec![0; 64 << 10];
    loop {
        match de.read(&mut b).map_err(|e| e.to_string())? {
            0 => return Ok(()),
            n => each(&b[..n])?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_published_one_is_an_error() {
        let new_one = |v| NewOne { version: Version::read(v).unwrap(), size: 1, digest: [0; 32] };
        let current = Version::read("0.11.0").unwrap();
        assert_eq!(newer(new_one("0.11.1"), current), Ok(Some(new_one("0.11.1"))));
        assert_eq!(newer(new_one("0.11.0"), current), Ok(None));
        assert!(newer(new_one("0.10.9"), current).is_err());
    }

    #[test]
    fn versions() {
        let v = |s| Version::read(s);
        assert!(v("0.10.1") > v("0.9.9") && v("1.0.0") > v("0.99.99") && v("0.11.0") == v("0.11.0"));
        for bad_one in ["", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.x", "+1.2.3", "01.2.3", "1.2.3 ", "1..3", "../../1.2.3", "1.2.99999999999"] {
            assert_eq!(v(bad_one), None, "{bad_one}");
        }
        assert_eq!(v("0.11.0").unwrap().to_string(), "0.11.0");
        assert!(v(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn accepts_only_what_the_key_signed() {
        let folder = std::env::temp_dir().join(format!("doca-atualizacao-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("a.exe");
        std::fs::write(&exe, vec![7; 200_000]).unwrap();
        let (key_id, public_key) = signature::generate().unwrap();
        let public_key = in_hex(&public_key);
        let text = NewOne::publish(Version([1, 2, 3]), &exe, &key_id).unwrap();
        let new_one = NewOne::read(&text, &public_key).unwrap();
        assert_eq!((new_one.version, new_one.size), (Version([1, 2, 3]), 200_000));
        assert_eq!(NewOne::read(&text.replace('\n', "\r\n"), &public_key), Some(new_one.clone()));

        // Outra versão, outro tamanho, outro resumo, outra chave, sem assinatura.
        let another = in_hex(&signature::generate().unwrap().1);
        assert_eq!(NewOne::read(&text, &another), None);
        assert_eq!(NewOne::read(&text, KEY_ID), None);
        for (de, dest) in [("1.2.3", "1.2.4"), (" 200000 ", " 200001 "), ("Doca", "doca"), ("\n", "\n00")] {
            let swapped = text.replacen(de, dest, 1);
            assert!(swapped != text && NewOne::read(&swapped, &public_key).is_none(), "{de}");
        }
        assert!(["", "\n", "Doca 1.2.3 1 00\n"].iter().all(|t| NewOne::read(t, &public_key).is_none()));

        // Conferido, o arquivo não pode mais ser trocado; mexido antes, é recusado e apagado.
        let ready = new_one.verify(exe.clone()).unwrap();
        assert!(std::fs::write(&exe, "x").is_err() && std::fs::remove_file(&exe).is_err());
        drop(ready);
        let mut touched = vec![7; 200_000];
        touched[100_000] = 8;
        std::fs::write(&exe, touched).unwrap();
        assert!(new_one.verify(exe.clone()).is_err() && !exe.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_public_key_is_whole() {
        assert_eq!(from_hex(KEY_ID.trim()).map(|c| c.len()), Some(64));
    }

    #[test]
    fn hex() {
        assert_eq!(from_hex("00ff1A"), Some(vec![0, 255, 26]));
        assert!(from_hex("0").is_none() && from_hex("zz").is_none() && from_hex("é").is_none());
    }

    /// Depois de publicar: o que as Docas instaladas vão achar, baixar e aceitar. Não instala.
    #[test]
    #[ignore]
    fn the_published_one_is_accepted() {
        let new_one = find_all("0.10.0").unwrap().unwrap();
        let folder = std::env::temp_dir().join(format!("doca-publicada-{}", std::process::id()));
        drop(new_one.download(&folder).unwrap());
        assert_eq!(find_all(&new_one.version.to_string()), Ok(None));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// `cargo test -p doca-atualizacao -- --ignored`: fala com o GitHub de verdade.
    #[test]
    #[ignore]
    fn downloads_from_github_and_respects_the_limit() {
        let path = format!("{REPOSITORY}/download/v0.11.0/Doca-Setup-0.11.0.exe");
        let mut b = vec![];
        network::download(&path, LARGER, &mut b).unwrap();
        assert!(b.starts_with(b"MZ") && b.len() > 1 << 20);
        assert!(network::download(&path, 1000, &mut vec![]).is_err());
        assert!(network::download(&format!("{REPOSITORY}/download/v0.0.0/nada"), LARGER, &mut vec![]).is_err());
    }
}
