//! [`BindValue`]: a Rust value a query can bind.

use fundamental_core::model::typeql::{OwnedField, Value};

/// A value `typeql!` can bind where a query says `{value}`.
///
/// Every type a model field can be has it: a `bool`, an integer, an `f64`, a `String`, a
/// `Uuid`, a chrono date or time, a `#[derive(Attribute)]` newtype. So does `str`, and a
/// reference to any of them, since the macro calls it as a method.
///
/// ```
/// use fundamental_core::model::typeql::Value;
/// use fundamental_typeql::BindValue as _;
///
/// let name = "Ada";
/// assert_eq!((&name).bind_value(), Value::String("Ada".to_owned()));
/// assert_eq!((&36_i64).bind_value(), Value::Integer(36));
/// ```
pub trait BindValue {
    /// The value as it travels beside the query's text.
    fn bind_value(&self) -> Value;
}

impl<T: OwnedField> BindValue for T {
    fn bind_value(&self) -> Value {
        self.to_value()
    }
}

impl BindValue for str {
    fn bind_value(&self) -> Value {
        Value::String(self.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(
        clippy::needless_borrow,
        reason = "`typeql!` binds `(&value)`, whatever the value is: this is that call"
    )]
    fn a_value_and_any_reference_to_it_bind_the_same() {
        let owned = "Ada".to_owned();
        let borrowed = &owned;
        let text = Value::String("Ada".to_owned());
        assert_eq!((&owned).bind_value(), text);
        assert_eq!((&borrowed).bind_value(), text);
        assert_eq!((&"Ada").bind_value(), text);
        assert_eq!((&true).bind_value(), Value::Boolean(true));
    }
}
