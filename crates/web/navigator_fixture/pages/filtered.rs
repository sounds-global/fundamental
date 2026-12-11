//! A page at `/filtered` that shows its query string, so the address its content belongs to can
//! be read off the page.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/filtered`.
pub fn page() -> impl IntoView {
    let context = expect_context::<PageContext>();
    context.set_title("Filtered");
    let query = context.query_raw().to_owned();
    view! {
        <h1>"Filtered"</h1>
        <p class="query">{query}</p>
    }
}
