//! [`StoredAs`]: what the values under a `string` attribute type are held to be.

use fundamental_core::model::typeql::SealedField;

/// What a schema says the values under an attribute type are, by the framework's marker its
/// `@regex` is, or is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoredAs {
    /// Plain values: no marker.
    Plain,
    /// Ciphertext envelopes only ([`SealedField::MARKER`]): an encrypted field.
    Envelopes,
    /// Plain text and envelopes, on the way to envelopes ([`SealedField::SEALING`]).
    Sealing,
    /// Plain text and envelopes, on the way to plain text ([`SealedField::UNSEALING`]).
    Unsealing,
}

impl StoredAs {
    /// What an attribute type whose `@regex` is `regex` holds.
    pub(crate) fn of(regex: Option<&str>) -> Self {
        match regex {
            Some(SealedField::ENVELOPE) => Self::Envelopes,
            Some(SealedField::SEALING_PATTERN) => Self::Sealing,
            Some(SealedField::UNSEALING_PATTERN) => Self::Unsealing,
            _ => Self::Plain,
        }
    }

    /// Whether the values are some plain and some envelopes: a field being converted in
    /// place.
    pub(crate) const fn in_transition(self) -> bool {
        matches!(self, Self::Sealing | Self::Unsealing)
    }

    /// Whether `self` may become `next` in one migration: every change but the two that
    /// would leave what is stored unread, plain text taken for ciphertext or the reverse.
    /// Those go through a transition, whose last step is checked against what is stored.
    pub(crate) const fn may_become(self, next: Self) -> bool {
        !matches!(
            (self, next),
            (Self::Plain, Self::Envelopes) | (Self::Envelopes, Self::Plain)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_says_what_is_stored_and_any_other_regex_says_plain() {
        assert_eq!(StoredAs::of(None), StoredAs::Plain);
        assert_eq!(StoredAs::of(Some("^.+@.+$")), StoredAs::Plain);
        assert_eq!(
            StoredAs::of(Some(SealedField::ENVELOPE)),
            StoredAs::Envelopes
        );
        assert_eq!(
            StoredAs::of(Some(SealedField::SEALING_PATTERN)),
            StoredAs::Sealing
        );
        assert_eq!(
            StoredAs::of(Some(SealedField::UNSEALING_PATTERN)),
            StoredAs::Unsealing
        );
    }

    #[test]
    fn only_a_transition_stands_between_plain_text_and_ciphertext() {
        let all = [
            StoredAs::Plain,
            StoredAs::Envelopes,
            StoredAs::Sealing,
            StoredAs::Unsealing,
        ];
        for from in all {
            for to in all {
                let direct = !from.in_transition() && !to.in_transition() && from != to;
                assert_eq!(from.may_become(to), !direct, "{from:?} to {to:?}");
            }
        }
    }
}
