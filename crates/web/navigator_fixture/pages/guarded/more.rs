//! A second guarded page, at `/guarded/more`.

use fundamental::web::prelude::*;

/// The page at `/guarded/more`.
pub fn page() -> impl IntoView {
    view! { <h1>"More guarded"</h1> }
}
