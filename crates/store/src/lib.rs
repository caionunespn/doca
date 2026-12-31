//! The store's items: the file format, and everything an item has to respect. A friend's file goes through the same.
pub mod image;
mod item;
mod package;

pub use package::Package;

/// Why an item was turned down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Bigger than what the store takes.
    TooBig,
    /// Not a Doca file, or cut short.
    NotOne,
    /// The header doesn't say what it should; the reason is for whoever is making the item.
    Header(String),
    /// The name of the picture.
    Picture(String),
}
