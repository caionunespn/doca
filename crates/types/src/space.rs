//! Spaces: open programs and where their windows are, to rebuild it all later.
use crate::App;
use serde::{Deserialize, Serialize};

/// What tells a space put in the dock apart, at the start of the `id`.
const SPACE: &str = "espaco:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: u32,
    #[serde(rename = "nome")]
    pub name: String,
    /// The frontmost first.
    #[serde(rename = "janelas")]
    pub windows: Vec<SavedWindow>,
}

/// Deliberately no title, document or command line: this goes to disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub app: App,
    #[serde(rename = "lugar")]
    pub placement: WindowPlacement,
}

/// What is visible of the window, as fractions of the monitor's work area: that way it holds at another resolution or
/// scale.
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

/// Outside `Normal`, the place is the one for when it is restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    Normal,
    #[serde(rename = "Maximizada")]
    Maximized,
    #[serde(rename = "Minimizada")]
    Minimized,
}

/// The text is the `id` of the space's icon.
#[derive(Clone, Debug, PartialEq)]
pub enum SpaceRequest {
    /// A new one, with what is open.
    Save,
    /// This one, with what is open now.
    Refresh(String),
    Rename(String, String),
    Erase(String),
}

impl Space {
    /// Its icon in the dock.
    pub fn app(&self) -> App {
        App { id: format!("{SPACE}{}", self.id), name: self.name.clone(), exe: None }
    }
}

impl App {
    pub fn space(&self) -> bool {
        self.id.starts_with(SPACE)
    }
}
