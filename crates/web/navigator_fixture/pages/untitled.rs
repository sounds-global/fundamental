//! The page at `/untitled`: content without a heading.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/untitled`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Untitled");
    view! {
        <p class="untitled">"This page has no heading."</p>
    }
}
