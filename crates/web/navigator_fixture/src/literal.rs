//! A text as a script's string literal, for the scripts a test runs on a fixture page.

/// `text` as a script's string literal.
///
/// # Panics
/// Never: a string is always JSON.
#[must_use]
pub fn literal(text: &str) -> String {
    serde_json::to_string(text).expect("a string as JSON")
}
