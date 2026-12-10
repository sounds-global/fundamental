//! The pinned Tailwind CSS standalone binary a web app's `css_command` runs, checked against
//! the release's published digest before every use.

mod compile;
mod pinned_dir;
mod scratch_dir;
mod utilities;

pub use compile::compile;
pub use pinned_dir::{VERSION, pinned_dir};
pub use utilities::utilities;
