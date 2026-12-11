//! The page at `/pane/one`, titled "Pane one": longer than the content pane, with a link at its
//! end to `/pane/two`.

use fundamental::web::prelude::*;

use crate::long_page;

/// The page at `/pane/one`.
pub fn page() -> impl IntoView {
    long_page("Pane one", "/pane/two", "The second page in the pane")
}
