//! The not-found page: what an address no page answers is shown, under the root layout.

use fundamental::web::prelude::*;

/// The not-found page.
pub fn page() -> impl IntoView {
    view! { <h1>"Not found"</h1> }
}
