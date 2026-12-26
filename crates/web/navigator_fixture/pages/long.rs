//! A page taller than any window, at `/long`: something to scroll, and a place at its end.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/long`.
pub fn page() -> impl IntoView {
    if let Some(page) = use_context::<PageContext>() {
        page.set_title("Long");
    }
    view! {
        <h1>"Long"</h1>
        {lines(200)}
        <h2 id="end">"The end"</h2>
        {lines(100)}
    }
}

/// `count` paragraphs, each a line tall.
fn lines(count: u32) -> impl IntoView {
    (0..count)
        .map(|line| view! { <p>"Line " {line}</p> })
        .collect_view()
}
