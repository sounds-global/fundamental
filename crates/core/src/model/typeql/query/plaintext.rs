//! [`Plaintext`]: what a field would have to be for a query to read its value.

/// A field whose value TypeDB holds as it is, so a query can compare, search and sort by it.
///
/// No handle implements it. The handle of an encrypted field names it as the bound of every
/// method a query would read the value with, so that using one is refused where it is written,
/// with why.
#[diagnostic::on_unimplemented(
    message = "an encrypted field cannot be compared, searched or sorted by in a query",
    label = "stored as ciphertext",
    note = "TypeDB holds only the ciphertext of an encrypted field, and a new one each time it \
            is written, so no query can read, match or order its value. Filter on another \
            field, or read the instances and compare in the application. An optional encrypted \
            field can be asked `is_some()` and `is_none()`."
)]
pub trait Plaintext {
    /// Never called: nothing implements the trait.
    #[doc(hidden)]
    fn never<R>(&self) -> R;
}
