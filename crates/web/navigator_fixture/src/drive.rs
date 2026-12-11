//! What a test does on a fixture page beyond opening it and following its links: marking a node
//! to tell later whether it is still the same node, and reading what the stand-in bundle
//! recorded.

use fundamental_test_browser::Page;

use crate::literal;

/// Puts a mark on the first element `selector` matches: a property of the node itself, which
/// no other node built from the same HTML carries.
///
/// # Panics
/// When no element matches `selector`.
pub async fn mark(page: &Page, selector: &str) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ document.querySelector({}).__mark = 'kept'; return true; }})()",
            literal(selector)
        ))
        .await
        .expect("the node is marked");
}

/// Whether the first element `selector` matches is the node [`mark`] marked.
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

/// The names of the islands the stand-in bundle brought to life, and of those it disposed, each
/// in order.
///
/// # Panics
/// When the page carries no stand-in's record: it was served the real bundle.
pub async fn stand_in_record(page: &Page) -> (Vec<String>, Vec<String>) {
    page.eval("[window.__standIn.hydrated, window.__standIn.disposed]")
        .await
        .expect("reads the stand-in's record")
}
