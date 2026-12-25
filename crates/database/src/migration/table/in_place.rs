use std::collections::BTreeSet;

/// What a model declares of the columns it converts between plain and encrypted where they
/// are, without a second column.
///
/// A column being sealed (`#[model(sealing)]`) is not here: until it is declared
/// [`sealed`](Self::sealed) it is a plain column to the schema, and generates nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InPlace {
    /// Encrypted columns that were stored plain and whose values were sealed where they are
    /// (`#[model(sealed_in_place)]`): the next migration gives each its marker.
    pub sealed: BTreeSet<String>,
    /// Encrypted columns being unsealed (`#[model(unsealing)]`): each has lost its marker,
    /// is read either way and written plain.
    pub unsealing: BTreeSet<String>,
    /// Plain columns that were encrypted and whose values were opened where they are
    /// (`#[model(unsealed_in_place)]`): the next migration checks that no envelope is left.
    pub unsealed: BTreeSet<String>,
}

impl InPlace {
    /// Whether the model let `column`'s marker go: it is being unsealed, or was.
    #[must_use]
    pub fn unmarks(&self, column: &str) -> bool {
        self.unsealing.contains(column) || self.unsealed.contains(column)
    }
}
