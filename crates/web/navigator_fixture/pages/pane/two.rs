//! The page at `/pane/two`, titled "Pane two": longer than the content pane, with a link at its
//! end back to `/pane/one`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::{SCROLL_STYLESHEET_PATH, lines};

/// The page at `/pane/two`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Pane two");
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    view! {
        <h1>"Pane two"</h1>
        {lines("Pane two")}
        <a id="onward" href="/pane/one">"The first page in the pane"</a>
    }
}
