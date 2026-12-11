//! The second page, at `/second`: static content, no island.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/second`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Second");
    view! {
        <h1>"Second"</h1>
        <p>"Nothing here comes to life."</p>
    }
}
