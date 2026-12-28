use crate::{SearchDocument, WordMatch};

/// A document a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The document as the index holds it.
    pub document: SearchDocument,
    /// Every word of it that matched, in the fields the group looked in.
    pub matches: Vec<WordMatch>,
}
