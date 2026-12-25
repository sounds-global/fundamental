//! [`Numeric`]: a field type a query can add up and average.

use super::Reduced;
use crate::model::typeql::OwnedField;

/// A field type whose values a query can sum, and take the mean, median and standard deviation
/// of.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` is not a number to add up or average",
    label = "`{Self}` is not a number",
    note = "`sum`, `mean`, `median` and `std` reduce an integer or an `f64` field."
)]
pub trait Numeric: OwnedField {
    /// What a sum of these is: an `i64` for an integer of any width, an `f64` for an `f64`.
    type Sum: Reduced;
}

macro_rules! integers {
    ($($rust:ty),+ $(,)?) => {
        $(impl Numeric for $rust {
            type Sum = i64;
        })+
    };
}

integers!(i8, i16, i32, i64, u8, u16, u32);

impl Numeric for f64 {
    type Sum = Self;
}
