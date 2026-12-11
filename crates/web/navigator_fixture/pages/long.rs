//! The page at `/long`, titled "Long": longer than the window, with a link at its end to
//! `/longer`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::{SCROLL_STYLESHEET_PATH, lines};

/// The page at `/long`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Long");
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    view! {
        <h1>"Long"</h1>
        {lines("Long")}
        <a id="onward" href="/longer">"A longer page"</a>
    }
}
