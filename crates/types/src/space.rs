//! Os espaços: programas abertos e o lugar das janelas deles, para remontar tudo depois.
use crate::App;
use serde::{Deserialize, Serialize};

/// O que distingue um espaço posto na dock, no começo do `id`.
const SPACE: &str = "espaco:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: u32,
    #[serde(rename = "nome")]
    pub name: String,
    /// A da frente primeiro.
    #[serde(rename = "janelas")]
    pub windows: Vec<SavedWindow>,
}

/// De propósito sem título, documento ou linha de comando: isto vai para o disco.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub app: App,
    #[serde(rename = "lugar")]
    pub placement: WindowPlacement,
}

/// O que se vê da janela, em partes da área de trabalho do monitor: assim vale em outra resolução ou escala.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub monitor: String,
    pub x: f32,
    pub y: f32,
    #[serde(rename = "largura")]
    pub width: f32,
    #[serde(rename = "altura")]
    pub height: f32,
    #[serde(rename = "modo")]
    pub mode: WindowMode,
}

/// Fora do `Normal`, o lugar é o de quando ela for restaurada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    Normal,
    #[serde(rename = "Maximizada")]
    Maximized,
    #[serde(rename = "Minimizada")]
    Minimized,
}

/// O texto é o `id` do ícone do espaço.
#[derive(Clone, Debug, PartialEq)]
pub enum SpaceRequest {
    /// Um novo, com o que está aberto.
    Save,
    /// Este, com o que está aberto agora.
    Refresh(String),
    Rename(String, String),
    Erase(String),
}

impl Space {
    /// O ícone dele na dock.
    pub fn app(&self) -> App {
        App { id: format!("{SPACE}{}", self.id), name: self.name.clone(), exe: None }
    }
}

impl App {
    pub fn space(&self) -> bool {
        self.id.starts_with(SPACE)
    }
}
