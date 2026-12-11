//! The page at `/long`, titled "Long": longer than the window, with a link at its end to
//! `/longer`.

use fundamental::web::prelude::*;

use crate::long_page;

/// The page at `/long`.
pub fn page() -> impl IntoView {
    long_page("Long", "/longer", "A longer page")
}
