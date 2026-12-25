//! [`EncryptedField`]: the handle on a required encrypted field of a model.

use core::marker::PhantomData;

use super::sealed_handle::sealed_handle;
use super::{Plaintext, Predicate, SortKey, Var};

/// The handle on a field that holds an encrypted `T`.
///
/// TypeDB stores the field's ciphertext, so a query cannot read its value: the handle has the
/// comparisons and sort keys of a [`Field`](super::Field) only so that using one says why it
/// does not compile, and it keys no group and feeds no reduction.
///
/// ```compile_fail
/// use fundamental_core::model::typeql::query::{EncryptedField, Var};
/// use fundamental_core::secrets::SecretString;
///
/// let ssn: EncryptedField<SecretString> = EncryptedField::new(Var::slot(0), "person-ssn");
/// // error[E0277]: an encrypted field cannot be compared, searched or sorted by in a query
/// let _ = ssn.eq("078-05-1120");
/// ```
#[derive(Debug)]
pub struct EncryptedField<T> {
    owner: Var,
    attribute: &'static str,
    /// `fn() -> T`, so the field's type cannot change the handle's auto traits.
    holds: PhantomData<fn() -> T>,
}

sealed_handle!(EncryptedField);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_knows_the_attribute_its_ciphertext_is_stored_under() {
        let ssn: EncryptedField<()> = EncryptedField::new(Var::slot(1), "person-ssn");
        assert_eq!(ssn.owner(), &Var::slot(1));
        assert_eq!(ssn.attribute(), "person-ssn");
    }
}
