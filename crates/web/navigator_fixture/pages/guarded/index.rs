//! The guarded page at `/guarded`, with a link to another guarded page.

use fundamental::web::prelude::*;

/// The page at `/guarded`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Guarded"</h1>
        <a id="more" href="/guarded/more">"More of it"</a>
    }
}
