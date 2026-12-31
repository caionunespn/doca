//! The widgets on the desktop: small glass cards behind every window.
pub mod data;
pub mod desk;
pub mod draw;
mod editor;
pub mod halftone;
pub mod layer;
pub mod layout;
pub mod menu;
pub mod models;
pub mod notes;
pub mod plan;
#[cfg(test)]
mod tests;

pub use data::Data;
pub use desk::{Desk, Manner, WidgetAction};
pub use plan::{Duties, Item};
