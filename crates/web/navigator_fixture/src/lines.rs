//! The lines that make a fixture page longer than any window or pane it is shown in.

use fundamental::web::prelude::*;

/// How many lines a long page holds: enough to scroll a window or a pane far down.
const LINES: usize = 80;

/// [`LINES`] paragraphs, each naming `page` and its number.
pub(crate) fn lines(page: &'static str) -> impl IntoView {
    (1..=LINES)
        .map(|line| view! { <p>{format!("{page}, line {line}")}</p> })
        .collect_view()
}
