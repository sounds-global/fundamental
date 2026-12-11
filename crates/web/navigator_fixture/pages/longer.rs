//! The page at `/longer`, titled "Longer": longer than the window, with a link at its end back
//! to `/long`.

use fundamental::web::prelude::*;

use crate::long_page;

/// The page at `/longer`.
pub fn page() -> impl IntoView {
    long_page("Longer", "/long", "The long page")
}
