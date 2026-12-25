/// Where a stored value stands against the key its field names today, as its envelope's header
/// says: nothing is decrypted to tell.
///
/// A value is current when its envelope names the field's key id and that key's current
/// version, the highest one the key manager holds. Anything else is stale: sealed under an
/// older version, or under the key id the field named before.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SealState {
    /// Sealed under the field's key id, at that key's current version: there is nothing to do.
    Current,
    /// Sealed under another key id or another version, which the key manager holds: it can be
    /// opened and sealed again.
    Stale,
    /// Sealed under a key id or a version the key manager does not hold: it is stale, and it
    /// stays as it is until a process that holds the key reseals it.
    NotHeld {
        /// The key id the envelope names.
        key_id: String,
        /// The key version the envelope names.
        key_version: u32,
    },
}

impl SealState {
    /// Whether the value is not under its field's current key: stale, held or not.
    #[must_use]
    pub const fn is_stale(&self) -> bool {
        !matches!(self, Self::Current)
    }
}

#[cfg(test)]
mod tests {
    use super::SealState;

    #[test]
    fn only_a_current_value_is_not_stale() {
        assert!(!SealState::Current.is_stale());
        assert!(SealState::Stale.is_stale());
        let not_held = SealState::NotHeld {
            key_id: "pii".to_owned(),
            key_version: 1,
        };
        assert!(not_held.is_stale());
    }
}
