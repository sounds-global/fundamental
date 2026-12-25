//! [`Resealing`]: what the diff does with a field that changed whether it is encrypted.

/// What the diff does with an attribute type that stays and changes whether its values are
/// ciphertext: what is stored under it is then not what the models read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resealing {
    /// Refused: the steps are for a migration to hold, and no statement moves the values.
    Refused,
    /// Reported, as the step that gives or takes the marker of an encrypted field: the steps
    /// say what a database is short of, and are shown, never written to a file.
    Reported,
}
