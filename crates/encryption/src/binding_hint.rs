use fundamental_core::model::sql::Rebinding;

/// The mark an envelope carries while the binding of its table is changing: the id of the
/// binding it was sealed under, as a last member of the envelope, `"binding":"<id>"`.
///
/// A ciphertext is sealed to the bound columns of its row, and nothing in a stored envelope
/// says which columns those were. While a model changes them (`#[model(rebinding)]`), every
/// envelope written under the new binding carries its id, so the store can count the rows
/// still under the old one and a read knows which binding to open with. The mark is a hint,
/// not a proof: an envelope opens only under the binding it was sealed with, whatever it
/// says, and one without the mark reads as any envelope does.
///
/// ```
/// use fundamental_encryption::BindingHint;
///
/// let hint = BindingHint::new("9f2c11d07a3b5e68");
/// let marked = hint.mark(r#"{"ciphertext":"QUJD","key_id":"pii","format":2}"#.to_owned());
/// assert_eq!(
///     marked,
///     r#"{"ciphertext":"QUJD","key_id":"pii","format":2,"binding":"9f2c11d07a3b5e68"}"#
/// );
/// assert!(hint.marks(&marked));
/// assert!(!BindingHint::new("0000000000000000").marks(&marked));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingHint<'a> {
    id: &'a str,
}

impl<'a> BindingHint<'a> {
    /// The mark of the binding `id` names.
    #[must_use]
    pub const fn new(id: &'a str) -> Self {
        Self { id }
    }

    /// What a marked envelope ends with.
    fn suffix(&self) -> String {
        Rebinding::suffix(self.id)
    }

    /// `envelope`, as [`encode_envelope`](crate::encode_envelope) wrote it, with the mark.
    /// Anything that is no JSON object is returned as it is.
    #[must_use]
    pub fn mark(&self, mut envelope: String) -> String {
        if envelope.ends_with('}') && !self.marks(&envelope) {
            envelope.pop();
            envelope.push_str(&self.suffix());
        }
        envelope
    }

    /// Whether `stored` carries this mark.
    #[must_use]
    pub fn marks(&self, stored: &str) -> bool {
        stored.ends_with(&self.suffix())
    }

    /// The regular expression a stored text matches exactly when it carries this mark: what
    /// a store counts the rows still under another binding with.
    #[must_use]
    pub fn pattern(&self) -> String {
        Rebinding::pattern(self.id)
    }
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::BindingHint;
    use crate::{EncryptedString, KeyManager, RowBinding, decode_envelope, encode_envelope};

    #[test]
    fn a_marked_envelope_opens_as_it_did_and_matches_its_pattern_alone() {
        let keys = KeyManager::builder().with_local_key("pii", &[1; 32]);
        let keys = keys.build().expect("a key manager");
        let row = RowBinding::new("accounts", "token", &[]);
        let sealed = keys.encrypt_string("078-05-1120", "pii", &row);
        let plain = encode_envelope(&sealed.expect("sealed"));
        let hint = BindingHint::new("9f2c11d07a3b5e68");

        let marked = hint.mark(plain.clone());

        assert!(hint.marks(&marked) && !hint.marks(&plain));
        assert_eq!(hint.mark(marked.clone()), marked, "marked once");
        let pattern = Regex::new(&hint.pattern()).expect("a pattern");
        assert!(pattern.is_match(&marked) && !pattern.is_match(&plain));
        let other = BindingHint::new("0000000000000000");
        assert!(!other.marks(&marked));
        assert!(
            !Regex::new(&other.pattern())
                .expect("a pattern")
                .is_match(&marked)
        );
        let read: EncryptedString = decode_envelope(&marked).expect("an envelope");
        assert_eq!(
            keys.decrypt_string(&read, &row).expect("opened"),
            "078-05-1120"
        );
    }

    #[test]
    fn what_is_no_envelope_is_left_as_it_is() {
        let hint = BindingHint::new("9f2c11d07a3b5e68");
        assert_eq!(hint.mark("plain".to_owned()), "plain");
        assert!(!hint.marks("plain"));
    }
}
