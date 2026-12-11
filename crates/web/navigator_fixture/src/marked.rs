//! Reading whether a node on a fixture page is still the node a test marked.

use fundamental_test_browser::Page;

use crate::literal;

/// Whether the first element `selector` matches is the node [`mark`](crate::mark()) marked.
///
/// # Panics
/// When the page cannot be read.
pub async fn marked(page: &Page, selector: &str) -> bool {
    page.eval(&format!(
        "document.querySelector({})?.__mark === 'kept'",
        literal(selector)
    ))
    .await
    .expect("the node is read")
}
