//! [`OptionalEncryptedField`]: the handle on an optional encrypted field of a model.

use core::marker::PhantomData;

use super::sealed_handle::sealed_handle;
use super::single_valued::owns;
use super::{Plaintext, Predicate, SortKey, Var};

/// The handle on a field that holds an encrypted `T` or nothing.
///
/// A query can ask whether a value is there, which TypeDB knows without reading it:
/// [`is_some`](Self::is_some) and [`is_none`](Self::is_none). It cannot read the value, as
/// [`EncryptedField`](super::EncryptedField) says.
///
/// ```
/// use fundamental_core::model::typeql::query::{OptionalEncryptedField, Var};
/// use fundamental_core::secrets::SecretString;
///
/// let ssn: OptionalEncryptedField<SecretString> =
///     OptionalEncryptedField::new(Var::slot(0), "person-ssn");
/// let unrecorded = ssn.is_none();
/// # let _ = unrecorded;
/// ```
#[derive(Debug)]
pub struct OptionalEncryptedField<T> {
    owner: Var,
    attribute: &'static str,
    /// `fn() -> T`, so the field's type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> T>,
}

sealed_handle!(OptionalEncryptedField);

impl<T> OptionalEncryptedField<T> {
    /// The field holds nothing.
    pub fn is_none(&self) -> Predicate {
        !self.is_some()
    }

    /// The field holds a value.
    pub fn is_some(&self) -> Predicate {
        owns(&self.owner, self.attribute)
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use super::*;

    #[test]
    fn a_value_is_there_or_it_is_not_and_nothing_reads_it() {
        let ssn: OptionalEncryptedField<()> =
            OptionalEncryptedField::new(Var::slot(0), "person-ssn");
        let owned = Predicate::Owns {
            owner: Var::slot(0),
            attribute: "person-ssn",
        };
        assert_eq!(ssn.is_some(), owned);
        assert_eq!(ssn.is_none(), Predicate::Not(Box::new(owned)));
    }
}
