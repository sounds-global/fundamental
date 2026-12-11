//! The error page: what a request the server failed is shown, under the root layout.

use fundamental::web::prelude::*;

/// The error page.
pub fn page() -> impl IntoView {
    view! { <h1>"Something went wrong"</h1> }
}
