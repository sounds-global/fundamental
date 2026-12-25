//! [`Value`]: one value of an attribute, as it travels to and from TypeDB.

use alloc::string::String;

use super::ValueType;

/// One attribute value, of one of the value types a model field can be stored as.
///
/// A query's values travel as these beside its text, never written into it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// A `boolean`.
    Boolean(bool),
    /// An `integer`.
    Integer(i64),
    /// A `double`.
    Double(f64),
    /// A `string`.
    String(String),
    /// A `date`.
    #[cfg(feature = "chrono")]
    Date(chrono::NaiveDate),
    /// A `datetime`.
    #[cfg(feature = "chrono")]
    Datetime(chrono::NaiveDateTime),
    /// A `datetime-tz`.
    #[cfg(feature = "chrono")]
    DatetimeTz(chrono::DateTime<chrono::FixedOffset>),
}

impl Value {
    /// The value type this value is of.
    #[must_use]
    pub const fn value_type(&self) -> ValueType {
        match self {
            Self::Boolean(_) => ValueType::Boolean,
            Self::Integer(_) => ValueType::Integer,
            Self::Double(_) => ValueType::Double,
            Self::String(_) => ValueType::String,
            #[cfg(feature = "chrono")]
            Self::Date(_) => ValueType::Date,
            #[cfg(feature = "chrono")]
            Self::Datetime(_) => ValueType::Datetime,
            #[cfg(feature = "chrono")]
            Self::DatetimeTz(_) => ValueType::DatetimeTz,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_knows_its_value_type() {
        assert_eq!(Value::Boolean(true).value_type(), ValueType::Boolean);
        assert_eq!(Value::Integer(3).value_type(), ValueType::Integer);
        assert_eq!(Value::Double(0.5).value_type(), ValueType::Double);
        assert_eq!(Value::String("a".into()).value_type(), ValueType::String);
    }
}
