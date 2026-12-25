//! [`OwnedValues`]: the attributes read for one instance, taken field by field.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use super::{
    DecodeRefusal, OpenSealed, OwnedField, SealRefusal, Sealable, SealedField, Value, ValueRefusal,
    ValueType,
};

/// The attribute values TypeDB returned for one instance, each under its attribute type's
/// label, from which a model takes its fields.
///
/// An encrypted field's value is its ciphertext, which the field opens as it is taken, with
/// what [`opened_by`](Self::opened_by) attached. Two are equal when they hold the same values.
#[derive(Clone, Default)]
pub struct OwnedValues {
    values: Vec<(String, Value)>,
    /// What opens the ciphertext of an encrypted field, when the read was given one.
    opener: Option<Arc<dyn OpenSealed>>,
    /// The values already taken, kept while there is an opener: a sealed value is bound to its
    /// instance's key, whichever of the two fields is taken first.
    taken: Vec<(String, Value)>,
}

impl fmt::Debug for OwnedValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnedValues")
            .field("values", &self.values)
            .field("opens_sealed", &self.opener.is_some())
            .finish()
    }
}

impl PartialEq for OwnedValues {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl OwnedValues {
    /// Wraps the `(label, value)` pairs read for one instance.
    #[must_use]
    pub const fn new(values: Vec<(String, Value)>) -> Self {
        Self {
            values,
            opener: None,
            taken: Vec::new(),
        }
    }

    /// These values, with `opener` to open the ciphertext of the model's encrypted fields.
    /// Without one, taking an encrypted field is refused.
    #[must_use]
    pub fn opened_by(mut self, opener: Arc<dyn OpenSealed>) -> Self {
        self.opener = Some(opener);
        self
    }

    /// Takes every value owned under `attribute`, as it was read.
    fn take_raw(&mut self, attribute: &str) -> Vec<Value> {
        let taken: Vec<Value> = self
            .values
            .extract_if(.., |(label, _)| label == attribute)
            .map(|(_, value)| value)
            .collect();
        if self.opener.is_some() {
            let kept = taken.iter().cloned();
            self.taken
                .extend(kept.map(|value| (String::from(attribute), value)));
        }
        taken
    }

    /// Takes every value owned under `attribute`.
    fn take<T: OwnedField>(&mut self, attribute: &'static str) -> Result<Vec<T>, DecodeRefusal> {
        self.take_raw(attribute)
            .into_iter()
            .map(|value| {
                T::from_value(value).map_err(|refusal| DecodeRefusal::Value { attribute, refusal })
            })
            .collect()
    }

    /// The value owned under `attribute`, taken already or not.
    fn peek(&self, attribute: &str) -> Option<&Value> {
        self.values
            .iter()
            .chain(&self.taken)
            .find(|(label, _)| label == attribute)
            .map(|(_, value)| value)
    }

    /// Opens `stored`, the ciphertext read for `field`.
    fn open<T: Sealable>(&self, field: &SealedField, stored: Value) -> Result<T, DecodeRefusal> {
        let attribute = field.attribute;
        let sealed = |refusal| DecodeRefusal::Sealed { attribute, refusal };
        let value = |refusal| DecodeRefusal::Value { attribute, refusal };
        let Value::String(stored) = stored else {
            return Err(value(ValueRefusal::Mismatch {
                expected: ValueType::String,
                found: stored.value_type(),
            }));
        };
        let opener = self
            .opener
            .as_ref()
            .ok_or_else(|| sealed(SealRefusal::NoKeyManager))?;
        let key = field
            .key
            .and_then(|key| self.peek(key))
            .ok_or_else(|| sealed(SealRefusal::NoKey))?;
        let plaintext = opener.open(field, key, &stored).map_err(sealed)?;
        T::from_plaintext(plaintext).map_err(value)
    }

    /// Takes and opens the one value of a required encrypted field.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when none or several are owned, or the ciphertext does not open: see
    /// [`SealRefusal`].
    pub fn sealed_one<T: Sealable>(&mut self, field: &SealedField) -> Result<T, DecodeRefusal> {
        self.sealed_optional(field)?.ok_or(DecodeRefusal::Missing {
            attribute: field.attribute,
        })
    }

    /// Takes and opens the value of an optional encrypted field, if one is owned.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when several are owned, or the ciphertext does not open.
    pub fn sealed_optional<T: Sealable>(
        &mut self,
        field: &SealedField,
    ) -> Result<Option<T>, DecodeRefusal> {
        let mut stored = self.take_raw(field.attribute);
        if stored.len() > 1 {
            return Err(DecodeRefusal::TooMany {
                attribute: field.attribute,
                found: stored.len(),
            });
        }
        stored
            .pop()
            .map(|stored| self.open(field, stored))
            .transpose()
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

    const SSN: SealedField = SealedField {
        owner: "person",
        attribute: "person-ssn",
        key: Some("person-name"),
        key_id: "default",
    };

    /// Opens a "ciphertext" that is its plaintext after the key it was sealed for.
    struct Prefixed;

    impl OpenSealed for Prefixed {
        fn open(
            &self,
            _field: &SealedField,
            key: &Value,
            stored: &str,
        ) -> Result<Vec<u8>, SealRefusal> {
            let Value::String(key) = key else {
                return Err(SealRefusal::Decrypt);
            };
            stored
                .strip_prefix(key.as_str())
                .map(|plaintext| plaintext.as_bytes().to_vec())
                .ok_or(SealRefusal::Decrypt)
        }
    }

    fn sealed(stored: &str) -> OwnedValues {
        OwnedValues::new(alloc::vec![
            ("person-name".into(), Value::String("Ada".into())),
            ("person-ssn".into(), Value::String(stored.into())),
        ])
    }

    type Ssn = crate::secrets::Secret<String>;

    #[test]
    fn an_encrypted_field_opens_its_ciphertext_for_the_instances_key() {
        let mut owned = sealed("Ada078").opened_by(Arc::new(Prefixed));
        let ssn = owned.sealed_one::<Ssn>(&SSN).expect("opened");
        assert_eq!(ssn.expose(), "078");
    }

    #[test]
    fn an_encrypted_field_opens_after_the_key_was_taken_too() {
        let mut owned = sealed("Ada078").opened_by(Arc::new(Prefixed));
        assert_eq!(owned.one::<String>("person-name"), Ok("Ada".into()));
        let ssn = owned.sealed_optional::<Ssn>(&SSN).expect("opened");
        assert_eq!(ssn.map(|ssn| ssn.expose_owned()), Some("078".into()));
    }

    #[test]
    fn an_encrypted_field_is_refused_with_nothing_to_open_it() {
        let refused = sealed("Ada078").sealed_one::<Ssn>(&SSN).map(|_| ());
        assert_eq!(
            refused,
            Err(DecodeRefusal::Sealed {
                attribute: "person-ssn",
                refusal: SealRefusal::NoKeyManager
            })
        );
    }

    #[test]
    fn a_ciphertext_sealed_for_another_instance_is_refused() {
        let mut owned = sealed("Bob078").opened_by(Arc::new(Prefixed));
        assert_eq!(
            owned.sealed_one::<Ssn>(&SSN).map(|_| ()),
            Err(DecodeRefusal::Sealed {
                attribute: "person-ssn",
                refusal: SealRefusal::Decrypt
            })
        );
    }

    #[test]
    fn an_optional_encrypted_field_with_no_value_is_none_and_a_required_one_is_missing() {
        let mut owned = owned().opened_by(Arc::new(Prefixed));
        assert!(matches!(owned.sealed_optional::<Ssn>(&SSN), Ok(None)));
        assert_eq!(
            owned.sealed_one::<Ssn>(&SSN).map(|_| ()),
            Err(DecodeRefusal::Missing {
                attribute: "person-ssn"
            })
        );
    }

    #[test]
    fn debug_shows_whether_sealed_values_open_and_not_what_opens_them() {
        let owned = sealed("x").opened_by(Arc::new(Prefixed));
        assert!(alloc::format!("{owned:?}").contains("opens_sealed: true"));
        assert_eq!(owned, sealed("x"));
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
