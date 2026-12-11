//! The page at `/longer`, titled "Longer": longer than the window, with a link at its end back
//! to `/long`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::{SCROLL_STYLESHEET_PATH, lines};

/// The page at `/longer`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Longer");
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    view! {
        <h1>"Longer"</h1>
        {lines("Longer")}
        <a id="onward" href="/long">"The long page"</a>
    }
}
