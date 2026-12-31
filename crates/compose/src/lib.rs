//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod contrast;
pub mod effect;
pub mod energy;
pub mod gfx;
pub mod glass;
pub mod painter;
pub mod parts;
pub mod play;
pub mod sheet;
pub mod thumbs;
pub mod wallpaper;

pub use contrast::contrast;
pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Shape};
pub use painter::{Align, Bitmap, Face, Painter, TextStyle};
pub use sheet::Sheet;
pub use thumbs::Thumbs;
