//! The members' page, at `/members`: served, and left out of a static export.

use fundamental::web::prelude::*;

/// A static export does not write this page.
pub const STATIC_EXPORT: bool = false;

/// The page at `/members`.
pub fn page() -> impl IntoView {
    view! { <h1>"Members"</h1> }
}
