//! [`OpenSealed`]: what turns a stored ciphertext back into plaintext.

use alloc::vec::Vec;

use super::{SealRefusal, SealedField, Value};

/// Opens the ciphertext stored for an encrypted field.
///
/// The adapter implements it over a key manager and attaches it to the
/// [`OwnedValues`](super::OwnedValues) it reads, so a model's fields open themselves and this
/// crate names no cipher.
pub trait OpenSealed: Send + Sync {
    /// The plaintext of `stored`, the value read for `field` of the instance keyed `key`.
    ///
    /// # Errors
    /// [`SealRefusal`] when `stored` is no envelope, does not authenticate for this field and
    /// key, or names a key that is not held.
    fn open(&self, field: &SealedField, key: &Value, stored: &str) -> Result<Vec<u8>, SealRefusal>;
}
