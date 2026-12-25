//! O que a pessoa escolheu, em `%LOCALAPPDATA%\Doca\config.json`.
use doca_tipos::App;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Config {
    pub fixados: Vec<App>,
}

pub fn caminho() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Doca").join("config.json"))
}

/// `None` na primeira vez. Um arquivo que não dá para ler é guardado ao lado, para não ser perdido.
pub fn ler(arquivo: &Path) -> Option<Config> {
    let texto = std::fs::read(arquivo).ok()?;
    match serde_json::from_slice(&texto) {
        Ok(c) => Some(c),
        Err(_) => {
            let _ = std::fs::rename(arquivo, arquivo.with_extension("estragado.json"));
            None
        }
    }
}

pub fn gravar(arquivo: &Path, c: &Config) -> std::io::Result<()> {
    if let Some(pasta) = arquivo.parent() {
        std::fs::create_dir_all(pasta)?;
    }
    let novo = arquivo.with_extension("novo");
    std::fs::write(&novo, serde_json::to_vec_pretty(c)?)?;
    std::fs::rename(novo, arquivo)
}

/// Na primeira vez: o Explorador e o que já estava fixado na barra do Windows.
pub fn iniciais(instalados: &[App]) -> Vec<App> {
    let pasta = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    let atalhos: Vec<String> = pasta
        .and_then(|p| std::fs::read_dir(p).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| Some(f.path().file_stem()?.to_string_lossy().into_owned()))
        .collect();
    escolher(instalados, &atalhos)
}

fn escolher(instalados: &[App], atalhos: &[String]) -> Vec<App> {
    let explorador = |a: &App| a.id == "Microsoft.Windows.Explorer";
    let mut v: Vec<App> = instalados.iter().filter(|a| explorador(a)).cloned().collect();
    v.extend(instalados.iter().filter(|a| !explorador(a) && atalhos.iter().any(|n| n.eq_ignore_ascii_case(&a.nome))).cloned());
    v
}

#[cfg(test)]
mod testes {
    use super::*;
    fn app(id: &str, nome: &str) -> App {
        App { id: id.into(), nome: nome.into(), exe: None }
    }

    #[test]
    fn vai_e_volta_e_guarda_o_estragado() {
        let pasta = std::env::temp_dir().join(format!("doca-config-{}", std::process::id()));
        let arquivo = pasta.join("config.json");
        assert_eq!(ler(&arquivo), None);
        let c = Config { fixados: vec![app("a", "Á")] };
        gravar(&arquivo, &c).unwrap();
        gravar(&arquivo, &c).unwrap();
        assert_eq!(ler(&arquivo), Some(c));
        std::fs::write(&arquivo, "{").unwrap();
        assert_eq!(ler(&arquivo), None);
        assert!(pasta.join("config.estragado.json").exists());
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn explorador_primeiro_e_depois_os_atalhos() {
        let todos = [app("e", "Edge"), app("x", "Outro"), app("Microsoft.Windows.Explorer", "Explorador")];
        let nomes: Vec<_> = escolher(&todos, &["edge".into(), "Sumido".into()]).into_iter().map(|a| a.nome).collect();
        assert_eq!(nomes, ["Explorador", "Edge"]);
    }
}
