//! The first page, at `/`: a heading and an island of its own.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::PageCounter;

/// The page at `/`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Home");
    view! {
        <h1>"Home"</h1>
        <PageCounter />
    }
}
