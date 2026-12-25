//! [`Numeric`]: a field type a query can add up and average.

use super::Reduced;
use crate::model::typeql::{OwnedField, ValueNewtype};

/// A field type whose values a query can sum, and take the mean, median and standard deviation
/// of.
///
/// The integers and `f64` are, and so is a `#[derive(Attribute)]` newtype over one of them.
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` is not a number to add up or average",
    label = "`{Self}` is not a number",
    note = "`sum`, `mean`, `median` and `std` reduce an integer or an `f64` field, or one that \
            holds a `#[derive(Attribute)]` newtype over one of them."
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

/// A newtype is a number when the value it wraps is, and its sum is that value's.
#[diagnostic::do_not_recommend]
impl<N> Numeric for N
where
    N: ValueNewtype + OwnedField,
    N::Inner: Numeric,
{
    type Sum = <N::Inner as Numeric>::Sum;
}
