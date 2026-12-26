//! O que a pessoa escolheu, em `%LOCALAPPDATA%\Doca\config.json`.
use doca_tipos::{App, Espaco, Opcoes, PastaLaunchpad};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub fixados: Vec<App>,
    pub opcoes: Opcoes,
    /// As do launchpad.
    pub pastas: Vec<PastaLaunchpad>,
    pub espacos: Vec<Espaco>,
}

pub fn caminho() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Doca").join("config.json"))
}

/// `None` na primeira vez. Um arquivo que não dá para ler é guardado ao lado, para não ser perdido.
pub fn ler(arquivo: &Path) -> Option<Config> {
    let texto = std::fs::read(arquivo).ok()?;
    match serde_json::from_slice(&texto).and_then(|v| serde_json::from_value(atualizar(v))) {
        Ok(c) => Some(c),
        Err(_) => {
            let _ = std::fs::rename(arquivo, arquivo.with_extension("estragado.json"));
            None
        }
    }
}

/// Até a 0.6.0 as duas barras se recolhiam juntas, e até a 0.6.1 subiam juntas. Até a 0.11.1, desligar os copiados
/// era não olhar nada do que se copia: a captura começa desligada para quem fez isso.
fn atualizar(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(o) = v.get_mut("opcoes").and_then(|o| o.as_object_mut()) {
        if let Some(l) = o.get("linha").cloned().filter(|_| !o.contains_key("relogio_linha")) {
            o.insert("relogio_linha".into(), l);
        }
        if let Some(g) = o.get("guardar_copiados").cloned().filter(|_| !o.contains_key("mostrar_captura")) {
            o.insert("mostrar_captura".into(), g);
        }
        let ligada = |n: &str| o.get(n).and_then(|v| v.as_bool()).unwrap_or(false);
        let (esconder, um) = (ligada("esconder_sozinha"), ligada("so_o_primeiro"));
        if (esconder || um) && !o.contains_key("icones") {
            o.insert("icones".into(), if esconder { "Esconder" } else { "Um" }.into());
            o.insert("relogio".into(), "Esconder".into());
        }
    }
    v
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
    let atalhos = pasta.and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten().filter_map(|f| doca_apps::atalho(&f.path())).collect();
    escolher(instalados, atalhos)
}

/// O app instalado vale mais que o atalho para ele, porque o id dele casa com mais janelas.
fn escolher(instalados: &[App], atalhos: Vec<App>) -> Vec<App> {
    let mut v: Vec<App> = instalados.iter().filter(|a| a.id == "Microsoft.Windows.Explorer").cloned().collect();
    for t in atalhos {
        let mesmo = |a: &&App| a.nome.eq_ignore_ascii_case(&t.nome) || matches!((&a.exe, &t.exe), (Some(x), Some(y)) if x.as_os_str().eq_ignore_ascii_case(y.as_os_str()));
        let app = instalados.iter().find(mesmo).cloned().unwrap_or(t);
        if !v.contains(&app) {
            v.push(app);
        }
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;
    use doca_tipos::{JanelaSalva, Juncao, LugarDaJanela, ModoDaJanela, Recolher};

    #[test]
    fn cada_barra_tem_o_seu_modo_tambem_juntas() {
        use Recolher::*;
        for juncao in [Juncao::Nenhuma, Juncao::Direita] {
            for (icones, relogio) in [(Nunca, Um), (Um, Nunca), (Um, Um), (Esconder, Esconder)] {
                let o = Opcoes { icones, relogio, juncao, ..Default::default() };
                assert_eq!((o.modo(false), o.modo(true)), (icones, relogio));
            }
        }
        let o = Opcoes { icones: Esconder, relogio: Nunca, juncao: Juncao::Acima, ..Default::default() };
        assert_eq!((o.modo(false), o.modo(true)), (Um, Nunca));
    }
    fn app(id: &str, nome: &str) -> App {
        App { id: id.into(), nome: nome.into(), exe: None }
    }

    #[test]
    fn vai_e_volta_e_guarda_o_estragado() {
        let pasta = std::env::temp_dir().join(format!("doca-config-{}", std::process::id()));
        let arquivo = pasta.join("config.json");
        assert_eq!(ler(&arquivo), None);
        let c = Config {
            fixados: vec![app("a", "Á")],
            opcoes: Opcoes { tecla_windows: false, ..Default::default() },
            pastas: vec![PastaLaunchpad { nome: "Jogos".into(), apps: vec!["a".into(), "b".into()] }],
            espacos: vec![Espaco {
                id: 1,
                nome: "Espaço 1".into(),
                janelas: vec![JanelaSalva { app: app("a", "Á"), lugar: LugarDaJanela { monitor: "m".into(), x: 0.1, y: 1.0 / 3.0, largura: 0.5, altura: 1.0, modo: ModoDaJanela::Maximizada } }],
            }],
        };
        gravar(&arquivo, &c).unwrap();
        gravar(&arquivo, &c).unwrap();
        assert_eq!(ler(&arquivo), Some(c));
        std::fs::write(&arquivo, r#"{"fixados":[]}"#).unwrap();
        assert_eq!(ler(&arquivo), Some(Config::default()), "um arquivo de antes das opções");
        std::fs::write(&arquivo, r#"{"opcoes":{"guardar_copiados":false}}"#).unwrap();
        assert!(!ler(&arquivo).unwrap().opcoes.mostrar_captura, "quem desligou os copiados não ganha a captura");
        std::fs::write(&arquivo, r#"{"opcoes":{"guardar_copiados":true}}"#).unwrap();
        assert!(ler(&arquivo).unwrap().opcoes.mostrar_captura, "ligada para os outros que vêm de uma versão sem ela");
        std::fs::write(&arquivo, r#"{"opcoes":{"guardar_copiados":false,"mostrar_captura":true}}"#).unwrap();
        assert!(ler(&arquivo).unwrap().opcoes.mostrar_captura, "depois disso, uma não muda a outra");
        for (antes, icones) in [("esconder_sozinha", Recolher::Esconder), ("so_o_primeiro", Recolher::Um)] {
            std::fs::write(&arquivo, format!(r#"{{"opcoes":{{"{antes}":true}}}}"#)).unwrap();
            assert_eq!(ler(&arquivo).unwrap().opcoes, Opcoes { icones, relogio: Recolher::Esconder, ..Default::default() });
        }
        std::fs::write(&arquivo, r#"{"opcoes":{"linha":3}}"#).unwrap();
        assert_eq!(ler(&arquivo).unwrap().opcoes, Opcoes { linha: 3, relogio_linha: 3, ..Default::default() });
        std::fs::write(&arquivo, "{").unwrap();
        assert_eq!(ler(&arquivo), None);
        assert!(pasta.join("config.estragado.json").exists());
        std::fs::remove_dir_all(pasta).unwrap();
    }

    #[test]
    fn explorador_primeiro_e_depois_os_atalhos() {
        let com_exe = |id: &str, nome: &str, exe: &str| App { exe: Some(exe.into()), ..app(id, nome) };
        let todos = [app("e", "Edge"), app("x", "Outro"), com_exe("Microsoft.Windows.Explorer", "Explorador", r"C:\explorer.exe")];
        let atalhos = vec![com_exe("1", "edge", r"C:\e.exe"), com_exe("2", "File Explorer", r"C:\Explorer.exe"), com_exe("3", "Solto", r"C:\s.exe")];
        let ids: Vec<_> = escolher(&todos, atalhos).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["Microsoft.Windows.Explorer", "e", "3"]);
    }
}
