//! The page at `/pane/two`, titled "Pane two": longer than the content pane, with a link at its
//! end back to `/pane/one`.

use fundamental::web::prelude::*;

use crate::long_page;

/// The page at `/pane/two`.
pub fn page() -> impl IntoView {
    long_page("Pane two", "/pane/one", "The first page in the pane")
}
