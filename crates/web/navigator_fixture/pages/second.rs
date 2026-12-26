//! The second page, at `/second`: static content, no island.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/second`.
pub fn page() -> impl IntoView {
    if let Some(page) = use_context::<PageContext>() {
        page.set_title("Second");
        page.set_description("The second page of the fixture.");
    }
    view! {
        <h1>"Second"</h1>
        <p>"Nothing here comes to life."</p>
    }
}
