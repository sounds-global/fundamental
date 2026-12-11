//! A page at `/slow`, titled "Slow", whose answer the server holds back until a test lets it go
//! (`loader.rs` and `src/held.rs`), so a person can click elsewhere while it is on its way.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/slow`, with the sentence its loader gave once it was let go.
pub fn page(arrival: String) -> impl IntoView {
    expect_context::<PageContext>().set_title("Slow");
    view! {
        <h1>"Slow"</h1>
        <p class="arrival">{arrival}</p>
    }
}
