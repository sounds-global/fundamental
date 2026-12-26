//! A person's page, at `/people/{person}`: an address the page captures, so a static export
//! writes it only where `static_params` lists it.

use fundamental::AnyError;
use fundamental::web::prelude::*;

/// The people a static export writes a page for, each the value of `{person}`.
///
/// # Errors
/// Never: the fixture's people are fixed.
pub fn static_params((): ()) -> Result<Vec<&'static str>, AnyError> {
    Ok(vec!["ada", "grace"])
}

/// The page at `/people/{person}`.
pub fn page() -> impl IntoView {
    view! { <h1>"A person"</h1> }
}
