//! An island whose hydration throws.

use fundamental::web::prelude::*;
#[cfg(feature = "hydrate")]
use wasm_bindgen::throw_str;

/// An island that renders on the server and throws as the browser brings it to life.
///
/// It stands for an island of the first page whose hydration failed: the bootstrap's first walk
/// stops at it, and the islands after it never come to life.
#[island]
pub fn FailingIsland() -> impl IntoView {
    refuse_to_start();
    view! { <p class="failing-island">"An island that fails to start"</p> }
}

/// Throws, in the browser.
#[cfg(feature = "hydrate")]
fn refuse_to_start() {
    throw_str("the fixture's failing island refuses to come to life");
}

/// Nothing, on the server: the island renders there as any other.
#[cfg(not(feature = "hydrate"))]
const fn refuse_to_start() {}
