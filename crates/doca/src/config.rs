//! What the person chose, in `%LOCALAPPDATA%\Doca\config.json`.
use doca_types::{App, Board, LaunchpadFolder, Options, Space, StoreConfig};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    #[serde(rename = "fixados")]
    pub pinned_apps: Vec<App>,
    #[serde(rename = "opcoes")]
    pub options: Options,
    /// The launchpad's.
    #[serde(rename = "pastas")]
    pub folders: Vec<LaunchpadFolder>,
    #[serde(rename = "espacos")]
    pub spaces: Vec<Space>,
    #[serde(rename = "loja")]
    pub store: StoreConfig,
    /// Where the widgets are.
    #[serde(rename = "blocos")]
    pub blocks: Board,
}

/// Only while developing: a whole Doca apart from the one in use, with its own folder. It takes over nothing.
pub fn apart() -> Option<PathBuf> {
    std::env::var_os("DOCA_TESTE").filter(|_| cfg!(debug_assertions)).map(PathBuf::from)
}

pub fn path() -> Option<PathBuf> {
    if let Some(f) = apart() {
        return Some(f.join("config.json"));
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Doca").join("config.json"))
}

/// `None` the first time. A file that can't be read is kept aside, so it isn't lost.
pub fn read(file: &Path) -> Option<Config> {
    let text = std::fs::read(file).ok()?;
    match serde_json::from_slice(&text).and_then(|v| serde_json::from_value(refresh(v))) {
        Ok(c) => Some(c),
        Err(_) => {
            let _ = std::fs::rename(file, file.with_extension("estragado.json"));
            None
        }
    }
}

/// Someone's file, which stays as it is even when it's no good.
pub fn from_outside(text: &[u8]) -> Option<Config> {
    let v: serde_json::Value = serde_json::from_slice(text).ok()?;
    // Everything has a default: without this, any JSON would erase what the person chose.
    v.get("opcoes")?.as_object()?;
    serde_json::from_value(refresh(v)).ok()
}

/// Up to 0.6.0 the two bars hid together, and up to 0.6.1 they came up together. Up to 0.11.1, turning clips off meant
/// not looking at anything copied: capture starts off for whoever did that.
fn refresh(mut v: serde_json::Value) -> serde_json::Value {
    // From a newer Doca, or touched by hand: loses only itself, not the pinned apps along with it.
    if v.get("loja").is_some_and(|l| StoreConfig::deserialize(l).is_err()) {
        v["loja"] = serde_json::json!({});
    }
    if v.get("blocos").is_some_and(|b| Board::deserialize(b).is_err()) {
        v["blocos"] = serde_json::json!([]);
    }
    if let Some(o) = v.get_mut("opcoes").and_then(|o| o.as_object_mut()) {
        if let Some(l) = o.get("linha").cloned().filter(|_| !o.contains_key("relogio_linha")) {
            o.insert("relogio_linha".into(), l);
        }
        if let Some(g) = o.get("guardar_copiados").cloned().filter(|_| !o.contains_key("mostrar_captura")) {
            o.insert("mostrar_captura".into(), g);
        }
        let turned_on = |n: &str| o.get(n).and_then(|v| v.as_bool()).unwrap_or(false);
        let (hide, one) = (turned_on("esconder_sozinha"), turned_on("so_o_primeiro"));
        if (hide || one) && !o.contains_key("icones") {
            o.insert("icones".into(), if hide { "Esconder" } else { "Um" }.into());
            o.insert("relogio".into(), "Esconder".into());
        }
    }
    v
}

pub fn save(file: &Path, c: &Config) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // The number is so that it doesn't take the place of a file of the person's when exporting.
    let fresh = file.with_extension(format!("{}.novo", std::process::id()));
    std::fs::write(&fresh, serde_json::to_vec_pretty(c)?)?;
    std::fs::rename(fresh, file)
}

/// The first time: Explorer and what was already pinned on the Windows taskbar.
pub fn initial_ones(installed: &[App]) -> Vec<App> {
    let folder = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    let shortcuts = folder.and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten().filter_map(|f| doca_apps::shortcut(&f.path())).collect();
    choose(installed, shortcuts)
}

/// The installed app beats the shortcut to it, because its id matches more windows.
fn choose(installed: &[App], shortcuts: Vec<App>) -> Vec<App> {
    let mut v: Vec<App> = installed.iter().filter(|a| a.id == "Microsoft.Windows.Explorer").cloned().collect();
    for t in shortcuts {
        let the_same = |a: &&App| a.name.eq_ignore_ascii_case(&t.name) || matches!((&a.exe, &t.exe), (Some(x), Some(y)) if x.as_os_str().eq_ignore_ascii_case(y.as_os_str()));
        let app = installed.iter().find(the_same).cloned().unwrap_or(t);
        if !v.contains(&app) {
            v.push(app);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use doca_types::{Collapse, Joint, SavedWindow, WindowMode, WindowPlacement};

    #[test]
    fn each_bar_has_its_mode_even_joined() {
        use Collapse::*;
        for joint in [Joint::Absent, Joint::Right] {
            for (icons, clock) in [(Never, One), (One, Never), (One, One), (Hide, Hide)] {
                let o = Options { icons, clock, joint, ..Default::default() };
                assert_eq!((o.mode(false), o.mode(true)), (icons, clock));
            }
        }
        let o = Options { icons: Hide, clock: Never, joint: Joint::Above, ..Default::default() };
        assert_eq!((o.mode(false), o.mode(true)), (One, Never));
    }
    fn app(id: &str, name: &str) -> App {
        App { id: id.into(), name: name.into(), exe: None }
    }

    #[test]
    fn round_trips_and_keeps_the_broken_one() {
        let folder = std::env::temp_dir().join(format!("doca-config-{}", std::process::id()));
        let file = folder.join("config.json");
        assert_eq!(read(&file), None);
        let c = Config {
            pinned_apps: vec![app("a", "Á")],
            options: Options { windows_key: false, ..Default::default() },
            folders: vec![LaunchpadFolder { name: "Jogos".into(), apps: vec!["a".into(), "b".into()] }],
            spaces: vec![Space {
                id: 1,
                name: "Espaço 1".into(),
                windows: vec![SavedWindow { app: app("a", "Á"), placement: WindowPlacement { monitor: "m".into(), x: 0.1, y: 1.0 / 3.0, width: 0.5, height: 1.0, mode: WindowMode::Maximized } }],
            }],
            ..Default::default()
        };
        save(&file, &c).unwrap();
        save(&file, &c).unwrap();
        assert_eq!(read(&file), Some(c));
        std::fs::write(&file, r#"{"fixados":[]}"#).unwrap();
        assert_eq!(read(&file), Some(Config::default()), "a file from before the options");
        std::fs::write(&file, r#"{"opcoes":{"guardar_copiados":false}}"#).unwrap();
        assert!(!read(&file).unwrap().options.show_capture, "whoever turned off clips doesn't get the capture");
        std::fs::write(&file, r#"{"opcoes":{"guardar_copiados":true}}"#).unwrap();
        assert!(read(&file).unwrap().options.show_capture, "on for others coming from a version without it");
        std::fs::write(&file, r#"{"opcoes":{"guardar_copiados":false,"mostrar_captura":true}}"#).unwrap();
        assert!(read(&file).unwrap().options.show_capture, "after that, one doesn't change the other");
        for (before, icons) in [("esconder_sozinha", Collapse::Hide), ("so_o_primeiro", Collapse::One)] {
            std::fs::write(&file, format!(r#"{{"opcoes":{{"{before}":true}}}}"#)).unwrap();
            assert_eq!(read(&file).unwrap().options, Options { icons, clock: Collapse::Hide, ..Default::default() });
        }
        std::fs::write(&file, r#"{"opcoes":{"linha":3}}"#).unwrap();
        assert_eq!(read(&file).unwrap().options, Options { row: 3, clock_row: 3, ..Default::default() });
        assert_eq!(from_outside(br#"{"a":1}"#), None);
        assert_eq!(from_outside(b"{"), None);
        assert!(from_outside(br#"{"opcoes":{"guardar_copiados":false}}"#).is_some_and(|c| !c.options.show_capture));
        std::fs::write(&file, "{").unwrap();
        assert_eq!(read(&file), None);
        assert!(folder.join("config.estragado.json").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_store_does_not_lose_the_rest() {
        let c = |rest: &str| from_outside(format!(r#"{{"opcoes":{{"tamanho":80}},{rest}}}"#).as_bytes()).unwrap();
        for bad in [r#""loja":3"#, r#""loja":{"widgets":[{"chave":"x"}]}"#, r#""blocos":{}"#, r#""blocos":[{"chave":2,"lugar":"Longe"}]"#] {
            let c = c(bad);
            assert_eq!((c.options.size, c.store, c.blocks), (80, StoreConfig::default(), Board::default()), "{bad}");
        }
        let good = c(r#""loja":{"tema":"sangue","widgets":[{"chave":2,"item":"mes"}],"ultimo_catalogo":7}"#);
        assert_eq!((good.store.theme.as_deref(), good.store.widgets.len(), good.store.last_catalog), (Some("sangue"), 1, 7));
    }

    #[test]
    fn explorer_first_and_then_the_shortcuts() {
        let with_exe = |id: &str, name: &str, exe: &str| App { exe: Some(exe.into()), ..app(id, name) };
        let everything = [app("e", "Edge"), app("x", "Outro"), with_exe("Microsoft.Windows.Explorer", "Explorador", r"C:\explorer.exe")];
        let shortcuts = vec![with_exe("1", "edge", r"C:\e.exe"), with_exe("2", "File Explorer", r"C:\Explorer.exe"), with_exe("3", "Solto", r"C:\s.exe")];
        let ids: Vec<_> = choose(&everything, shortcuts).into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["Microsoft.Windows.Explorer", "e", "3"]);
    }

    /// Written by 0.13, with every value each option had: the names on disk are the ones people already have.
    #[test]
    fn a_file_from_0_13_reads_and_writes_the_same() {
        use doca_types::*;
        /// Everything the old file had, with the same names. What came later may be there too.
        fn holds(now: &serde_json::Value, old: &serde_json::Value) -> bool {
            match (now, old) {
                (serde_json::Value::Object(n), serde_json::Value::Object(o)) => o.iter().all(|(k, v)| n.get(k).is_some_and(|x| holds(x, v))),
                _ => now == old,
            }
        }
        fn same<T: Serialize + serde::de::DeserializeOwned>(all: &serde_json::Value, key: &str) {
            let v = &all[key];
            assert!(!v.is_null(), "{key}");
            let read: T = serde_json::from_value(v.clone()).unwrap();
            assert!(holds(&serde_json::to_value(read).unwrap(), v), "{key}");
        }
        let all: serde_json::Value = serde_json::from_str(include_str!("config_0_13.json")).unwrap();
        same::<Config>(&all, "config");
        same::<Vec<Language>>(&all, "idioma");
        same::<Vec<Side>>(&all, "lado");
        same::<Vec<Joint>>(&all, "juncao");
        same::<Vec<Collapse>>(&all, "recolher");
        same::<Vec<Zoom>>(&all, "zoom");
        same::<Vec<Theme>>(&all, "tema");
        same::<Vec<Pane>>(&all, "vidro");
        same::<Vec<ColorChoice>>(&all, "cor");
        same::<Vec<Corners>>(&all, "cantos");
    }
}
