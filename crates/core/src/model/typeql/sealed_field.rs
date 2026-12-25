//! [`SealedField`]: an encrypted field of a model, and what its ciphertext is bound to.

use super::ValueConstraint;
use crate::model::ENVELOPE_PATTERN;

/// One encrypted field of a TypeDB model: where its ciphertext is stored, the key it is
/// encrypted under, and what the ciphertext is bound to.
///
/// A sealed value is authenticated with the label of the type that declares the field, the
/// label of its attribute type, and the instance's key: moved under another attribute or onto
/// another instance, it no longer opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SealedField {
    /// The label of the entity or relation type that declares the field: a subtype's instance
    /// seals an inherited field under its supertype's label.
    pub owner: &'static str,
    /// The label of the `string` attribute type the ciphertext is stored under.
    pub attribute: &'static str,
    /// The label of the attribute type that keys an instance, or `None` for a relation
    /// identified by its players, which has nothing to bind a sealed value to.
    pub key: Option<&'static str>,
    /// The id of the encryption key, as the key manager names it.
    pub key_id: &'static str,
}

impl SealedField {
    /// What every sealed value starts with, as a regular expression: the envelope's opening
    /// brace, its base64 ciphertext and the name of the member after it.
    ///
    /// Every envelope matches, whatever its key, key version or algorithm, and ordinary text
    /// does not. It is [`ENVELOPE_PATTERN`], the definition every backend shares.
    pub const ENVELOPE: &'static str = ENVELOPE_PATTERN;

    /// The constraint the attribute type of every encrypted field carries, which is how a
    /// schema tells it from a plain `string` attribute: TypeDB refuses a value that is no
    /// envelope where it is written, and refuses the constraint itself while a stored value
    /// breaks it.
    pub const MARKER: ValueConstraint = ValueConstraint::Regex(Self::ENVELOPE);

    /// The pattern of [`SEALING`](Self::SEALING). Every text matches it: its first branch is
    /// the start of any text, and its second only says what the constraint is there for.
    pub const SEALING_PATTERN: &'static str = "^|fundamental-sealing";

    /// The pattern of [`UNSEALING`](Self::UNSEALING), which every text matches too.
    pub const UNSEALING_PATTERN: &'static str = "^|fundamental-unsealing";

    /// The constraint the attribute type of a field carries while it is being encrypted in
    /// place (`sealing`): it lets plain text and envelopes through alike, and it is how a
    /// schema records that the values under it are both. Once every value is an envelope it
    /// is redefined as the [`MARKER`](Self::MARKER), which TypeDB refuses while one is not.
    pub const SEALING: ValueConstraint = ValueConstraint::Regex(Self::SEALING_PATTERN);

    /// The constraint the attribute type of a field carries while it is being decrypted in
    /// place (`unsealing`): it lets plain text and envelopes through alike. It is taken away
    /// once no value under it is an envelope, which the migration that takes it away checks.
    pub const UNSEALING: ValueConstraint = ValueConstraint::Regex(Self::UNSEALING_PATTERN);

    /// Whether `stored` is a sealed value: whether it starts as
    /// [`ENVELOPE`](Self::ENVELOPE) says an envelope does.
    ///
    /// It is the test TypeDB applies with the [`MARKER`](Self::MARKER), so a field in
    /// transition, the run that converts its values and the server tell an envelope from plain
    /// text the same way. A plain text that starts exactly so is taken for an envelope.
    ///
    /// ```
    /// use fundamental_core::model::typeql::SealedField;
    ///
    /// assert!(SealedField::is_envelope(r#"{"ciphertext":"QUJD","key_id":"pii","key_version":1}"#));
    /// assert!(!SealedField::is_envelope("influenza"));
    /// assert!(!SealedField::is_envelope(r#"{"key_id":"pii"}"#));
    /// ```
    #[must_use]
    pub fn is_envelope(stored: &str) -> bool {
        let Some(rest) = stored.strip_prefix(r#"{"ciphertext":""#) else {
            return false;
        };
        let base64 = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
            .count();
        if base64 == 0 {
            return false;
        }
        // The pattern takes at most two `=`, and then the quote that ends the ciphertext.
        let Some(padded) = rest.get(base64..) else {
            return false;
        };
        let after = padded.trim_start_matches('=');
        padded.len() - after.len() <= 2 && after.starts_with(r#"","key_id":""#)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_envelope_is_told_by_how_it_starts() {
        for envelope in [
            r#"{"ciphertext":"QUJD","key_id":"pii","key_version":1}"#,
            r#"{"ciphertext":"QQ==","key_id":""#,
            r#"{"ciphertext":"QUI=","key_id":"default"}"#,
            "{\"ciphertext\":\"a+/9\",\"key_id\":\"k\"}\nand more",
        ] {
            assert!(SealedField::is_envelope(envelope), "{envelope}");
        }
    }

    #[test]
    fn plain_text_is_no_envelope_even_when_it_is_json() {
        for plain in [
            "",
            "influenza",
            r#"{"key_id":"default"}"#,
            r#" {"ciphertext":"QQ==","key_id":""#,
            r#"{"ciphertext":"","key_id":""#,
            r#"{"ciphertext":"QQ===","key_id":""#,
            r#"{"ciphertext":"Q Q","key_id":""#,
            r#"{"ciphertext":"QQ==","key_ID":""#,
            r#"{"ciphertext":"QQ=="#,
        ] {
            assert!(!SealedField::is_envelope(plain), "{plain}");
        }
    }

    #[test]
    fn the_markers_of_a_field_in_transition_are_not_the_marker_of_an_encrypted_one() {
        assert_ne!(SealedField::SEALING, SealedField::MARKER);
        assert_ne!(SealedField::UNSEALING, SealedField::MARKER);
        assert_ne!(SealedField::SEALING, SealedField::UNSEALING);
    }
}
