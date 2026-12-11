//! [`literal`], text as a script's string literal.

use serde_json::to_string;

/// `text` as a script's string literal, quoted and escaped, for a script a test runs on a page.
///
/// # Panics
/// Never: a string always serialises as JSON.
#[must_use]
pub fn literal(text: &str) -> String {
    to_string(text).expect("a string as JSON")
}
