//! [`SealedField`]: an encrypted field of a model, and what its ciphertext is bound to.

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
