//! [`rewrite`]: edit a file of a generated project in place.

use std::fs;
use std::path::Path;

/// Replaces the text of `file` with what `edit` makes of it.
///
/// # Panics
/// If `file` cannot be read or written.
#[allow(dead_code)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]
pub fn rewrite(file: &Path, edit: impl Fn(String) -> String) {
    let text =
        fs::read_to_string(file).unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
    fs::write(file, edit(text)).unwrap_or_else(|error| panic!("write {}: {error}", file.display()));
}
