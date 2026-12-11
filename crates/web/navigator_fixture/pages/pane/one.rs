//! The page at `/pane/one`, titled "Pane one": longer than the content pane, with a link at its
//! end to `/pane/two`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::{SCROLL_STYLESHEET_PATH, lines};

/// The page at `/pane/one`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Pane one");
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    view! {
        <h1>"Pane one"</h1>
        {lines("Pane one")}
        <a id="onward" href="/pane/two">"The second page in the pane"</a>
    }
}
