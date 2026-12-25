//! [`Ordered`]: a field type whose values a query can order.

use alloc::string::String;

use crate::model::typeql::{OwnedField, ValueNewtype};

/// A field type a query can compare with `<` and `>`, sort by, and take the least or greatest of.
///
/// Numbers, strings (compared byte for byte), ids and dates are. A `bool` is not: nothing is
/// meant by one being greater than another. A `#[derive(Attribute)]` newtype and a typed id
/// are ordered when the value they wrap is.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` has no order to compare or sort by",
    label = "`{Self}` is not ordered",
    note = "Numbers, strings, ids and dates are ordered, and so is a `#[derive(Attribute)]` \
            newtype or a typed id over one of them. A `bool` is not.",
    note = "`eq`, `ne` and `one_of` compare any field."
)]
pub trait Ordered: OwnedField {}

/// A newtype is ordered as the value it wraps is.
#[diagnostic::do_not_recommend]
impl<N> Ordered for N
where
    N: ValueNewtype + OwnedField,
    N::Inner: Ordered,
{
}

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
