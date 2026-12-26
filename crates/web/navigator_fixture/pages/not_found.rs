//! The page an address that names no page is answered with, and a static export writes as
//! `404.html`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The not-found page.
pub fn page() -> impl IntoView {
    if let Some(page) = use_context::<PageContext>() {
        page.set_title("Not found");
    }
    view! { <h1>"No such page"</h1> }
}
