//! The store's items: the file format, and everything an item has to respect. A friend's file goes through the same.
mod catalog;
pub mod image;
mod item;
mod package;
mod shelf;

pub use catalog::{Catalog, Entry, THUMB};
pub use item::good_id;
pub use package::Package;
pub use shelf::Shelf;

/// Why an item was turned down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Bigger than what the store takes.
    TooBig,
    /// Not a Doca file, or cut short.
    NotOne,
    /// The header doesn't say what it should; the reason is for whoever is making the item.
    Header(String),
    /// An older catalog than one already seen.
    Old,
    /// The name of the picture.
    Picture(String),
}
