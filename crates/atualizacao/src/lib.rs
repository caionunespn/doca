//! Procura, confere e instala uma versão nova. É a única parte da Doca que usa a internet, e só fala com o GitHub.
//!
//! Cada versão publicada tem um `atualizacao.txt` assinado com a chave de quem a publica, que nunca sai do
//! computador dessa pessoa. Quem tomar a conta do GitHub não consegue fazer a Doca instalar outra coisa.
pub mod assinatura;
mod rede;

use doca_idioma::{t, tf};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// O par desta fica só com quem publica. Trocá-la deixa para trás todas as Docas já instaladas.
const CHAVE: &str = include_str!("chave.pub");
const REPOSITORIO: &str = "/caionunespn/doca/releases";
/// Folga grande sobre os poucos megabytes de hoje.
const MAIOR: u64 = 200 << 20;

/// Só números: o texto dela vira nome de arquivo e endereço.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Versao([u32; 3]);

impl Versao {
    pub fn ler(s: &str) -> Option<Versao> {
        let mut partes = s.split('.').map(|p| p.parse().ok().filter(|n: &u32| n.to_string() == p));
        let v = [partes.next()??, partes.next()??, partes.next()??];
        partes.next().is_none().then_some(Versao(v))
    }
}
impl fmt::Display for Versao {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// O que a assinatura garante.
#[derive(Clone, Debug, PartialEq)]
pub struct Nova {
    pub versao: Versao,
    tamanho: u64,
    resumo: [u8; 32],
}

impl Nova {
    /// O conteúdo do `atualizacao.txt`: a linha assinada e, na outra, a assinatura.
    pub fn publicar(versao: Versao, instalador: &Path, chave: &[u8]) -> Result<String, String> {
        let arquivo = File::open(instalador).map_err(|e| e.to_string())?;
        let tamanho = arquivo.metadata().map_err(|e| e.to_string())?.len();
        let linha = Nova { versao, tamanho, resumo: assinatura::resumo(arquivo)? }.linha();
        let assinada = assinatura::assinar(chave, linha.as_bytes())?;
        Ok(format!("{linha}\n{}\n", em_hexa(&assinada)))
    }
    fn linha(&self) -> String {
        format!("Doca {} {} {}", self.versao, self.tamanho, em_hexa(&self.resumo))
    }
    /// `None` se não foi assinado por quem publica, ou se não é exatamente o que `publicar` escreve.
    fn ler(texto: &str, chave: &str) -> Option<Nova> {
        let (linha, assinada) = texto.trim_end().split_once('\n')?;
        let linha = linha.trim_end();
        if !assinatura::confere(&de_hexa(chave.trim())?, linha.as_bytes(), &de_hexa(assinada)?) {
            return None;
        }
        let mut p = linha.split(' ');
        (p.next()? == "Doca").then_some(())?;
        let nova = Nova { versao: Versao::ler(p.next()?)?, tamanho: p.next()?.parse().ok()?, resumo: de_hexa(p.next()?)?.try_into().ok()? };
        (nova.linha() == linha && nova.tamanho <= MAIOR).then_some(nova)
    }

    /// Baixa para `pasta` e só devolve o instalador se ele for o assinado.
    pub fn baixar(&self, pasta: &Path) -> Result<Instalador, String> {
        let nome = format!("Doca-Setup-{}.exe", self.versao);
        let caminho = pasta.join(&nome);
        let disco = |e: std::io::Error| tf("Não deu para guardar o instalador: {}", &[&e]);
        std::fs::create_dir_all(pasta).map_err(disco)?;
        rede::baixar(&format!("{REPOSITORIO}/download/v{}/{nome}", self.versao), self.tamanho, &mut File::create(&caminho).map_err(disco)?)?;
        self.conferir(caminho)
    }
    fn conferir(&self, caminho: PathBuf) -> Result<Instalador, String> {
        // Enquanto este ficar aberto, ninguém escreve no arquivo nem o troca por outro.
        let arquivo = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&caminho).map_err(|e| tf("Não deu para conferir o instalador: {}", &[&e]))?;
        let certo = arquivo.metadata().is_ok_and(|m| m.len() == self.tamanho) && assinatura::resumo(&arquivo)? == self.resumo;
        if !certo {
            drop(arquivo);
            let _ = std::fs::remove_file(&caminho);
            return Err(t("O instalador baixado não é o que foi publicado. Nada foi instalado.").into());
        }
        Ok(Instalador { caminho, _arquivo: arquivo })
    }
}

/// Já conferido.
pub struct Instalador {
    caminho: PathBuf,
    _arquivo: File,
}
impl Instalador {
    /// Dando certo não volta: o instalador fecha esta Doca e abre a nova.
    pub fn instalar(self) -> Result<(), String> {
        let r = std::process::Command::new(&self.caminho).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).status();
        match r {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(t("O instalador não terminou. A Doca continua na versão de antes.").into()),
            Err(e) => Err(tf("O instalador não abriu: {}", &[&e])),
        }
    }
}

/// A versão publicada, se for mais nova que `atual`.
pub fn procurar(atual: &str) -> Result<Option<Nova>, String> {
    let mut texto = vec![];
    rede::baixar(&format!("{REPOSITORIO}/latest/download/atualizacao.txt"), 1024, &mut texto)?;
    let nova = std::str::from_utf8(&texto).ok().and_then(|t| Nova::ler(t, CHAVE)).ok_or(t("A versão publicada não tem a assinatura certa"))?;
    mais_nova(nova, Versao::ler(atual).ok_or(t("Esta versão não tem um número válido"))?)
}

/// Uma publicada mais velha que a instalada é um `atualizacao.txt` antigo de volta, e não "em dia".
/// shortcut: o que volta para a mesma versão instalada passa por "em dia"; só uma data assinada e renovada o pegaria.
fn mais_nova(nova: Nova, atual: Versao) -> Result<Option<Nova>, String> {
    if nova.versao < atual {
        return Err(tf("O GitHub oferece a {}, mais antiga que esta", &[&nova.versao]));
    }
    Ok(Some(nova).filter(|n| n.versao > atual))
}

pub fn em_hexa(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn de_hexa(s: &str) -> Option<Vec<u8>> {
    let digito = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let s = s.as_bytes();
    s.len().is_multiple_of(2).then(|| s.chunks(2).map(|p| Some(digito(p[0])? << 4 | digito(p[1])?)).collect())?
}

/// Lê tudo, aos pedaços.
fn pedacos(mut de: impl Read, mut cada: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut b = vec![0; 64 << 10];
    loop {
        match de.read(&mut b).map_err(|e| e.to_string())? {
            0 => return Ok(()),
            n => cada(&b[..n])?,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn publicada_mais_velha_e_erro() {
        let nova = |v| Nova { versao: Versao::ler(v).unwrap(), tamanho: 1, resumo: [0; 32] };
        let atual = Versao::ler("0.11.0").unwrap();
        assert_eq!(mais_nova(nova("0.11.1"), atual), Ok(Some(nova("0.11.1"))));
        assert_eq!(mais_nova(nova("0.11.0"), atual), Ok(None));
        assert!(mais_nova(nova("0.10.9"), atual).is_err());
    }

    #[test]
    fn versoes() {
        let v = |s| Versao::ler(s);
        assert!(v("0.10.1") > v("0.9.9") && v("1.0.0") > v("0.99.99") && v("0.11.0") == v("0.11.0"));
        for ruim in ["", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.x", "+1.2.3", "01.2.3", "1.2.3 ", "1..3", "../../1.2.3", "1.2.99999999999"] {
            assert_eq!(v(ruim), None, "{ruim}");
        }
        assert_eq!(v("0.11.0").unwrap().to_string(), "0.11.0");
        assert!(v(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn so_aceita_o_que_a_chave_assinou() {
        let pasta = std::env::temp_dir().join(format!("doca-atualizacao-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let exe = pasta.join("a.exe");
        std::fs::write(&exe, vec![7; 200_000]).unwrap();
        let (chave, publica) = assinatura::gerar().unwrap();
        let publica = em_hexa(&publica);
        let texto = Nova::publicar(Versao([1, 2, 3]), &exe, &chave).unwrap();
        let nova = Nova::ler(&texto, &publica).unwrap();
        assert_eq!((nova.versao, nova.tamanho), (Versao([1, 2, 3]), 200_000));
        assert_eq!(Nova::ler(&texto.replace('\n', "\r\n"), &publica), Some(nova.clone()));

        // Outra versão, outro tamanho, outro resumo, outra chave, sem assinatura.
        let outra = em_hexa(&assinatura::gerar().unwrap().1);
        assert_eq!(Nova::ler(&texto, &outra), None);
        assert_eq!(Nova::ler(&texto, CHAVE), None);
        for (de, para) in [("1.2.3", "1.2.4"), (" 200000 ", " 200001 "), ("Doca", "doca"), ("\n", "\n00")] {
            let trocado = texto.replacen(de, para, 1);
            assert!(trocado != texto && Nova::ler(&trocado, &publica).is_none(), "{de}");
        }
        assert!(["", "\n", "Doca 1.2.3 1 00\n"].iter().all(|t| Nova::ler(t, &publica).is_none()));

        // Conferido, o arquivo não pode mais ser trocado; mexido antes, é recusado e apagado.
        let pronto = nova.conferir(exe.clone()).unwrap();
        assert!(std::fs::write(&exe, "x").is_err() && std::fs::remove_file(&exe).is_err());
        drop(pronto);
        let mut mexido = vec![7; 200_000];
        mexido[100_000] = 8;
        std::fs::write(&exe, mexido).unwrap();
        assert!(nova.conferir(exe.clone()).is_err() && !exe.exists());
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn a_chave_publica_esta_inteira() {
        assert_eq!(de_hexa(CHAVE.trim()).map(|c| c.len()), Some(64));
    }

    #[test]
    fn hexa() {
        assert_eq!(de_hexa("00ff1A"), Some(vec![0, 255, 26]));
        assert!(de_hexa("0").is_none() && de_hexa("zz").is_none() && de_hexa("é").is_none());
    }

    /// Depois de publicar: o que as Docas instaladas vão achar, baixar e aceitar. Não instala.
    #[test]
    #[ignore]
    fn a_publicada_e_aceita() {
        let nova = procurar("0.10.0").unwrap().unwrap();
        let pasta = std::env::temp_dir().join(format!("doca-publicada-{}", std::process::id()));
        drop(nova.baixar(&pasta).unwrap());
        assert_eq!(procurar(&nova.versao.to_string()), Ok(None));
        std::fs::remove_dir_all(pasta).unwrap();
    }

    /// `cargo test -p doca-atualizacao -- --ignored`: fala com o GitHub de verdade.
    #[test]
    #[ignore]
    fn baixa_do_github_e_respeita_o_limite() {
        let caminho = format!("{REPOSITORIO}/download/v0.11.0/Doca-Setup-0.11.0.exe");
        let mut b = vec![];
        rede::baixar(&caminho, MAIOR, &mut b).unwrap();
        assert!(b.starts_with(b"MZ") && b.len() > 1 << 20);
        assert!(rede::baixar(&caminho, 1000, &mut vec![]).is_err());
        assert!(rede::baixar(&format!("{REPOSITORIO}/download/v0.0.0/nada"), MAIOR, &mut vec![]).is_err());
    }
}
