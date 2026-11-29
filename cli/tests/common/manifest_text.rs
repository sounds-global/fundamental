//! [`manifest_text`]: a generated project's `fun.toml`.

use std::fs;
use std::path::Path;

/// The project's `fun.toml` at `root`, as text.
///
/// # Panics
/// If it cannot be read.
#[allow(dead_code)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]
pub fn manifest_text(root: &Path) -> String {
    let file = root.join("fun.toml");
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("read {}: {error}", file.display()))
}
