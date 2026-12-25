//! [`Text`]: a field type that holds text a query can search.

use alloc::string::String;

use crate::model::typeql::{OwnedField, ValueNewtype};

/// A field type stored as a string that a query can search with `contains`, `starts_with` and
/// `like`.
///
/// A `String` is, and so is a `#[derive(Attribute)]` newtype or a typed id over one.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` is not text to search",
    label = "`{Self}` is not text",
    note = "`contains`, `starts_with` and `like` search a `String` field, or one that holds a \
            `#[derive(Attribute)]` newtype or a typed id over a `String`."
)]
pub trait Text: OwnedField {}

impl Text for String {}

/// A newtype is text when the value it wraps is.
#[diagnostic::do_not_recommend]
impl<N> Text for N
where
    N: ValueNewtype + OwnedField,
    N::Inner: Text,
{
}
