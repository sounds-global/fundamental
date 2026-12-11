//! The page at `/failing`, which its loader never lets render.

use fundamental::web::prelude::*;

/// The page at `/failing`, were its load ever to succeed.
pub fn page(name: String) -> impl IntoView {
    view! { <h1>{name}</h1> }
}
