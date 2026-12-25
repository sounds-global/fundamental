//! [`Sealer`]: what encrypts a model's secret fields on their way in, and opens them on their
//! way out.

#[cfg(feature = "encryption")]
use std::sync::Arc;

#[cfg(feature = "encryption")]
use fundamental_core::model::typeql::OpenSealed;
use fundamental_core::model::typeql::{OwnedValues, SealRefusal, SealedField, Value};
#[cfg(feature = "encryption")]
use fundamental_encryption::{
    EncryptedBytes, KeyError, RowBinding, SharedKeyManager, decode_envelope, encode_envelope,
};

use crate::{TypeqlError, TypeqlResult};

/// The key manager of a pool, if it was given one, as the operations use it.
///
/// A sealed value is the framework's envelope, as text, authenticated with the label of the
/// type that declares the field, the label of its attribute type, and the instance's key.
/// Without the `encryption` feature, or with no key manager, a model with an encrypted field
/// is refused where it is first written or read.
#[derive(Clone, Default)]
pub(crate) struct Sealer {
    #[cfg(feature = "encryption")]
    keys: Option<SharedKeyManager>,
}

impl Sealer {
    /// A sealer over `keys`.
    #[cfg(feature = "encryption")]
    pub(crate) const fn with(keys: SharedKeyManager) -> Self {
        Self { keys: Some(keys) }
    }

    /// The key manager, if there is one.
    #[cfg(feature = "encryption")]
    pub(crate) const fn keys(&self) -> Option<&SharedKeyManager> {
        self.keys.as_ref()
    }

    /// Whether there is a key manager.
    pub(crate) const fn holds_keys(&self) -> bool {
        #[cfg(feature = "encryption")]
        return self.keys.is_some();
        #[cfg(not(feature = "encryption"))]
        false
    }

    /// Appends to `owned`, the values an `entity` hands out, the ciphertext of each plaintext
    /// `each_sealed` hands out, bound to the key `owned` holds.
    ///
    /// # Errors
    /// [`TypeqlError::NoKeyManager`] when there is a plaintext and nothing to seal it with, and
    /// [`TypeqlError::Sealed`] when the key manager refuses.
    pub(crate) fn seal_into(
        &self,
        entity: &'static str,
        owned: &mut Vec<(&'static str, Value)>,
        each_sealed: impl FnOnce(&mut dyn FnMut(&SealedField, &[u8])),
    ) -> TypeqlResult<()> {
        let mut sealed = Vec::new();
        let mut refused = None;
        each_sealed(&mut |field, plaintext| {
            if refused.is_some() {
                return;
            }
            match self.seal(field, owned, plaintext) {
                Ok(value) => sealed.push((field.attribute, value)),
                Err(refusal) => {
                    refused = Some(TypeqlError::sealed(entity, field.attribute, refusal));
                }
            }
        });
        refused.map_or(Ok(()), Err)?;
        owned.extend(sealed);
        Ok(())
    }

    /// The ciphertext of `plaintext`, for `field` of the instance whose key is among `owned`.
    fn seal(
        &self,
        field: &SealedField,
        owned: &[(&'static str, Value)],
        plaintext: &[u8],
    ) -> Result<Value, SealRefusal> {
        #[cfg(feature = "encryption")]
        {
            let keys = self.keys.as_ref().ok_or(SealRefusal::NoKeyManager)?;
            let key = owned
                .iter()
                .find(|(label, _)| Some(*label) == field.key)
                .map(|(_, value)| value)
                .ok_or(SealRefusal::NoKey)?;
            let parts = bound(field, key)?;
            let binding = RowBinding::new(field.owner, field.attribute, &parts);
            let sealed = keys
                .encrypt_bytes(plaintext, field.key_id, &binding)
                .map_err(|error| refusal_of(&error))?;
            Ok(Value::String(encode_envelope(&sealed)))
        }
        #[cfg(not(feature = "encryption"))]
        {
            let _ = (field, owned, plaintext);
            Err(SealRefusal::NoKeyManager)
        }
    }

    /// `owned`, able to open the ciphertext of its model's encrypted fields when there is a
    /// key manager. Without one, such a field refuses to be read.
    pub(crate) fn opening(&self, owned: OwnedValues) -> OwnedValues {
        #[cfg(feature = "encryption")]
        if let Some(keys) = &self.keys {
            return owned.opened_by(Arc::new(Opener(Arc::clone(keys))));
        }
        owned
    }
}

impl std::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealer")
            .field("holds_keys", &self.holds_keys())
            .finish()
    }
}

/// The one part a sealed value is bound to beside its labels: a name and its bytes.
#[cfg(feature = "encryption")]
pub(crate) type Bound = [(&'static str, Option<Vec<u8>>); 1];

/// What a sealed value of `field` is bound to beside its labels: the instance's `key`, under
/// the key's label.
#[cfg(feature = "encryption")]
pub(crate) fn bound(field: &SealedField, key: &Value) -> Result<Bound, SealRefusal> {
    let label = field.key.ok_or(SealRefusal::NoKey)?;
    Ok([(label, Some(key_bytes(key)))])
}

/// The bytes a key is bound as: its value type, then the value as text. A moment with an
/// offset is bound as the instant it names, whichever offset it is read back with.
#[cfg(feature = "encryption")]
fn key_bytes(key: &Value) -> Vec<u8> {
    let written = match key {
        Value::String(text) => text.clone(),
        Value::Integer(number) => number.to_string(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Double(number) => number.to_bits().to_string(),
        Value::Date(date) => date.to_string(),
        Value::Datetime(moment) => moment.to_string(),
        Value::DatetimeTz(moment) => moment.to_utc().to_rfc3339(),
        // A value type added later is bound as it is written out.
        other => format!("{other:?}"),
    };
    format!("{}:{written}", key.value_type()).into_bytes()
}

/// Why the key manager's `error` refuses a value. The error itself can name a key, and is
/// kept out of what a caller is shown.
#[cfg(feature = "encryption")]
pub(crate) fn refusal_of(error: &KeyError) -> SealRefusal {
    tracing::debug!(error = %error, "the key manager refused a sealed value");
    match error {
        KeyError::KeyNotFound(_) | KeyError::KeyVersionNotFound { .. } => SealRefusal::KeyNotHeld,
        KeyError::Decryption(_) => SealRefusal::Decrypt,
        KeyError::Serialization(_) => SealRefusal::Envelope,
        _ => SealRefusal::Unavailable,
    }
}

/// Opens sealed values with a key manager.
#[cfg(feature = "encryption")]
struct Opener(SharedKeyManager);

#[cfg(feature = "encryption")]
impl OpenSealed for Opener {
    fn open(&self, field: &SealedField, key: &Value, stored: &str) -> Result<Vec<u8>, SealRefusal> {
        let sealed: EncryptedBytes = decode_envelope(stored).map_err(|_| SealRefusal::Envelope)?;
        let parts = bound(field, key)?;
        let binding = RowBinding::new(field.owner, field.attribute, &parts);
        self.0
            .decrypt_bytes(&sealed, &binding)
            .map_err(|error| refusal_of(&error))
    }
}

#[cfg(all(test, feature = "encryption"))]
mod tests {
    use fundamental_encryption::KeyManager;
    use regex::Regex;

    use super::*;

    const SSN: SealedField = SealedField {
        owner: "person",
        attribute: "person-ssn",
        key: Some("person-id"),
        key_id: "default",
    };

    fn sealer() -> Sealer {
        let keys = KeyManager::builder()
            .with_local_key("default", &[7; 32])
            .build()
            .expect("keys");
        Sealer::with(Arc::new(keys))
    }

    fn owned(id: &str) -> Vec<(&'static str, Value)> {
        vec![("person-id", Value::String(id.to_owned()))]
    }

    /// What `sealer` stores for the SSN of the person `id`.
    fn stored(sealer: &Sealer, id: &str) -> Vec<(&'static str, Value)> {
        let mut owned = owned(id);
        sealer
            .seal_into("person", &mut owned, |visit| visit(&SSN, b"078-05-1120"))
            .expect("sealed");
        owned
    }

    /// The SSN read back from `stored` with `sealer`, under `field`.
    fn opened(sealer: &Sealer, stored: Vec<(&'static str, Value)>, field: &SealedField) -> String {
        let values = stored
            .into_iter()
            .map(|(label, value)| (label.to_owned(), value))
            .collect();
        let mut owned = sealer.opening(OwnedValues::new(values));
        match owned.sealed_one::<fundamental_core::secrets::SecretString>(field) {
            Ok(secret) => secret.expose_owned(),
            Err(refused) => refused.to_string(),
        }
    }

    #[test]
    fn a_sealed_value_is_an_envelope_that_holds_no_plaintext_and_opens_again() {
        let sealer = sealer();
        let stored = stored(&sealer, "ada");
        let Some((_, Value::String(envelope))) = stored.last() else {
            panic!("a sealed string is appended: {stored:?}");
        };
        assert!(!envelope.contains("078"), "{envelope}");
        assert!(envelope.contains("key_id"), "{envelope}");
        assert_eq!(opened(&sealer, stored, &SSN), "078-05-1120");
    }

    #[test]
    fn a_sealed_value_is_what_the_marker_of_an_encrypted_field_lets_through() {
        let marker = Regex::new(SealedField::ENVELOPE).expect("a pattern");
        let stored = stored(&sealer(), "ada");
        let Some((_, Value::String(envelope))) = stored.last() else {
            panic!("a sealed string is appended: {stored:?}");
        };
        assert!(marker.is_match(envelope), "{envelope}");
        // What a `String` field holds is not taken for one, even when it is JSON.
        for plain in [
            "078-05-1120",
            "",
            r#"{"key_id":"default"}"#,
            " {\"ciphertext\":\"QQ==\",\"key_id\":\"",
        ] {
            assert!(!marker.is_match(plain), "{plain}");
        }
    }

    #[test]
    fn a_model_in_transition_tells_an_envelope_exactly_as_the_marker_does() {
        let marker = Regex::new(SealedField::ENVELOPE).expect("a pattern");
        let stored = stored(&sealer(), "ada");
        let Some((_, Value::String(envelope))) = stored.last() else {
            panic!("a sealed string is appended: {stored:?}");
        };
        let texts = [
            envelope.as_str(),
            "",
            "078-05-1120",
            "{",
            r#"{"ciphertext":""#,
            r#"{"ciphertext":"","key_id":""#,
            r#"{"ciphertext":"QQ","key_id":""#,
            r#"{"ciphertext":"QQ==","key_id":""#,
            r#"{"ciphertext":"QQ===","key_id":""#,
            r#"{"ciphertext":"==","key_id":""#,
            r#"{"ciphertext":"Q=Q=","key_id":""#,
            r#"{"ciphertext":"Q Q","key_id":""#,
            r#"{"ciphertext":"QQ","key_id":"pii"} and more"#,
            r#"{"ciphertext":"QQ", "key_id":""#,
            r#"{"ciphertext":"QQ","key_id":"#,
            " {\"ciphertext\":\"QQ\",\"key_id\":\"",
            "first line\n{\"ciphertext\":\"QQ\",\"key_id\":\"",
            r#"{"ciphertext":"+/09azAZ=","key_id":"é"#,
            r#"{"ciphertext":"é","key_id":""#,
        ];
        for text in texts {
            assert_eq!(
                SealedField::is_envelope(text),
                marker.is_match(text),
                "{text}"
            );
        }
    }

    #[test]
    fn a_sealed_value_does_not_open_for_another_instance_attribute_or_type() {
        let sealer = sealer();
        let mut moved = stored(&sealer, "ada");
        moved[0].1 = Value::String("bob".to_owned());
        let refused = "the encrypted `person-ssn` was not opened: the envelope does not \
                       authenticate for this instance and attribute";
        assert_eq!(opened(&sealer, moved, &SSN), refused);
        let other_type = SealedField {
            owner: "employee",
            ..SSN
        };
        assert_eq!(
            opened(&sealer, stored(&sealer, "ada"), &other_type),
            refused
        );
        let mut renamed = stored(&sealer, "ada");
        renamed[1].0 = "person-tax-id";
        let other_attribute = SealedField {
            attribute: "person-tax-id",
            ..SSN
        };
        let refused = refused.replace("person-ssn", "person-tax-id");
        assert_eq!(opened(&sealer, renamed, &other_attribute), refused);
    }

    #[test]
    fn with_no_key_manager_a_secret_is_neither_written_nor_read() {
        let mut owned = owned("ada");
        let refused = Sealer::default()
            .seal_into("person", &mut owned, |visit| visit(&SSN, b"078"))
            .expect_err("refused");
        assert!(matches!(
            refused,
            TypeqlError::NoKeyManager {
                attribute: "person-ssn",
                ..
            }
        ));
        assert_eq!(owned.len(), 1);
        let read = opened(&Sealer::default(), stored(&sealer(), "ada"), &SSN);
        assert!(
            read.ends_with("no key manager is attached to open it"),
            "{read}"
        );
    }

    #[test]
    fn a_key_the_manager_does_not_hold_and_a_value_that_is_no_envelope_are_refused() {
        let pii = SealedField {
            key_id: "pii",
            ..SSN
        };
        let mut owned = owned("ada");
        let refused = sealer()
            .seal_into("person", &mut owned, |visit| visit(&pii, b"078"))
            .expect_err("refused");
        assert!(
            matches!(
                refused,
                TypeqlError::Sealed {
                    refusal: SealRefusal::KeyNotHeld,
                    ..
                }
            ),
            "{refused:?}"
        );
        let mut plain = owned;
        plain.push(("person-ssn", Value::String("078-05-1120".to_owned())));
        let read = opened(&sealer(), plain, &SSN);
        assert!(
            read.ends_with("the stored value is not an encryption envelope"),
            "{read}"
        );
    }

    #[test]
    fn a_key_is_bound_by_its_type_and_its_value() {
        assert_eq!(key_bytes(&Value::String("7".to_owned())), b"string:7");
        assert_eq!(key_bytes(&Value::Integer(7)), b"integer:7");
    }
}
