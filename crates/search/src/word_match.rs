use std::ops::Range;

/// Where a word of a document matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordMatch {
    /// The search field.
    pub field: String,
    /// The bytes of the field's text that matched: from the start of the word, over at least the
    /// part that was searched for.
    pub range: Range<usize>,
}
