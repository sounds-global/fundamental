//! The gate: what a refused request is shown, under the root layout.

use fundamental::web::Refused;
use fundamental::web::prelude::*;

/// The gate, for a reader a page refused.
pub fn page(_refused: Refused) -> impl IntoView {
    view! { <h1>"Sign in first"</h1> }
}
