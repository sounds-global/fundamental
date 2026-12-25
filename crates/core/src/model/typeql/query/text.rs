//! [`Text`]: a field type that holds text a query can search.

use alloc::string::String;

use crate::model::typeql::OwnedField;

/// A field type stored as a string that a query can search with `contains`, `starts_with` and
/// `like`.
///
/// A `String` is. A `#[derive(Attribute)]` newtype over one is when its author says so, with
/// `impl Text for Email {}`.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` is not text to search",
    label = "`{Self}` is not text",
    note = "`contains`, `starts_with` and `like` search a `String` field. A \
            `#[derive(Attribute)]` newtype over a `String` is text once its author writes \
            `impl Text for` it."
)]
pub trait Text: OwnedField {}

impl Text for String {}
