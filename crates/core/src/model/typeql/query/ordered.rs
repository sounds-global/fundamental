//! [`Ordered`]: a field type whose values a query can order.

use alloc::string::String;

use crate::model::typeql::OwnedField;

/// A field type a query can compare with `<` and `>`, sort by, and take the least or greatest of.
///
/// Numbers, strings (compared byte for byte), ids and dates are. A `bool` is not: nothing is
/// meant by one being greater than another. A `#[derive(Attribute)]` newtype is when its
/// author says so, with `impl Ordered for Email {}`.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` has no order to compare or sort by",
    label = "`{Self}` is not ordered",
    note = "Numbers, strings, ids and dates are ordered. A `#[derive(Attribute)]` newtype over \
            one of them is once its author writes `impl Ordered for` it.",
    note = "`eq`, `ne` and `one_of` compare any field."
)]
pub trait Ordered: OwnedField {}

macro_rules! ordered {
    ($($rust:ty),+ $(,)?) => {
        $(impl Ordered for $rust {})+
    };
}

ordered!(i8, i16, i32, i64, u8, u16, u32, f64, String, uuid::Uuid);

#[cfg(feature = "chrono")]
ordered!(
    chrono::NaiveDate,
    chrono::NaiveDateTime,
    chrono::DateTime<chrono::FixedOffset>,
    chrono::DateTime<chrono::Utc>,
);
