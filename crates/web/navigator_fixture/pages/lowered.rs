//! The page at `/lowered`, titled "Lowered": its heading comes after lines enough to put it below
//! the window, so focus on it would scroll the window if it were let to.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// How many lines come before the heading.
const LINES: usize = 80;

/// The page at `/lowered`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Lowered");
    let lines = (1..=LINES)
        .map(|line| view! { <p>{format!("Before the heading, line {line}")}</p> })
        .collect_view();
    view! {
        {lines}
        <h1>"Lowered"</h1>
    }
}
