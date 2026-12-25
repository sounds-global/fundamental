//! [`OwnedValues`]: the attributes read for one instance, taken field by field.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::{DecodeRefusal, OwnedField, Value};

/// The attribute values TypeDB returned for one instance, each under its attribute type's
/// label, from which a model takes its fields.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnedValues {
    values: Vec<(String, Value)>,
}

impl OwnedValues {
    /// Wraps the `(label, value)` pairs read for one instance.
    #[must_use]
    pub const fn new(values: Vec<(String, Value)>) -> Self {
        Self { values }
    }

    /// Takes every value owned under `attribute`.
    fn take<T: OwnedField>(&mut self, attribute: &'static str) -> Result<Vec<T>, DecodeRefusal> {
        self.values
            .extract_if(.., |(label, _)| label == attribute)
            .map(|(_, value)| {
                T::from_value(value).map_err(|refusal| DecodeRefusal::Value { attribute, refusal })
            })
            .collect()
    }

    /// Takes the one value of a required field.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when none or several are owned, or the value is not a `T`.
    pub fn one<T: OwnedField>(&mut self, attribute: &'static str) -> Result<T, DecodeRefusal> {
        self.optional(attribute)?
            .ok_or(DecodeRefusal::Missing { attribute })
    }

    /// Takes the value of an optional field, if one is owned.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when several are owned, or the value is not a `T`.
    pub fn optional<T: OwnedField>(
        &mut self,
        attribute: &'static str,
    ) -> Result<Option<T>, DecodeRefusal> {
        let mut values = self.take::<T>(attribute)?;
        if values.len() > 1 {
            return Err(DecodeRefusal::TooMany {
                attribute,
                found: values.len(),
            });
        }
        Ok(values.pop())
    }

    /// Takes every value of a set field.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when a value is not a `T`.
    pub fn set<T: OwnedField + Ord>(
        &mut self,
        attribute: &'static str,
    ) -> Result<BTreeSet<T>, DecodeRefusal> {
        Ok(self.take::<T>(attribute)?.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::model::typeql::{ValueRefusal, ValueType};

    fn owned() -> OwnedValues {
        OwnedValues::new(alloc::vec![
            ("person-name".into(), Value::String("Ada".into())),
            ("person-tags".into(), Value::String("b".into())),
            ("person-tags".into(), Value::String("a".into())),
            ("person-age".into(), Value::Integer(36)),
        ])
    }

    #[test]
    fn a_required_field_takes_its_one_value() {
        assert_eq!(owned().one::<String>("person-name"), Ok("Ada".into()));
    }

    #[test]
    fn a_required_field_with_no_value_is_refused() {
        assert_eq!(
            owned().one::<String>("person-email"),
            Err(DecodeRefusal::Missing {
                attribute: "person-email"
            })
        );
    }

    #[test]
    fn an_optional_field_takes_one_or_none() {
        assert_eq!(owned().optional::<u8>("person-age"), Ok(Some(36)));
        assert_eq!(owned().optional::<u8>("person-height"), Ok(None));
    }

    #[test]
    fn a_single_field_owning_several_is_refused() {
        assert_eq!(
            owned().optional::<String>("person-tags"),
            Err(DecodeRefusal::TooMany {
                attribute: "person-tags",
                found: 2
            })
        );
    }

    #[test]
    fn a_set_field_takes_every_value_in_order() {
        let tags = owned().set::<String>("person-tags").expect("decoded");
        assert_eq!(tags.into_iter().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn a_value_of_another_type_is_refused_under_its_attribute() {
        assert_eq!(
            owned().one::<String>("person-age"),
            Err(DecodeRefusal::Value {
                attribute: "person-age",
                refusal: ValueRefusal::Mismatch {
                    expected: ValueType::String,
                    found: ValueType::Integer
                }
            })
        );
    }
}
