//! A page at `/written`, titled "Written": it shows how many writes the controls' "Save" made.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/written`, with the sentence its loader gave: the writes made so far.
pub fn page(writes: String) -> impl IntoView {
    expect_context::<PageContext>().set_title("Written");
    view! {
        <h1>"Written"</h1>
        <p class="writes">{writes}</p>
    }
}
