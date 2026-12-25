//! [`SealRefusal`]: why a stored ciphertext was not opened.

use core::fmt;

/// Why the ciphertext stored for an encrypted field did not become its plaintext.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SealRefusal {
    /// Nothing that opens sealed values was given to the read: the pool has no key manager.
    NoKeyManager,
    /// The instance has no key attribute, so there is nothing its sealed values are bound to.
    NoKey,
    /// The stored value is not an envelope this framework writes.
    Envelope,
    /// The envelope did not authenticate: it was written under another key, for another
    /// instance or attribute, or it was changed.
    Decrypt,
    /// The field's key, or the version of it an envelope names, is not one this process holds.
    KeyNotHeld,
    /// The key store failed, which says nothing about the stored value.
    Unavailable,
}

impl fmt::Display for SealRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoKeyManager => "no key manager is attached to open it",
            Self::NoKey => "its instance has no key for it to be bound to",
            Self::Envelope => "the stored value is not an encryption envelope",
            Self::Decrypt => "the envelope does not authenticate for this instance and attribute",
            Self::KeyNotHeld => "its key, or that version of it, is not held by this process",
            Self::Unavailable => "the key store failed",
        })
    }
}

impl core::error::Error for SealRefusal {}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn a_refusal_says_why_without_naming_a_value() {
        assert_eq!(
            SealRefusal::NoKeyManager.to_string(),
            "no key manager is attached to open it"
        );
        assert_eq!(
            SealRefusal::KeyNotHeld.to_string(),
            "its key, or that version of it, is not held by this process"
        );
    }
}
