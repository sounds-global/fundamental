//! Marking a node on a fixture page, to tell later whether it is still the same node.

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
