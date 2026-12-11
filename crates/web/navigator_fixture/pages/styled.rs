//! The page at `/styled`, titled "Styled": a stylesheet of its own, which no other page links, so
//! a navigation to it is a page load.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/styled`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Styled");
    ctx.add_link("stylesheet", "/styled.css");
    view! { <h1>"Styled"</h1> }
}
